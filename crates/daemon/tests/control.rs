use std::sync::{Arc, Mutex};
use std::time::Duration;

use siliconfan_core::backend::Backend;
use siliconfan_core::config::{Config, Mode};
use siliconfan_core::control::{FanMode, FanReading};
use siliconfan_core::fan::FanDevice;
use siliconfan_core::ipc::{Request, Response, Status};
use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};
use siliconfan_daemon::server::{Daemon, FanSetup, Options};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

const HP: &str = "hwmon.macsmc_hwmon.heatpipe-power";

struct Heat(Arc<Mutex<f64>>);
impl Backend for Heat {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![MetricInfo::new(HP, "Heatpipe Power", Group::Power, Unit::Watt)]
    }
    fn read(&mut self) -> Vec<Sample> {
        vec![Sample { id: HP.into(), value: *self.0.lock().unwrap() }]
    }
}

#[derive(Clone, Default)]
struct FakeFan {
    log: Arc<Mutex<Vec<String>>>,
    fail_manual: Arc<Mutex<bool>>,
    target: Arc<Mutex<f64>>,
    /// (min, max); default (1199, 7199).
    range: Option<(f64, f64)>,
}
impl FanDevice for FakeFan {
    fn read(&mut self) -> std::io::Result<FanReading> {
        let (min, max) = self.range.unwrap_or((1199., 7199.));
        Ok(FanReading { target: *self.target.lock().unwrap(), min, max })
    }
    fn set_manual(&mut self, rpm: f64) -> std::io::Result<()> {
        if *self.fail_manual.lock().unwrap() {
            self.log.lock().unwrap().push("manual-error".into());
            return Err(std::io::Error::other("gone"));
        }
        self.log.lock().unwrap().push(format!("manual {rpm}"));
        *self.target.lock().unwrap() = rpm;
        Ok(())
    }
    fn set_apple(&mut self) -> std::io::Result<()> {
        self.log.lock().unwrap().push("apple".into());
        *self.target.lock().unwrap() = 1200.;
        Ok(())
    }
}

struct Fx {
    _dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    daemon: Option<Daemon>,
    heat: Arc<Mutex<f64>>,
    fan: FakeFan,
    refinds: Arc<Mutex<u32>>,
    notes: Arc<Mutex<Vec<String>>>,
}

async fn start(mode: Mode, with_fan: bool) -> Fx {
    let fan = FakeFan { target: Arc::new(Mutex::new(1200.)), ..Default::default() };
    start_fans(mode, with_fan.then(|| vec![fan.clone()]), fan).await
}

/// `fans: None` = no fan setup at all; `Some(vec![])` = a Mac without fans.
async fn start_fans(mode: Mode, fans: Option<Vec<FakeFan>>, first: FakeFan) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let config = dir.path().join("c.toml");
    siliconfan_core::config::save(&config, &Config { mode, poll_ms: 100, down_delay_s: 0, ..Default::default() }).unwrap();
    let heat = Arc::new(Mutex::new(3.0));
    let fan = first;
    let refinds = Arc::new(Mutex::new(0u32));
    let notes = Arc::new(Mutex::new(Vec::new()));
    let fan_setup = fans.map(|fans| {
        let r = refinds.clone();
        FanSetup::new(move || {
            *r.lock().unwrap() += 1;
            Ok(fans.iter().map(|f| Box::new(f.clone()) as Box<dyn FanDevice>).collect())
        })
    });
    let n = notes.clone();
    let opts = Options {
        fan: fan_setup,
        no_fan_reason: "no fan here".into(),
        notify: Arc::new(move |m: &str| n.lock().unwrap().push(m.to_string())),
        ..Default::default()
    };
    let daemon = Daemon::start_opts(Box::new(Heat(heat.clone())), &socket, &config, Arc::new(|_| true), opts).unwrap();
    Fx { _dir: dir, socket, daemon: Some(daemon), heat, fan, refinds, notes }
}

async fn call(p: &std::path::Path, r: &Request) -> Response {
    let (rd, mut w) = UnixStream::connect(p).await.unwrap().into_split();
    w.write_all(format!("{}\n", serde_json::to_string(r).unwrap()).as_bytes()).await.unwrap();
    let line = BufReader::new(rd).lines().next_line().await.unwrap().unwrap();
    serde_json::from_str(&line).unwrap()
}

async fn status(p: &std::path::Path) -> (Status, Option<FanMode>) {
    match call(p, &Request::GetMetrics).await {
        Response::Metrics { status, fans, .. } => (status, fans.first().map(|f| f.mode)),
        other => panic!("{other:?}"),
    }
}

fn settle() -> tokio::time::Sleep {
    tokio::time::sleep(Duration::from_millis(700))
}

#[tokio::test]
async fn startup_writes_apple_first() {
    let f = start(Mode::Auto, true).await;
    settle().await;
    assert_eq!(f.fan.log.lock().unwrap().first().map(String::as_str), Some("apple"));
    assert_eq!(status(&f.socket).await.0, Status::Auto);
}

#[tokio::test]
async fn custom_mode_takes_over_and_reports_controlling() {
    let f = start(Mode::Custom, true).await;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    assert!(f.fan.log.lock().unwrap().contains(&"manual 4500".to_string()), "{:?}", f.fan.log.lock().unwrap());
    let (s, m) = status(&f.socket).await;
    assert_eq!(s, Status::Controlling);
    assert!(matches!(m, Some(FanMode::Manual { .. })));
}

#[tokio::test]
async fn auto_mode_returns_to_apple() {
    let f = start(Mode::Custom, true).await;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    let cfg = Config { mode: Mode::Auto, poll_ms: 100, down_delay_s: 0, ..Default::default() };
    assert_eq!(call(&f.socket, &Request::SetConfig { config: cfg }).await, Response::Ok);
    settle().await;
    assert_eq!(f.fan.log.lock().unwrap().last().map(String::as_str), Some("apple"));
    assert_eq!(status(&f.socket).await.0, Status::Auto);
}

#[tokio::test]
async fn drop_returns_to_apple() {
    let mut f = start(Mode::Custom, true).await;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    drop(f.daemon.take());
    assert_eq!(f.fan.log.lock().unwrap().last().map(String::as_str), Some("apple"));
}

#[tokio::test]
async fn fan_write_error_returns_to_apple() {
    let f = start(Mode::Custom, true).await;
    *f.fan.fail_manual.lock().unwrap() = true;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    let log = f.fan.log.lock().unwrap().clone();
    let i = log.iter().position(|e| e == "manual-error").expect("no write attempted");
    assert_eq!(log.get(i + 1).map(String::as_str), Some("apple"), "{log:?}");
    assert!(*f.refinds.lock().unwrap() >= 2, "fan was not re-found");
}

#[tokio::test]
async fn status_monitor_only_without_fan() {
    let f = start(Mode::Custom, false).await;
    settle().await;
    assert_eq!(status(&f.socket).await.0, Status::MonitorOnly { reason: "no fan here".into() });
}

#[tokio::test]
async fn watchdog_ping_only_after_successful_tick() {
    let f = start(Mode::Auto, true).await;
    settle().await;
    let notes = f.notes.lock().unwrap().clone();
    assert_eq!(notes.first().map(String::as_str), Some("READY=1"), "{notes:?}");
    assert!(notes.iter().filter(|n| *n == "WATCHDOG=1").count() >= 2, "{notes:?}");
}

fn fake(min: f64, max: f64) -> FakeFan {
    FakeFan { target: Arc::new(Mutex::new(1200.)), range: Some((min, max)), ..Default::default() }
}

#[tokio::test]
async fn two_fans_follow_scaled_demand() {
    let (a, b) = (fake(1200., 7200.), fake(1000., 5000.));
    let f = start_fans(Mode::Custom, Some(vec![a.clone(), b.clone()]), a.clone()).await;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    assert!(a.log.lock().unwrap().contains(&"manual 4500".to_string()), "{:?}", a.log.lock().unwrap());
    // 4500 in 1200..7200 maps to 1000 + 3300 * 4000/6000 = 3200 in 1000..5000.
    assert!(b.log.lock().unwrap().contains(&"manual 3200".to_string()), "{:?}", b.log.lock().unwrap());
    match call(&f.socket, &Request::GetMetrics).await {
        Response::Metrics { fans, .. } => assert_eq!(fans.iter().map(|s| s.index).collect::<Vec<_>>(), vec![0, 1]),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn one_fan_failure_hands_all_back() {
    let (a, b) = (fake(1200., 7200.), fake(1000., 5000.));
    *b.fail_manual.lock().unwrap() = true;
    let f = start_fans(Mode::Custom, Some(vec![a.clone(), b.clone()]), a.clone()).await;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    let la = a.log.lock().unwrap().clone();
    let i = la.iter().position(|l| l == "manual 4500").expect("fan 0 took over");
    assert!(la[i..].contains(&"apple".to_string()), "fan 0 not handed back: {la:?}");
    assert!(b.log.lock().unwrap().contains(&"manual-error".to_string()));
}

#[tokio::test]
async fn zero_fans_is_monitor_only_with_reason() {
    let f = start_fans(Mode::Custom, Some(vec![]), FakeFan::default()).await;
    settle().await;
    match call(&f.socket, &Request::GetMetrics).await {
        Response::Metrics { status, samples, fans, .. } => {
            assert_eq!(status, Status::MonitorOnly { reason: "No fan on this Mac".into() });
            assert!(fans.is_empty());
            assert!(!samples.iter().any(|s| s.id == "fan.controlling"));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn fan_controlling_in_history() {
    let f = start(Mode::Auto, true).await;
    *f.heat.lock().unwrap() = 20.0;
    settle().await;
    let cfg = Config { mode: Mode::Custom, poll_ms: 100, down_delay_s: 0, ..Default::default() };
    assert_eq!(call(&f.socket, &Request::SetConfig { config: cfg }).await, Response::Ok);
    settle().await;
    match call(&f.socket, &Request::GetHistory { id: "fan.controlling".into(), since: 0 }).await {
        Response::History { points, .. } => {
            assert_eq!(points.first().map(|p| p.1), Some(0.0), "{points:?}");
            assert_eq!(points.last().map(|p| p.1), Some(1.0), "{points:?}");
        }
        other => panic!("{other:?}"),
    }
}

/// Reports the heatpipe sensor only while `present` is true.
struct Flaky(Arc<Mutex<bool>>);
impl Backend for Flaky {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![MetricInfo::new(HP, "Heatpipe Power", Group::Power, Unit::Watt)]
    }
    fn read(&mut self) -> Vec<Sample> {
        if *self.0.lock().unwrap() { vec![Sample { id: HP.into(), value: 3.0 }] } else { Vec::new() }
    }
}

#[tokio::test]
async fn sensor_that_stops_reading_sends_fan_to_max() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let config = dir.path().join("c.toml");
    siliconfan_core::config::save(&config, &Config { mode: Mode::Custom, poll_ms: 100, down_delay_s: 0, ..Default::default() }).unwrap();
    let present = Arc::new(Mutex::new(true));
    let fan = FakeFan { target: Arc::new(Mutex::new(1200.)), ..Default::default() };
    let f = fan.clone();
    let opts = Options { fan: Some(FanSetup::new(move || Ok(vec![Box::new(f.clone()) as Box<dyn FanDevice>]))), ..Default::default() };
    let _d = Daemon::start_opts(Box::new(Flaky(present.clone())), &socket, &config, Arc::new(|_| true), opts).unwrap();
    settle().await;
    // Custom holds the fan even when cool: the heatpipe curve's floor.
    assert!(fan.log.lock().unwrap().contains(&"manual 1200".to_string()), "Custom must hold the fan: {:?}", fan.log.lock().unwrap());
    *present.lock().unwrap() = false;
    settle().await;
    assert!(fan.log.lock().unwrap().contains(&"manual 7199".to_string()), "lost sensor must force max: {:?}", fan.log.lock().unwrap());
}

#[tokio::test]
async fn writes_that_never_hold_stop_after_three_tries() {
    let f = start(Mode::Custom, true).await;
    *f.fan.fail_manual.lock().unwrap() = true;
    *f.heat.lock().unwrap() = 20.0;
    tokio::time::sleep(Duration::from_millis(1500)).await; // ~15 ticks
    let errors = |f: &Fx| f.fan.log.lock().unwrap().iter().filter(|e| *e == "manual-error").count();
    assert_eq!(errors(&f), 3, "{:?}", f.fan.log.lock().unwrap());
    match status(&f.socket).await.0 {
        Status::MonitorOnly { reason } => assert!(reason.contains("change the fan mode to try again"), "{reason}"),
        s => panic!("{s:?}"),
    }
    // A config change (the user switching mode) tries again.
    let auto = Config { mode: Mode::Auto, poll_ms: 100, down_delay_s: 0, ..Default::default() };
    assert_eq!(call(&f.socket, &Request::SetConfig { config: auto }).await, Response::Ok);
    settle().await; // a tick sees Auto (a person switching takes longer than one tick)
    let custom = Config { mode: Mode::Custom, poll_ms: 100, down_delay_s: 0, ..Default::default() };
    assert_eq!(call(&f.socket, &Request::SetConfig { config: custom }).await, Response::Ok);
    settle().await;
    assert!(errors(&f) > 3, "no new attempt after the mode change");
}

#[tokio::test]
async fn one_failure_then_success_keeps_control() {
    let f = start(Mode::Custom, true).await;
    *f.fan.fail_manual.lock().unwrap() = true;
    *f.heat.lock().unwrap() = 20.0;
    tokio::time::sleep(Duration::from_millis(150)).await;
    *f.fan.fail_manual.lock().unwrap() = false;
    settle().await;
    assert_eq!(status(&f.socket).await.0, Status::Controlling);
}

/// A backend whose `read` can be made slow, and says when a slow read has begun.
struct SlowHeat {
    heat: Arc<Mutex<f64>>,
    slow_ms: Arc<std::sync::atomic::AtomicU64>,
    in_read: Arc<std::sync::atomic::AtomicBool>,
}
impl Backend for SlowHeat {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![MetricInfo::new(HP, "Heatpipe Power", Group::Power, Unit::Watt)]
    }
    fn read(&mut self) -> Vec<Sample> {
        let ms = self.slow_ms.load(std::sync::atomic::Ordering::SeqCst);
        if ms > 0 {
            self.in_read.store(true, std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(ms));
        }
        vec![Sample { id: HP.into(), value: *self.heat.lock().unwrap() }]
    }
}

/// Seen on the j493 (2026-12-05, test 5F): SIGTERM arrived while the sampler was inside the
/// slow SMC read; `Drop` handed back, then that tick took the fan again and the process
/// exited leaving it manual. After the hand-back, no tick may write the fan.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_fan_write_after_drop_even_mid_tick() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let (socket, config) = (dir.path().join("s.sock"), dir.path().join("c.toml"));
    siliconfan_core::config::save(&config, &Config { mode: Mode::Custom, poll_ms: 100, down_delay_s: 0, ..Default::default() }).unwrap();
    let heat = Arc::new(Mutex::new(20.0));
    let (slow_ms, in_read) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    let fan = FakeFan { target: Arc::new(Mutex::new(1200.)), ..Default::default() };
    let f2 = fan.clone();
    let opts = Options { fan: Some(FanSetup::new(move || Ok(vec![Box::new(f2.clone()) as Box<dyn FanDevice>]))), ..Default::default() };
    let backend = SlowHeat { heat: heat.clone(), slow_ms: slow_ms.clone(), in_read: in_read.clone() };
    let daemon = Daemon::start_opts(Box::new(backend), &socket, &config, Arc::new(|_| true), opts).unwrap();
    settle().await;
    assert!(fan.log.lock().unwrap().iter().any(|l| l.starts_with("manual")), "{:?}", fan.log.lock().unwrap());
    slow_ms.store(400, Ordering::SeqCst);
    while !in_read.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    drop(daemon); // the sampler is inside `read` now
    tokio::time::sleep(Duration::from_millis(600)).await; // let that read finish
    let log = fan.log.lock().unwrap().clone();
    assert_eq!(log.last().map(String::as_str), Some("apple"), "{log:?}");
}

/// Records what the daemon asks it to read every tick.
struct Fresh(Arc<Mutex<Vec<std::collections::HashSet<String>>>>);
impl Backend for Fresh {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![
            MetricInfo::new(HP, "Heatpipe Power", Group::Power, Unit::Watt),
            MetricInfo::new("smc.PP0b", "CPU power (P-cores + Neural Engine)", Group::Power, Unit::Watt),
            MetricInfo::new("smc.VD0R", "VD0R", Group::Voltage, Unit::Volt),
            MetricInfo::new("smc.IBAT", "IBAT", Group::Current, Unit::Ampere),
            MetricInfo::new("smc.Tp01", "CPU die sensor 2", Group::Temperature, Unit::Celsius),
            MetricInfo::new("smc.Tg0f", "GPU die sensor 1", Group::Temperature, Unit::Celsius),
            MetricInfo::new("smc.TB0T", "Battery", Group::Temperature, Unit::Celsius),
        ]
    }
    fn read(&mut self) -> Vec<Sample> {
        vec![Sample { id: HP.into(), value: 3.0 }, Sample { id: "smc.PP0b".into(), value: 2.0 }]
    }
    fn keep_fresh(&mut self, ids: &std::collections::HashSet<String>) {
        self.0.lock().unwrap().push(ids.clone());
    }
}

#[tokio::test]
async fn curve_inputs_roles_and_derive_parts_are_read_every_tick() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let config = dir.path().join("c.toml");
    let mut cfg = Config { mode: Mode::Auto, poll_ms: 100, down_delay_s: 0, ..Default::default() };
    cfg.curves[0].input = "smc.VD0R".into();
    siliconfan_core::config::save(&config, &cfg).unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let _d = Daemon::start_opts(Box::new(Fresh(asked.clone())), &socket, &config, Arc::new(|_| true), Options::default()).unwrap();
    settle().await;
    let sets = asked.lock().unwrap().clone();
    assert_eq!(sets.len(), 1, "sent once, not every tick: {sets:?}");
    let ids = &sets[0];
    assert!(ids.contains("smc.VD0R"), "curve input: {ids:?}");
    assert!(ids.contains(HP), "shown by role (power.heatpipe): {ids:?}");
    assert!(ids.contains("smc.PP0b"), "part of cpu.power: {ids:?}");
    assert!(ids.contains("smc.Tp01") && ids.contains("smc.Tg0f"), "die temperatures: {ids:?}");
    assert!(!ids.contains("smc.IBAT") && !ids.contains("smc.TB0T"), "nothing else: {ids:?}");
}

/// A backend whose `read` takes `work` of wall time, counting reads.
struct Slow(Arc<Mutex<u32>>, Duration);
impl Backend for Slow {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![MetricInfo::new(HP, "Heatpipe Power", Group::Power, Unit::Watt)]
    }
    fn read(&mut self) -> Vec<Sample> {
        std::thread::sleep(self.1);
        *self.0.lock().unwrap() += 1;
        vec![Sample { id: HP.into(), value: 3.0 }]
    }
}

/// The tick period is `poll_ms`, not `poll_ms` plus the tick's work: history is keyed by whole
/// seconds, so a 1 s + 65 ms period skipped a second every ~15 s (Mac round 2).
#[tokio::test(flavor = "multi_thread")]
async fn tick_period_does_not_grow_with_read_time() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let config = dir.path().join("c.toml");
    siliconfan_core::config::save(&config, &Config { mode: Mode::Auto, poll_ms: 100, down_delay_s: 0, ..Default::default() }).unwrap();
    let reads = Arc::new(Mutex::new(0u32));
    let _d = Daemon::start_opts(Box::new(Slow(reads.clone(), Duration::from_millis(40))), &socket, &config, Arc::new(|_| true), Options::default()).unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    let r0 = *reads.lock().unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let n = *reads.lock().unwrap() - r0;
    // 15 at a 100 ms period; 10–11 if each tick's 40 ms of work adds to it. 13 leaves room
    // for a busy test machine.
    assert!(n >= 13, "{n} reads in 1.5 s at poll_ms 100 with 40 ms reads");
}
