//! SMC sensors shared by every OS: which keys to read, their metric infos, and batched reads.
//! Each OS supplies an [`SmcPort`] (Linux: the `siliconfan_smc` module; macOS: IOKit).

use std::collections::{HashMap, HashSet};
use std::io;

use crate::metric::{Group, MetricInfo, Sample};
pub use crate::smc::ListedKey;
use crate::smc::{decode, select, sensor_kind};
use crate::smc_keys::{asleep_below, known_label};

/// Raw access to one SMC.
pub trait SmcPort: Send {
    /// Every readable, non-function key with type and size.
    fn list(&mut self) -> io::Result<Vec<ListedKey>>;
    /// Raw bytes for each key that could be read; others are absent.
    fn read(&mut self, keys: &[&str]) -> io::Result<HashMap<String, Vec<u8>>>;
}

/// At most this many keys per `read` (the Linux module's limit).
pub const BATCH: usize = 256;

/// Keys outside the fresh set are read on every `SLOW_EVERY`th tick and repeat their last
/// reading in between. Each SMC read costs ~35 µs on macOS, and ~285 keys a second was most
/// of the daemon's CPU (Mac test 9).
pub const SLOW_EVERY: u32 = 5;

struct Key {
    key: String,
    ty: String,
    info: MetricInfo,
    /// Readings below this mean the sensor is asleep (see `asleep_below`).
    asleep_below: Option<f64>,
    /// Last awake reading, reported while the sensor sleeps.
    held: Option<f64>,
    /// Read every tick: the ids given to [`SmcSensors::set_fresh`]; until it is first called,
    /// every temperature (a safe start). Others are read every `SLOW_EVERY` ticks.
    fresh: bool,
    /// What the last read reported; repeated by slow keys between their reads.
    last: Option<f64>,
}

/// The sensor-shaped SMC keys chosen at discovery, read in batches.
pub struct SmcSensors {
    keys: Vec<Key>,
    tick: u32,
}

impl SmcSensors {
    /// Keys in `skip` are reported elsewhere (hwmon on Linux, under hwmon IDs on macOS).
    pub fn discover(port: &mut dyn SmcPort, soc: Option<&str>, skip: &HashSet<String>) -> io::Result<SmcSensors> {
        let listed = port.list()?;
        let keys = select(&listed, skip)
            .into_iter()
            .filter_map(|k| {
                let (group, unit) = sensor_kind(&k.key)?;
                let label = known_label(soc, &k.key).unwrap_or_else(|| k.key.clone());
                let info = MetricInfo::new(format!("smc.{}", k.key), label, group, unit);
                let asleep_below = asleep_below(soc, &k.key);
                let fresh = info.group == Group::Temperature;
                Some(Key { key: k.key, ty: k.ty, info, asleep_below, held: None, fresh, last: None })
            })
            .collect();
        Ok(SmcSensors { keys, tick: 0 })
    }

    /// Metric ids to read every tick (curve inputs, CPU/GPU die temperatures, what the app
    /// shows by role, what derived metrics add up). Replaces the previous set.
    pub fn set_fresh(&mut self, ids: &HashSet<String>) {
        for k in &mut self.keys {
            k.fresh = ids.contains(&k.info.id);
        }
    }

    pub fn infos(&self) -> Vec<MetricInfo> {
        self.keys.iter().map(|k| k.info.clone()).collect()
    }

    /// Keys the port refuses or fails to read are left out (their curves then count as lost)
    /// until a later read succeeds. A sleeping sensor reports its last awake reading, or
    /// nothing if it has none yet. Fresh keys are read every call, the rest every
    /// `SLOW_EVERY`th call (the first included), repeating their last reading in between.
    pub fn read(&mut self, port: &mut dyn SmcPort) -> io::Result<Vec<Sample>> {
        let all = self.tick.is_multiple_of(SLOW_EVERY);
        self.tick = self.tick.wrapping_add(1);
        let due: Vec<usize> = (0..self.keys.len()).filter(|&i| all || self.keys[i].fresh).collect();
        for chunk in due.chunks(BATCH) {
            let names: Vec<&str> = chunk.iter().map(|&i| self.keys[i].key.as_str()).collect();
            let raw = match port.read(&names) {
                Ok(raw) => raw,
                Err(e) => {
                    // Nothing held may outlive a failing SMC: every key counts as lost.
                    for k in &mut self.keys {
                        k.last = None;
                    }
                    self.tick = 0;
                    return Err(e);
                }
            };
            for &i in chunk {
                let k = &mut self.keys[i];
                let v = raw.get(&k.key).and_then(|b| decode(&k.ty, b));
                k.last = match (v, k.asleep_below) {
                    (None, _) => None,
                    (Some(v), Some(floor)) if v < floor => k.held,
                    (Some(v), Some(_)) => Some(*k.held.insert(v)),
                    (Some(v), None) => Some(v),
                };
            }
        }
        Ok(self.keys.iter().filter_map(|k| Some(Sample { id: k.info.id.clone(), value: k.last? })).collect())
    }

    pub fn count(&self) -> usize {
        self.keys.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metric::{Group, Sample, Unit};
    use std::sync::{Arc, Mutex};

    /// In-memory port: listed keys, raw values, a fail switch and a count of `read` calls.
    #[derive(Clone, Default)]
    struct FakePort {
        list: Vec<ListedKey>,
        values: HashMap<String, Vec<u8>>,
        fail_reads: bool,
        reads: Arc<Mutex<usize>>,
        /// Every key asked for, in order.
        asked: Arc<Mutex<Vec<String>>>,
    }
    impl SmcPort for FakePort {
        fn list(&mut self) -> io::Result<Vec<ListedKey>> {
            Ok(self.list.clone())
        }
        fn read(&mut self, keys: &[&str]) -> io::Result<HashMap<String, Vec<u8>>> {
            *self.reads.lock().unwrap() += 1;
            self.asked.lock().unwrap().extend(keys.iter().map(|k| k.to_string()));
            if self.fail_reads {
                return Err(io::Error::other("smc gone"));
            }
            Ok(keys.iter().filter_map(|k| Some((k.to_string(), self.values.get(*k)?.clone()))).collect())
        }
    }

    fn flt(key: &str) -> ListedKey {
        ListedKey { key: key.into(), ty: "flt ".into(), size: 4 }
    }

    fn fake() -> FakePort {
        FakePort {
            list: vec![flt("Tp01"), flt("Tz9Q"), flt("PSTR")],
            values: HashMap::from([("Tp01".into(), 55f32.to_le_bytes().to_vec()), ("Tz9Q".into(), 40f32.to_le_bytes().to_vec())]),
            ..Default::default()
        }
    }

    #[test]
    fn discover_names_known_and_raw_keys() {
        let mut f = fake();
        let s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::from(["PSTR".to_string()])).unwrap();
        let infos = s.infos();
        assert_eq!((infos.len(), s.count()), (2, 2));
        let a = infos.iter().find(|i| i.id == "smc.Tp01").unwrap();
        assert_eq!((a.label.as_str(), a.group, a.unit), ("CPU die sensor 2", Group::Temperature, Unit::Celsius));
        assert_eq!(infos.iter().find(|i| i.id == "smc.Tz9Q").unwrap().label, "Tz9Q");
    }

    #[test]
    fn skip_set_is_left_out() {
        let mut f = fake();
        f.list.push(flt("TB0T"));
        let s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::from(["TB0T".to_string()])).unwrap();
        assert!(!s.infos().iter().any(|i| i.id == "smc.TB0T"));
    }

    #[test]
    fn read_decodes_values_and_leaves_out_unreadable() {
        let mut f = fake();
        let mut s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::new()).unwrap();
        let v = s.read(&mut f).unwrap();
        assert!(v.contains(&Sample { id: "smc.Tp01".into(), value: 55.0 }));
        assert!(v.contains(&Sample { id: "smc.Tz9Q".into(), value: 40.0 }));
        assert!(!v.iter().any(|s| s.id == "smc.PSTR"));
    }

    #[test]
    fn read_error_is_returned() {
        let mut f = fake();
        let mut s = SmcSensors::discover(&mut f, None, &HashSet::new()).unwrap();
        f.fail_reads = true;
        assert!(s.read(&mut f).is_err());
    }

    #[test]
    fn reads_in_batches_of_256() {
        let mut f = FakePort::default();
        for i in 0..300 {
            let k = format!("T{i:03}");
            f.values.insert(k.clone(), 30f32.to_le_bytes().to_vec());
            f.list.push(flt(&k));
        }
        let mut s = SmcSensors::discover(&mut f, None, &HashSet::new()).unwrap();
        let v = s.read(&mut f).unwrap();
        assert_eq!(*f.reads.lock().unwrap(), 2);
        assert_eq!(v.len(), 300);
        assert_eq!(BATCH, 256);
    }

    #[test]
    fn sleeping_key_holds_after_refactor() {
        let mut f = FakePort { list: vec![flt("Tg0e")], ..Default::default() };
        f.values.insert("Tg0e".into(), 4.6f32.to_le_bytes().to_vec());
        let mut s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::new()).unwrap();
        assert!(s.read(&mut f).unwrap().is_empty(), "asleep and never seen awake: nothing");
        f.values.insert("Tg0e".into(), 50.0f32.to_le_bytes().to_vec());
        assert_eq!(s.read(&mut f).unwrap(), vec![Sample { id: "smc.Tg0e".into(), value: 50.0 }]);
        f.values.insert("Tg0e".into(), 4.6f32.to_le_bytes().to_vec());
        assert_eq!(s.read(&mut f).unwrap(), vec![Sample { id: "smc.Tg0e".into(), value: 50.0 }], "held");
    }

    fn port_with(keys: &[(&str, f32)]) -> FakePort {
        let mut f = FakePort::default();
        for (k, v) in keys {
            f.list.push(flt(k));
            f.values.insert(k.to_string(), v.to_le_bytes().to_vec());
        }
        f
    }

    fn asked(f: &FakePort, key: &str) -> usize {
        f.asked.lock().unwrap().iter().filter(|k| *k == key).count()
    }

    fn value(v: &[Sample], id: &str) -> Option<f64> {
        v.iter().find(|s| s.id == id).map(|s| s.value)
    }

    #[test]
    fn slow_keys_are_read_every_fifth_tick_and_repeat_in_between() {
        // VD0R: a voltage (slow); TB0T: a temperature (always fresh).
        let mut f = port_with(&[("VD0R", 12.0), ("TB0T", 30.0)]);
        let mut s = SmcSensors::discover(&mut f, None, &HashSet::new()).unwrap();
        let first = s.read(&mut f).unwrap();
        assert_eq!(value(&first, "smc.VD0R"), Some(12.0));
        f.values.insert("VD0R".into(), 13f32.to_le_bytes().to_vec());
        for _ in 1..SLOW_EVERY {
            let v = s.read(&mut f).unwrap();
            assert_eq!(value(&v, "smc.VD0R"), Some(12.0), "held between reads");
            assert_eq!(value(&v, "smc.TB0T"), Some(30.0));
        }
        assert_eq!((asked(&f, "VD0R"), asked(&f, "TB0T")), (1, SLOW_EVERY as usize));
        assert_eq!(value(&s.read(&mut f).unwrap(), "smc.VD0R"), Some(13.0), "read again on tick SLOW_EVERY");
        assert_eq!(SLOW_EVERY, 5);
    }

    #[test]
    fn fresh_ids_are_read_every_tick() {
        let mut f = port_with(&[("PSTR", 6.0), ("IBAT", 1.0)]);
        let mut s = SmcSensors::discover(&mut f, None, &HashSet::new()).unwrap();
        s.set_fresh(&HashSet::from(["smc.PSTR".to_string()]));
        for _ in 0..SLOW_EVERY {
            s.read(&mut f).unwrap();
        }
        assert_eq!((asked(&f, "PSTR"), asked(&f, "IBAT")), (SLOW_EVERY as usize, 1));
        // A new set replaces the old one.
        s.set_fresh(&HashSet::new());
        assert!(s.keys.iter().all(|k| !k.fresh));
    }

    #[test]
    fn temperatures_are_fresh_until_a_set_is_given() {
        let mut f = port_with(&[("TB0T", 30.0), ("Tp01", 50.0)]);
        let mut s = SmcSensors::discover(&mut f, Some("t8112"), &HashSet::new()).unwrap();
        assert!(s.keys.iter().all(|k| k.fresh), "safe start: every temperature every tick");
        s.set_fresh(&HashSet::from(["smc.Tp01".to_string()]));
        for _ in 0..SLOW_EVERY {
            s.read(&mut f).unwrap();
        }
        assert_eq!((asked(&f, "Tp01"), asked(&f, "TB0T")), (SLOW_EVERY as usize, 1));
    }

    #[test]
    fn slow_key_that_fails_is_lost_until_read_again() {
        let mut f = port_with(&[("VD0R", 12.0)]);
        let mut s = SmcSensors::discover(&mut f, None, &HashSet::new()).unwrap();
        s.read(&mut f).unwrap();
        for _ in 1..SLOW_EVERY {
            s.read(&mut f).unwrap();
        }
        f.values.remove("VD0R");
        for _ in 0..SLOW_EVERY {
            assert_eq!(value(&s.read(&mut f).unwrap(), "smc.VD0R"), None, "no held value after a failed read");
        }
    }

    #[test]
    fn port_error_drops_every_held_value() {
        let mut f = port_with(&[("VD0R", 12.0), ("TB0T", 30.0)]);
        let mut s = SmcSensors::discover(&mut f, None, &HashSet::new()).unwrap();
        s.read(&mut f).unwrap();
        f.fail_reads = true;
        assert!(s.read(&mut f).is_err());
        f.fail_reads = false;
        f.values.remove("VD0R");
        // The next read is a full one, so the slow key's old value can't reappear.
        let v = s.read(&mut f).unwrap();
        assert_eq!((value(&v, "smc.VD0R"), value(&v, "smc.TB0T")), (None, Some(30.0)));
    }
}
