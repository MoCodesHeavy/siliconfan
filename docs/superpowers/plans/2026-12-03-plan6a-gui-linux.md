# Plan 6a: SiliconFan GUI on Linux (daemon additions + Tauri app) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the Power Gadget–style Liquid Glass app (layout A) on Asahi Linux, together with the daemon additions it needs:
- metric roles, per-core load and cluster names;
- system info and chip facts;
- fan controller settings in config, plus the richer fan status;
- support for 0, 1 or 2 fans;
- a `fan.controlling` history series.

**Architecture:**
- **Daemon side** (`crates/core`, `crates/backend-linux`, `crates/daemon`): grows the data the app needs, keeping the newline-JSON socket protocol backward compatible.
- **`crates/client`** (new, pure Rust, no GUI deps) holds the socket client, the CSV recorder and the renderer-CPU probe, so they are testable without WebKit.
- **App** (`app/`): Tauri 2. The Rust shell is `app/src-tauri`. The Svelte 5 + TypeScript UI draws charts with uPlot, and has a mock data source so the UI also runs in a plain browser for development.

**Tech Stack:** Rust 1.100, tokio, serde; Tauri 2; Svelte 5 (runes) + TypeScript + Vite; uPlot; Vitest; Node 24 (Fedora).

**Spec:** `docs/superpowers/specs/2026-12-03-siliconfan-gui-design.md` (approved 2026-12-03). It extends `docs/superpowers/specs/2026-12-02-siliconfan-design.md`.

## Global Constraints

### Protocol and data

- The socket protocol stays backward compatible. New fields carry `#[serde(default)]`. Existing metric ids (`cpu.freq.policyN`, `cpu.load.policyN`, `hwmon.<chip>.<slug>`, `mem.*`, `battery.*`, `cpu.die.max`, `gpu.die.max`, `temp.max`) do not change. Saved configs need no migration.
- The app never needs root. It talks only to `/run/siliconfan/siliconfan.sock`.
- The UI binds to **roles**, never to raw ids, except in the Sensors sheet. Roles may repeat (two P clusters, two fans), and the UI orders repeats by id.
- **No fake data in the real app.** A row with no source is shown dimmed, with a reason. The mock source is used only when not running inside Tauri.
- **Detection is built in.** Nothing is chosen by model. Cluster count, fan count (0–2), GPU, ANE and memory rows come from what is found.

### Fan safety

- Fan safety is unchanged:
  - never below Apple;
  - a lost sensor means max;
  - Apple is restored on any exit.
- These rules are not editable.
- Controller settings ranges (validated in `Config::validate`):

  | Field | Default | Range |
  |---|---|---|
  | `poll_ms` | 1000 | 100–5000 |
  | `down_delay_s` | 10 | 0–120 |
  | `takeover_margin_rpm` | 200 | 50–1000 |
  | `takeover_ticks` | 3 | 1–10 |
  | `probe_interval_s` | 60 | 15–300 |
  | `rewrite_threshold_rpm` | 50 | 10–500 |

### Look and performance

- **Budget:** the app uses ≤ 3 % of one core on average while visible, and about 0 % when hidden (charts stop drawing; buffers still fill).
- **Contrast:** text sits on panels at least 60 % opaque (light mode) or 45 % (dark mode), and must meet WCAG AA.
- **Window:** default 1280×820, minimum 1100×700. Because the minimum width is 1100, the spec's "collapse below 1100 px" never triggers; the collapse is not built in 6a.
- **macOS:** the Liquid Glass window, menu-bar item and macOS build belong to Plan 5. 6a builds and tests Linux only, but keeps the UI free of Linux-only assumptions.

### Behaviour and files

- **Time windows:** 1 m / 5 m / 30 m / 1 h, default 5 m. History is 3600 points per metric.
- **CSV:**
  - Default folder `~/Documents/SiliconFan/`.
  - Header: `time` followed by every metric id with its unit in brackets, e.g. `cpu.freq.policy4 [mhz]`.
  - One row per tick.
- **Closing the window:**
  - Closing quits the app.
  - If a recording is running, it first asks "Stop recording and quit?".

### Build and dependencies

- npm with a committed `package-lock.json` is an accepted dependency source.
- Git identity is MoCodesHeavy. Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Claude's shells cannot sudo. Anything needing root goes through a script the owner starts from a desktop launcher.

## Review Focus

These are the five input classes most likely to bite a user. Each has a test in the task that owns the code.

1. **Daemon not running or restarted mid-session.** The app shows "siliconfand isn't running" and reconnects every 2 s without losing its buffers. Tests: Task 7 `reconnects_after_server_restart`, Task 9 `status_pill_shows_service_down`.
2. **Old config file without the new controller fields.** It loads with the defaults; nothing resets the owner's curves. Test: Task 5 `old_config_without_tunables_keeps_curves`.
3. **User not in `wheel`.** The mode switch and curve edits are disabled with "Needs an administrator account", and they never fail silently. Tests: Task 4 `can_write_reports_peer_permission`, Task 10 `controls_disabled_without_write`.
4. **A curve whose input metric doesn't exist** (typo, sensor from a future module). It is saved and shown as "sensor missing", and never drives the fan. Tests: Task 5 `unknown_input_never_takes_over`, Task 10 `missing_input_badge`.
5. **A machine with zero fans or unknown chip ids.** The fan strip shows "No fan on this Mac"; the chip card shows only what was read. Tests: Task 6 `zero_fans_is_monitor_only_with_reason`, Task 4 `unknown_soc_has_no_facts`, Task 9 `fan_strip_no_fan`.

---

## File Structure

```
crates/core/src/
  metric.rs        + MetricInfo.role, MetricInfo::new
  roles.rs         NEW  role rules from ids/labels (SMC labels, fans, mem, battery)
  chips.rs         NEW  chip-fact + board-fact + MIDR tables
  sysinfo.rs       NEW  SystemInfo, Cluster, CoreType, GpuInfo, AneInfo, MemoryInfo
  config.rs        + controller tunables, ranges, curve-name checks
  control.rs       uses Config tunables; ControllerView
  curve.rs         + Ramp::hold_remaining, TargetDecision::winner, scale_curves
  ipc.rs           + GetSystemInfo/CanWrite requests; fans: Vec<FanStatus>; richer FanStatus
  backend.rs       + Backend::system_info (default impl)
crates/backend-linux/src/
  topology.rs      NEW  clusters from cpufreq + MIDR, per-core cpu list
  sysinfo.rs       NEW  Linux SystemInfo (DT compatible, GPU compat + OPP max, meminfo)
  procstat.rs      + per-core load
  fan.rs           find_fans (0..N)
crates/daemon/src/
  server.rs        multi-fan FanCtl, fan.controlling, new requests
  bin/siliconfanctl.rs  prints per-fan status, sysinfo
crates/client/      NEW crate siliconfan-client
  src/lib.rs, conn.rs (socket client + reconnect), recorder.rs (CSV), procstat.rs (renderer CPU)
app/                NEW  Tauri app
  package.json, package-lock.json, vite.config.ts, svelte.config.js, tsconfig.json, index.html
  src/main.ts, App.svelte
  src/lib/ipc.ts (types + Tauri/mock source), mock.ts, store.svelte.ts, roles.ts, format.ts, why.ts, marks.ts, curve-edit.ts
  src/lib/charts/LiveChart.svelte, sync.ts, glow.ts
  src/components/Sidebar.svelte, ChipCard.svelte, ClusterBlock.svelte, Toolbar.svelte, ChartPanel.svelte,
                 FanStrip.svelte, Tooltip.svelte, Toast.svelte
  src/sheets/FansSheet.svelte, CurveEditor.svelte, ControllerSettings.svelte, SensorsSheet.svelte, SettingsSheet.svelte
  src/styles/theme.css, glass.css
  src/**/*.test.ts (Vitest)
  src-tauri/Cargo.toml, tauri.conf.json, build.rs, icons/, src/main.rs, commands.rs
packaging/linux/
  dev-setup.sh NEW, install.sh / uninstall.sh (+ app), siliconfan.desktop NEW
~/Desktop/SiliconFan dev setup.desktop NEW (owner's launcher)
```

---

### Task 1: One-click dev setup (build dependencies + daemon reinstall)

This task comes first so the owner can click the launcher while Tasks 2–7 (which need nothing new) run.

**Files:**
- Create: `packaging/linux/dev-setup.sh`
- Create: `/home/mo/Desktop/SiliconFan dev setup.desktop`

**Interfaces:**
- Produces: these are installed system-wide:
  - `node`, `npm`;
  - `webkit2gtk4.1-devel`, `openssl-devel`, `librsvg2-devel`, `libappindicator-gtk3-devel`;
  - an up-to-date `/usr/local/bin/siliconfand`.

- [ ] **Step 1: Write `dev-setup.sh`.** It runs under `konsole -e` and asks for the password via sudo once. In order:
  1. `sudo dnf install -y /usr/bin/node /usr/bin/npm webkit2gtk4.1-devel openssl-devel librsvg2-devel libappindicator-gtk3-devel`;
  2. `cargo build --release -p siliconfan-daemon` as the user;
  3. run `packaging/linux/install.sh`, answering "n" to the reboot question;
  4. print `node --version`, `pkg-config --modversion webkit2gtk-4.1` and `systemctl is-active siliconfand`;
  5. finish with `read -r -p "Press Enter to close." _`.

  On any failure it prints the failing step and waits for Enter.
- [ ] **Step 2: Check the script parses.** Run `bash -n packaging/linux/dev-setup.sh`. Expected: no output, exit 0.
- [ ] **Step 3: Write the launcher.** Model it on `~/Desktop/Install SiliconFan.desktop`: `Name=SiliconFan dev setup`, `Exec=konsole -e /home/mo/Ai/siliconfan/packaging/linux/dev-setup.sh`, `Icon=run-build-install`. Then run `chmod +x` on the script.
- [ ] **Step 4: Commit** (the script only; the desktop file lives outside the repo).
  ```bash
  git add packaging/linux/dev-setup.sh && git commit -m "build: one-click dev setup (tauri deps, node, daemon reinstall)"
  ```
- [ ] **Step 5: Ask the owner to double-click "SiliconFan dev setup".** Continue with Task 2 without waiting. Before Task 8, check: `node --version && pkg-config --exists webkit2gtk-4.1 && echo ok`.

---

### Task 2: Metric roles

**Files:**
- Modify: `crates/core/src/metric.rs`
- Modify: every `MetricInfo { … }` literal: `crates/core/src/derive.rs`, `crates/backend-linux/src/{hwmon,cpufreq,battery,meminfo,procstat}.rs`, `crates/daemon/tests/{server,control}.rs`
- Create: `crates/core/src/roles.rs`; add `pub mod roles;` to `crates/core/src/lib.rs`
- Modify: `crates/daemon/src/server.rs`, so `State::info()` runs `roles::assign`

**Interfaces:**
- Produces:
  - In `metric.rs`: `pub role: Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`, and `MetricInfo::new(id: impl Into<String>, label: impl Into<String>, group: Group, unit: Unit) -> MetricInfo` (role `None`).
  - In `roles.rs`: `pub fn assign(info: &mut [MetricInfo])`, which sets `role` where it is `None` and a rule matches. It never overwrites a role a backend already set.
- Rules: label matching is case-insensitive and exact. "Id ends …" refers to the hwmon id.

  | Match | Role |
  |---|---|
  | Label "Total System Power" | `power.system` |
  | Label "Heatpipe Power" | `power.heatpipe` |
  | Label "AC Input Power" | `power.ac_in` |
  | Label "AC Input Current" | `current.ac_in` |
  | Label "CPU Power" / "GPU Power" / "ANE Power" / "DRAM Power" | `power.cpu` / `power.gpu` / `power.ane` / `power.dram` |
  | Group Fan, unit Rpm, id not ending `-target` / `-min` / `-max` | `fan.actual` |
  | Group Fan, id ending `-target` | `fan.target` |
  | Ids `mem.used`, `mem.total` | Same as id |
  | `battery.power` | `power.battery` |
  | Ids `cpu.die.max`, `gpu.die.max`, `temp.max`, `fan.controlling` | Same as id |

- [ ] **Step 1: Write failing tests in `roles.rs`:**
  - `smc_labels_get_power_roles`: labels "Total System Power", "Heatpipe Power" and "AC Input Current" give `power.system`, `power.heatpipe` and `current.ac_in`.
  - `fan_input_and_target_roles`: `hwmon.macsmc_hwmon.fan` (Fan/Rpm) gives `fan.actual`; `…fan-target` gives `fan.target`; `…fan-min` gives `None`.
  - `backend_role_is_kept`: a metric with `role: Some("clock.cluster.p")` and label "Heatpipe Power" keeps `clock.cluster.p`.
  - `unknown_stays_none`: label "NAND Flash Temperature" gives `None`.

  In `metric.rs`:
  - `role_omitted_when_none`: serialising `MetricInfo::new(...)` contains no `"role"`.
  - `old_json_without_role_parses`: an existing JSON shape (no `role`) deserialises with `role == None`.
- [ ] **Step 2: Run it.** Run `cargo test -p siliconfan-core roles metric`. Expected: compile failure, because `role` and `assign` don't exist yet.
- [ ] **Step 3: Implement.**
  - Add the field and `MetricInfo::new`.
  - Replace every struct literal with `MetricInfo::new(...)`. Only `derive.rs` sets `role: Some(id)` after `new`.
  - Implement `assign`.
  - In `server.rs`, call `roles::assign(&mut info)` at the end of `State::info()`.
- [ ] **Step 4: Run all tests.** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: all pass, with 0 warnings.
- [ ] **Step 5: Commit** with message `feat(core): metric roles`.

---

### Task 3: Cluster topology, core names and per-core load

**Files:**
- Create: `crates/backend-linux/src/topology.rs`
- Modify: `crates/backend-linux/src/{procstat.rs,cpufreq.rs,lib.rs}`
- Create: `crates/core/src/chips.rs`, with the MIDR part only here (chip facts come in Task 4); `crates/core/src/sysinfo.rs`, with `CoreType` only here
- Test: in-module tests using `tempfile` fixture trees

**Interfaces:**
- Produces in core:
  - `sysinfo::CoreType { Efficiency, Performance }` (serde snake_case);
  - `chips::core_name(implementer: u32, part: u32) -> Option<(&'static str, CoreType)>`. With implementer `0x61`:

    | Part | Core | Type |
    |---|---|---|
    | `0x022` | Icestorm | Efficiency |
    | `0x023` | Firestorm | Performance |
    | `0x024` | Icestorm | Efficiency |
    | `0x025` | Firestorm | Performance |
    | `0x028` | Icestorm | Efficiency |
    | `0x029` | Firestorm | Performance |
    | `0x032` | Blizzard | Efficiency |
    | `0x033` | Avalanche | Performance |
    | `0x034` | Blizzard | Efficiency |
    | `0x035` | Avalanche | Performance |
    | `0x038` | Blizzard | Efficiency |
    | `0x039` | Avalanche | Performance |

    These are the parts named in the Linux kernel's `arch/arm64/include/asm/cputype.h` (`APPLE_M1_*` / `APPLE_M2_*`); cite it in a comment. M3/M4 parts are added only once they appear there or in Asahi docs. Anything else gives `None`.
- Produces in backend-linux:
  - `topology::Cluster { policy: String, cpus: Vec<usize>, name: Option<String>, core_type: CoreType, max_mhz: f64 }`;
  - `topology::clusters(sys_cpu: &Path) -> Vec<Cluster>`. MIDR comes from `cpu<N>/regs/identification/midr_el1` (hex; part = bits 4..15, implementer = bits 24..31) of the first cpu in the policy.
    - **`core_type` fallback** when the part is unknown: the cluster(s) with the lowest `cpuinfo_max_freq` are Efficiency, the others Performance. A single cluster counts as Performance.
  - Roles set by the backend on its metrics:

    | Metric | Role |
    |---|---|
    | `cpu.freq.<policy>` | `clock.cluster.e` / `clock.cluster.p` |
    | `cpu.load.<policy>` | `load.cluster.e` / `load.cluster.p` |
    | New `cpu.load.core<N>` | `load.core.<N>` |

  - `CpuLoad::update` also returns `cpu.load.core<N>` for every cpu in any policy; `load_infos` adds them, labelled "CPU <N> load".
  - Cluster labels become "<name> ×<count>" when the name is known (e.g. "Avalanche ×4 clock"), otherwise the existing label.

- [ ] **Step 1: Write failing tests:**
  - `chips::tests::m2_parts`: `core_name(0x61, 0x032) == Some(("Blizzard", Efficiency))`, `(0x61, 0x033)` gives Avalanche/Performance, and `(0x61, 0x999) == None`.
  - `topology::tests::j493_fixture`: a fixture with `policy0` cpus 0–3 (max 2424000, midr `0x00000000611f0320`) and `policy4` cpus 4–7 (max 3204000, midr `0x00000000611f0330`) gives two clusters, Blizzard/Efficiency 2424.0 and Avalanche/Performance 3204.0.
  - `topology::tests::unknown_parts_fall_back_to_clock`: same, but with midr part `0x0ab`. Names are `None`; policy0 is Efficiency and policy4 is Performance.
  - `topology::tests::three_clusters`: an M1 Pro–like fixture (policy0 cpus 0–1 at part 0x024; policy2 and policy6 at part 0x025) gives one Efficiency cluster and two Performance clusters.
  - `procstat::tests::per_core_load`: from the existing A/B snapshots with `cpu0` gives `cpu.load.core0` = 60.0 (matching the existing total test).
  - `lib` test `roles_on_cpu_metrics`: using the j493 fixture, `discover()` gives `cpu.freq.policy4` role `clock.cluster.p` and `cpu.load.core5` role `load.core.5`.
- [ ] **Step 2: Run it.** Run `cargo test -p siliconfan-core chips && cargo test -p siliconfan-backend-linux`. Expected: compile failure.
- [ ] **Step 3: Implement** the signatures above. `LinuxBackend` keeps `clusters: Vec<Cluster>` from discovery (refreshed with policies).
- [ ] **Step 4: Run all tests plus a live check.** Run `cargo test --workspace && cargo run -p siliconfan-backend-linux --example dump | grep -E 'core[0-9]|Avalanche|Blizzard'`. Expected: tests pass, and the live dump shows Avalanche ×4 / Blizzard ×4 and 8 per-core loads.
- [ ] **Step 5: Commit** with message `feat(linux): cluster names from MIDR, per-core load, cpu roles`.

---

### Task 4: System info, chip facts, `GetSystemInfo` and `CanWrite`

**Files:**
- Modify: `crates/core/src/{sysinfo.rs,chips.rs,ipc.rs,backend.rs}`
- Create: `crates/backend-linux/src/sysinfo.rs`
- Modify: `crates/backend-linux/src/lib.rs`, `crates/daemon/src/server.rs`, `crates/daemon/src/bin/siliconfanctl.rs`
- Test: `crates/daemon/tests/server.rs`

**Interfaces:**
- Produces in core `sysinfo.rs` (all `Serialize`/`Deserialize`/`Clone`/`PartialEq`/`Debug`/`Default`, with `#[serde(default)]` on structs):
  ```rust
  pub struct SystemInfo { pub soc: Option<String>, pub board: Option<String>, pub chip: Option<ChipFacts>,
      pub board_facts: Option<BoardFacts>, pub clusters: Vec<ClusterInfo>, pub gpu: Option<GpuInfo>,
      pub ane: Option<AneInfo>, pub memory: MemoryInfo }
  pub struct ClusterInfo { pub name: Option<String>, pub core_type: CoreType, pub cpus: Vec<usize>, pub max_mhz: f64 }
  pub struct GpuInfo { pub generation: Option<String>, pub cores: Option<u32>, pub max_mhz: Option<f64> }
  pub struct AneInfo { pub cores: u32, pub tops: f64 }
  pub struct MemoryInfo { pub total_bytes: Option<u64>, pub kind: Option<String>, pub bus_bits: Option<u32>, pub peak_gbs: Option<f64> }
  ```
- Produces in core `chips.rs`:
  ```rust
  pub struct ChipFacts { pub name: &'static str, pub codename: Option<&'static str>, pub process: Option<&'static str>,
      pub transistors_b: Option<f64>, pub ane_cores: Option<u32>, pub ane_tops: Option<f64>,
      pub mem_kind: Option<&'static str>, pub mem_bus_bits: Option<u32>, pub mem_peak_gbs: Option<f64> }
  pub struct BoardFacts { pub model: &'static str, pub gpu_cores: Option<u32> }
  ```
  - `chip_facts(soc: &str) -> Option<ChipFacts>` and `board_facts(board: &str) -> Option<BoardFacts>`. Both serialise; for the static strings use `Serialize` only and convert into owned `String` copies in `SystemInfo`.
  - **Table contents:** the M1/M2/M3/M4 families (base/Pro/Max/Ultra), keyed by Apple's `tXXXX` SoC ids.
    - Values come only from Apple's published tech specs (name, transistors, ANE cores/TOPS, memory bandwidth) and the Asahi Linux device docs (`tXXXX` ids, codenames).
    - **Any value without a source stays `None`.** Add a comment with the source URL above each family.
    - Must contain: `t8112` → name "Apple M2", codename "Staten", process "TSMC N5P", transistors 20.0, ANE 16 cores at 15.8 TOPS, "LPDDR5-6400", 128-bit, 100.0 GB/s.
    - `board_facts("j493")` → model "MacBook Pro (13-inch, M2, 2022)", gpu_cores 10.
- Produces in `backend.rs`: `fn system_info(&self) -> SystemInfo { SystemInfo::default() }` as a default trait method.
- Produces in `ipc.rs`:
  - `Request::GetSystemInfo` → `Response::SystemInfo { info: SystemInfo }`;
  - `Request::CanWrite` → `Response::CanWrite { allowed: bool }`.
- Produces in backend-linux `sysinfo.rs`: `read_system_info(dt: &Path, sys_cpu: &Path, meminfo: &str) -> SystemInfo`, where `dt` is normally `/proc/device-tree`.
  - **soc and board** come from `compatible`: the `apple,tXXXX` entry and the other `apple,` entry, minus the `apple,arm-platform` entry.
  - **GPU generation:** from the `compatible` of any `soc/gpu@*` node, taking the `apple,agx-gNNx` entry and uppercasing it: "G14G".
  - **GPU `max_mhz`:** the highest big-endian u64 `opp-hz` in `opp-table-gpu/*/opp-hz`, divided by 1e6. That gives 1398.0 on this Mac.
  - **Clusters** come from `topology::clusters`.
  - **Memory:** `total_bytes` comes from `MemTotal`; `kind`, `bus_bits` and `peak_gbs` come from the chip facts.
  - **`ane`** comes from the chip facts.
- `siliconfanctl sysinfo` prints these as readable lines.

- [ ] **Step 1: Write failing tests:**
  - `chips::tests::m2_facts`: the exact `t8112` values above.
  - `chips::tests::unknown_soc_has_no_facts`: `chip_facts("t9999") == None`.
  - backend-linux `sysinfo::tests::j493_fixture`: a DT fixture with
    - `compatible` = `apple,j493\0apple,t8112\0apple,arm-platform\0`;
    - `soc/gpu@206400000/compatible` = `apple,agx-t8112\0apple,agx-g14g\0`;
    - `opp-table-gpu/opp00/opp-hz` = BE u64 444000000 and `opp08` = 1398000000.

    It must give soc `t8112`, board `j493`, GPU "G14G" at 1398.0 with 10 cores, and ANE 16/15.8.
  - `sysinfo::tests::missing_dt_is_empty`: a nonexistent dt path gives soc `None`, gpu `None` and no panic.
  - daemon `tests/server.rs`:
    - `get_system_info_roundtrip`: a fake backend returning a fixed `SystemInfo` gives the same back over the socket.
    - `can_write_reports_peer_permission`: with `may_write` false, returns `allowed: false`; with true, returns `true`.
- [ ] **Step 2: Run it.** Run `cargo test --workspace`. Expected: compile failure.
- [ ] **Step 3: Implement.** `Shared` keeps the backend's `SystemInfo`, read once at start and refreshed at each rescan.
- [ ] **Step 4: Run all tests plus a live check.** Run `cargo test --workspace && cargo build -p siliconfan-daemon && cargo run -p siliconfan-daemon --bin siliconfand -- --socket /tmp/sf-t4.sock --config /tmp/sf-t4.toml & sleep 2; cargo run -q -p siliconfan-daemon --bin siliconfanctl -- --socket /tmp/sf-t4.sock sysinfo; kill %1`. The daemon runs unprivileged here, so it is monitor-only; that's fine for this check. Expected: "Apple M2 · T8112 Staten", Blizzard ×4 / Avalanche ×4, GPU G14G 1398 MHz 10-core, 16-core ANE, memory about 7.3 GiB LPDDR5-6400.
- [ ] **Step 5: Commit** with message `feat: system info, chip facts, GetSystemInfo/CanWrite`.

---

### Task 5: Controller settings in Config, richer fan status

**Files:**
- Modify: `crates/core/src/{config.rs,control.rs,curve.rs,ipc.rs}`
- Test: in-module tests plus `crates/daemon/tests/control.rs`

**Interfaces:**
- Produces in `Config` (`#[serde(default)]` already on the struct): `takeover_margin_rpm: f64` (200), `takeover_ticks: u32` (3), `probe_interval_s: u64` (60), `rewrite_threshold_rpm: f64` (50).
- `Config::validate` additionally checks:
  - each range from Global Constraints, including `down_delay_s` 0–120;
  - curve names are non-empty after trimming, and unique.

  Error text names the field and range, e.g. `"takeover_ticks must be between 1 and 10"`.
- `pub const` items `TAKEOVER_MARGIN_RPM`, `TAKEOVER_SUSTAIN_TICKS`, `PROBE_INTERVAL_S` and `REWRITE_THRESHOLD_RPM` are removed. `Controller::step` reads them from `cfg`, and uses `cfg.down_delay_s` at every `Ramp::new`.
- `curve.rs`:
  - `Ramp::hold_remaining(&self, now: u64) -> Option<u64>`: seconds until a pending ramp-down applies, or `None` if not holding.
  - `TargetDecision::winner(&self) -> Option<&str>`: the name of the `Active` curve with the highest RPM, if it is above the Apple value used.
  - `TargetDecision` gains `pub apple: f64` (the Apple value passed in). Construct it in `target_rpm`.
- `control.rs`:
  - `pub struct ControllerView { pub over_ticks: u32, pub next_probe_s: Option<u64>, pub ramp_hold_s: Option<u64> }`;
  - `Controller::view(&self, now: u64, cfg: &Config) -> ControllerView`. `next_probe_s` is `Some` only in Manual: `probe_interval_s - (now - manual_since)`, saturating.
- `ipc.rs` `FanStatus` becomes:
  ```rust
  pub struct FanStatus { pub index: usize, pub mode: FanMode, pub decision: TargetDecision,
      pub apple_target: Option<f64>, pub min: f64, pub max: f64,
      pub over_ticks: u32, pub next_probe_s: Option<u64>, pub ramp_hold_s: Option<u64> }
  ```
  `apple_target` is the last Apple target seen: the reading's target in Apple mode, `apple_at_takeover` in Manual.

- [ ] **Step 1: Write failing tests:**
  - `config::tests::old_config_without_tunables_keeps_curves`: TOML with only `mode = "custom"` and one curve gives defaults 200/3/60/50 and the curve kept.
  - `config::tests::ranges`: `takeover_ticks = 0`, `probe_interval_s = 10`, `down_delay_s = 121` and `rewrite_threshold_rpm = 5.0` each give `Err` naming the field.
  - `config::tests::duplicate_or_blank_curve_names_rejected`.
  - `control::tests::takeover_ticks_from_config`: with `takeover_ticks = 1`, demand above the margin takes over on the first tick.
  - `control::tests::probe_interval_from_config`: with `probe_interval_s = 15`, the hand-back probe happens at manual_since + 15.
  - `control::tests::unknown_input_never_takes_over`: a Custom-mode curve with input `"does.not.exist"` (never seen) and Apple 1200 gives `Action::None` for 10 ticks, with state `Inactive`.
  - `curve::tests::hold_remaining_counts_down`: Ramp(10) at out 3000, then desired 1200 at t=100, gives `hold_remaining(104) == Some(6)`.
  - `curve::tests::winner_is_highest_active`.
  - `control::tests::view_next_probe`.

  Existing tests that used the removed constants switch to `Config::default()` values.
- [ ] **Step 2: Run it.** Run `cargo test -p siliconfan-core`. Expected: failures or compile errors on the new names.
- [ ] **Step 3: Implement.** `server.rs`'s `FanCtl::tick` fills the new `FanStatus` fields from the reading and `controller.view(now, cfg)`.
- [ ] **Step 4: Run all tests.** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** with message `feat(control): tunables in config; richer fan status`.

---

### Task 6: 0–2 fans, `fan.controlling` history

**Files:**
- Modify: `crates/backend-linux/src/fan.rs`, `crates/backend-linux/examples/findfan.rs`, `crates/core/src/{curve.rs,ipc.rs}`, `crates/daemon/src/{server.rs,main.rs,bin/siliconfanctl.rs}`
- Test: `crates/daemon/tests/control.rs`, `crates/daemon/tests/server.rs`, in-module

**Interfaces:**
- **`fan::find_fans(hwmon_root: &Path) -> Result<Vec<LinuxFan>, String>`**: every writable `fan*_target` on the `macsmc_hwmon` chip, sorted by N.
  - `Ok(vec![])` when the chip exists but has no `fan*_input` at all.
  - The existing errors stay for a missing chip, or fans present but read-only.
  - `find_fan` is removed.
- **`FanSetup::new(f: impl FnMut() -> Result<Vec<Box<dyn FanDevice>>, String> + Send + 'static)`.**
- **`curve::scale_curves(curves: &[Curve], from: (f64, f64), to: (f64, f64)) -> Vec<Curve>`.** Maps each point's RPM linearly from fan 0's `(min, max)` to this fan's range: `to.0 + (y - from.0) * (to.1 - to.0) / (from.1 - from.0)`. When `from` has zero width, it returns the curves unchanged.
- **`FanCtl` keeps a `Vec<FanChannel { device, controller, last: Option<FanStatus> }>`.**
  - Fan i ≥ 1 is ticked with a `Config` whose curves are `scale_curves(cfg.curves, fan0 range, fan_i range)`.
  - A read or write failure on any fan hands **all** fans back to Apple and drops all devices; reacquire happens on the next tick, as today.
- **`Status`:**
  - zero fans → `MonitorOnly { reason: "No fan on this Mac" }`;
  - any fan in Manual → `Controlling`;
  - otherwise `Auto`.
- **`Response::Metrics`** replaces `fan: Option<FanStatus>` with `#[serde(default)] fans: Vec<FanStatus>`.
- **Derived metric `fan.controlling`** (Group Fan, Unit Percent, label "SiliconFan in control", role `fan.controlling`): 1.0 when any fan is Manual, else 0.0.
  - Pushed into history and `samples` **after** the fan tick of the same timestamp.
  - Present only when at least one fan exists.
- **`siliconfanctl status`** prints one line per fan.

- [ ] **Step 1: Write failing tests:**
  - backend-linux `fan::tests::two_fans_found` and `no_fan_inputs_is_empty_ok` (fixture trees).
  - `curve::tests::scale_curves_maps_range`: from (1200, 7200) to (1000, 5000), point 4200 gives 3000.
  - daemon `tests/control.rs::two_fans_follow_scaled_demand`: two fake fans (1200–7200 and 1000–5000), heatpipe 20 W in Custom gives fan 0 `SetManual(4500)` and fan 1 `SetManual(3500)` after `takeover_ticks`.
  - `tests/control.rs::one_fan_failure_hands_all_back`: a write error on fan 1 leaves both fakes at `set_apple` called.
  - `tests/server.rs::zero_fans_is_monitor_only_with_reason`: refind returning `Ok(vec![])` gives status reason "No fan on this Mac" and no `fan.controlling` sample.
  - `tests/server.rs::fan_controlling_in_history`: after a take-over, `GetHistory{id:"fan.controlling"}` ends with value 1.0.
- [ ] **Step 2: Run it.** Run `cargo test --workspace`. Expected: failures or compile errors.
- [ ] **Step 3: Implement.** Update `main.rs` to `find_fans(...)`, mapping each fan to a `Box<dyn FanDevice>`.
- [ ] **Step 4: Run all tests plus a live check.**
  - Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
  - Run `cargo run -p siliconfan-backend-linux --example findfan`. Expected: lists 1 fan on this Mac.
- [ ] **Step 5: Commit** with message `feat: 0-2 fans with scaled curves; fan.controlling history`.

---

### Task 7: `siliconfan-client` crate (socket client, CSV recorder, renderer CPU)

**Files:**
- Create: `crates/client/Cargo.toml` (deps: siliconfan-core, tokio, serde_json; dev: tempfile), `src/lib.rs`, `src/conn.rs`, `src/recorder.rs`, `src/procstat.rs`
- Modify: root `Cargo.toml`, adding `"crates/client"` to members

**Interfaces:**
- `conn.rs`:
  - `pub struct Client { path: PathBuf }` and `Client::new(path)`.
  - `pub async fn request(&self, req: &Request) -> io::Result<Response>`: one-shot connect, write line, read line.
  - `pub fn subscribe(path: PathBuf, retry: Duration) -> tokio::sync::mpsc::Receiver<Event>`.
  - `pub enum Event { Connected, Metrics(Response), Disconnected(String) }`.
  - `subscribe` spawns a task that connects, sends `Subscribe`, and forwards each line. On EOF or error it sends `Disconnected(reason)`, then retries every `retry` (2 s in the app), forever, until the receiver drops.
- `recorder.rs`:
  - `pub struct Recorder` with `Recorder::start(dir: &Path, info: &[MetricInfo], now: SystemTime) -> io::Result<(Recorder, PathBuf)>`.
    - It creates the dir and a file `siliconfan-YYYYMMDD-HHMMSS.csv` (local time via `libc::localtime_r`, or UTC if that's simpler; note which in a doc comment).
    - The header is `time,<id> [<unit>],…` in `info` order.
  - `record(&mut self, t: u64, samples: &[Sample]) -> io::Result<()>`: writes one row in the header's order, with an empty cell for a missing id. Ids not in the header are ignored.
  - `finish(self) -> io::Result<PathBuf>`.
- `procstat.rs`: `pub fn tree_cpu_jiffies(proc_: &Path, root_pid: u32) -> u64`, the utime+stime sum of `root_pid` and all its descendants, using `/proc/<pid>/stat` field 4 (ppid) to build the tree. The app turns two readings 10 s apart into a % using `CLK_TCK` (100).

- [ ] **Step 1: Write failing tests:**
  - `conn::tests::request_roundtrip`: a tokio `UnixListener` fake answers `GetConfig` with `Config`.
  - `conn::tests::reconnects_after_server_restart`: a fake server sends one Metrics line and closes. The receiver gets `Connected`, `Metrics`, then `Disconnected`. The fake rebinds the same path, and the receiver gets `Connected` again within 1 s (retry 100 ms).
  - `recorder::tests::header_and_rows`: info `[a:W, b:mhz]`, record t=5 with `{b:2}` gives lines `time,a [watt],b [mhz]` and `5,,2`.
  - `procstat::tests::sums_descendants`: fixture `/proc` with pid 10 → 11 → 12 plus an unrelated pid 20 sums 10, 11 and 12 only.
- [ ] **Step 2: Run it.** Run `cargo test -p siliconfan-client`. Expected: compile failure.
- [ ] **Step 3: Implement** the signatures above. Unit names for the header come from the serde names of `Unit` (`serde_json::to_string(&unit)` with the quotes trimmed).
- [ ] **Step 4: Run all tests.** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** with message `feat(client): socket client with reconnect, CSV recorder, process-tree CPU`.

---

### Task 8: Tauri shell, Svelte scaffold, data store

**Precondition:** the Task 1 launcher has run. Check with `node --version && pkg-config --exists webkit2gtk-4.1`. If it fails, stop and ask the owner to click "SiliconFan dev setup".

**Files:**
- Create:
  - `app/package.json` with:
    - deps: `@tauri-apps/api@^2`, `uplot@^1.6`;
    - dev: `@tauri-apps/cli@^2`, `svelte@^5`, `@sveltejs/vite-plugin-svelte`, `vite`, `typescript`, `svelte-check`, `vitest`, `jsdom`;
    - scripts: `dev`, `build`, `check` (svelte-check), `test` (vitest run), `tauri`.
  - Also `package-lock.json`, `vite.config.ts`, `svelte.config.js`, `tsconfig.json`, `index.html`, `src/main.ts`, `src/App.svelte`.
  - `app/src/lib/{ipc.ts,mock.ts,store.svelte.ts,roles.ts,format.ts}`.
  - `app/src-tauri/{Cargo.toml,build.rs,tauri.conf.json,icons/*,src/main.rs,src/commands.rs}`.
- Modify: root `Cargo.toml`, adding `"app/src-tauri"` to members.

**Interfaces:**
- **Rust commands** (`commands.rs`). Each returns `Result<T, String>`, and the JSON shapes are the core types:
  - `get_history(ids: Vec<String>, since: u64) -> HashMap<String, Vec<(u64,f64)>>`;
  - `get_config() -> Config` and `set_config(config: Config) -> ()`. `set_config` passes the daemon's `Error.message` through as `Err`.
  - `get_system_info() -> SystemInfo` and `can_write() -> bool`;
  - `start_recording(dir: Option<String>) -> String` (the file path) and `stop_recording() -> String`;
  - `renderer_cpu() -> f64` (% of one core over the last call interval).
- **Rust events:**
  - `"metrics"` carries the `Response::Metrics` JSON;
  - `"service"` carries `{ up: bool, reason?: string }`.

  In `main.rs` setup, spawn `siliconfan_client::conn::subscribe(SOCK, 2s)` and forward. Each Metrics event also goes to the recorder when it is active.
- **Window** (`tauri.conf.json`): title "SiliconFan", 1280×820, min 1100×700, `decorations: true` on Linux; identifier `io.github.mocodesheavy.siliconfan`.
- **`ipc.ts`:**
  - TypeScript types mirroring the core JSON: `MetricInfo`, `Sample`, `MetricsMsg`, `FanStatus`, `Config`, `Curve`, `SystemInfo`.
  - `interface Source { onMetrics(cb); onService(cb); getHistory(ids, since); getConfig(); setConfig(c); getSystemInfo(); canWrite(); startRecording(dir?); stopRecording(); rendererCpu() }`.
  - `export function source(): Source` returns the Tauri source when `'__TAURI_INTERNALS__' in window`, else `mock.ts`.
- **`mock.ts`:** a deterministic generator based on the mockup's `step()` in `.superpowers/mockups/gui-a-glass-v2.html`, emitting j493-shaped ids and roles, one fan, and `SystemInfo` for t8112/j493. It is used for browser development only.
- **`store.svelte.ts`:**
  - `class Store` with `$state` fields `info: Map<id, MetricInfo>`, `system`, `status`, `fans: FanStatus[]`, `service: {up, reason?}` and `paused: boolean`.
  - A `Float64Array` ring buffer per id: capacity 3600, holding `t` and `v`.
  - Methods:
    - `ingest(msg: MetricsMsg)`;
    - `byRole(role): MetricInfo[]`, sorted by id;
    - `series(id, sinceT): {t: number[], v: number[]}`;
    - `latest(id): number | undefined`;
    - `loadHistory(ids)`.
- **`roles.ts`:** role constants used by the components (exactly the role strings from Tasks 2–6).
- **`format.ts`:** `fmtNum(v, unit)`. MHz shows as GHz with 2 decimals at ≥ 1000; W with 1 decimal; RPM with a thin space as thousands separator ("1 210"); °C with 1 decimal; bytes as GB with 1 decimal. Missing values show "—".

- [ ] **Step 1: Scaffold.** Run `npm create vite@latest`-equivalent by hand, using the files above. Run `npm install` and commit the lockfile. Configure the Tauri crate with `tauri = "2"` and `tauri-build = "2"`.
- [ ] **Step 2: Write failing Vitest tests:**
  - `store.test.ts::ring_buffer_caps_at_3600`;
  - `store.test.ts::byRole_orders_repeats_by_id`;
  - `store.test.ts::series_respects_window`;
  - `format.test.ts`: `1210` rpm gives "1 210"; `3204` mhz gives "3.20 GHz"; `undefined` gives "—".
- [ ] **Step 3: Run it.** Run `cd app && npm test`. Expected: fail.
- [ ] **Step 4: Implement** the store, format, ipc, mock, commands and main. `App.svelte` shows only a status line and the chip name for now.
- [ ] **Step 5: Verify.**
  - Run `cd app && npm test && npm run check && cd .. && cargo build -p siliconfan-app`. Expected: all pass, and the build succeeds.
  - Then run `cd app && npm run tauri dev` with the installed daemon running. The window shows "Apple in control" and "Apple M2". Confirm via the terminal log line printed on the first Metrics event (the app logs `first metrics: N samples`).
- [ ] **Step 6: Commit** with message `feat(app): tauri shell, svelte scaffold, data store`.

---

### Task 9: Main window: glass theme, sidebar, toolbar, live charts, fan strip

**Files:**
- Create:
  - `app/src/styles/{theme.css,glass.css}`;
  - `app/src/components/{Sidebar,ChipCard,ClusterBlock,Toolbar,ChartPanel,FanStrip,Tooltip,Toast}.svelte`;
  - `app/src/lib/charts/{LiveChart.svelte,sync.ts,glow.ts}`;
  - `app/src/lib/{why.ts,marks.ts}` with tests.
- Modify: `app/src/App.svelte`

**Interfaces:**
- **Look:** copy the visual recipe from the approved mockup `.superpowers/mockups/gui-a-glass-v2.html`:
  - glass fill, top-edge highlight, inner hairline and shadow;
  - capsule controls, the chip-card gradient, glow lines with gradient fills, accent colours.
  - The Linux backdrop is a static gradient painted by the app, not the desktop.
  - Light and dark follow `prefers-color-scheme`, unless the setting overrides it (Task 10).
- **`marks.ts`:** `fanEvents(t: number[], v: number[]): {t: number, kind: 'take'|'give'}[]`. It reads changes in `fan.controlling`: 0→1 is a take, 1→0 is a give.
- **`why.ts`:** `winner(decision)` mirrors Rust `TargetDecision::winner` (the highest `Active` curve above `decision.apple`), plus `whyLine(fans: FanStatus[], status, cfg): string`. Exact copy:
  - Manual: `"SiliconFan · {winner} curve wants {rpm} rpm (Apple {apple})"`.
  - Manual with `next_probe_s` ≤ 10: `"SiliconFan · next Apple check in {n} s"`.
  - Apple mode with `over_ticks` > 0: `"Apple · demand {d}, {k}/{n} ticks to take over"`.
  - Apple, otherwise: `"Apple in control"`.
  - Monitor-only: the reason.
  - Service down: `"siliconfand isn't running"`.
- **`sync.ts`:** a shared cursor store. Every chart's uPlot `cursor.sync` uses the same key. The Tooltip lists every visible series at the hovered timestamp, with the age line `"{n} s ago"` or `"now"`.
- **`LiveChart.svelte` props:** `series: {role|id, color, fill?: boolean, dashed?: boolean}[]`, `windowS`, `height`, `marks`, `unit`. It redraws on each store tick unless `store.paused` or `document.hidden`.
- **Layout, as in the spec's "Window (layout A)":**
  - **Sidebar:**
    - chip card;
    - one `ClusterBlock` per `system.clusters` (title `"{name} ×{n}"`, or `"Performance ×n"` when unnamed; current clock; max; per-core bars from `load.core.<cpu>`);
    - GPU, Neural Engine and Unified memory rows;
    - Power (SMC) rows by role;
    - "All sensors ›".
  - **Toolbar:** a 1 m / 5 m / 30 m / 1 h capsule, Record (shows elapsed mm:ss while recording, red), Pause, and the status pill with the why line.
  - **Charts:**
    - Power: `power.system`, `power.heatpipe`, `power.cpu`, `power.gpu`, `power.ane`, `power.dram`;
    - Clocks: `clock.cluster.p`, `clock.cluster.e`, `clock.gpu`;
    - Temperature: `temp.max`, `cpu.die.max`, `gpu.die.max`.
  - **FanStrip:** one per fan in `fans` (0–2), showing a big RPM (or "Off" below 50), actual solid plus target dashed, the Auto/Custom switch and "Edit curves ›". With zero fans it shows "No fan on this Mac" instead.
- **Unavailable rows:** a role with no metric renders dimmed, with a reason:
  - GPU clock and memory bandwidth: "not on Linux yet";
  - `power.cpu`, `power.gpu`, `power.ane`, `power.dram`, `cpu.die.max` and `gpu.die.max`: "extra sensors not installed yet" (until Plan 4).
- **Closing:** on `onCloseRequested`, if recording, `confirm("Stop recording and quit?")`. If yes, stop recording and close; otherwise cancel.
- **Mode switch:** calls `setConfig({...cfg, mode})`. If `canWrite()` is false, it is disabled with the title "Needs an administrator account".

- [ ] **Step 1: Write failing Vitest tests:**
  - `marks.test.ts::take_and_give`: `[0,0,1,1,0]` at t 1..5 gives take@3, give@5.
  - `why.test.ts`, one case per phrase above. Examples: Manual heatpipe 3000 vs Apple 1200 gives exactly `"SiliconFan · heatpipe curve wants 3 000 rpm (Apple 1 200)"`; Apple with over_ticks 2 of 3, demand 1300, gives `"Apple · demand 1 300, 2/3 ticks to take over"`.
  - `status_pill_shows_service_down` (pure function `pillState(service, status)` in `why.ts`).
  - `fan_strip_no_fan`: Svelte component test with jsdom and an empty `fans` list renders "No fan on this Mac".
- [ ] **Step 2: Run it.** Run `cd app && npm test`. Expected: fail.
- [ ] **Step 3: Implement** the components.
- [ ] **Step 4: Visual check in the browser pane.**
  - Run `npm run dev` (mock source) and open `http://localhost:5173` in the browser pane at 1360×900.
  - Compare against the mockup: sidebar blocks, three charts plus the fan strip, linked hover tooltip, event marks, light/dark toggle (via the OS emulation `colorScheme`).
  - Fix differences, then screenshot both themes.
- [ ] **Step 5: Live check.** Run `npm run tauri dev` against the installed daemon. Run `stress-ng --cpu 8 --timeout 60` if present (else `yes > /dev/null` ×8 for 60 s) and watch heatpipe and clocks rise, the fan take over, and a "SiliconFan ▲" mark. Ask the owner to look at the window and confirm.
- [ ] **Step 6: Run all checks.** Run `cd app && npm test && npm run check && cd .. && cargo test --workspace`. Expected: pass.
- [ ] **Step 7: Commit** with message `feat(app): layout A main window with glass, live charts, linked hover, fan strip`.

---

### Task 10: Sheets: Fans (curves + controller settings), Sensors, Settings

**Files:**
- Create: `app/src/sheets/{FansSheet,CurveEditor,ControllerSettings,SensorsSheet,SettingsSheet}.svelte`, `app/src/lib/curve-edit.ts` with tests
- Modify: `app/src/App.svelte` (sheet routing), `Sidebar.svelte` / `FanStrip.svelte` (openers)

**Interfaces:**
- **Pure point-editing operations** in `curve-edit.ts`. These keep points sorted by x and clamp y to [fan min, fan max]:
  - `addPoint(points, x, y)`;
  - `movePoint(points, i, x, y)`, where x is clamped between its neighbours;
  - `removePoint(points, i)`, which refuses to remove the last remaining point;
  - `validateDraft(cfg): string | null`, mirroring `Config::validate` (the ranges and curve-name rules from Task 5) so errors show before Apply.
- **Fans sheet:**
  - **Left side:** the curve list (add / delete / rename / enable).
  - **Right side, CurveEditor:**
    - SVG with axes from the input metric's unit and rpm (fan 0 range);
    - draggable points; double-click to add, right-click to remove;
    - a live dot at (input now, rpm asked);
    - a dashed line for Apple's target;
    - an input-metric picker listing metrics by role-then-label.
  - **Each curve row** shows its live input, the RPM it asks for, and its state (active / inactive / lost / sensor missing). The winner is highlighted. "Sensor missing" means the input id is not in `store.info`.
  - **ControllerSettings:**
    - the six numeric settings plus mode, each with value, default, range and a one-line explanation;
    - read-only fan min, target, max and the last Apple target;
    - "Reset to defaults";
    - an "Always on" list with the three safety rules.
  - **Apply / Revert:** Apply calls `setConfig`; errors go to a Toast.
- **Sensors sheet:**
  - All metrics grouped by `group`, each with value, unit and a 60 s sparkline.
  - A pin toggles the metric as an extra series on the chart matching its unit (W → Power, MHz → Clocks, °C → Temperature). Pins persist in `localStorage["sf.pins"]`.
- **Settings sheet:**
  - appearance: system / light / dark (`localStorage["sf.theme"]`);
  - glass: auto / reduced (`localStorage["sf.glass"]`);
  - CSV folder: a text field, default `~/Documents/SiliconFan`;
  - about: app version, socket path, daemon status.
- **Write permission:** when `canWrite()` is false, every editing control is disabled with the title "Needs an administrator account".

- [ ] **Step 1: Write failing Vitest tests:**
  - `curve-edit.test.ts`: `add_keeps_sorted`, `move_clamps_between_neighbours_and_to_fan_range`, `cannot_remove_last_point`, `validate_rejects_duplicate_names`, `validate_rejects_takeover_ticks_0`.
  - Component tests: `missing_input_badge` (a curve with input `"x.y"` shows "sensor missing") and `controls_disabled_without_write` (Apply is disabled and has the title text).
- [ ] **Step 2: Run it.** Run `cd app && npm test`. Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Visual check (mock) plus a live check.**
  - In the browser pane, drag a point, add a curve, change takeover ticks, and pin a sensor.
  - In `npm run tauri dev`, change `down_delay_s` to 20 and Apply. Then confirm `siliconfanctl config` shows 20. Restore it.
- [ ] **Step 5: Run all checks.** Run `cd app && npm test && npm run check`. Expected: pass.
- [ ] **Step 6: Commit** with message `feat(app): fans sheet with curve editor and controller settings; sensors and settings sheets`.

---

### Task 11: Glass auto/reduced and the CPU budget

**Files:**
- Modify: `app/src/styles/glass.css`, `app/src/App.svelte`
- Create: `app/src/lib/budget.ts` with tests

**Interfaces:**
- `glass.css`: the class `body.glass-reduced` removes every `backdrop-filter` but keeps fills, edges and shadows. Panel opacity is raised to meet the contrast rule.
- `budget.ts`: `decideGlass(samples: number[], setting: 'auto'|'reduced'): 'full'|'reduced'`.
  - With `auto`, after at least 3 samples (30 s at a 10 s interval), it returns `'reduced'` if the mean is above 3.0.
  - It never switches back automatically.
  - The result persists as `localStorage["sf.glass.auto-result"]`.
- `App.svelte`:
  - While visible, every 10 s call `rendererCpu()` and feed `decideGlass`.
  - On `visibilitychange` to hidden, stop chart redraws and the sampler; the store keeps ingesting.

- [ ] **Step 1: Write failing tests:** `budget.test.ts::switches_after_mean_over_3`, `stays_full_under_budget`, `needs_three_samples`.
- [ ] **Step 2: Run it.** Run `cd app && npm test`. Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Measure live.**
  - Run the release build (`npm run tauri build -- --no-bundle`) against the daemon for 2 minutes, visible, at 5 m.
  - Record the app tree CPU %: run the `siliconfan-client` `tree_cpu_jiffies` via a tiny example, or use `ps -o %cpu --ppid` plus the pid.
  - **Expected:** ≤ 3 % average, or the app auto-switched to reduced and is then ≤ 3 %.
  - With the window minimised: about 0 %.
  - Write the numbers into the plan's Outcome section.
- [ ] **Step 5: Commit** with message `feat(app): glass auto/reduced by measured CPU; pause when hidden`.

---

### Task 12: Install the app; owner acceptance

**Files:**
- Modify: `packaging/linux/install.sh`, `packaging/linux/uninstall.sh`
- Create: `packaging/linux/siliconfan.desktop` (Name=SiliconFan, Exec=/usr/local/bin/siliconfan, Icon=siliconfan, Categories=System;Monitor;), `app/src-tauri/icons/` (glass-style fan icon, 512 px PNG plus the sizes Tauri requires)

**Interfaces:**
- `install.sh`:
  1. As the invoking user (`sudo -u "$SUDO_USER"`), run `cd app && npm ci && npm run tauri build -- --no-bundle` only if `node` exists; otherwise skip the app with a printed note.
  2. Then install `target/release/siliconfan-app` as `/usr/local/bin/siliconfan`, the `.desktop` to `/usr/local/share/applications/`, and the icon to `/usr/local/share/icons/hicolor/512x512/apps/siliconfan.png`.
- `uninstall.sh`: removes those three files.

- [ ] **Step 1: Edit both scripts.** Check with `bash -n` on each. Expected: exit 0.
- [ ] **Step 2: Owner reinstall.** Ask the owner to double-click "Install SiliconFan" and answer n to reboot. Then check with `ls -l /usr/local/bin/siliconfan /usr/local/share/applications/siliconfan.desktop` that both exist.
- [ ] **Step 3: Owner acceptance checklist.** The owner opens SiliconFan from the app launcher and confirms each item:
  1. Chip card shows Apple M2 · T8112 "Staten" · J493.
  2. Avalanche ×4 / Blizzard ×4 with live per-core bars.
  3. The power, clocks and temperature charts scroll live; the 1 m to 1 h windows work.
  4. Hover lines up every chart, with one tooltip.
  5. Under load the fan takes over, with a mark on the timeline and the why line.
  6. Record writes a CSV to `~/Documents/SiliconFan/`.
  7. The Fans sheet edits curves and controller settings, and Apply works.
  8. Glass looks right in light and dark mode.
  9. Closing while recording asks first.
- [ ] **Step 4: Write the Outcome section** in this plan: measured CPU, anything deferred, and the owner's notes. Update `docs/superpowers/plans/2026-12-02-plan1-foundation-linux-monitor.md`'s roadmap line for 6a.
- [ ] **Step 5: Commit** with message `build(linux): install app with launcher entry; plan 6a outcome`.

---

## Outcome (2026-12-04)

- All 12 tasks done on branch `plan6a-gui` (cut from `plan3-fan-control`). Tests: 134 Rust, 38 Vitest; svelte-check and clippy clean.
- Live on the owner's M2: chip card, Blizzard/Avalanche with per-core bars, live charts with linked hover, fan take-over marks, Fans/Sensors/Settings sheets; installed with a launcher entry.
- **CPU budget:** first release build used ~40 % of a core and itself triggered a fan take-over. Causes: endless pulse animation, per-tick CSS transitions, canvas `shadowBlur` glow. After fixes, visible: 1.8 % and 3.6 % over two 60 s runs (≈2.7 %); hidden ≈0.7–1 %.
- **Acceptance:** owner confirmed fan curves/settings and temperatures. "Stuck" CPU clocks were real: tuned profile `throughput-performance` pins the governor at `performance`. Added the governor to each cluster in the app ("pinned at max") and power-profile launchers; owner switched profile via the taskbar and clocks now move.
- **Deferred:** GPU clock/load on Linux (Plan K); extra SMC sensors (Plan 4); macOS app (Plan 5).
