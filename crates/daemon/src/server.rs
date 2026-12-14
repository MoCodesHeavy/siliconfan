//! Sampling loop + Unix-socket JSON server.
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use siliconfan_core::backend::Backend;
use siliconfan_core::config::{self, Config};
use siliconfan_core::control::{Action, Controller, FanMode};
use siliconfan_core::curve::scale_curves;
use siliconfan_core::fan::FanDevice;
use siliconfan_core::derive::derive;
use siliconfan_core::history::History;
use siliconfan_core::ipc::{FanStatus, Request, Response, Status};
use siliconfan_core::sysinfo::SystemInfo;
use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, mpsc, Semaphore};
use tokio::task::JoinHandle;

pub type WriteCheck = Arc<dyn Fn(u32) -> bool + Send + Sync>;

pub type Notify = Arc<dyn Fn(&str) + Send + Sync>;

/// Builds a fresh snapshot of the daemon's current state (D-Bus widget feed, menu bar).
pub type SnapshotSource = Arc<dyn Fn() -> siliconfan_core::snapshot::Snapshot + Send + Sync>;
type Refind = Box<dyn FnMut() -> Result<Vec<Box<dyn FanDevice>>, String> + Send>;

/// How the daemon (re)acquires the fans; called at start and after any fan error.
/// `Ok(vec![])` means this Mac has no fan.
pub struct FanSetup {
    refind: Refind,
}

impl FanSetup {
    pub fn new(f: impl FnMut() -> Result<Vec<Box<dyn FanDevice>>, String> + Send + 'static) -> FanSetup {
        FanSetup { refind: Box::new(f) }
    }
}

pub struct Options {
    pub limits: Limits,
    /// `None` → monitor-only with `no_fan_reason`.
    pub fan: Option<FanSetup>,
    pub no_fan_reason: String,
    /// systemd notifications (`READY=1`, `WATCHDOG=1`).
    pub notify: Notify,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            limits: Limits::default(),
            fan: None,
            no_fan_reason: "no fan device".into(),
            notify: Arc::new(|_| {}),
        }
    }
}

pub const NO_FAN_REASON: &str = "No fan on this Mac";
const FAN_CONTROLLING: &str = "fan.controlling";

struct FanChannel {
    device: Box<dyn FanDevice>,
    controller: Controller,
    last: Option<FanStatus>,
}

struct FanCtl {
    setup: Option<FanSetup>,
    /// `None` until acquired (or after a failure); `Some(vec![])` on a Mac with no fan.
    channels: Option<Vec<FanChannel>>,
    reason: String,
    down_delay_s: u64,
    /// Fan errors in a row; at [`MAX_FAN_FAILURES`] the daemon stops retrying.
    failures: u32,
    /// The config of the last tick: a change (the user switching mode) allows a new try.
    last_cfg: Option<Config>,
    /// Set by [`FanCtl::restore`] on shutdown: no tick touches the fan after the hand-back,
    /// not even one already running when the daemon was dropped.
    closed: bool,
}

/// After this many fan errors in a row (a fan that never holds a write), stay monitor-only
/// until the config changes, instead of flipping the fan between manual and Apple every tick.
const MAX_FAN_FAILURES: u32 = 3;

impl FanCtl {
    fn acquire(&mut self) {
        if self.channels.is_some() {
            return;
        }
        let Some(setup) = self.setup.as_mut() else { return };
        match (setup.refind)() {
            Ok(mut devs) => {
                for d in devs.iter_mut() {
                    if let Err(e) = d.set_apple() {
                        self.reason = format!("fan not usable: {e}");
                        return;
                    }
                }
                let delay = self.down_delay_s;
                self.channels = Some(
                    devs.into_iter().map(|device| FanChannel { device, controller: Controller::new(delay), last: None }).collect(),
                );
            }
            Err(reason) => self.reason = reason,
        }
    }

    /// Any fan error hands every fan back to Apple and drops them; the next tick reacquires.
    fn fail(&mut self, what: &str, e: std::io::Error) {
        eprintln!("siliconfand: fan {what} failed: {e}; handing every fan back to Apple");
        for ch in self.channels.iter_mut().flatten() {
            let _ = ch.device.set_apple();
        }
        self.channels = None;
        self.failures += 1;
        self.reason = if self.failures >= MAX_FAN_FAILURES {
            format!("fan {what} failed {} times in a row: {e}; change the fan mode to try again", self.failures)
        } else {
            format!("fan {what} failed: {e}")
        };
    }

    fn tick(&mut self, now: u64, cfg: &Config, latest: &HashMap<String, f64>, seen: &HashSet<String>) {
        if self.closed {
            return;
        }
        if self.last_cfg.as_ref() != Some(cfg) {
            self.failures = 0;
            self.last_cfg = Some(cfg.clone());
        }
        if self.failures >= MAX_FAN_FAILURES {
            return; // monitor-only with the reason until the config changes
        }
        self.acquire();
        self.down_delay_s = cfg.down_delay_s;
        let Some(chs) = self.channels.as_mut() else { return };
        let mut readings = Vec::with_capacity(chs.len());
        for ch in chs.iter_mut() {
            match ch.device.read() {
                Ok(r) => readings.push(r),
                Err(e) => return self.fail("read", e),
            }
        }
        let Some(first) = readings.first().copied() else { return };
        let mut failed = None;
        for (i, (ch, reading)) in chs.iter_mut().zip(readings).enumerate() {
            // Curves are written for fan 1's range; other fans get the same demand in theirs.
            let scaled;
            let cfg_i = if i == 0 {
                cfg
            } else {
                scaled = Config {
                    curves: scale_curves(&cfg.curves, (first.min, first.max), (reading.min, reading.max)),
                    ..cfg.clone()
                };
                &scaled
            };
            let (action, decision) = ch.controller.step(now, cfg_i, latest, seen, reading);
            let result = match action {
                Action::None => Ok(()),
                Action::SetManual(rpm) => ch.device.set_manual(rpm),
                Action::ReturnToApple => ch.device.set_apple(),
            };
            if let Err(e) = result {
                failed = Some(e);
                break;
            }
            let view = ch.controller.view(now);
            let apple_target = match ch.controller.mode {
                FanMode::Apple => Some(reading.target),
                FanMode::Manual { apple_at_takeover, .. } => Some(apple_at_takeover),
            };
            ch.last = Some(FanStatus {
                index: i,
                mode: ch.controller.mode,
                decision,
                apple_target,
                min: reading.min,
                max: reading.max,
                ramp_hold_s: view.ramp_hold_s,
            });
        }
        match failed {
            Some(e) => self.fail("write", e),
            None => self.failures = 0,
        }
    }

    fn status(&self) -> Status {
        match &self.channels {
            None => Status::MonitorOnly { reason: self.reason.clone() },
            Some(chs) if chs.is_empty() => Status::MonitorOnly { reason: NO_FAN_REASON.into() },
            Some(chs) if chs.iter().any(|c| matches!(c.controller.mode, FanMode::Manual { .. })) => Status::Controlling,
            Some(_) => Status::Auto,
        }
    }

    fn statuses(&self) -> Vec<FanStatus> {
        self.channels.iter().flatten().filter_map(|c| c.last.clone()).collect()
    }

    /// 1.0 while SiliconFan drives any fan; `None` without fans.
    fn controlling(&self) -> Option<f64> {
        let chs = self.channels.as_ref().filter(|c| !c.is_empty())?;
        Some(if chs.iter().any(|c| matches!(c.controller.mode, FanMode::Manual { .. })) { 1.0 } else { 0.0 })
    }

    /// Hands every fan back for good: the daemon is stopping.
    fn restore(&mut self) {
        self.closed = true;
        for ch in self.channels.iter_mut().flatten() {
            if let Err(e) = ch.device.set_apple() {
                eprintln!("siliconfand: could not hand fan back to Apple: {e}");
            }
            ch.controller.forget_manual();
        }
    }
}

/// Resource limits protecting the root daemon from local clients.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Longest accepted request line; longer drops the client.
    pub max_line_bytes: usize,
    /// Concurrent clients; extra connections are closed at once.
    pub max_clients: usize,
    /// How often sensors are rediscovered (driver loaded late / reloaded).
    pub rescan_ms: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { max_line_bytes: 64 * 1024, max_clients: 64, rescan_ms: 10_000 }
    }
}

struct State {
    discovered: Vec<MetricInfo>,
    derived: HashMap<String, MetricInfo>,
    t: u64,
    samples: Vec<Sample>,
    ever_seen: HashSet<String>,
    history: History,
    config: Config,
}

impl State {
    fn info(&self) -> Vec<MetricInfo> {
        let mut v = self.discovered.clone();
        siliconfan_core::roles::apply_sensor_names(&mut v, &self.config.sensor_names);
        let mut d: Vec<&MetricInfo> = self.derived.values().collect();
        d.sort_by(|a, b| a.id.cmp(&b.id));
        v.extend(d.into_iter().cloned());
        siliconfan_core::roles::assign(&mut v);
        v
    }

    /// What the backend must read every tick: curve inputs, everything the app shows by role,
    /// and the parts derived metrics add up: CPU/GPU die temperatures (cpu.die.max,
    /// gpu.die.max, the fast end of temp.max) and "CPU power (…)" (cpu.power). Other
    /// temperatures (battery, SSD, Wi-Fi, unnamed keys) feed temp.max up to 4 s late.
    fn fresh_ids(&self) -> HashSet<String> {
        let info = self.info();
        let mut ids: HashSet<String> = self.config.curves.iter().map(|c| c.input.clone()).collect();
        ids.extend(
            info.iter()
                .filter(|i| i.group == Group::Temperature && (i.label.starts_with("CPU ") || i.label.starts_with("GPU ")))
                .map(|i| i.id.clone()),
        );
        ids.extend(info.iter().filter(|i| i.role.is_some()).map(|i| i.id.clone()));
        ids.extend(info.iter().filter(|i| i.group == Group::Power && i.label.starts_with("CPU power (")).map(|i| i.id.clone()));
        ids
    }

    fn metrics(&self, fan: &FanCtl) -> Response {
        Response::Metrics {
            t: self.t,
            info: self.info(),
            samples: self.samples.clone(),
            status: fan.status(),
            fans: fan.statuses(),
        }
    }
}

struct Shared {
    state: Mutex<State>,
    sysinfo: Mutex<SystemInfo>,
    fan: Mutex<FanCtl>,
    notify: Notify,
    tx: broadcast::Sender<Arc<str>>,
    config_path: PathBuf,
    may_write: WriteCheck,
    limits: Limits,
}

/// A running daemon; dropping it stops all tasks and removes the socket.
pub struct Daemon {
    shared: Arc<Shared>,
    sampler: JoinHandle<()>,
    acceptor: JoinHandle<()>,
    socket: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.sampler.abort();
        self.acceptor.abort();
        // Every exit path hands the fan back to Apple (the driver never does it itself).
        self.shared.fan.lock().unwrap_or_else(|e| e.into_inner()).restore();
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// How long to wait from `now_ms` (Unix ms) until the next tick slot. Slots sit half a period
/// into each `poll_ms` window of the wall clock (12:00:00.500, 12:00:01.500, … at 1000 ms).
/// History is keyed by whole seconds and a tick takes its timestamp after reading: a tick
/// starting near a second boundary landed in the next second on its slower ticks, giving
/// that second two points and the one before none. A slot half a period away or closer is
/// skipped, so the tick after the first (which runs at once) never shares its window.
pub fn until_next_slot(now_ms: u64, poll_ms: u64) -> u64 {
    if poll_ms == 0 {
        return 0;
    }
    let half = poll_ms / 2;
    // Time since the last slot, then the rest of the period.
    let wait = poll_ms - (now_ms + poll_ms - half) % poll_ms;
    if wait <= half { wait + poll_ms } else { wait }
}

impl Daemon {
    /// Binds the socket (mode 0666) and starts sampling. Must be called inside a tokio runtime.
    pub fn start(backend: Box<dyn Backend>, socket: &Path, config_path: &Path, may_write: WriteCheck) -> std::io::Result<Daemon> {
        Daemon::start_with(backend, socket, config_path, may_write, Limits::default())
    }

    pub fn start_with(
        backend: Box<dyn Backend>,
        socket: &Path,
        config_path: &Path,
        may_write: WriteCheck,
        limits: Limits,
    ) -> std::io::Result<Daemon> {
        Daemon::start_opts(backend, socket, config_path, may_write, Options { limits, ..Default::default() })
    }

    /// Builds a read-only snapshot on demand (the D-Bus `Snapshot` method).
    pub fn snapshot_source(&self) -> SnapshotSource {
        let shared = self.shared.clone();
        std::sync::Arc::new(move || {
            let st = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            let fan = shared.fan.lock().unwrap_or_else(|e| e.into_inner());
            siliconfan_core::snapshot::snapshot(&st.info(), &st.samples, &fan.statuses())
        })
    }

    pub fn start_opts(
        mut backend: Box<dyn Backend>,
        socket: &Path,
        config_path: &Path,
        may_write: WriteCheck,
        opts: Options,
    ) -> std::io::Result<Daemon> {
        let limits = opts.limits;
        let (cfg, warning) = config::load(config_path);
        if let Some(w) = warning {
            eprintln!("siliconfand: {w}");
        }
        let discovered = backend.discover();
        let sysinfo = backend.system_info();
        let state = State {
            discovered,
            derived: HashMap::new(),
            t: 0,
            samples: Vec::new(),
            ever_seen: HashSet::new(),
            history: History::new(cfg.history_len),
            config: cfg,
        };
        let (tx, _) = broadcast::channel(16);
        let mut fan = FanCtl {
            setup: opts.fan,
            channels: None,
            reason: opts.no_fan_reason,
            down_delay_s: state.config.down_delay_s,
            failures: 0,
            last_cfg: None,
            closed: false,
        };
        fan.acquire(); // hands the fan to Apple before anything else
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            sysinfo: Mutex::new(sysinfo),
            fan: Mutex::new(fan),
            notify: opts.notify,
            tx,
            config_path: config_path.to_path_buf(),
            may_write,
            limits,
        });

        if let Some(dir) = socket.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let _ = std::fs::remove_file(socket);
        let listener = UnixListener::bind(socket)?;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o666))?;

        let sampler = tokio::spawn(sample_loop(backend, shared.clone()));
        let acceptor = tokio::spawn(accept_loop(listener, shared.clone()));
        (shared.notify)("READY=1");
        Ok(Daemon { shared, sampler, acceptor, socket: socket.to_path_buf() })
    }

    /// Resolves when the sampler or acceptor stops (e.g. a panic). The process should then
    /// exit non-zero so systemd restarts it, instead of serving stale data.
    pub async fn wait(&mut self) {
        tokio::select! {
            r = &mut self.sampler => eprintln!("siliconfand: sampler stopped: {r:?}"),
            r = &mut self.acceptor => eprintln!("siliconfand: acceptor stopped: {r:?}"),
        }
    }
}

/// `SILICONFAN_PROFILE=1`: once a minute, where the sampler's time went (wall time per part)
/// next to the whole process's CPU time, so CPU outside the ticks shows up too (test item 9).
#[derive(Default)]
struct Profile {
    on: bool,
    ticks: u32,
    discover: Duration,
    read: Duration,
    rest: Duration,
    since: Option<(std::time::Instant, Duration)>,
}

impl Profile {
    fn new() -> Profile {
        Profile { on: std::env::var_os("SILICONFAN_PROFILE").is_some(), ..Default::default() }
    }

    fn cpu() -> Duration {
        use nix::sys::resource::{getrusage, UsageWho};
        getrusage(UsageWho::RUSAGE_SELF)
            .map(|u| {
                let t = |v: nix::sys::time::TimeVal| Duration::new(v.tv_sec() as u64, v.tv_usec() as u32 * 1000);
                t(u.user_time()) + t(u.system_time())
            })
            .unwrap_or_default()
    }

    fn tick(&mut self, discover: Duration, read: Duration, rest: Duration) {
        if !self.on {
            return;
        }
        let (t0, cpu0) = *self.since.get_or_insert_with(|| (std::time::Instant::now(), Profile::cpu()));
        self.ticks += 1;
        self.discover += discover;
        self.read += read;
        self.rest += rest;
        let wall = t0.elapsed();
        if wall >= Duration::from_secs(60) {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0 / self.ticks as f64;
            let cpu = Profile::cpu().saturating_sub(cpu0);
            eprintln!(
                "siliconfand profile: {} ticks; per tick: discover {:.2} ms, read {:.2} ms, rest {:.2} ms (wall); process CPU {:.2} % ({:.2} ms/s)",
                self.ticks,
                ms(self.discover),
                ms(self.read),
                ms(self.rest),
                cpu.as_secs_f64() / wall.as_secs_f64() * 100.0,
                cpu.as_secs_f64() * 1000.0 / wall.as_secs_f64(),
            );
            *self = Profile { on: true, ..Default::default() };
        }
    }
}

async fn sample_loop(mut backend: Box<dyn Backend>, shared: Arc<Shared>) {
    let rescan = Duration::from_millis(shared.limits.rescan_ms);
    let mut last_scan = tokio::time::Instant::now();
    let mut fresh: Option<HashSet<String>> = None;
    let mut profile = Profile::new();
    loop {
        let t0 = std::time::Instant::now();
        if last_scan.elapsed() >= rescan {
            let info = backend.discover();
            shared.state.lock().unwrap().discovered = info;
            *shared.sysinfo.lock().unwrap() = backend.system_info();
            last_scan = tokio::time::Instant::now();
        }
        let t1 = std::time::Instant::now();
        let raw = backend.read();
        let t2 = std::time::Instant::now();
        let poll_ms = {
            let mut st = shared.state.lock().unwrap();
            // Confirmed names first: derive picks die temps by their "CPU "/"GPU " labels.
            let mut named = st.discovered.clone();
            siliconfan_core::roles::apply_sensor_names(&mut named, &st.config.sensor_names);
            let (dinfo, dsamples) = derive(&named, &raw);
            for i in dinfo {
                st.derived.insert(i.id.clone(), i);
            }
            let mut samples = raw;
            samples.extend(dsamples);
            st.t = now();
            let t = st.t;
            st.history.push(t, &samples);
            // Remember every sensor that has ever reported: a curve whose input then goes
            // missing is "lost" and forces max fan (spec safety rule).
            st.ever_seen.extend(samples.iter().map(|s| s.id.clone()));
            let latest: HashMap<String, f64> = samples.iter().map(|s| (s.id.clone(), s.value)).collect();
            st.samples = samples;
            let mut fan = shared.fan.lock().unwrap();
            let config = st.config.clone();
            fan.tick(t, &config, &latest, &st.ever_seen);
            if let Some(v) = fan.controlling() {
                // After the tick, so the mark lands on the second the fan changed hands.
                let s = Sample { id: FAN_CONTROLLING.into(), value: v };
                st.history.push(t, std::slice::from_ref(&s));
                st.samples.push(s);
                st.derived.entry(FAN_CONTROLLING.into()).or_insert_with(|| {
                    MetricInfo::new(FAN_CONTROLLING, "SiliconFan in control", Group::Fan, Unit::Percent)
                });
            }
            if let Ok(json) = serde_json::to_string(&st.metrics(&fan)) {
                let _ = shared.tx.send(Arc::from(json));
            }
            let want = st.fresh_ids();
            if fresh.as_ref() != Some(&want) {
                backend.keep_fresh(&want);
                fresh = Some(want);
            }
            st.config.poll_ms.max(10)
        };
        (shared.notify)("WATCHDOG=1");
        profile.tick(t1 - t0, t2 - t1, t2.elapsed());
        // The next tick goes in the middle of the next poll_ms slot of the wall clock, so
        // the period stays poll_ms however long this tick took, and whole-second
        // timestamps never land two ticks in one second (see until_next_slot).
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        tokio::time::sleep(Duration::from_millis(until_next_slot(now_ms, poll_ms))).await;
    }
}

async fn accept_loop(listener: UnixListener, shared: Arc<Shared>) {
    let slots = Arc::new(Semaphore::new(shared.limits.max_clients));
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let Ok(permit) = slots.clone().try_acquire_owned() else {
                    drop(stream); // over the client limit
                    continue;
                };
                let shared = shared.clone();
                tokio::spawn(async move {
                    handle_client(stream, shared).await;
                    drop(permit);
                });
            }
            Err(e) => {
                eprintln!("siliconfand: accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

fn handle(req: Request, uid: u32, shared: &Shared) -> Response {
    match req {
        Request::GetMetrics => {
            let st = shared.state.lock().unwrap();
            let fan = shared.fan.lock().unwrap();
            st.metrics(&fan)
        }
        Request::GetHistory { id, since } => {
            let points = shared.state.lock().unwrap().history.series(&id, since);
            Response::History { id, points }
        }
        Request::GetConfig => Response::Config { config: shared.state.lock().unwrap().config.clone() },
        Request::SetConfig { config: cfg } => {
            if !(shared.may_write)(uid) {
                return Response::Error { message: "permission denied".into() };
            }
            if let Err(e) = cfg.validate() {
                return Response::Error { message: format!("invalid config: {e}") };
            }
            if let Err(e) = config::save(&shared.config_path, &cfg) {
                return Response::Error { message: format!("could not save config: {e}") };
            }
            shared.state.lock().unwrap().config = cfg;
            Response::Ok
        }
        Request::GetSystemInfo => Response::SystemInfo { info: Box::new(shared.sysinfo.lock().unwrap().clone()) },
        Request::CanWrite => Response::CanWrite { allowed: (shared.may_write)(uid) },
        Request::Subscribe => unreachable!("handled by caller"),
    }
}

/// Reads newline-terminated lines of at most `max` bytes. Ends (dropping the sender) on EOF,
/// IO error, or an over-long line.
async fn read_lines(r: tokio::net::unix::OwnedReadHalf, max: usize, tx: mpsc::Sender<String>) {
    let mut reader = BufReader::new(r);
    loop {
        let mut buf = Vec::new();
        let n = match (&mut reader).take(max as u64 + 1).read_until(b'\n', &mut buf).await {
            Ok(n) => n,
            Err(_) => return,
        };
        if n == 0 || (buf.last() != Some(&b'\n') && buf.len() > max) {
            return;
        }
        let line = String::from_utf8_lossy(&buf).trim().to_string();
        if !line.is_empty() && tx.send(line).await.is_err() {
            return;
        }
        if buf.last() != Some(&b'\n') {
            return; // EOF without newline
        }
    }
}

async fn handle_client(stream: UnixStream, shared: Arc<Shared>) {
    let uid = stream.peer_cred().map(|c| c.uid()).unwrap_or(u32::MAX);
    let (r, mut w) = stream.into_split();
    let (line_tx, mut line_rx) = mpsc::channel::<String>(8);
    let reader = tokio::spawn(read_lines(r, shared.limits.max_line_bytes, line_tx));
    let mut sub: Option<broadcast::Receiver<Arc<str>>> = None;

    loop {
        let out: String = tokio::select! {
            line = line_rx.recv() => {
                let Some(line) = line else { break };
                match serde_json::from_str::<Request>(&line) {
                    Ok(Request::Subscribe) => {
                        sub = Some(shared.tx.subscribe());
                        continue;
                    }
                    Ok(req) => serde_json::to_string(&handle(req, uid, &shared)).unwrap_or_default(),
                    Err(e) => serde_json::to_string(&Response::Error { message: format!("bad request: {e}") }).unwrap_or_default(),
                }
            }
            msg = async { sub.as_mut().unwrap().recv().await }, if sub.is_some() => {
                match msg {
                    Ok(json) => json.to_string(),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        };
        if w.write_all(out.as_bytes()).await.is_err() || w.write_all(b"\n").await.is_err() {
            break;
        }
    }
    reader.abort();
}

#[cfg(test)]
mod tests {
    use super::until_next_slot;

    #[test]
    fn ticks_land_mid_second() {
        assert_eq!(until_next_slot(10_600, 1000), 900, "after a tick at .500 plus 100 ms of work");
        assert_eq!(until_next_slot(10_500, 1000), 1000, "at a slot: the next one");
        assert_eq!(until_next_slot(10_970, 1000), 530);
        // A slot half a period away or closer is skipped: two ticks never share a second
        // (the first tick runs at once, wherever in the second the daemon started).
        assert_eq!(until_next_slot(10_000, 1000), 1500);
        assert_eq!(until_next_slot(10_499, 1000), 1001);
        for t in (0..3000).step_by(7) {
            let w = until_next_slot(t, 1000);
            assert_eq!((t + w) % 1000, 500, "from {t}: lands on .500");
            assert!(w > 500 && w <= 1500, "from {t}: wait {w}");
            assert!((t + w) / 1000 > t / 1000, "from {t}: a later second");
        }
    }

    #[test]
    fn other_periods_and_zero() {
        assert_eq!(until_next_slot(1_060, 100), 90);
        assert_eq!(until_next_slot(1_000, 100), 150);
        assert_eq!(until_next_slot(1_049, 100), 101);
        assert_eq!(until_next_slot(1_234, 2000), 1766, "slots 1 s into each 2 s window: 1000, 3000, …");
        assert_eq!(until_next_slot(5, 0), 0, "no period: no wait");
    }
}
