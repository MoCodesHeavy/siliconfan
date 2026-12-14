//! [`SmcPort`] over raw AppleSMC access, so the shared sensor layer works on macOS.

use std::collections::HashMap;
use std::io;

use siliconfan_core::smc_sensors::{ListedKey, SmcPort};

use crate::os::{fourcc, SmcIo, ATTR_FUNCTION, ATTR_READ};

/// Lists keys by index and reads them one at a time (AppleSMC has no batch read).
pub struct IokitSmcPort<I: SmcIo> {
    pub io: I,
    sizes: HashMap<String, u8>,
}

impl<I: SmcIo> IokitSmcPort<I> {
    pub fn new(io: I) -> IokitSmcPort<I> {
        IokitSmcPort { io, sizes: HashMap::new() }
    }

    /// Reads one key's value with its listed (or freshly looked-up) size.
    pub fn read_key(&mut self, key: &str) -> io::Result<Vec<u8>> {
        let k = fourcc(key).ok_or_else(|| io::Error::other(format!("bad key {key:?}")))?;
        let size = match self.sizes.get(key) {
            Some(s) => *s,
            None => self.io.key_info(k)?.size,
        };
        self.io.read_bytes(k, size)
    }
}

impl<I: SmcIo> SmcPort for IokitSmcPort<I> {
    fn list(&mut self) -> io::Result<Vec<ListedKey>> {
        let n = self.io.key_count()?;
        let mut out = Vec::new();
        for i in 0..n {
            let Ok(k) = self.io.key_at(i) else { continue };
            let Ok(info) = self.io.key_info(k) else { continue };
            if info.attr & ATTR_READ == 0 || info.attr & ATTR_FUNCTION != 0 {
                continue;
            }
            let (Ok(key), Ok(ty)) = (std::str::from_utf8(&k), std::str::from_utf8(&info.ty)) else { continue };
            let ty = ty.trim_end_matches('\0').to_string();
            let ty = format!("{ty:<4}");
            self.sizes.insert(key.to_string(), info.size);
            out.push(ListedKey { key: key.to_string(), ty, size: info.size });
        }
        Ok(out)
    }

    /// Keys that fail to read are left out (as the Linux module's `!E…` answers).
    fn read(&mut self, keys: &[&str]) -> io::Result<HashMap<String, Vec<u8>>> {
        Ok(keys.iter().filter_map(|k| Some((k.to_string(), self.read_key(k).ok()?))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{flt, FakeIo};
    use crate::os::{ATTR_FUNCTION, ATTR_READ};

    #[test]
    fn lists_readable_value_keys_with_types() {
        let mut p = IokitSmcPort::new(FakeIo::with(&[("Tp01", "flt ", flt(48.0)), ("F0Md", "ui8 ", vec![0])]));
        let l = p.list().unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].key.as_str(), l[0].ty.as_str(), l[0].size), ("Tp01", "flt ", 4));
    }

    #[test]
    fn smc_list_skips_function_keys() {
        let mut io = FakeIo::with(&[("Tp01", "flt ", flt(48.0)), ("MSDW", "{fds", vec![0; 4]), ("XXXX", "flt ", flt(1.0))]);
        io.keys[1].3 = ATTR_READ | ATTR_FUNCTION;
        io.keys[2].3 = 0; // not readable
        let l = IokitSmcPort::new(io).list().unwrap();
        assert_eq!(l.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(), ["Tp01"]);
    }

    #[test]
    fn read_returns_present_keys_only() {
        let mut p = IokitSmcPort::new(FakeIo::with(&[("Tp01", "flt ", flt(48.0))]));
        p.list().unwrap();
        let r = p.read(&["Tp01", "Tnope"]).unwrap();
        assert_eq!(r.get("Tp01"), Some(&flt(48.0)));
        assert!(!r.contains_key("Tnope"));
    }
}
