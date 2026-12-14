# SiliconFan Plan 3 — Linux Fan Control

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `siliconfand` drives the MacBook's fan from the curves in Custom mode — ramping earlier than Apple, never below Apple's own choice — and always hands control back to Apple when it stops, crashes, hangs or is uninstalled.

**Architecture:** A pure `Controller` state machine in `core` decides each tick between "leave Apple in charge", "take over at N RPM" and "hand back". A `FanDevice` trait abstracts the hardware; the Linux implementation writes `fan1_target` on `macsmc_hwmon`. The daemon runs the controller in its sample loop, reports status, restores Apple's control on every exit path, and pings the systemd watchdog. Owner-run steps (sudo) happen in Konsole, never in Claude's shells.

**Tech Stack:** Rust (existing workspace), tokio, systemd (`Type=notify`, watchdog, `ExecStopPost`).

**Spec:** `docs/superpowers/specs/2026-12-02-siliconfan-design.md` · Builds on Plan 1 (`docs/superpowers/plans/2026-12-02-plan1-foundation-linux-monitor.md`, see its "Carry-forward").

## Driver facts (from `AsahiLinux/linux` `drivers/hwmon/macsmc-hwmon.c`, read 2026-12-02)

- `fan_control` is `module_param_unsafe` (taints the kernel when set). Attribute permissions are decided at probe, so it must be set **before the driver loads**: `options macsmc_hwmon fan_control=1` in `/etc/modprobe.d/` + reboot.
- With it on, **only `fan1_target` becomes writable (0644)**; `fan1_min/max/input` stay read-only. No `pwm*` attributes.
- Writing `v` with `min ≤ v ≤ max` → SMC mode key set to manual, target set to `v`. Writing **`0` → back to automatic (Apple)**. Anything else → `EINVAL`. The driver clamps nothing.
- Reading `fan1_target` returns the SMC's target key: **Apple's own target while in auto**, our value while manual. Apple's auto target is not readable while we are in manual.
- **The driver has no remove/shutdown hook: unloading it or our service dying leaves the fan in manual.** Restoring auto is entirely our job.
- A missing SMC key only skips that sensor (or that whole fan, for fan keys); the device still probes. (Answers the Plan 4 spike question.)

## Global Constraints

- Fan target is **never below Apple's own choice** in Custom mode (spec anti-goal).
- Every exit path ends with `0` written to `fan1_target`: normal stop, SIGTERM/SIGINT, panic, crash/SIGKILL (via systemd `ExecStopPost`), watchdog timeout, uninstall. Startup also writes `0` first.
- Starts in **Auto** after install; the owner enables Custom.
- Never write a value outside `[fan1_min, fan1_max]`; if limits are unreadable or invalid, stay in / return to Auto.
- Find the chip by `name` = `macsmc_hwmon` and the fan by having a writable `fan*_target`; never by hwmon index. Rescan immediately after any fan write error.
- Root steps are run by the owner in **Konsole** (Claude's shells have `no_new_privs`; sudo fails there).

## Review Focus

1. **Service killed with SIGKILL or crashes mid-manual** → fan must return to Apple within seconds (systemd `ExecStopPost`). (Task 6 live step; Task 4 test `restore_auto_cli_writes_zero`.)
2. **Service hangs (sampler stuck)** → watchdog kills it → `ExecStopPost` restores Apple. (Task 5 `WatchdogSec`; Task 4 test `watchdog_ping_only_after_successful_tick`.)
3. **Apple wants more than our curves** (e.g. battery heat our curves don't watch) → we never hold the fan below Apple: stay in auto, or hand back. (Task 2 tests `stays_auto_when_apple_wants_more`, `hands_back_when_demand_drops_to_takeover_rpm`.)
4. **Driver reloaded / hwmon renumbered while controlling** → write fails → rescan, return to auto, no write to a wrong device. (Task 3 test `write_error_reports_and_rescans`; Task 4 test `fan_write_error_returns_to_auto`.)
5. **`fan_control` not enabled** → service runs monitor-only with a clear reason, never crashes. (Task 3 test `read_only_target_means_no_fan_device`; Task 4 test `status_monitor_only_without_fan`.)

---

### Task 1: Spike — enable fan control (owner in Konsole)

**Files:** Create `packaging/linux/siliconfan-modprobe.conf` (content: `options macsmc_hwmon fan_control=1`), `docs/spike-linux-fan.md` (record results).

- [ ] **Step 1 (owner, Konsole):** `sudo install -m644 /home/mo/Ai/siliconfan/packaging/linux/siliconfan-modprobe.conf /etc/modprobe.d/siliconfan.conf`, then reboot.
- [ ] **Step 2 (Claude):** verify `cat /sys/module/macsmc_hwmon/parameters/fan_control` = `Y` and `fan1_target` mode is `-rw-r--r--`. Expected: both true. If not → record and stop the plan (monitor-only stays).
- [ ] **Step 3 (owner, Konsole):** `H=$(grep -l macsmc_hwmon /sys/class/hwmon/*/name | xargs dirname); echo 3000 | sudo tee $H/fan1_target; sleep 8; cat $H/fan1_input; echo 0 | sudo tee $H/fan1_target; sleep 10; cat $H/fan1_target $H/fan1_input`. Expected: input ~3000 after the first write; after `0`, target back to Apple's value (~1200) and input falling.
- [ ] **Step 4 (owner, Konsole):** `echo 99999 | sudo tee $H/fan1_target` → expected `Invalid argument`.
- [ ] **Step 5:** write results to `docs/spike-linux-fan.md`; commit `docs: linux fan-control spike results`.

### Task 2: Controller state machine (core)

**Files:** Create `crates/core/src/control.rs`.

**Interfaces — Produces:**
- `enum FanMode { Apple, Manual { rpm: f64, apple_at_takeover: f64 } }` (serde).
- `enum Action { None, SetManual(f64), ReturnToApple }`.
- `struct Controller { mode: FanMode, ramp: Ramp, .. }`; `Controller::new(down_delay_s: u64)`.
- `Controller::step(&mut self, now: u64, cfg: &Config, latest: &HashMap<String, f64>, ever_seen: &HashSet<String>, fan: FanReading) -> (Action, TargetDecision)` where `struct FanReading { target: f64, min: f64, max: f64 }` (`target` = current `fan1_target`: Apple's target while `mode == Apple`).
- Rules: `cfg.mode == Auto` → `ReturnToApple` if Manual else `None`. Invalid limits (non-finite or min > max) → same as Auto. Custom & Apple: compute `desired = target_rpm(curves, latest, ever_seen, fan.target, min, max).rpm`; if `desired > fan.target + TAKEOVER_MARGIN_RPM` (= **200**) → `SetManual(desired)`, mode Manual with `apple_at_takeover = fan.target`. Custom & Manual: `desired = target_rpm(.., apple_at_takeover, ..)`; `out = ramp.step(now, desired)`; if `out <= apple_at_takeover` → `ReturnToApple`, mode Apple; else if `out` differs from `rpm` by ≥ **50** RPM → `SetManual(out)`; else `None`. Any `Lost` curve → `SetManual(max)` immediately (bypass ramp).
- `Controller::forget_manual(&mut self)` — called after a write error: mode becomes Apple.

- [ ] **Step 1: Failing tests** (helper `cfg_custom()` = default config with `mode: Custom`; heatpipe curve input `hwmon.macsmc_hwmon.heatpipe-power`; `fan(t) = FanReading { target: t, min: 1199., max: 7199. }`):
  - `auto_mode_never_writes` — Auto config, any input → `Action::None` while Apple.
  - `auto_mode_returns_to_apple_from_manual`.
  - `takes_over_when_curve_exceeds_apple` — heatpipe 20 W, Apple 1200 → `SetManual(4750.)`.
  - `stays_auto_when_apple_wants_more` — heatpipe 20 W (curve 4750), Apple target 5000 → `None`.
  - `small_excess_does_not_take_over` — curve 1350 vs Apple 1200 → `None`.
  - `hands_back_when_demand_drops_to_takeover_rpm` — take over at t=0; heatpipe 3 W from t=1; still Manual at t=10 (ramp delay 10); `ReturnToApple` at t=11.
  - `ramps_up_immediately_while_manual` — 20 W → 25 W gives `SetManual(6000.)` next tick.
  - `lost_input_goes_max_immediately`.
  - `invalid_limits_return_to_apple` — Manual then `fan(min 1199, max 0)` → `ReturnToApple`.
  - `tiny_changes_do_not_rewrite` — Manual 4750 then desired 4770 → `None`.
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** PASS.
- [ ] **Step 5:** commit `feat(core): fan controller state machine`.

### Task 3: Linux fan device

**Files:** Create `crates/core/src/fan.rs` (trait), `crates/backend-linux/src/fan.rs`.

**Interfaces — Produces:**
- core: `trait FanDevice: Send { fn read(&mut self) -> std::io::Result<FanReading>; fn set_manual(&mut self, rpm: f64) -> std::io::Result<()>; fn set_apple(&mut self) -> std::io::Result<()>; }`.
- linux: `fn find_fan(hwmon_root: &Path) -> Result<LinuxFan, String>` — chip `name` == `macsmc_hwmon`, first `fan*_target` whose permission bits include owner-write (`mode & 0o200`); `Err` reasons: `"macsmc_hwmon not found"`, `"fan control is off (fan1_target is read-only; enable fan_control)"`. `LinuxFan` implements `FanDevice`: `read` parses `fanN_target/min/max`; `set_manual` writes `rpm.round()` as integer text; `set_apple` writes `0`.
- `fn restore_apple(hwmon_root: &Path) -> Result<(), String>` — find + `set_apple`; used by `--restore-auto`.

- [ ] **Step 1: Failing tests** (fixture chip like Plan 1's, with `fan1_target` mode 0644 or 0444 via `set_permissions`):
  - `finds_writable_fan_by_name` (chip at `hwmon9`).
  - `read_only_target_means_no_fan_device` → `Err` containing `"fan control is off"`.
  - `set_manual_writes_integer_rpm` (4750.4 → file `"4750"`), `set_apple_writes_zero`.
  - `read_parses_target_min_max`.
  - `write_error_reports_and_rescans` — remove the chip dir after `find_fan` → `set_manual` returns `Err`; `find_fan` again → `Err("macsmc_hwmon not found")`.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** commit `feat(linux): macsmc fan device`.

### Task 4: Daemon integration

**Files:** Modify `crates/daemon/src/server.rs`, `crates/daemon/src/main.rs`, `crates/core/src/ipc.rs`; Create `crates/daemon/src/notify.rs`; Modify `crates/core/src/config.rs` (default curves).

**Interfaces:**
- `Daemon::start_with(backend, fan: Option<Box<dyn FanDevice>>, fan_unavailable_reason: Option<String>, socket, config, may_write, limits)` (fan `None` → monitor-only with the reason). Keep `Daemon::start` for tests without a fan.
- Status: `MonitorOnly { reason }` (no fan), `Auto` (Apple in charge, mode Auto or Custom-not-taken-over), `Controlling` (Manual). Add to `Response::Metrics` a field `fan: Option<FanStatus>` where `FanStatus { mode: FanMode, decision: TargetDecision }` (serde default for old clients).
- Each tick (after sampling): `fan.read()` → `controller.step(...)` → execute action. On any fan IO error: log, `set_apple()` best-effort, `controller.forget_manual()`, mark fan for re-find next tick via a `refind: Box<dyn FnMut() -> Result<Box<dyn FanDevice>, String>>` passed by main.
- Startup: `set_apple()` before the first tick. Shutdown (`Drop`/signal/`wait()` failure): `set_apple()`.
- `ever_seen`: set of ids seen in any sample since start (kept in State).
- `notify.rs`: `fn sd_notify(msg: &str)` — if `$NOTIFY_SOCKET` set, send datagram (`std::os::unix::net::UnixDatagram`, abstract `@` prefix supported). `READY=1` after start; `WATCHDOG=1` after each successful tick.
- main: `siliconfand --restore-auto` → `restore_apple("/sys/class/hwmon")`, exit 0 (also 0 if no writable fan: nothing to restore), print result.
- Config defaults gain a 4th curve `cpu-load` on `cpu.load.total`: 50 %→1200, 100 %→3000 (spec's no-die-temp fallback). Plan 1's `defaults_match_spec` test updated accordingly.

- [ ] **Step 1: Failing tests** (`crates/daemon/tests/control.rs`, fake `FanDevice` recording writes in an `Arc<Mutex<Vec<String>>>`, fake backend whose heatpipe value the test sets):
  - `startup_writes_apple_first`.
  - `custom_mode_takes_over_and_reports_controlling` — SetConfig Custom, heatpipe 20 → writes `manual 4750`, status `Controlling`.
  - `auto_mode_returns_to_apple` — then SetConfig Auto → write `apple`, status `Auto`.
  - `drop_returns_to_apple`.
  - `fan_write_error_returns_to_apple` — fake errors on `set_manual` → next writes include `apple`, refind called.
  - `status_monitor_only_without_fan` — fan `None` with reason → status `MonitorOnly { reason }`.
  - `watchdog_ping_only_after_successful_tick` — unit test on a `Ticker` helper that records notify messages (inject notify fn).
  - core: `defaults_match_spec` updated for the `cpu-load` curve; `metrics_fan_field_defaults_when_missing` (deserialize old JSON without `fan`).
  - linux: `restore_auto_cli_writes_zero` — `restore_apple(fixture)` writes `0`.
- [ ] **Steps 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace` → clean. Commit `feat(daemon): fan control with fail-safe`.

### Task 5: CLI mode switch, systemd unit, install scripts

**Files:** Modify `crates/daemon/src/bin/siliconfanctl.rs`, `packaging/linux/siliconfand.service`; Create `packaging/linux/install.sh`, `packaging/linux/uninstall.sh`.

- `siliconfanctl mode auto|custom` → GetConfig, set `mode`, SetConfig; prints new status. `siliconfanctl status` → status line + fan mode + per-curve states. Broken pipe on stdout exits quietly (fixes Plan 1 minor).
- Unit (exact):
```ini
[Unit]
Description=SiliconFan sensor and fan service

[Service]
Type=notify
ExecStartPre=/usr/local/bin/siliconfand --restore-auto
ExecStart=/usr/local/bin/siliconfand
ExecStopPost=/usr/local/bin/siliconfand --restore-auto
Restart=always
RestartSec=2
WatchdogSec=10
RuntimeDirectory=siliconfan
ProtectSystem=strict
ReadWritePaths=/sys/class/hwmon /sys/devices /etc/siliconfan /run/siliconfan
ProtectHome=yes
PrivateTmp=yes
NoNewPrivileges=yes
LimitNOFILE=4096

[Install]
WantedBy=multi-user.target
```
  Socket default moves to `/run/siliconfan/siliconfan.sock` (RuntimeDirectory); update both binaries' defaults.
- `install.sh` (run with sudo): builds nothing — expects `target/release`; installs binaries to `/usr/local/bin`, unit, modprobe conf, creates `/etc/siliconfan`; `systemctl daemon-reload && systemctl enable --now siliconfand`; prints "reboot once to enable fan control" if `fan_control` is `N`.
- `uninstall.sh`: `systemctl disable --now siliconfand`; `siliconfand --restore-auto`; remove binaries, unit, modprobe conf, `/etc/siliconfan` (ask first with `read -p`); daemon-reload.

- [ ] **Step 1: Failing test** `ctl_status_formats_curves` (format fn in daemon lib: given `FanStatus` → lines like `cpu: inactive`, `heatpipe: 4750 RPM`, `mode: controlling (Apple was 1200 RPM)`).
- [ ] **Steps 2–4:** FAIL → implement → PASS. `systemd-analyze verify packaging/linux/siliconfand.service` → no errors (warnings about missing binary path OK).
- [ ] **Step 5:** `bash -n` both scripts. Commit `feat: mode switch, hardened systemd unit, install scripts`.

### Task 6: Live test (owner in Konsole + Claude reads)

- [ ] **Step 1 (owner):** `cd /home/mo/Ai/siliconfan && cargo build --release && sudo packaging/linux/install.sh`. Claude: `siliconfanctl status` → `Auto`.
- [ ] **Step 2 (owner):** `siliconfanctl mode custom`. Claude runs 8-core load for 30 s and samples every 5 s. Expected: status `Controlling` within 2 s; `fan1_target` ≈ heatpipe curve value (~4750 at 20 W); `fan1_input` climbing toward it.
- [ ] **Step 3:** after load stops — expected: target holds ~10 s (ramp delay), then status `Auto` and `fan1_target` back to Apple's value.
- [ ] **Step 4 (owner):** during load in Custom: `sudo systemctl kill -s KILL siliconfand`. Expected within 5 s: `fan1_target` = Apple's value (ExecStopPost), service restarted, status `Controlling` again shortly after.
- [ ] **Step 5 (owner):** `siliconfanctl mode auto`; `sudo systemctl stop siliconfand` → `fan1_target` Apple's value. `sudo systemctl start siliconfand`.
- [ ] **Step 6:** record results in `docs/spike-linux-fan.md`; commit `test: plan 3 live results`.

---

## Outcome (2026-12-02)

Live on j493: `fan_control` needed an initramfs rebuild (driver loads from initramfs) — install.sh now runs `dracut -f`. Custom mode under 8-core load: take-over in ~3 s, ~4,400–4,870 RPM (Apple held ~1,200). Two live bugs fixed: Apple's idle target is 0 (fan off) → baseline = max(target, min); idle flapping → 3-tick sustained take-over, heatpipe curve from 8 W. `kill -9` → ExecStopPost restores Apple the same second, restart in 2 s (kill-while-manual not caught live; same write-0 path proven by live hand-backs). Final review: no criticals; fixed periodic Apple probe (60 s) and `poll_ms` bounds (100–5000). 92 tests.

### Deferred minors (from final review)
- Single failed sensor read → Lost → max fan at once (require 2–3 consecutive misses).
- Shutdown race outside systemd can leave manual at max (clear the device in `restore()`).
- Ramp uses wall-clock seconds (switch to monotonic).
- `ReadWritePaths=/etc/siliconfan` fails the unit if the dir is missing (use `-` prefix / `ConfigurationDirectory=`).
- install.sh rebuilds only the running kernel's initramfs; uninstall.sh ignores dracut failure; install stops before enabling the service if dracut fails.
- hwmon `name` not re-checked before each write; watchdog test doesn't prove pings stop on a hang; 3-tick sustain is tick-based.
- Not yet tested: suspend/resume while in manual.
