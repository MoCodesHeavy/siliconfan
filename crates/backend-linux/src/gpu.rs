//! GPU usage from the kernel's GPU-scheduler trace events (`drm_sched_job_run` /
//! `drm_sched_job_done`), read from a private tracefs instance. The asahi driver exposes no
//! usage counter; busy time is the union of the intervals with at least one job in flight.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use siliconfan_core::metric::{Group, MetricInfo, Unit};

#[derive(Debug, PartialEq)]
pub enum Ev {
    Run(String),
    Done(String),
}

/// `(timestamp_s, event)` from one trace line; `None` for anything else.
pub fn parse_event(line: &str) -> Option<(f64, Ev)> {
    let (prefix, rest, run) = if let Some((p, r)) = line.split_once(": drm_sched_job_run: ") {
        (p, r, true)
    } else {
        let (p, r) = line.split_once(": drm_sched_job_done: ")?;
        (p, r, false)
    };
    let ts: f64 = prefix.split_whitespace().last()?.parse().ok()?;
    let fence = rest.split_once("fence=")?.1.split([',', ' ']).next().filter(|f| !f.is_empty())?.to_string();
    Some((ts, if run { Ev::Run(fence) } else { Ev::Done(fence) }))
}

/// A job whose done event never arrives (lost in a buffer overrun, GPU reset) stops counting
/// as busy after this long.
const STALE_S: f64 = 5.0;

#[derive(Default)]
pub struct BusyTracker {
    inflight: HashMap<String, f64>,
    busy_start: f64,
    busy: f64,
    last_take: Option<f64>,
}

impl BusyTracker {
    pub fn feed(&mut self, line: &str) {
        let Some((ts, ev)) = parse_event(line) else { return };
        // Never count time before the last take twice.
        let ts = self.last_take.map_or(ts, |l| ts.max(l));
        match ev {
            Ev::Run(f) => {
                if self.inflight.is_empty() {
                    self.busy_start = ts;
                }
                self.inflight.entry(f).or_insert(ts);
            }
            Ev::Done(f) => {
                if self.inflight.remove(&f).is_some() && self.inflight.is_empty() {
                    self.busy += (ts - self.busy_start).max(0.0);
                }
            }
        }
    }

    /// % of the time since the previous call with a GPU job in flight; `None` on the first call.
    pub fn take_load(&mut self, now_s: f64) -> Option<f64> {
        // A job that started after `now` (read in the same batch) counts from its own start.
        if !self.inflight.is_empty() && now_s > self.busy_start {
            self.busy += now_s - self.busy_start;
            self.busy_start = now_s;
        }
        let busy = std::mem::take(&mut self.busy);
        let last = self.last_take.replace(now_s);
        self.inflight.retain(|_, start| now_s - *start < STALE_S);
        let wall = now_s - last?;
        (wall > 0.0).then(|| (busy / wall * 100.0).clamp(0.0, 100.0))
    }
}

/// Name of the private tracefs instance (only ours is ever touched).
pub const INSTANCE: &str = "siliconfan-gpu";
const EVENTS: [&str; 2] = ["drm_sched_job_run", "drm_sched_job_done"];
const O_NONBLOCK: i32 = 0o4000; // Linux, all architectures this runs on
/// Upper bound on what one read takes from the pipe, so a flood can't stall a tick.
const MAX_READ: usize = 8 << 20;

/// Writes `v` to `p`, creating parents (they already exist on tracefs).
fn put(p: &Path, v: &str) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(p, v)
}

/// A private trace instance with only the two GPU-scheduler events on.
pub struct GpuTrace {
    dir: PathBuf,
    pipe: Option<File>,
    partial: String,
    tracker: BusyTracker,
}

impl GpuTrace {
    /// `None` when the kernel has no gpu_scheduler events or the instance can't be set up.
    pub fn open(tracing: &Path) -> Option<GpuTrace> {
        if !tracing.join("events/gpu_scheduler/drm_sched_job_run/enable").is_file() {
            return None;
        }
        let dir = tracing.join("instances").join(INSTANCE);
        // Left by a daemon that was killed: tracefs lets us remove it. If it can't be removed,
        // another live process has it open; leave it alone.
        if dir.exists() && fs::remove_dir(&dir).is_err() {
            return None;
        }
        let g = GpuTrace { dir, pipe: None, partial: String::new(), tracker: BusyTracker::default() };
        let setup = || -> std::io::Result<()> {
            fs::create_dir_all(&g.dir)?;
            put(&g.dir.join("trace_clock"), "mono")?;
            for e in EVENTS {
                put(&g.dir.join(format!("events/gpu_scheduler/{e}/enable")), "1")?;
            }
            put(&g.dir.join("tracing_on"), "1")
        };
        setup().ok()?;
        Some(g)
    }

    /// GPU usage % since the previous call; `None` on the first call or when the pipe can't be read.
    pub fn read_load(&mut self) -> Option<f64> {
        // The marker's timestamp is "now" on the trace clock.
        put(&self.dir.join("trace_marker"), "siliconfan\n").ok()?;
        if self.pipe.is_none() {
            self.pipe = fs::OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(self.dir.join("trace_pipe")).ok();
        }
        let pipe = self.pipe.as_mut()?;
        let mut buf = vec![0u8; 64 << 10];
        let mut got = 0;
        let mut now = None;
        while got < MAX_READ {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    got += n;
                    self.partial.push_str(&String::from_utf8_lossy(&buf[..n]));
                    let end = self.partial.rfind('\n').map_or(0, |i| i + 1);
                    let lines: String = self.partial.drain(..end).collect();
                    for l in lines.lines() {
                        if let Some((p, _)) = l.split_once(": tracing_mark_write: siliconfan") {
                            now = p.split_whitespace().last().and_then(|t| t.parse().ok()).or(now);
                        } else {
                            self.tracker.feed(l);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.pipe = None;
                    return None;
                }
            }
        }
        self.tracker.take_load(now?)
    }
}

impl Drop for GpuTrace {
    fn drop(&mut self) {
        self.pipe = None;
        let _ = put(&self.dir.join("tracing_on"), "0");
        for e in EVENTS {
            let _ = put(&self.dir.join(format!("events/gpu_scheduler/{e}/enable")), "0");
        }
        let _ = fs::remove_dir(&self.dir);
    }
}

pub fn gpu_infos() -> Vec<MetricInfo> {
    let mut load = MetricInfo::new("gpu.load", "GPU usage", Group::Load, Unit::Percent);
    load.role = Some("load.gpu".into());
    vec![load]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ts: f64, f: &str) -> String {
        format!("          vkcube-1234    [002] .....  {ts:.6}: drm_sched_job_run: dev=206400000.gpu, fence={f}, ring=asahi, job count:1, hw job count:0, client_id:7")
    }
    fn done(ts: f64, f: &str) -> String {
        format!("          <idle>-0       [000] d.h1.  {ts:.6}: drm_sched_job_done: fence={f} signaled")
    }
    fn tracker_at(t0: f64) -> BusyTracker {
        let mut b = BusyTracker::default();
        assert_eq!(b.take_load(t0), None);
        b
    }

    #[test]
    fn parses_both_fence_formats() {
        assert_eq!(parse_event(&run(12.5, "5:42")), Some((12.5, Ev::Run("5:42".into()))));
        assert_eq!(parse_event(&done(12.75, "5:42")), Some((12.75, Ev::Done("5:42".into()))));
        let old = "  kworker-9 [001] ..... 100.000001: drm_sched_job_run: entity=0xffff00001, id=3, fence=0xffff8000deadbeef, ring=gfx, job count:1, hw job count:0";
        assert_eq!(parse_event(old), Some((100.000001, Ev::Run("0xffff8000deadbeef".into()))));
        assert_eq!(parse_event(" x-1 [000] ..... 100.5: drm_sched_job_done: fence=0xffff8000deadbeef signaled"), Some((100.5, Ev::Done("0xffff8000deadbeef".into()))));
    }

    #[test]
    fn ignores_other_lines() {
        assert_eq!(parse_event("# tracer: nop"), None);
        assert_eq!(parse_event(""), None);
        assert_eq!(parse_event("  a-1 [000] ..... 5.0: drm_sched_job_queue: dev=x, fence=1:1, ring=r"), None);
        assert_eq!(parse_event("garbage: drm_sched_job_run: fence=1:2"), None);
    }

    #[test]
    fn first_take_none() {
        assert_eq!(BusyTracker::default().take_load(1.0), None);
    }

    #[test]
    fn overlapping_jobs_count_once() {
        let mut b = tracker_at(1.0);
        for l in [run(1.0, "1:1"), run(1.2, "1:2"), done(1.5, "1:1"), done(1.6, "1:2")] {
            b.feed(&l);
        }
        let v = b.take_load(2.0).unwrap();
        assert!((v - 60.0).abs() < 1e-6, "{v}");
    }

    #[test]
    fn open_job_counts_up_to_now() {
        let mut b = tracker_at(1.0);
        b.feed(&run(1.5, "1:1"));
        assert!((b.take_load(2.0).unwrap() - 50.0).abs() < 1e-6);
        assert!((b.take_load(3.0).unwrap() - 100.0).abs() < 1e-6, "still running: whole second busy");
        b.feed(&done(3.25, "1:1"));
        assert!((b.take_load(4.0).unwrap() - 25.0).abs() < 1e-6);
    }

    #[test]
    fn done_without_run_ignored() {
        let mut b = tracker_at(1.0);
        b.feed(&done(1.5, "9:9"));
        assert_eq!(b.take_load(2.0), Some(0.0));
    }

    fn fake_tracing() -> (tempfile::TempDir, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let tr = t.path().join("tracing");
        let ev = tr.join("events/gpu_scheduler/drm_sched_job_run");
        std::fs::create_dir_all(&ev).unwrap();
        std::fs::write(ev.join("enable"), "0").unwrap();
        (t, tr)
    }
    fn inst(tr: &Path) -> std::path::PathBuf {
        tr.join("instances").join(INSTANCE)
    }
    fn rd(p: std::path::PathBuf) -> String {
        std::fs::read_to_string(p).unwrap().trim().to_string()
    }
    fn append(p: std::path::PathBuf, s: &str) {
        use std::io::Write;
        std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap().write_all(s.as_bytes()).unwrap();
    }
    fn marker(ts: f64) -> String {
        format!("     siliconfand-77      [001] .....  {ts:.6}: tracing_mark_write: siliconfan\n")
    }

    #[test]
    fn no_events_no_gpu_metric() {
        let t = tempfile::tempdir().unwrap();
        assert!(GpuTrace::open(&t.path().join("tracing")).is_none());
    }

    #[test]
    fn open_writes_instance_settings() {
        let (_t, tr) = fake_tracing();
        let _g = GpuTrace::open(&tr).unwrap();
        let i = inst(&tr);
        assert_eq!(rd(i.join("trace_clock")), "mono");
        assert_eq!(rd(i.join("events/gpu_scheduler/drm_sched_job_run/enable")), "1");
        assert_eq!(rd(i.join("events/gpu_scheduler/drm_sched_job_done/enable")), "1");
        assert_eq!(rd(i.join("tracing_on")), "1");
        assert_eq!(rd(tr.join("events/gpu_scheduler/drm_sched_job_run/enable")), "0", "global tracing untouched");
    }

    #[test]
    fn open_removes_stale_instance() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, tr) = fake_tracing();
        let i = inst(&tr);
        std::fs::create_dir_all(&i).unwrap();
        std::fs::set_permissions(&i, std::fs::Permissions::from_mode(0o500)).unwrap(); // unusable as is
        let _g = GpuTrace::open(&tr).expect("stale instance replaced");
        assert_eq!(rd(i.join("tracing_on")), "1");
    }

    #[test]
    fn busy_instance_left_alone() {
        // Another live daemon holds the instance (rmdir fails): don't take it over or switch it off.
        let (_t, tr) = fake_tracing();
        let i = inst(&tr);
        std::fs::create_dir_all(&i).unwrap();
        std::fs::write(i.join("tracing_on"), "1").unwrap();
        assert!(GpuTrace::open(&tr).is_none());
        assert_eq!(rd(i.join("tracing_on")), "1");
        assert!(!i.join("trace_clock").exists());
    }

    #[test]
    fn drop_stops_tracing() {
        let (_t, tr) = fake_tracing();
        drop(GpuTrace::open(&tr).unwrap());
        let i = inst(&tr);
        assert_eq!(rd(i.join("tracing_on")), "0");
        assert_eq!(rd(i.join("events/gpu_scheduler/drm_sched_job_run/enable")), "0");
    }

    #[test]
    fn reads_load_between_markers() {
        let (_t, tr) = fake_tracing();
        let mut g = GpuTrace::open(&tr).unwrap();
        let pipe = inst(&tr).join("trace_pipe");
        append(pipe.clone(), &marker(1.0));
        assert_eq!(g.read_load(), None, "first read sets the baseline");
        assert!(rd(inst(&tr).join("trace_marker")).contains("siliconfan"));
        append(pipe.clone(), &format!("{}\n{}", run(1.2, "3:1"), &marker(2.0)[..20])); // marker line split across reads
        assert_eq!(g.read_load(), None, "no complete marker yet");
        append(pipe, &marker(2.0)[20..]);
        let v = g.read_load().unwrap();
        assert!((v - 80.0).abs() < 1e-6, "{v}");
    }

    #[test]
    fn stale_inflight_dropped() {
        let mut b = tracker_at(1.0);
        b.feed(&run(1.0, "1:1")); // its done event is lost
        for s in 2..=6 {
            assert!(b.take_load(s as f64).unwrap() > 99.0, "t={s}");
        }
        assert_eq!(b.take_load(7.0), Some(0.0));
        assert_eq!(b.take_load(8.0), Some(0.0));
    }
}
