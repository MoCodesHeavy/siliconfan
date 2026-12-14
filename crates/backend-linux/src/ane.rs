//! Neural Engine load from the experimental `ane_t6021` driver's `ane_stats`
//! (`busy_ns N\njobs N\n`, cumulative). No file means no driver: no metrics.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use siliconfan_core::metric::{Group, MetricInfo, Unit};

/// First `class/accel/accel*/device/ane_stats` under `sys`, by name.
pub fn find_stats(sys: &Path) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(sys.join("class/accel"))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("device/ane_stats"))
        .filter(|p| p.is_file())
        .collect();
    v.sort();
    v.into_iter().next()
}

/// `(busy_ns, jobs)` from the driver's `busy_ns N\njobs N\n`.
pub fn parse_stats(s: &str) -> Option<(u64, u64)> {
    let (mut busy, mut jobs) = (None, None);
    for l in s.lines() {
        match l.split_once(' ') {
            Some(("busy_ns", v)) => busy = Some(v.trim().parse().ok()?),
            Some(("jobs", v)) => jobs = Some(v.trim().parse().ok()?),
            _ => {}
        }
    }
    busy.zip(jobs)
}

/// Busy-time counter → load %, between consecutive reads.
#[derive(Default)]
pub struct AneLoad {
    prev: Option<(u64, Instant)>,
}

impl AneLoad {
    /// `None` on the first read and when the counter went backwards (driver reloaded).
    pub fn update(&mut self, busy_ns: u64, now: Instant) -> Option<f64> {
        let prev = self.prev.replace((busy_ns, now));
        let (b0, t0) = prev?;
        let wall = now.checked_duration_since(t0)?.as_nanos() as f64;
        if busy_ns < b0 || wall <= 0.0 {
            return None;
        }
        Some(((busy_ns - b0) as f64 / wall * 100.0).clamp(0.0, 100.0))
    }
}

pub fn ane_infos() -> Vec<MetricInfo> {
    let mut load = MetricInfo::new("ane.load", "Neural Engine load", Group::Load, Unit::Percent);
    load.role = Some("ane.load".into());
    let mut jobs = MetricInfo::new("ane.jobs", "Neural Engine jobs", Group::Load, Unit::Count);
    jobs.role = Some("ane.jobs".into());
    vec![load, jobs]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn parses_stats() {
        assert_eq!(parse_stats("busy_ns 1500000000\njobs 42\n"), Some((1_500_000_000, 42)));
    }

    #[test]
    fn garbage_stats_none() {
        assert_eq!(parse_stats("nonsense"), None);
        assert_eq!(parse_stats("busy_ns x\njobs 1\n"), None);
        assert_eq!(parse_stats("busy_ns 5\n"), None);
    }

    #[test]
    fn first_update_is_none() {
        assert_eq!(AneLoad::default().update(10, Instant::now()), None);
    }

    #[test]
    fn load_is_busy_over_wall() {
        let t0 = Instant::now();
        let mut l = AneLoad::default();
        l.update(0, t0);
        assert_eq!(l.update(250_000_000, t0 + Duration::from_secs(1)), Some(25.0));
    }

    #[test]
    fn counter_reset_rebaselines() {
        let t0 = Instant::now();
        let mut l = AneLoad::default();
        l.update(900_000_000, t0);
        assert_eq!(l.update(100, t0 + Duration::from_secs(1)), None);
        assert_eq!(l.update(500_000_100, t0 + Duration::from_secs(2)), Some(50.0));
    }

    #[test]
    fn load_clamped_to_100() {
        let t0 = Instant::now();
        let mut l = AneLoad::default();
        l.update(0, t0);
        assert_eq!(l.update(3_000_000_000, t0 + Duration::from_secs(1)), Some(100.0));
    }

    #[test]
    fn finds_first_accel_stats() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(find_stats(t.path()), None);
        for n in ["accel1", "accel0"] {
            let d = t.path().join("class/accel").join(n).join("device");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("ane_stats"), "busy_ns 0\njobs 0\n").unwrap();
        }
        assert_eq!(find_stats(t.path()), Some(t.path().join("class/accel/accel0/device/ane_stats")));
    }

    #[test]
    fn infos_have_roles() {
        let i = ane_infos();
        assert_eq!(i[0].id, "ane.load");
        assert_eq!(i[0].role.as_deref(), Some("ane.load"));
        assert_eq!(i[0].unit, siliconfan_core::metric::Unit::Percent);
        assert_eq!(i[1].id, "ane.jobs");
        assert_eq!(i[1].role.as_deref(), Some("ane.jobs"));
        assert_eq!(i[1].unit, siliconfan_core::metric::Unit::Count);
    }
}
