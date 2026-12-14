//! Fan control through the SMC: `F<i>Md` (0 Apple, 1 manual) and `F<i>Tg` (target rpm, `flt`).
//! On recent macOS, manual writes may need `Ftst=1` first; the Mac test decides ([`NEEDS_FTST`]).

use std::io;

use siliconfan_core::control::FanReading;
use siliconfan_core::fan::FanDevice;
use siliconfan_core::hwmon_keys::fan_keys;

use crate::os::{fourcc, SmcIo};

/// Whether manual writes need `Ftst=1` first. Not on the j493 under macOS 27.3: `Ftst` does not
/// exist (SMC result 132), and a plain `F0Md=1`, `F0Tg` write holds (fan_probe, 2026-12-05).
pub const NEEDS_FTST: bool = false;

/// How long a fan write may take to read back (measured ~0.25 s).
const SETTLE: std::time::Duration = std::time::Duration::from_secs(1);

fn key(k: &str) -> [u8; 4] {
    fourcc(k).expect("fan keys are four bytes")
}

fn read_f32(io: &mut impl SmcIo, k: &str) -> io::Result<f64> {
    let b = io.read_bytes(key(k), 4)?;
    let b: [u8; 4] = b.as_slice().try_into().map_err(|_| io::Error::other(format!("{k}: expected 4 bytes")))?;
    Ok(f32::from_le_bytes(b) as f64)
}

/// Fans present: `FNum` if readable, else `F<i>Ac` probed from 0 until one is missing.
pub fn fan_count(io: &mut impl SmcIo) -> usize {
    if let Ok(n) = io.read_bytes(key("FNum"), 1) {
        if let Some(n) = n.first() {
            return *n as usize;
        }
    }
    (0..8).take_while(|i| io.key_info(key(&fan_keys(*i)[0])).is_ok()).count()
}

pub struct MacFan<I: SmcIo> {
    io: I,
    keys: [String; 5],
    needs_ftst: bool,
    /// We set `Ftst=1` and must clear it on hand-back.
    ftst_set: bool,
    /// The rpm we hold the fan at, while manual; `read` checks macOS hasn't taken it back.
    commanded: Option<f64>,
}

impl<I: SmcIo> MacFan<I> {
    pub fn new(io: I, index: usize, needs_ftst: bool) -> MacFan<I> {
        MacFan { io, keys: fan_keys(index), needs_ftst, ftst_set: false, commanded: None }
    }
}

impl<I: SmcIo> FanDevice for MacFan<I> {
    /// While manual, also checks macOS hasn't taken the fan back (`F<i>Md` back to 0, or the
    /// target moved): that is an error, so the daemon hands back and shows the reason.
    fn read(&mut self) -> io::Result<FanReading> {
        let r = FanReading {
            target: read_f32(&mut self.io, &self.keys[1])?,
            min: read_f32(&mut self.io, &self.keys[2])?,
            max: read_f32(&mut self.io, &self.keys[3])?,
        };
        if let Some(rpm) = self.commanded {
            let md = self.io.read_bytes(key(&self.keys[4]), 1)?;
            if md.first() != Some(&1) {
                return Err(io::Error::other(format!("macOS took the fan back ({} is {:?})", self.keys[4], md.first())));
            }
            if (r.target - rpm).abs() > 1.0 {
                return Err(io::Error::other(format!("macOS took the fan back (target moved from {rpm:.0} to {:.0})", r.target)));
            }
        }
        Ok(r)
    }

    /// A target that doesn't read back (within 1 rpm) is an error, so the daemon hands back.
    fn set_manual(&mut self, rpm: f64) -> io::Result<()> {
        if self.needs_ftst && !self.ftst_set {
            self.io.write_bytes(key("Ftst"), &[1])?;
            self.ftst_set = true;
        }
        self.io.write_bytes(key(&self.keys[4]), &[1])?;
        self.io.write_bytes(key(&self.keys[1]), &(rpm as f32).to_le_bytes())?;
        // The SMC applies writes ~0.25 s late (fan_probe, 2026-12-05): re-read for up to 1 s.
        let deadline = std::time::Instant::now() + SETTLE;
        let md_key = key(&self.keys[4]);
        let mut got = read_f32(&mut self.io, &self.keys[1])?;
        let mut md = self.io.read_bytes(md_key, 1)?.first().copied();
        while ((got - rpm).abs() > 1.0 || md != Some(1)) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            got = read_f32(&mut self.io, &self.keys[1])?;
            md = self.io.read_bytes(md_key, 1)?.first().copied();
        }
        if (got - rpm).abs() > 1.0 {
            return Err(io::Error::other(format!("fan target did not hold (wrote {rpm:.0}, read {got:.0})")));
        }
        self.commanded = Some(rpm);
        Ok(())
    }

    fn set_apple(&mut self) -> io::Result<()> {
        self.commanded = None;
        self.io.write_bytes(key(&self.keys[4]), &[0])?;
        if self.ftst_set {
            self.io.write_bytes(key("Ftst"), &[0])?;
            self.ftst_set = false;
        }
        Ok(())
    }
}

/// One [`MacFan`] per fan, each with its own SMC connection from `open`.
pub fn find_fans<I: SmcIo>(mut open: impl FnMut() -> io::Result<I>) -> Result<Vec<MacFan<I>>, String> {
    let mut open = || open().map_err(|e| format!("cannot open the SMC: {e}"));
    let n = fan_count(&mut open()?);
    (0..n).map(|i| Ok(MacFan::new(open()?, i, NEEDS_FTST))).collect()
}

/// Every fan to Apple (`F<i>Md=0`), then `Ftst=0` if the key exists. Used at start, by the guard,
/// the panic hook and `--restore-auto`. With no fan count readable, fan 0 is still tried.
pub fn restore_apple<I: SmcIo>(io: &mut I) -> io::Result<()> {
    let n = fan_count(io).max(1);
    let mut first_err = None;
    for i in 0..n {
        if let Err(e) = io.write_bytes(key(&fan_keys(i)[4]), &[0]) {
            first_err.get_or_insert(e);
        }
    }
    if io.key_info(key("Ftst")).is_ok() {
        if let Err(e) = io.write_bytes(key("Ftst"), &[0]) {
            first_err.get_or_insert(e);
        }
    }
    first_err.map_or(Ok(()), Err)
}

#[cfg(target_os = "macos")]
pub fn find_system_fans() -> Result<Vec<MacFan<crate::os_stub::RealSmc>>, String> {
    find_fans(crate::os_stub::RealSmc::open)
}

#[cfg(target_os = "macos")]
pub fn restore_apple_system() -> io::Result<()> {
    restore_apple(&mut crate::os_stub::RealSmc::open()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeIo;
    use siliconfan_core::fan::FanDevice;

    #[test]
    fn reads_target_min_max() {
        let mut f = MacFan::new(FakeIo::j493(), 0, false);
        let r = f.read().unwrap();
        assert_eq!((r.target, r.min, r.max), (2500.0, 2500.0, 7199.0));
    }

    #[test]
    fn set_manual_sequence_without_ftst() {
        let io = FakeIo::j493();
        let mut f = MacFan::new(io.clone(), 0, false);
        f.set_manual(3600.0).unwrap();
        assert_eq!(io.writes(), ["F0Md=1", "F0Tg=3600"]);
        f.set_apple().unwrap();
        assert_eq!(io.writes(), ["F0Md=1", "F0Tg=3600", "F0Md=0"]);
    }

    #[test]
    fn set_manual_sequence_with_ftst() {
        let io = FakeIo::j493();
        let mut f = MacFan::new(io.clone(), 0, true);
        f.set_manual(3600.0).unwrap();
        f.set_apple().unwrap();
        assert_eq!(io.writes(), ["Ftst=1", "F0Md=1", "F0Tg=3600", "F0Md=0", "Ftst=0"]);
    }

    #[test]
    fn set_manual_waits_for_the_smc_to_apply_the_write() {
        // The real SMC: a read in the same instant still shows the old target; ~0.25 s later
        // it shows the new one (fan_probe, 2026-12-05).
        let mut io = FakeIo::j493_real();
        io.lag = 3;
        let mut f = MacFan::new(io, 0, false);
        f.set_manual(3665.0).unwrap();
        assert_eq!(f.read().unwrap().target, 3665.0);
    }

    #[test]
    fn set_manual_errors_when_readback_differs() {
        let mut io = FakeIo::j493();
        io.ignore.push("F0Tg".into());
        let mut f = MacFan::new(io, 0, false);
        let e = f.set_manual(4000.0).unwrap_err();
        assert!(e.to_string().contains("did not hold"), "{e}");
    }

    #[test]
    fn manual_fan_taken_back_by_macos_is_a_read_error() {
        let io = FakeIo::j493();
        let mut f = MacFan::new(io.clone(), 0, false);
        f.set_manual(3600.0).unwrap();
        assert!(f.read().is_ok());
        io.change_externally("F0Md", vec![0]); // thermalmonitord takes the fan back
        let e = f.read().unwrap_err();
        assert!(e.to_string().contains("macOS took the fan back"), "{e}");
    }

    #[test]
    fn manual_target_moved_by_macos_is_a_read_error() {
        let io = FakeIo::j493();
        let mut f = MacFan::new(io.clone(), 0, false);
        f.set_manual(3600.0).unwrap();
        io.change_externally("F0Tg", 5000f32.to_le_bytes().to_vec());
        assert!(f.read().is_err());
        f.set_apple().unwrap();
        assert!(f.read().is_ok(), "under Apple the target may move freely");
    }

    #[test]
    fn restore_apple_without_fan_count_still_writes_fan_0() {
        let mut io = FakeIo::with(&[("F0Md", "ui8 ", vec![1])]);
        restore_apple(&mut io).unwrap();
        assert_eq!(io.writes(), ["F0Md=0"]);
    }

    #[test]
    fn restore_apple_all_fans() {
        let mut io = FakeIo::j493();
        io.keys.retain(|k| k.0 != "FNum");
        io.keys.push(("F1Ac".into(), "flt ".into(), crate::fake::flt(0.0), crate::os::ATTR_READ));
        io.keys.push(("F1Md".into(), "ui8 ".into(), vec![1], crate::os::ATTR_READ));
        restore_apple(&mut io).unwrap();
        assert_eq!(io.writes(), ["F0Md=0", "F1Md=0", "Ftst=0"]);
    }

    #[test]
    fn find_fans_one_per_fnum() {
        let fans = find_fans(|| Ok(FakeIo::j493())).unwrap();
        assert_eq!(fans.len(), 1);
        let none = find_fans(|| Ok(FakeIo::default())).unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn find_fans_reports_open_error() {
        match find_fans::<FakeIo>(|| Err(std::io::Error::other("no AppleSMC"))) {
            Err(e) => assert!(e.contains("no AppleSMC"), "{e}"),
            Ok(_) => panic!("expected an error"),
        }
    }
}
