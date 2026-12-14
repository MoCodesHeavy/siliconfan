//! Extra SMC sensors through the read-only `siliconfan_smc` module (`/dev/siliconfan_smc`).
//! The sensor logic lives in `siliconfan_core::smc_sensors`; this file is the Linux port.
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use siliconfan_core::smc::{parse_list, parse_read, ListedKey};
pub use siliconfan_core::smc_sensors::{SmcPort, SmcSensors};

pub const DEV_PATH: &str = "/dev/siliconfan_smc";

/// The module's text protocol: one command → one response.
pub trait TextSmc: Send {
    fn command(&mut self, cmd: &str) -> io::Result<String>;
}

/// `list` and `read K…` over any [`TextSmc`].
pub struct TextPort<T: TextSmc>(pub T);

impl<T: TextSmc> SmcPort for TextPort<T> {
    fn list(&mut self) -> io::Result<Vec<ListedKey>> {
        Ok(parse_list(&self.0.command("list")?))
    }
    fn read(&mut self, keys: &[&str]) -> io::Result<HashMap<String, Vec<u8>>> {
        Ok(parse_read(&self.0.command(&format!("read {}", keys.join(" ")))?))
    }
}

pub struct DevSmc {
    path: PathBuf,
}

/// `None` when the module isn't loaded (no device node).
pub fn open_dev(path: &Path) -> Option<TextPort<DevSmc>> {
    path.exists().then(|| TextPort(DevSmc { path: path.to_path_buf() }))
}

impl TextSmc for DevSmc {
    /// One command per open: write it, then read the whole response.
    fn command(&mut self, cmd: &str) -> io::Result<String> {
        use std::io::{Read, Write};
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&self.path)?;
        f.write_all(format!("{}\n", cmd.trim_end()).as_bytes())?;
        let mut out = String::new();
        f.read_to_string(&mut out)?;
        Ok(out)
    }
}

/// Keys the device tree already gives macsmc_hwmon (`soc/smc@*/hwmon/*/apple,key-id`).
pub fn dt_hwmon_keys(dt: &Path) -> HashSet<String> {
    let Ok(soc) = std::fs::read_dir(dt.join("soc")) else { return HashSet::new() };
    soc.filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("smc@"))
        .filter_map(|e| std::fs::read_dir(e.path().join("hwmon")).ok())
        .flatten()
        .filter_map(|e| std::fs::read(e.ok()?.path().join("apple,key-id")).ok())
        .map(|b| String::from_utf8_lossy(&b).trim_end_matches('\0').to_string())
        .filter(|k| k.len() == 4)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use siliconfan_core::metric::{Group, Sample, Unit};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// In-memory stand-in for the module.
    #[derive(Clone, Default)]
    pub(crate) struct FakeSmc {
        pub list: String,
        pub values: HashMap<String, Vec<u8>>,
        pub fail_reads: Arc<Mutex<bool>>,
    }
    impl TextSmc for FakeSmc {
        fn command(&mut self, cmd: &str) -> io::Result<String> {
            let cmd = cmd.trim();
            if cmd == "list" {
                return Ok(self.list.clone());
            }
            if *self.fail_reads.lock().unwrap() {
                return Err(io::Error::other("smc gone"));
            }
            let keys = cmd.strip_prefix("read ").ok_or_else(|| io::Error::other("bad cmd"))?;
            Ok(keys
                .split_whitespace()
                .map(|k| match self.values.get(k) {
                    Some(b) => format!("{k} {}\n", b.iter().map(|x| format!("{x:02x}")).collect::<String>()),
                    None => format!("{k} !EPERM\n"),
                })
                .collect())
        }
    }

    pub(crate) fn fake() -> FakeSmc {
        FakeSmc {
            list: "#count 3\nTp01 flt_ 4\nTz9Q flt_ 4\nPSTR flt_ 4\n".into(),
            values: HashMap::from([("Tp01".into(), 55f32.to_le_bytes().to_vec()), ("Tz9Q".into(), 40f32.to_le_bytes().to_vec())]),
            ..Default::default()
        }
    }

    #[test]
    fn discover_names_known_and_raw_keys() {
        let mut f = TextPort(fake());
        let s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::from(["PSTR".to_string()])).unwrap();
        let infos = s.infos();
        assert_eq!(infos.len(), 2);
        assert_eq!(s.count(), 2);
        let a = infos.iter().find(|i| i.id == "smc.Tp01").unwrap();
        // Measured on M2: built-in name. Unmeasured keys keep their raw code.
        assert_eq!((a.label.as_str(), a.group, a.unit), ("CPU die sensor 2", Group::Temperature, Unit::Celsius));
        assert_eq!(infos.iter().find(|i| i.id == "smc.Tz9Q").unwrap().label, "Tz9Q");
    }

    #[test]
    fn read_decodes_values() {
        let mut f = TextPort(fake());
        let mut s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::new()).unwrap();
        let v = s.read(&mut f).unwrap();
        assert!(v.contains(&Sample { id: "smc.Tp01".into(), value: 55.0 }));
        assert!(v.contains(&Sample { id: "smc.Tz9Q".into(), value: 40.0 }));
        assert!(!v.iter().any(|s| s.id == "smc.PSTR"), "PSTR answered !EPERM, so no sample (text protocol → core)");
    }

    #[test]
    fn dt_hwmon_keys_reads_fixture() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("soc/smc@0/hwmon/power-PSTR");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("apple,key-id"), b"PSTR\0").unwrap();
        assert_eq!(dt_hwmon_keys(t.path()), HashSet::from(["PSTR".to_string()]));
        assert!(dt_hwmon_keys(&t.path().join("nope")).is_empty());
    }
}
