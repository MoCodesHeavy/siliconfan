//! CSV session recording (Power Gadget-style logging).
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use siliconfan_core::metric::{MetricInfo, Sample};

pub struct Recorder {
    path: PathBuf,
    ids: Vec<String>,
    out: BufWriter<File>,
}

/// `YYYYMMDD-HHMMSS` in UTC (kept dependency-free; the CSV's own times are Unix seconds).
fn stamp(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem / 60 % 60, rem % 60)
}

impl Recorder {
    /// Creates `dir` and `siliconfan-YYYYMMDD-HHMMSS.csv` (UTC) with a header of every metric
    /// id and unit, in `info` order.
    pub fn start(dir: &Path, info: &[MetricInfo], now: SystemTime) -> io::Result<(Recorder, PathBuf)> {
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("siliconfan-{}.csv", stamp(now)));
        let mut out = BufWriter::new(File::create(&path)?);
        let mut header = String::from("time");
        for i in info {
            let unit = serde_json::to_string(&i.unit).unwrap_or_default();
            header.push_str(&format!(",{} [{}]", i.id, unit.trim_matches('"')));
        }
        writeln!(out, "{header}")?;
        out.flush()?;
        let ids = info.iter().map(|i| i.id.clone()).collect();
        Ok((Recorder { path: path.clone(), ids, out }, path))
    }

    /// One row in header order; a missing value is an empty cell, unknown ids are ignored.
    /// Flushed every row so a crash loses at most the current second.
    pub fn record(&mut self, t: u64, samples: &[Sample]) -> io::Result<()> {
        let mut row = t.to_string();
        for id in &self.ids {
            row.push(',');
            if let Some(s) = samples.iter().find(|s| &s.id == id) {
                row.push_str(&s.value.to_string());
            }
        }
        writeln!(self.out, "{row}")?;
        self.out.flush()
    }

    pub fn finish(mut self) -> io::Result<PathBuf> {
        self.out.flush()?;
        Ok(self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::metric::{Group, Unit};
    use std::time::Duration;

    #[test]
    fn header_and_rows() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("SiliconFan");
        let info = [MetricInfo::new("a", "A", Group::Power, Unit::Watt), MetricInfo::new("b", "B", Group::Clock, Unit::MHz)];
        // 2026-12-03 12:34:56 UTC
        let now = UNIX_EPOCH + Duration::from_secs(1_796_301_296);
        let (mut r, path) = Recorder::start(&dir, &info, now).unwrap();
        assert_eq!(path.file_name().unwrap(), "siliconfan-20261203-123456.csv");
        r.record(5, &[Sample { id: "b".into(), value: 2.0 }, Sample { id: "zzz".into(), value: 9.0 }]).unwrap();
        r.record(6, &[Sample { id: "a".into(), value: 1.5 }, Sample { id: "b".into(), value: 3.0 }]).unwrap();
        assert_eq!(r.finish().unwrap(), path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "time,a [watt],b [mhz]\n5,,2\n6,1.5,3\n");
    }
}
