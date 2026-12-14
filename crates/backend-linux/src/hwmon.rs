use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use siliconfan_core::metric::{Group, MetricInfo, Unit};

/// One readable hwmon value.
#[derive(Debug, Clone, PartialEq)]
pub struct HwSensor {
    pub chip: String,
    pub attr: String,
    pub info: MetricInfo,
    pub input_path: PathBuf,
    /// Multiply the raw integer by this to get the published unit.
    pub scale: f64,
}

pub use siliconfan_core::hwmon_keys::slug;

fn kind(prefix: &str) -> Option<(Group, Unit, f64)> {
    Some(match prefix {
        "temp" => (Group::Temperature, Unit::Celsius, 1e-3),
        "power" => (Group::Power, Unit::Watt, 1e-6),
        "curr" => (Group::Current, Unit::Ampere, 1e-3),
        "in" => (Group::Voltage, Unit::Volt, 1e-3),
        "fan" => (Group::Fan, Unit::Rpm, 1.0),
        _ => return None,
    })
}

/// Splits `"temp12_input"` into `("temp", 12)`.
fn parse_input(file: &str) -> Option<(&str, u32)> {
    let attr = file.strip_suffix("_input")?;
    let split = attr.find(|c: char| c.is_ascii_digit())?;
    let (prefix, num) = attr.split_at(split);
    Some((prefix, num.parse().ok()?))
}

fn read_trimmed(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

/// Numeric sort key for `hwmonN` directory names.
fn dir_key(p: &Path) -> (u64, String) {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let n = name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(u64::MAX);
    (n, name)
}

/// Discover every sensor under `root` (normally `/sys/class/hwmon`), identifying chips by
/// their `name` file, never by index.
pub fn scan_hwmon(root: &Path) -> Vec<HwSensor> {
    let Ok(entries) = fs::read_dir(root) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort_by_key(|d| dir_key(d));

    let mut used = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Some(chip) = read_trimmed(&dir.join("name")) else { continue };
        let Ok(files) = fs::read_dir(&dir) else { continue };
        let mut attrs: Vec<(String, u32)> = files
            .filter_map(|f| f.ok()?.file_name().into_string().ok())
            .filter_map(|f| parse_input(&f).map(|(p, n)| (p.to_string(), n)))
            .filter(|(p, _)| kind(p).is_some())
            .collect();
        attrs.sort();

        for (prefix, n) in attrs {
            let (group, unit, scale) = kind(&prefix).expect("filtered");
            let attr = format!("{prefix}{n}");
            let label = read_trimmed(&dir.join(format!("{attr}_label"))).unwrap_or_else(|| attr.clone());
            let base = format!("hwmon.{chip}.{}", slug(&label));
            let mut push = |suffix: &str, label: String, file: String| {
                let path = dir.join(file);
                if !path.exists() {
                    return;
                }
                let mut id = format!("{base}{suffix}");
                let mut k = 2;
                while used.contains(&id) {
                    id = format!("{base}{suffix}-{k}");
                    k += 1;
                }
                used.insert(id.clone());
                out.push(HwSensor {
                    chip: chip.clone(),
                    attr: attr.clone(),
                    info: MetricInfo::new(id, label, group, unit),
                    input_path: path,
                    scale,
                });
            };
            push("", label.clone(), format!("{attr}_input"));
            if prefix == "fan" {
                for extra in ["target", "min", "max"] {
                    push(&format!("-{extra}"), format!("{label} {extra}"), format!("{attr}_{extra}"));
                }
            }
        }
    }
    out
}

/// Current value in published units, or `None` on any IO/parse error.
pub fn read_sensor(s: &HwSensor) -> Option<f64> {
    let raw: f64 = read_trimmed(&s.input_path)?.parse().ok()?;
    Some(raw * s.scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::metric::{Group, Unit};
    use std::fs;

    /// Creates `<root>/<dir>` hwmon chip. Each sensor: (attr, label or "", input value).
    fn mk_chip(root: &Path, dir: &str, name: &str, sensors: &[(&str, &str, &str)]) -> PathBuf {
        let d = root.join(dir);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("name"), format!("{name}\n")).unwrap();
        for (attr, label, value) in sensors {
            fs::write(d.join(format!("{attr}_input")), format!("{value}\n")).unwrap();
            if !label.is_empty() {
                fs::write(d.join(format!("{attr}_label")), format!("{label}\n")).unwrap();
            }
        }
        d
    }

    fn smc(root: &Path) -> PathBuf {
        mk_chip(
            root,
            "hwmon7",
            "macsmc_hwmon",
            &[
                ("temp1", "NAND Flash Temperature", "47373"),
                ("power4", "Heatpipe Power", "4243878"),
                ("curr1", "AC Input Current", "2500"),
                ("in0", "Battery Voltage", "12384"),
                ("fan1", "Fan", "1198"),
            ],
        )
    }

    fn find<'a>(v: &'a [HwSensor], id: &str) -> &'a HwSensor {
        v.iter().find(|s| s.info.id == id).unwrap_or_else(|| panic!("missing {id}: {:?}", v.iter().map(|s| &s.info.id).collect::<Vec<_>>()))
    }

    #[test]
    fn finds_chip_regardless_of_index() {
        let t = tempfile::tempdir().unwrap();
        smc(t.path());
        let v = scan_hwmon(t.path());
        let s = find(&v, "hwmon.macsmc_hwmon.nand-flash-temperature");
        assert_eq!(s.chip, "macsmc_hwmon");
        assert_eq!(s.info.group, Group::Temperature);
    }

    #[test]
    fn converts_units() {
        let t = tempfile::tempdir().unwrap();
        smc(t.path());
        let v = scan_hwmon(t.path());
        let r = |id| read_sensor(find(&v, id)).unwrap();
        assert!((r("hwmon.macsmc_hwmon.nand-flash-temperature") - 47.373).abs() < 1e-9);
        assert!((r("hwmon.macsmc_hwmon.heatpipe-power") - 4.243878).abs() < 1e-9);
        assert!((r("hwmon.macsmc_hwmon.ac-input-current") - 2.5).abs() < 1e-9);
        assert!((r("hwmon.macsmc_hwmon.battery-voltage") - 12.384).abs() < 1e-9);
        assert_eq!(r("hwmon.macsmc_hwmon.fan"), 1198.);
        assert_eq!(find(&v, "hwmon.macsmc_hwmon.heatpipe-power").info.unit, Unit::Watt);
        assert_eq!(find(&v, "hwmon.macsmc_hwmon.fan").info.unit, Unit::Rpm);
    }

    #[test]
    fn fan_limits_and_target_are_exposed() {
        let t = tempfile::tempdir().unwrap();
        let d = smc(t.path());
        fs::write(d.join("fan1_target"), "1200\n").unwrap();
        fs::write(d.join("fan1_min"), "1199\n").unwrap();
        fs::write(d.join("fan1_max"), "7199\n").unwrap();
        let v = scan_hwmon(t.path());
        assert_eq!(read_sensor(find(&v, "hwmon.macsmc_hwmon.fan-target")), Some(1200.));
        assert_eq!(read_sensor(find(&v, "hwmon.macsmc_hwmon.fan-min")), Some(1199.));
        assert_eq!(read_sensor(find(&v, "hwmon.macsmc_hwmon.fan-max")), Some(7199.));
        assert_eq!(find(&v, "hwmon.macsmc_hwmon.fan-max").info.label, "Fan max");
    }

    #[test]
    fn unreadable_input_is_skipped() {
        let t = tempfile::tempdir().unwrap();
        let d = smc(t.path());
        let v = scan_hwmon(t.path());
        fs::remove_file(d.join("temp1_input")).unwrap();
        fs::write(d.join("power4_input"), "garbage\n").unwrap();
        assert_eq!(read_sensor(find(&v, "hwmon.macsmc_hwmon.nand-flash-temperature")), None);
        assert_eq!(read_sensor(find(&v, "hwmon.macsmc_hwmon.heatpipe-power")), None);
        assert_eq!(read_sensor(find(&v, "hwmon.macsmc_hwmon.fan")), Some(1198.));
    }

    #[test]
    fn duplicate_labels_get_suffix() {
        let t = tempfile::tempdir().unwrap();
        mk_chip(t.path(), "hwmon4", "tas2764", &[("temp1", "", "40000")]);
        mk_chip(t.path(), "hwmon5", "tas2764", &[("temp1", "", "41000")]);
        let v = scan_hwmon(t.path());
        let ids: Vec<&str> = v.iter().map(|s| s.info.id.as_str()).collect();
        assert!(ids.contains(&"hwmon.tas2764.temp1"));
        assert!(ids.contains(&"hwmon.tas2764.temp1-2"));
    }

    #[test]
    fn missing_root_gives_empty() {
        assert!(scan_hwmon(Path::new("/nonexistent/siliconfan")).is_empty());
    }
}
