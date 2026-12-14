# SiliconFan Plan 1 — Foundation + Linux Monitor Daemon

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust workspace with the shared core (metrics, history, curve engine, config, IPC protocol) and a Linux backend, run by a monitor-only `siliconfand` daemon that serves live metrics and 1 h history over a Unix socket, plus a `siliconfanctl` CLI to read them.

**Architecture:** `core` is pure logic with no OS access (fully unit-tested). `backend-linux` reads sysfs/procfs from injectable root paths so tests run on fixture trees. `daemon` owns the 1 Hz sample loop, history and a tokio Unix-socket server speaking newline-delimited JSON. No fan writes in this plan — the daemon always reports `monitor-only`.

**Tech Stack:** Rust (stable, edition 2021), tokio, serde/serde_json, toml, thiserror, nix, tempfile (dev).

**Spec:** `docs/superpowers/specs/2026-12-02-siliconfan-design.md`

## Where this plan sits

The spec is several subsystems; each gets its own plan. Order:

1. **This plan** — foundation + Linux monitor daemon (runs on this Linux install, no hardware risk).
2. macOS spike (run from Claude Code on macOS): enumerate SMC keys, find CPU/GPU die keys, test fan write/return-to-auto, IOReport.
3. Linux fan control: `fan_control=1` spike, fan driver, never-below-Apple logic, fail-safe, watchdog, systemd hardening.
4. Linux DT patch hook (uses keys from plan 2; includes `boot.bin.old` recovery rehearsal).
5. macOS backend + LaunchDaemon (sudo install script).
6. Tauri app incl. CSV logging/export (mockups with owner first).
7. KDE widget + read-only D-Bus (mockups with owner first).
8. Installers, README, publish to GitHub.

The spec put the macOS spike first; this plan comes first instead because it doesn't depend on the spike, and the owner is on Linux now.

## Global Constraints

- Never hard-code a hwmon index; find chips by their `name` file.
- Sample/poll interval default **1000 ms**; history holds **≥ 3600 samples per metric** (1 h at 1 Hz).
- After install / with no config the mode is **Auto (Apple)**.
- Fan target is never below Apple's own choice in Custom mode (enforced in plan 3; the curve API here takes `apple_rpm` so it can be).
- Default curves (spec, tunable): CPU die max 50 °C→1200, 60→2500, 70→4000, 80→5500, 88→7199; GPU die max same; heatpipe power 5 W→1200, 15 W→3500, 25 W→6000.
- Fan limits on j493: min 1199, max 7199 (read from sysfs at runtime, not hard-coded).
- IPC: Unix socket, newline-delimited JSON. Reads open to any local user; writes only for users in the `wheel` group (Fedora's admin group) or root.
- Linux sensor units out of sysfs: temp m°C, power µW, current mA, voltage mV, fan RPM, cpufreq kHz. Publish °C, W, A, V, RPM, MHz.

## Review Focus

1. **hwmon numbering changes between boots** — macsmc_hwmon may be hwmon3 today and hwmon7 tomorrow; sensors must still be found. (Task 5 test `finds_chip_regardless_of_index`.)
2. **A sensor file read fails** (SMC returns EIO/ENODATA for a key, or a file vanishes) — that one sample is skipped, all others still publish, nothing panics. (Task 5 test `unreadable_input_is_skipped`.)
3. **Curve input missing** — input never discovered → curve inactive and reported; input seen then lost → max fan. (Task 2 tests `never_seen_input_is_inactive`, `lost_input_forces_max`.)
4. **Missing or corrupt config file** — daemon starts on defaults in Auto, logs why, never crashes and never starts in Custom. (Task 3 test `corrupt_file_falls_back_to_auto_defaults`.)
5. **A client disconnects mid-stream or stops reading** — the sampling loop never blocks on a client; other clients keep getting data. (Task 8 test `slow_client_does_not_stall_loop`.)

---

### Task 0: Toolchain, repo, workspace skeleton

**Files:**
- Create: `Cargo.toml` (workspace: `crates/core`, `crates/backend-linux`, `crates/daemon`), `crates/*/Cargo.toml`, `crates/*/src/lib.rs` (daemon: `src/main.rs`), `.gitignore` (`target/`), `LICENSE` (MIT, "MoCodesHeavy"), `README.md` (one paragraph: what it is, status "pre-alpha").

- [ ] **Step 1:** Install Rust (owner runs; needs sudo): `sudo dnf install rust cargo rustfmt clippy`. Verify: `cargo --version` prints ≥ 1.80.
- [ ] **Step 2:** `git init -b main` in `/home/mo/Ai/siliconfan`; set local identity from GitHub once `gh auth status` shows logged in (`git config user.name MoCodesHeavy`, `user.email` = the account's `@users.noreply.github.com` address from `gh api user`).
- [ ] **Step 3:** Create workspace files above; `cargo build` → succeeds with three empty crates.
- [ ] **Step 4:** Commit: `git add -A && git commit -m "chore: workspace skeleton and design spec"`.

### Task 1: Core metric model + history

**Files:** Create `crates/core/src/metric.rs`, `crates/core/src/history.rs`; Test: in-module `#[cfg(test)]`.

**Interfaces — Produces:**
- `enum Group { Temperature, Power, Current, Voltage, Clock, Load, Memory, Fan }` and `enum Unit { Celsius, Watt, Ampere, Volt, MHz, Percent, Bytes, Rpm }` — both `Serialize, Deserialize, Clone, Copy, PartialEq, Debug`, serde `rename_all = "snake_case"`.
- `struct MetricInfo { id: String, label: String, group: Group, unit: Unit }` and `struct Sample { id: String, value: f64 }` (serde).
- `History::new(capacity: usize) -> History`; `History::push(&mut self, t: u64, samples: &[Sample])`; `History::series(&self, id: &str, since: u64) -> Vec<(u64, f64)>` (oldest first); `History::latest(&self) -> HashMap<String, f64>`. `t` = Unix seconds.

- [ ] **Step 1: Write failing tests**
```rust
#[test] fn history_drops_oldest_beyond_capacity() {
    let mut h = History::new(3);
    for t in 0..5 { h.push(t, &[Sample { id: "a".into(), value: t as f64 }]); }
    assert_eq!(h.series("a", 0), vec![(2, 2.0), (3, 3.0), (4, 4.0)]);
}
#[test] fn series_respects_since_and_unknown_id() {
    let mut h = History::new(10);
    for t in 0..5 { h.push(t, &[Sample { id: "a".into(), value: 1.0 }]); }
    assert_eq!(h.series("a", 3).len(), 2);
    assert!(h.series("nope", 0).is_empty());
}
#[test] fn latest_returns_last_value_per_metric() { /* push a=1@t0, a=2,b=5@t1 → {a:2, b:5} */ }
#[test] fn unit_serializes_lowercase() { assert_eq!(serde_json::to_string(&Unit::MHz).unwrap(), "\"mhz\""); }
```
(`MHz` carries `#[serde(rename = "mhz")]`; the rest follow `rename_all = "snake_case"`.)
- [ ] **Step 2:** `cargo test -p siliconfan-core` → FAIL (types undefined).
- [ ] **Step 3:** Implement. History: `HashMap<String, VecDeque<(u64, f64)>>`, per-metric cap.
- [ ] **Step 4:** `cargo test -p siliconfan-core` → PASS.
- [ ] **Step 5:** Commit `feat(core): metric model and ring-buffer history`.

### Task 2: Curve engine

**Files:** Create `crates/core/src/curve.rs`.

**Interfaces — Produces:**
- `struct Curve { name: String, input: String, points: Vec<(f64, f64)>, enabled: bool }` (serde). `Curve::eval(&self, x: f64) -> f64` — linear interpolation over points sorted by x; below first point → first RPM; above last → last RPM.
- `enum CurveState { Active(f64), Inactive, Lost }` (serde).
- `struct TargetDecision { rpm: f64, per_curve: Vec<(String, CurveState)> }`.
- `fn target_rpm(curves: &[Curve], latest: &HashMap<String, f64>, ever_seen: &HashSet<String>, apple_rpm: f64, min: f64, max: f64) -> TargetDecision` — rpm = clamp(max(apple_rpm, active curve outputs), min, max); any enabled curve whose input is in `ever_seen` but absent from `latest` → `Lost` and rpm = max; input never in `ever_seen` → `Inactive` (ignored); disabled curves omitted.
- `struct Ramp { down_delay_s: u64, .. }`; `Ramp::new(down_delay_s: u64)`; `Ramp::step(&mut self, now: u64, desired: f64) -> f64` — rises immediately; falls to `desired` only after desired has stayed below the current output for `down_delay_s` continuous seconds.

- [ ] **Step 1: Write failing tests**
```rust
fn cpu() -> Curve { Curve { name: "cpu".into(), input: "cpu.die.max".into(),
    points: vec![(50.,1200.),(60.,2500.),(70.,4000.),(80.,5500.),(88.,7199.)], enabled: true } }
#[test] fn eval_interpolates_and_clamps_ends() {
    let c = cpu();
    assert_eq!(c.eval(40.), 1200.); assert_eq!(c.eval(55.), 1850.); assert_eq!(c.eval(95.), 7199.);
}
#[test] fn eval_sorts_unsorted_points() { let mut c = cpu(); c.points.reverse(); assert_eq!(c.eval(55.), 1850.); }
#[test] fn target_is_max_of_curves_and_apple() {
    let latest = HashMap::from([("cpu.die.max".to_string(), 65.)]);
    let seen = HashSet::from(["cpu.die.max".to_string()]);
    assert_eq!(target_rpm(&[cpu()], &latest, &seen, 1200., 1199., 7199.).rpm, 3250.);
    assert_eq!(target_rpm(&[cpu()], &latest, &seen, 5000., 1199., 7199.).rpm, 5000.);
}
#[test] fn never_seen_input_is_inactive() {
    let d = target_rpm(&[cpu()], &HashMap::new(), &HashSet::new(), 1200., 1199., 7199.);
    assert_eq!(d.rpm, 1200.); assert!(matches!(d.per_curve[0].1, CurveState::Inactive));
}
#[test] fn lost_input_forces_max() {
    let seen = HashSet::from(["cpu.die.max".to_string()]);
    let d = target_rpm(&[cpu()], &HashMap::new(), &seen, 1200., 1199., 7199.);
    assert_eq!(d.rpm, 7199.); assert!(matches!(d.per_curve[0].1, CurveState::Lost));
}
#[test] fn ramp_rises_now_falls_after_delay() {
    let mut r = Ramp::new(10);
    assert_eq!(r.step(0, 4000.), 4000.);
    assert_eq!(r.step(5, 2000.), 4000.);
    assert_eq!(r.step(14, 2000.), 4000.);
    assert_eq!(r.step(15, 2000.), 2000.);
    assert_eq!(r.step(16, 3000.), 3000.); // rise is immediate
}
#[test] fn ramp_delay_resets_if_demand_rises_again() { /* 4000@0, 2000@5, 4500@8, 2000@9 → still 4500 @18, 2000 @19 */ }
```
- [ ] **Step 2:** `cargo test -p siliconfan-core curve` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5:** Commit `feat(core): fan curve engine with hysteresis`.

### Task 3: Config

**Files:** Create `crates/core/src/config.rs`.

**Interfaces — Produces:**
- `enum Mode { Auto, Custom }` (serde snake_case).
- `struct Config { mode: Mode, poll_ms: u64, down_delay_s: u64, history_len: usize, curves: Vec<Curve> }`; `Default` = `Auto`, 1000, 10, 3600, three curves: `cpu` on `cpu.die.max`, `gpu` on `gpu.die.max` (both the spec CPU points), `heatpipe` on `hwmon.macsmc_hwmon.heatpipe-power` (5→1200, 15→3500, 25→6000); all `enabled: true`.
- `fn load(path: &Path) -> (Config, Option<String>)` — returns defaults plus a warning string when the file is missing or unparseable; never errors.
- `fn save(path: &Path, cfg: &Config) -> std::io::Result<()>` — write temp file + rename (atomic).

- [ ] **Step 1: Write failing tests:** `defaults_match_spec` (mode Auto, poll 1000, history 3600, curve inputs/points as above); `missing_file_gives_defaults_with_warning`; `corrupt_file_falls_back_to_auto_defaults` (write `"mode = 'custom'\ncurves = 7"` → returns `Mode::Auto` and `Some(warning)`); `save_then_load_round_trips` (tempfile).
- [ ] **Step 2:** FAIL. **Step 3:** Implement with `toml`. **Step 4:** PASS.
- [ ] **Step 5:** Commit `feat(core): TOML config with safe fallback`.

### Task 4: Derived metrics

**Files:** Create `crates/core/src/derive.rs`.

**Interfaces — Produces:** `fn derive(info: &[MetricInfo], samples: &[Sample]) -> (Vec<MetricInfo>, Vec<Sample>)` adding:
- `cpu.die.max` ("CPU die (hottest)", Temperature, Celsius) = max of Temperature samples whose label starts with `"CPU "`;
- `gpu.die.max` ("GPU die (hottest)") same for `"GPU "`;
- `temp.max` ("Hottest sensor") = max of all Temperature samples.
A derived metric is omitted when it has no source samples (so the curve engine sees it as never-seen / lost correctly).

- [ ] **Step 1: Failing tests:** `cpu_max_from_cpu_labels_only`; `no_cpu_sensors_omits_cpu_die_max`; `temp_max_over_all_temps`.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Commit `feat(core): derived hottest-die metrics`.

### Task 5: Linux hwmon reader

**Files:** Create `crates/backend-linux/src/hwmon.rs`; Test fixtures built in tests with `tempfile::TempDir`.

**Interfaces — Produces:** `fn scan_hwmon(root: &Path) -> Vec<HwSensor>` where `struct HwSensor { chip: String, attr: String, info: MetricInfo, input_path: PathBuf, scale: f64 }`; `fn read_sensor(s: &HwSensor) -> Option<f64>` (returns `None` on any IO/parse error). Id format: `hwmon.<chip>.<slug(label)>` where slug = lowercase, non-alphanumerics → `-`, trimmed (e.g. `hwmon.macsmc_hwmon.heatpipe-power`); no label → slug(attr). Duplicate ids within a chip get `-2`, `-3`… Prefixes handled: `temp` (÷1000, Celsius), `power` (÷1e6, Watt), `curr` (÷1000, Ampere), `in` (÷1000, Volt), `fan` (×1, Rpm; `fan*_input` only — also expose `fan*_target`, `fan*_min`, `fan*_max` as Fan metrics with ids `…-target`, `…-min`, `…-max`).

- [ ] **Step 1: Failing tests** (fixture helper `mk_chip(root, "hwmon7", "macsmc_hwmon", &[("temp1", "NAND Flash Temperature", "47373"), ("power4","Heatpipe Power","4243878"), ("fan1","Fan","1198")])`):
  - `finds_chip_regardless_of_index` (chip lives at `hwmon7`; id `hwmon.macsmc_hwmon.nand-flash-temperature` found).
  - `converts_units` (47373 → 47.373 °C; 4243878 → 4.243878 W; fan 1198 RPM).
  - `unreadable_input_is_skipped` (one `_input` file removed after scan → `read_sensor` = None, others Some).
  - `duplicate_labels_get_suffix` (two tas2764 chips each `temp1` no label → ids `hwmon.tas2764.temp1`, `hwmon.tas2764.temp1-2`).
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Commit `feat(linux): hwmon discovery and reading`.

### Task 6: Linux CPU, memory, battery readers

**Files:** Create `crates/backend-linux/src/{cpufreq.rs,procstat.rs,meminfo.rs,battery.rs}`.

**Interfaces — Produces:**
- `fn read_cpufreq(sys_cpu: &Path) -> Vec<(MetricInfo, Sample)>` — per `cpufreq/policyN`: id `cpu.freq.policyN`, label `"CPU cluster N clock (cpus a-b)"` from `related_cpus`, Clock, MHz (`scaling_cur_freq` ÷1000). Also `cpu.freq.policyN-max` from `cpuinfo_max_freq`.
- `struct CpuLoad`; `CpuLoad::new(policies: Vec<(String, Vec<usize>)>)`; `CpuLoad::update(&mut self, proc_stat: &str) -> Vec<Sample>` — ids `cpu.load.total`, `cpu.load.policyN` (Percent, busy = total − idle − iowait over delta). First call returns empty (no delta yet).
- `fn parse_meminfo(s: &str) -> Vec<Sample>` — `mem.total`, `mem.available`, `mem.used` (= total − available), `swap.used` (= SwapTotal − SwapFree), Bytes (kB ×1024).
- `fn read_battery(ps_root: &Path) -> Vec<(MetricInfo, Sample)>` — from `macsmc-battery/uevent`: `battery.voltage` (V, µV ÷1e6), `battery.current` (A, µA ÷1e6), `battery.power` (W, µW ÷1e6), `battery.temp` (°C, tenths ÷10).
- `fn static_infos() -> Vec<MetricInfo>` for the load/memory ids above with labels "CPU load (all)", "Memory used", etc.

- [ ] **Step 1: Failing tests** with literal fixture text:
  - `cpufreq_reads_clusters` (policy0 cpus `0 1 2 3`, cur 2424000 → 2424 MHz, label contains `cpus 0-3`).
  - `cpu_load_needs_two_samples` and `cpu_load_percent` (two `/proc/stat` snapshots; cpu0 busy delta 50 of 100 → `cpu.load.policy0` 50.0 for a one-cpu policy).
  - `meminfo_used_is_total_minus_available` (MemTotal 7654321 kB, MemAvailable 1000000 kB → used = 6654321×1024).
  - `battery_parses_uevent` (VOLTAGE_NOW=12384000 → 12.384; CURRENT_NOW=2548000 → 2.548; POWER_NOW=31554000 → 31.554; TEMP=356 → 35.6).
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Commit `feat(linux): cpu clock/load, memory and battery metrics`.

### Task 7: `LinuxBackend` + live smoke test

**Files:** Create `crates/core/src/backend.rs`, `crates/backend-linux/src/lib.rs` (assemble), `crates/backend-linux/examples/dump.rs`.

**Interfaces:**
- Produces (core): `trait Backend: Send { fn discover(&mut self) -> Vec<MetricInfo>; fn read(&mut self) -> Vec<Sample>; }`.
- Produces (linux): `LinuxBackend::new(sys: PathBuf, proc_: PathBuf) -> LinuxBackend` (production: `/sys`, `/proc`); implements `Backend` using Tasks 5–6; `discover` rescans everything; `read` re-reads known sensors and skips failures.
- Consumes: Tasks 1, 5, 6.

- [ ] **Step 1: Failing test** `backend_over_fixture_tree` — fixture `sys/class/hwmon/hwmon3` (macsmc_hwmon with 1 temp + fan), `sys/devices/system/cpu/cpufreq/policy0`, `sys/class/power_supply/macsmc-battery/uevent`, `proc/stat`, `proc/meminfo`; assert `discover()` contains the hwmon, cpufreq, battery and memory ids, and `read()` returns a value for each discovered id except `cpu.load.*` on the first read.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5: Live check on this Mac:** `cargo run -p siliconfan-backend-linux --example dump` prints a table; expected rows include `hwmon.macsmc_hwmon.heatpipe-power` (W), `hwmon.macsmc_hwmon.fan` (~1200 RPM), `cpu.freq.policy4` (≤3204 MHz), `mem.total` (~7.3 GiB), battery values. No panics.
- [ ] **Step 6:** Commit `feat(linux): LinuxBackend`.

### Task 8: IPC protocol + daemon

**Files:** Create `crates/core/src/ipc.rs`, `crates/daemon/src/{main.rs,server.rs,auth.rs}`.

**Interfaces — Produces:**
- `enum Request { GetMetrics, GetHistory { id: String, since: u64 }, GetConfig, SetConfig { config: Config }, Subscribe }` — serde `tag = "type"`, snake_case.
- `enum Response { Metrics { t: u64, info: Vec<MetricInfo>, samples: Vec<Sample>, status: Status }, History { id: String, points: Vec<(u64, f64)> }, Config { config: Config }, Ok, Error { message: String } }` — same tagging.
- `enum Status { MonitorOnly { reason: String }, Auto, Controlling }` — this plan always sends `MonitorOnly { reason: "fan control not implemented yet" }`.
- Daemon CLI: `siliconfand [--socket PATH] [--config PATH]`, defaults `/run/siliconfan.sock`, `/etc/siliconfan/config.toml`. Socket mode `0666`.
- `fn may_write(uid: u32) -> bool` in `auth.rs`: true for uid 0 or members of group `wheel` (via `nix::unistd::{User, getgrouplist, Group}`).
- Behavior: one sampling task every `poll_ms` (backend read → `derive` → history push → `tokio::sync::broadcast` with capacity 16). Each client: read lines → respond. `Subscribe` streams every broadcast `Metrics` until disconnect; a lagging subscriber skips missed messages (`RecvError::Lagged` → continue), never blocks the sampler. `SetConfig` from a non-writer → `Error { message: "permission denied" }`; from a writer → save + `Ok`.

- [ ] **Step 1: Failing tests** (`crates/daemon/tests/server.rs`, a fake `Backend` returning a counter, socket in a TempDir, `poll_ms` 50):
  - `request_json_shape` (core): `serde_json::to_string(&Request::GetHistory{id:"a".into(), since:5})` == `{"type":"get_history","id":"a","since":5}`.
  - `get_metrics_returns_monitor_only`.
  - `history_grows_each_tick` (after ~200 ms, `GetHistory` for the fake id has ≥ 3 points).
  - `slow_client_does_not_stall_loop` (client A subscribes and never reads; client B's `GetHistory` still sees new points 500 ms later).
  - `bad_json_gets_error_and_connection_stays_open`.
  - `set_config_denied_for_non_writer` (inject `may_write` as a closure in the server constructor so the test can deny).
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** Commit `feat(daemon): sampling loop and unix-socket JSON server`.

### Task 9: `siliconfanctl` + systemd unit + live run

**Files:** Create `crates/daemon/src/bin/siliconfanctl.rs`, `packaging/linux/siliconfand.service`.

**Interfaces:** Consumes Task 8 protocol. CLI: `siliconfanctl [--socket PATH] metrics` (grouped table: Group, Label, value with unit), `history <id> [--since SECONDS_AGO]`, `config` (prints TOML).

Unit file content (exact):
```ini
[Unit]
Description=SiliconFan sensor and fan service
After=multi-user.target

[Service]
ExecStart=/usr/local/bin/siliconfand
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

- [ ] **Step 1: Failing test** `ctl_formats_units` — `format_value(47.373, Unit::Celsius)` == `"47.4 °C"`; Watt `"4.24 W"`; Bytes `6654321*1024` → `"6.35 GiB"`; Rpm `"1198 RPM"`; MHz `"2424 MHz"`; Percent `"50 %"`.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5: Live run (owner approves sudo):** `cargo build --release`; `sudo install -m755 target/release/siliconfand /usr/local/bin/`; `sudo install -Dm644 packaging/linux/siliconfand.service /etc/systemd/system/`; `sudo systemctl daemon-reload && sudo systemctl start siliconfand`. Then `target/release/siliconfanctl metrics` → table with temps, power, fan, clocks, memory, status line `monitor-only: fan control not implemented yet`. `siliconfanctl history hwmon.macsmc_hwmon.fan --since 30` → ~30 points.
- [ ] **Step 6:** `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace` → clean.
- [ ] **Step 7:** Commit `feat: siliconfanctl CLI and systemd unit`.

---

## Outcome (2026-12-02)

Done on branch `plan1-foundation`: 58 tests, clippy clean, live-checked on j493 (40 metrics + derived). systemd install not yet run (needs the owner's sudo from a terminal outside Claude).

### Carry-forward for later plans

- **Plan 3:** rescan sensors immediately after reloading `macsmc_hwmon` (periodic rescan is 10 s); add unit hardening (`ProtectSystem`, `RuntimeDirectory`, `LimitNOFILE`); switch the sampler to `tokio::time::interval` + `MissedTickBehavior::Delay`; move blocking IO to `spawn_blocking`; decide whether defaults gain a CPU-load fallback curve (spec mentions it, defaults don't have it).
- **Plan 4:** device-tree sensor labels must start with exactly `"CPU "` / `"GPU "` — `derive.rs` matches on that prefix to build `cpu.die.max` / `gpu.die.max`.
- **Deferred minors from the final review:** duplicate-name chip suffixes follow probe order (tas2764 ids may swap); `history_len` applied only at startup; no upper bounds on `poll_ms`/`down_delay_s`; concurrent `SetConfig` share one `.tmp` and no fsync; CPU load can exceed 100 % if iowait goes backwards; cpufreq/battery infos fixed at discover time; start replaces a running instance's socket; half-closed subscriber gets no data; `siliconfanctl` panics on broken pipe; test gaps for intermittent sample drops and mid-stream disconnects.
