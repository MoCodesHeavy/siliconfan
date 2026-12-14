use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use siliconfan_core::backend::Backend;
use siliconfan_core::config::{Config, Mode};
use siliconfan_core::ipc::{Request, Response, Status};
use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};
use siliconfan_daemon::server::{Daemon, Limits};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// Fake backend: one metric "fake.counter" that increments per read.
struct Counter(f64);
impl Backend for Counter {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![MetricInfo::new("fake.counter", "Counter", Group::Load, Unit::Percent)]
    }
    fn read(&mut self) -> Vec<Sample> {
        self.0 += 1.0;
        vec![Sample { id: "fake.counter".into(), value: self.0 }]
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    socket: PathBuf,
    config: PathBuf,
    _daemon: Daemon,
}

async fn start(allow_write: bool) -> Fixture {
    start_with(allow_write, Box::new(Counter(0.0)), Limits::default()).await
}

async fn start_with(allow_write: bool, backend: Box<dyn Backend>, limits: Limits) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let config = dir.path().join("c.toml");
    let cfg = Config { poll_ms: 100, ..Default::default() };
    siliconfan_core::config::save(&config, &cfg).unwrap();
    let daemon = Daemon::start_with(backend, &socket, &config, Arc::new(move |_| allow_write), limits).unwrap();
    Fixture { _dir: dir, socket, config, _daemon: daemon }
}

struct Client {
    lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    w: tokio::net::unix::OwnedWriteHalf,
}

impl Client {
    async fn connect(p: &Path) -> Client {
        let (r, w) = UnixStream::connect(p).await.unwrap().into_split();
        Client { lines: BufReader::new(r).lines(), w }
    }
    async fn send_raw(&mut self, s: &str) {
        self.w.write_all(format!("{s}\n").as_bytes()).await.unwrap();
    }
    async fn recv(&mut self) -> Response {
        let line = tokio::time::timeout(Duration::from_secs(2), self.lines.next_line()).await.unwrap().unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }
    async fn call(&mut self, r: &Request) -> Response {
        self.send_raw(&serde_json::to_string(r).unwrap()).await;
        self.recv().await
    }
}

#[tokio::test]
async fn get_metrics_returns_monitor_only() {
    let f = start(true).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    let mut c = Client::connect(&f.socket).await;
    match c.call(&Request::GetMetrics).await {
        Response::Metrics { info, samples, status, .. } => {
            assert!(info.iter().any(|i| i.id == "fake.counter"));
            assert!(samples.iter().any(|s| s.id == "fake.counter"));
            assert_eq!(status, Status::MonitorOnly { reason: "no fan device".into() });
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn history_grows_each_tick() {
    let f = start(true).await;
    tokio::time::sleep(Duration::from_millis(450)).await;
    let mut c = Client::connect(&f.socket).await;
    match c.call(&Request::GetHistory { id: "fake.counter".into(), since: 0 }).await {
        Response::History { points, .. } => assert!(points.len() >= 3, "{points:?}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn slow_client_does_not_stall_loop() {
    let f = start(true).await;
    let mut a = Client::connect(&f.socket).await;
    a.send_raw(r#"{"type":"subscribe"}"#).await; // never reads
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut b = Client::connect(&f.socket).await;
    let count = |r: Response| match r {
        Response::History { points, .. } => points.len(),
        other => panic!("{other:?}"),
    };
    let n1 = count(b.call(&Request::GetHistory { id: "fake.counter".into(), since: 0 }).await);
    tokio::time::sleep(Duration::from_millis(900)).await;
    let n2 = count(b.call(&Request::GetHistory { id: "fake.counter".into(), since: 0 }).await);
    assert!(n2 >= n1 + 5, "{n1} -> {n2}");
}

#[tokio::test]
async fn subscribe_streams_metrics() {
    let f = start(true).await;
    let mut c = Client::connect(&f.socket).await;
    c.send_raw(r#"{"type":"subscribe"}"#).await;
    for _ in 0..2 {
        assert!(matches!(c.recv().await, Response::Metrics { .. }));
    }
}

#[tokio::test]
async fn bad_json_gets_error_and_connection_stays_open() {
    let f = start(true).await;
    let mut c = Client::connect(&f.socket).await;
    c.send_raw("{not json").await;
    assert!(matches!(c.recv().await, Response::Error { .. }));
    assert!(matches!(c.call(&Request::GetConfig).await, Response::Config { .. }));
}

#[tokio::test]
async fn set_config_denied_for_non_writer() {
    let f = start(false).await;
    let mut c = Client::connect(&f.socket).await;
    let cfg = Config { mode: Mode::Custom, ..Default::default() };
    match c.call(&Request::SetConfig { config: cfg }).await {
        Response::Error { message } => assert_eq!(message, "permission denied"),
        other => panic!("{other:?}"),
    }
    assert_eq!(siliconfan_core::config::load(&f.config).0.mode, Mode::Auto);
}

#[tokio::test]
async fn set_config_saved_for_writer() {
    let f = start(true).await;
    let mut c = Client::connect(&f.socket).await;
    let cfg = Config { mode: Mode::Custom, poll_ms: 100, ..Default::default() };
    assert_eq!(c.call(&Request::SetConfig { config: cfg.clone() }).await, Response::Ok);
    assert_eq!(siliconfan_core::config::load(&f.config).0, cfg);
    assert_eq!(c.call(&Request::GetConfig).await, Response::Config { config: cfg });
}

async fn assert_closed(c: &mut Client) {
    let r = tokio::time::timeout(Duration::from_secs(2), c.lines.next_line()).await.expect("not closed in time");
    assert!(!matches!(r, Ok(Some(_))), "expected EOF/error, got {r:?}");
}

#[tokio::test]
async fn oversized_line_drops_client() {
    let limits = Limits { max_line_bytes: 1024, ..Limits::default() };
    let f = start_with(true, Box::new(Counter(0.0)), limits).await;
    let mut bad = Client::connect(&f.socket).await;
    let _ = bad.w.write_all(&vec![b'x'; 8192]).await;
    assert_closed(&mut bad).await;
    let mut good = Client::connect(&f.socket).await;
    assert!(matches!(good.call(&Request::GetConfig).await, Response::Config { .. }));
}

#[tokio::test]
async fn extra_clients_beyond_limit_are_closed() {
    let limits = Limits { max_clients: 2, ..Limits::default() };
    let f = start_with(true, Box::new(Counter(0.0)), limits).await;
    let mut a = Client::connect(&f.socket).await;
    let mut b = Client::connect(&f.socket).await;
    assert!(matches!(a.call(&Request::GetConfig).await, Response::Config { .. }));
    assert!(matches!(b.call(&Request::GetConfig).await, Response::Config { .. }));
    let mut c = Client::connect(&f.socket).await;
    assert_closed(&mut c).await;
    drop(a);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut d = Client::connect(&f.socket).await;
    assert!(matches!(d.call(&Request::GetConfig).await, Response::Config { .. }));
}

/// Exposes "late" only from the second discover() on (driver loaded after start).
struct Late(u32);
impl Backend for Late {
    fn discover(&mut self) -> Vec<MetricInfo> {
        self.0 += 1;
        if self.0 < 2 {
            return Vec::new();
        }
        vec![MetricInfo::new("late", "Late", Group::Temperature, Unit::Celsius)]
    }
    fn read(&mut self) -> Vec<Sample> {
        if self.0 < 2 { Vec::new() } else { vec![Sample { id: "late".into(), value: 40.0 }] }
    }
}

#[tokio::test]
async fn late_sensors_are_discovered() {
    let limits = Limits { rescan_ms: 100, ..Limits::default() };
    let f = start_with(true, Box::new(Late(0)), limits).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let mut c = Client::connect(&f.socket).await;
    match c.call(&Request::GetMetrics).await {
        Response::Metrics { info, samples, .. } => {
            assert!(info.iter().any(|i| i.id == "late"));
            assert!(samples.iter().any(|s| s.id == "late"));
        }
        other => panic!("{other:?}"),
    }
}

struct Panics(u32);
impl Backend for Panics {
    fn discover(&mut self) -> Vec<MetricInfo> { Vec::new() }
    fn read(&mut self) -> Vec<Sample> {
        self.0 += 1;
        assert!(self.0 < 3, "backend exploded");
        Vec::new()
    }
}

#[tokio::test]
async fn sampler_panic_ends_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config { poll_ms: 100, ..Default::default() };
    siliconfan_core::config::save(&dir.path().join("c.toml"), &cfg).unwrap();
    let mut d = Daemon::start_with(Box::new(Panics(0)), &dir.path().join("s.sock"), &dir.path().join("c.toml"), Arc::new(|_| true), Limits::default()).unwrap();
    tokio::time::timeout(Duration::from_secs(2), d.wait()).await.expect("daemon kept running after sampler died");
}

#[tokio::test]
async fn invalid_set_config_rejected() {
    let f = start(true).await;
    let mut c = Client::connect(&f.socket).await;
    let cfg = Config { poll_ms: 0, ..Default::default() };
    assert!(matches!(c.call(&Request::SetConfig { config: cfg }).await, Response::Error { .. }));
    assert_eq!(siliconfan_core::config::load(&f.config).0.poll_ms, 100);
}

struct WithInfo;
impl Backend for WithInfo {
    fn discover(&mut self) -> Vec<MetricInfo> {
        Vec::new()
    }
    fn read(&mut self) -> Vec<Sample> {
        Vec::new()
    }
    fn system_info(&self) -> siliconfan_core::sysinfo::SystemInfo {
        siliconfan_core::sysinfo::SystemInfo { soc: Some("t8112".into()), ..Default::default() }
    }
}

#[tokio::test]
async fn get_system_info_roundtrip() {
    let f = start_with(true, Box::new(WithInfo), Limits::default()).await;
    let mut c = Client::connect(&f.socket).await;
    match c.call(&Request::GetSystemInfo).await {
        Response::SystemInfo { info } => assert_eq!(info.soc.as_deref(), Some("t8112")),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn can_write_reports_peer_permission() {
    for allowed in [false, true] {
        let f = start(allowed).await;
        let mut c = Client::connect(&f.socket).await;
        assert_eq!(c.call(&Request::CanWrite).await, Response::CanWrite { allowed });
    }
}

struct DieTemp;
impl Backend for DieTemp {
    fn discover(&mut self) -> Vec<MetricInfo> {
        vec![MetricInfo::new("smc.Tq01", "Tq01", Group::Temperature, Unit::Celsius)]
    }
    fn read(&mut self) -> Vec<Sample> {
        vec![Sample { id: "smc.Tq01".into(), value: 61.0 }]
    }
}

#[tokio::test]
async fn confirmed_names_reach_metrics_and_derive() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let config = dir.path().join("c.toml");
    let mut cfg = Config { poll_ms: 100, ..Default::default() };
    cfg.sensor_names.insert("Tq01".into(), siliconfan_core::config::SensorName { label: "CPU die 1".into() });
    siliconfan_core::config::save(&config, &cfg).unwrap();
    let _d = Daemon::start_with(Box::new(DieTemp), &socket, &config, Arc::new(|_| true), Limits::default()).unwrap();
    tokio::time::sleep(Duration::from_millis(350)).await;
    let mut c = Client::connect(&socket).await;
    match c.call(&Request::GetMetrics).await {
        Response::Metrics { info, samples, .. } => {
            assert_eq!(info.iter().find(|i| i.id == "smc.Tq01").unwrap().label, "CPU die 1");
            assert_eq!(samples.iter().find(|s| s.id == "cpu.die.max").map(|s| s.value), Some(61.0));
        }
        other => panic!("{other:?}"),
    }
}
