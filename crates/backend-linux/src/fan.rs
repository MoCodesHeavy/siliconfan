//! The MacBook fan via `macsmc_hwmon`'s `fanN_target` (writable only with `fan_control=1`).
//! Writing an RPM in min..=max takes manual control; writing `0` hands back to Apple.
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use siliconfan_core::control::FanReading;
use siliconfan_core::fan::FanDevice;

pub const CHIP: &str = "macsmc_hwmon";

#[derive(Debug)]
pub struct LinuxFan {
    dir: PathBuf,
    n: u32,
}

impl LinuxFan {
    pub fn target_path(&self) -> PathBuf {
        self.dir.join(format!("fan{}_target", self.n))
    }

    fn read_num(&self, what: &str) -> io::Result<f64> {
        let p = self.dir.join(format!("fan{}_{what}", self.n));
        fs::read_to_string(p)?
            .trim()
            .parse()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{what}: {e}")))
    }

    fn write(&self, value: i64) -> io::Result<()> {
        fs::write(self.target_path(), format!("{value}\n"))
    }
}

impl FanDevice for LinuxFan {
    fn read(&mut self) -> io::Result<FanReading> {
        Ok(FanReading { target: self.read_num("target")?, min: self.read_num("min")?, max: self.read_num("max")? })
    }

    fn set_manual(&mut self, rpm: f64) -> io::Result<()> {
        if !rpm.is_finite() || rpm <= 0.0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("bad rpm {rpm}")));
        }
        self.write(rpm.round() as i64)
    }

    fn set_apple(&mut self) -> io::Result<()> {
        self.write(0)
    }
}

/// Finds the `macsmc_hwmon` chip by name and its first fan whose `_target` is writable.
/// Every fan on the `macsmc_hwmon` chip, in fanN order. `Ok(vec![])` when the chip has no
/// fans (e.g. a MacBook Air). Errors when the chip is missing or its fans are read-only.
pub fn find_fans(hwmon_root: &Path) -> Result<Vec<LinuxFan>, String> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(hwmon_root)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    let Some(dir) = dirs.into_iter().find(|d| fs::read_to_string(d.join("name")).unwrap_or_default().trim() == CHIP) else {
        return Err(format!("{CHIP} not found"));
    };
    let mut fans = Vec::new();
    for n in 1..=8u32 {
        if !dir.join(format!("fan{n}_input")).exists() {
            continue;
        }
        let writable = fs::metadata(dir.join(format!("fan{n}_target"))).is_ok_and(|m| m.permissions().mode() & 0o200 != 0);
        if !writable {
            return Err(format!("fan control is off (fan{n}_target is read-only; enable fan_control)"));
        }
        fans.push(LinuxFan { dir: dir.clone(), n });
    }
    Ok(fans)
}

/// Hands every fan back to Apple. Used by `siliconfand --restore-auto` (systemd ExecStopPost).
/// Every fan is tried even if one fails; the first error is returned.
pub fn restore_apple(hwmon_root: &Path) -> Result<(), String> {
    let mut first_err = None;
    for mut f in find_fans(hwmon_root)? {
        if let Err(e) = f.set_apple() {
            first_err.get_or_insert(format!("fan{}: {e}", f.n));
        }
    }
    first_err.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn chip(root: &Path, dir: &str, writable: bool) -> PathBuf {
        let d = root.join(dir);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("name"), "macsmc_hwmon\n").unwrap();
        fs::write(d.join("fan1_input"), "1198\n").unwrap();
        fs::write(d.join("fan1_min"), "1199\n").unwrap();
        fs::write(d.join("fan1_max"), "7199\n").unwrap();
        fs::write(d.join("fan1_target"), "1200\n").unwrap();
        let mode = if writable { 0o644 } else { 0o444 };
        fs::set_permissions(d.join("fan1_target"), fs::Permissions::from_mode(mode)).unwrap();
        d
    }

    fn target(d: &Path) -> String {
        fs::read_to_string(d.join("fan1_target")).unwrap().trim().to_string()
    }

    #[test]
    fn finds_writable_fan_by_name() {
        let t = tempfile::tempdir().unwrap();
        let d = chip(t.path(), "hwmon9", true);
        let f = find_fans(t.path()).unwrap().remove(0);
        assert_eq!(f.target_path(), d.join("fan1_target"));
    }

    #[test]
    fn read_only_target_means_no_fan_device() {
        let t = tempfile::tempdir().unwrap();
        chip(t.path(), "hwmon3", false);
        let e = find_fans(t.path()).err().unwrap();
        assert!(e.contains("fan control is off"), "{e}");
    }

    #[test]
    fn missing_chip_is_reported() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(find_fans(t.path()).err().unwrap(), "macsmc_hwmon not found");
    }

    #[test]
    fn set_manual_writes_integer_rpm() {
        let t = tempfile::tempdir().unwrap();
        let d = chip(t.path(), "hwmon3", true);
        find_fans(t.path()).unwrap().remove(0).set_manual(4750.4).unwrap();
        assert_eq!(target(&d), "4750");
    }

    #[test]
    fn set_apple_writes_zero() {
        let t = tempfile::tempdir().unwrap();
        let d = chip(t.path(), "hwmon3", true);
        find_fans(t.path()).unwrap().remove(0).set_apple().unwrap();
        assert_eq!(target(&d), "0");
    }

    #[test]
    fn read_parses_target_min_max() {
        let t = tempfile::tempdir().unwrap();
        chip(t.path(), "hwmon3", true);
        let r = find_fans(t.path()).unwrap().remove(0).read().unwrap();
        assert_eq!((r.target, r.min, r.max), (1200., 1199., 7199.));
    }

    #[test]
    fn write_error_reports_and_rescans() {
        let t = tempfile::tempdir().unwrap();
        let d = chip(t.path(), "hwmon3", true);
        let mut f = find_fans(t.path()).unwrap().remove(0);
        fs::remove_dir_all(&d).unwrap();
        assert!(f.set_manual(3000.).is_err());
        assert_eq!(find_fans(t.path()).err().unwrap(), "macsmc_hwmon not found");
    }

    #[test]
    fn restore_auto_cli_writes_zero() {
        let t = tempfile::tempdir().unwrap();
        let d = chip(t.path(), "hwmon3", true);
        restore_apple(t.path()).unwrap();
        assert_eq!(target(&d), "0");
    }

    #[test]
    fn two_fans_found() {
        let t = tempfile::tempdir().unwrap();
        let d = chip(t.path(), "hwmon3", true);
        for (f, v) in [("fan2_input", "1000"), ("fan2_min", "1000"), ("fan2_max", "5000"), ("fan2_target", "0")] {
            fs::write(d.join(f), format!("{v}\n")).unwrap();
        }
        let fans = find_fans(t.path()).unwrap();
        assert_eq!(fans.len(), 2);
        assert_eq!(fans[1].target_path(), d.join("fan2_target"));
    }

    #[test]
    fn no_fan_inputs_is_empty_ok() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("hwmon0");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("name"), "macsmc_hwmon\n").unwrap();
        fs::write(d.join("temp1_input"), "40000\n").unwrap();
        assert!(find_fans(t.path()).unwrap().is_empty());
    }
}
