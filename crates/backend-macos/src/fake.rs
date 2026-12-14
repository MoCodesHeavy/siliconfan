//! Test doubles for `os.rs`: an in-memory SMC and a j493-like host.
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use siliconfan_core::sysinfo::CoreType;

use crate::os::*;

/// Writes not yet visible to reads: key → (value, reads left that still see the old one).
type Pending = HashMap<String, (Vec<u8>, usize)>;

#[derive(Clone, Default)]
pub struct FakeIo {
    /// key → (type, value bytes, attr)
    pub keys: Vec<(String, String, Vec<u8>, u8)>,
    /// Every write, in order, as `"KEY=bytes"` with the value decoded for readability.
    pub writes: Arc<Mutex<Vec<String>>>,
    /// Writes to these keys are accepted but not stored (a fan that won't hold).
    pub ignore: Vec<String>,
    /// Values changed behind our back (macOS taking the fan), shared by every clone.
    pub external: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// Reads of a just-written key that still return the old value (the real SMC applies
    /// writes ~0.25 s late, measured 2026-12-05).
    pub lag: usize,
    /// While above 0, listing the keys fails (and counts down): an SMC that isn't ready yet.
    pub fail_listing: Arc<Mutex<u32>>,
    pending: Arc<Mutex<Pending>>,
}

pub fn flt(v: f32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

impl FakeIo {
    pub fn with(keys: &[(&str, &str, Vec<u8>)]) -> FakeIo {
        FakeIo { keys: keys.iter().map(|(k, t, v)| (k.to_string(), t.to_string(), v.clone(), ATTR_READ)).collect(), ..Default::default() }
    }

    /// One fan, two table keys, two other sensors, and Ftst.
    pub fn j493() -> FakeIo {
        FakeIo::with(&[
            ("F0Ac", "flt ", flt(2500.0)),
            ("F0Tg", "flt ", flt(2500.0)),
            ("F0Mn", "flt ", flt(2500.0)),
            ("F0Mx", "flt ", flt(7199.0)),
            ("F0Md", "ui8 ", vec![0]),
            ("FNum", "ui8 ", vec![1]),
            ("Ftst", "ui8 ", vec![0]),
            ("PHPC", "flt ", flt(3.5)),
            ("TB0T", "flt ", flt(31.0)),
            ("Tp01", "flt ", flt(48.0)),
            ("Tg0e", "flt ", flt(40.0)),
        ])
    }

    /// The attribute bytes and keys the real j493 shows under macOS 27.3 (2026-12-05): the
    /// writable fan keys carry 0x10 (`F0Tg` 0xd4, `F0Md` 0xd0) and there is no `Ftst`.
    pub fn j493_real() -> FakeIo {
        let mut io = FakeIo::j493();
        io.keys.retain(|k| k.0 != "Ftst");
        for k in &mut io.keys {
            k.3 = match k.0.as_str() {
                "F0Tg" => 0xd4,
                "F0Md" => 0xd0,
                "F0Ac" | "F0Mn" => 0x84,
                "FNum" => 0x80,
                _ => 0x85,
            };
        }
        io
    }

    /// macOS changes `key` behind SiliconFan's back (seen by every clone).
    pub fn change_externally(&self, key: &str, bytes: Vec<u8>) {
        self.external.lock().unwrap().insert(key.into(), bytes);
    }

    pub fn writes(&self) -> Vec<String> {
        self.writes.lock().unwrap().clone()
    }

    fn find(&self, key: [u8; 4]) -> Option<&(String, String, Vec<u8>, u8)> {
        self.keys.iter().find(|k| k.0.as_bytes() == key)
    }
}

fn name(key: [u8; 4]) -> String {
    String::from_utf8_lossy(&key).into_owned()
}

impl SmcIo for FakeIo {
    fn key_count(&mut self) -> io::Result<u32> {
        let mut f = self.fail_listing.lock().unwrap();
        if *f > 0 {
            *f -= 1;
            return Err(io::Error::other("SMC busy"));
        }
        Ok(self.keys.len() as u32)
    }
    fn key_at(&mut self, index: u32) -> io::Result<[u8; 4]> {
        let k = self.keys.get(index as usize).ok_or_else(|| io::Error::other("no such index"))?;
        Ok(k.0.as_bytes().try_into().unwrap())
    }
    fn key_info(&mut self, key: [u8; 4]) -> io::Result<KeyInfo> {
        let (_, ty, v, attr) = self.find(key).ok_or_else(|| io::Error::other(format!("no key {}", name(key))))?;
        Ok(KeyInfo { size: v.len() as u8, ty: ty.as_bytes().try_into().unwrap(), attr: *attr })
    }
    fn read_bytes(&mut self, key: [u8; 4], _size: u8) -> io::Result<Vec<u8>> {
        if let Some(v) = self.external.lock().unwrap().get(&name(key)) {
            return Ok(v.clone());
        }
        if let Some((old, left)) = self.pending.lock().unwrap().get_mut(&name(key)) {
            if *left > 0 {
                *left -= 1;
                return Ok(old.clone());
            }
        }
        Ok(self.find(key).ok_or_else(|| io::Error::other("no key"))?.2.clone())
    }
    fn write_bytes(&mut self, key: [u8; 4], bytes: &[u8]) -> io::Result<()> {
        let n = name(key);
        let shown = match bytes.len() {
            4 => format!("{}", f32::from_le_bytes(bytes.try_into().unwrap())),
            _ => bytes.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(","),
        };
        self.writes.lock().unwrap().push(format!("{n}={shown}"));
        self.external.lock().unwrap().remove(&n);
        if self.ignore.contains(&n) {
            return Ok(());
        }
        let lag = self.lag;
        let slot = self.keys.iter_mut().find(|k| k.0 == n).ok_or_else(|| io::Error::other("no key"))?;
        if lag > 0 {
            self.pending.lock().unwrap().insert(n, (slot.2.clone(), lag));
        }
        slot.2 = bytes.to_vec();
        Ok(())
    }
}

pub struct FakeHost {
    pub levels: Vec<PerfLevel>,
    pub tick: u64,
    pub compatible: Vec<String>,
}

impl FakeHost {
    pub fn j493() -> FakeHost {
        FakeHost {
            levels: vec![PerfLevel { core_type: CoreType::Performance, cpus: 4 }, PerfLevel { core_type: CoreType::Efficiency, cpus: 4 }],
            tick: 0,
            compatible: vec!["J493AP".into(), "Mac14,7".into(), "AppleARM".into(), "t8112".into()],
        }
    }
}

impl Host for FakeHost {
    fn perf_levels(&mut self) -> io::Result<Vec<PerfLevel>> {
        Ok(self.levels.clone())
    }
    /// Each call: every core +50 busy, +50 idle ticks (50 % load).
    fn cpu_ticks(&mut self) -> io::Result<Vec<CpuTicks>> {
        self.tick += 50;
        Ok(vec![CpuTicks { user: self.tick, system: 0, idle: self.tick, nice: 0 }; 8])
    }
    fn vm_pages(&mut self) -> io::Result<VmPages> {
        Ok(VmPages { page_size: 16384, total_bytes: 16 << 30, free: 1000, inactive: 2000, speculative: 300, purgeable: 100 })
    }
    fn swap_used(&mut self) -> io::Result<u64> {
        Ok(1 << 20)
    }
    fn battery(&mut self) -> io::Result<Option<Battery>> {
        Ok(Some(Battery { voltage: 12.4, current: 0.8, power: 9.9, temp: 31.0 }))
    }
    fn clocks(&mut self) -> io::Result<Clocks> {
        Ok(Clocks {
            cluster_mhz: vec![(CoreType::Efficiency, 912.0), (CoreType::Performance, 3204.0)],
            cluster_max_mhz: vec![(CoreType::Efficiency, 2424.0), (CoreType::Performance, 3504.0)],
            gpu_mhz: Some(389.0),
            gpu_busy: Some(12.0),
            ane_bytes_per_s: Some(9.3e9),
            dram_bytes_per_s: Some(10.8e9),
        })
    }
    fn compatible(&mut self) -> io::Result<Vec<String>> {
        Ok(self.compatible.clone())
    }
}

#[allow(dead_code)]
pub fn map(keys: &[(&str, Vec<u8>)]) -> HashMap<String, Vec<u8>> {
    keys.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}
