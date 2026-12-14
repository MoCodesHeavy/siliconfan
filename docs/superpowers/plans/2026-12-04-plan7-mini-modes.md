# Plan 7: Mini Modes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** SiliconFan can live out of the way while staying glanceable: a tray icon with close-to-tray, a floating glass mini window with live graphs, a "minimize goes to" setting, and a KDE taskbar widget fed by a read-only D-Bus method on the daemon.

**Architecture:**
- A pure `snapshot()` in core turns the daemon's state into the handful of numbers every mini surface needs.
- The daemon serves that snapshot on the system bus (zbus), and the Plasma widget polls it once a second.
- The Tauri app gains a tray, single-instance, and a second undecorated `mini` window that reuses the same store and glass.
- Window behaviour (close and minimize) is decided by small pure TypeScript functions.

**Tech Stack:**
- Rust: zbus 5 with the tokio feature; Tauri 2 `tray-icon` and `tauri-plugin-single-instance`.
- Svelte 5 and TypeScript, Vitest.
- Plasma 6 QML using `org.kde.plasma.workspace.dbus`, installed with kpackagetool6.

**Spec:** `docs/superpowers/specs/2026-12-04-mini-modes-design.md`. Also follow `2026-12-04-real-glass-design.md` (glass, no gradients) and `2026-12-03-siliconfan-gui-design.md` (CPU budget).

**Branch:** `plan7-mini-modes`, cut from `plan4-smc`. Plan 4 is not merged yet, and this work needs its glass and app changes.

## Global Constraints
- No gradients anywhere. Flat colours only: the owner's rule, and the glass design.
- CPU: the mini window uses ≤ 1.5 % of one core while visible; the widget is about 0.
- The daemon's D-Bus surface is read-only: only `Snapshot`. The policy lets anyone call it, and only root may own the name.
- If the D-Bus registration fails, the daemon logs it and keeps running: sensors and fan control must never depend on the bus.
- Fan safety is unchanged: never touch `control.rs` behaviour, and Apple gets the fan back on any daemon exit.
- Names:
  - D-Bus service `io.github.mocodesheavy.SiliconFan1`, object path `/io/github/mocodesheavy/SiliconFan1`, interface `io.github.mocodesheavy.SiliconFan1`.
  - Plasmoid id `io.github.mocodesheavy.siliconfan`.
  - Mini window label `mini`.
- Root steps run through desktop launchers the owner double-clicks: Claude shells cannot sudo.

## Review Focus
1. **The daemon is up before the system bus, or the bus restarts.** The daemon must keep sampling and controlling the fan, and the widget shows "–" until `Snapshot` answers again. Task 2 has `serve_failure_is_not_fatal`.
2. **The app is launched a second time** (from the widget, tray or launcher). There must be one app, with its main window shown and focused, not a second tray icon. Covered in Task 3, checked by hand in Task 7.
3. **Closing the window while recording, with "Keep running in the tray" on.** Recording continues, since the app keeps running; only Quit asks to stop it. Task 4 has `close_hides_even_while_recording`.
4. **The mini window's saved position is off-screen** (for example after removing a monitor). It must open at the default corner. Task 5 has `offscreen_position_falls_back`.
5. **The daemon is down while the mini window or widget is showing.** Both show stale or "–", never old numbers presented as live. Task 5 has `mini_shows_dash_when_service_down`; Task 6's QML handles it.

---

### Task 1: Core snapshot

**Files:**
- Create: `crates/core/src/snapshot.rs`
- Modify: `crates/core/src/lib.rs` (add `pub mod snapshot;`)

**Interfaces:**
- Produces: `pub struct Snapshot { pub fan_rpm: Option<f64>, pub fan_max: Option<f64>, pub cpu_die: Option<f64>, pub temp_max: Option<f64>, pub power_system: Option<f64>, pub controlling: bool }` (derive `Debug, Clone, PartialEq, Default`).
- Produces: `pub fn snapshot(info: &[MetricInfo], samples: &[Sample], fans: &[FanStatus]) -> Snapshot`.
  - It finds metrics by role: `fan.actual` (the first one), `cpu.die.max`, `temp.max`, `power.system`.
  - `fan_max` = `fans[0].max`.
  - `controlling` = any fan in `FanMode::Manual`.
- Produces: `impl Snapshot { pub fn pairs(&self) -> Vec<(&'static str, f64)> }`. Only the present values, keyed `fan_rpm`, `fan_max`, `cpu_die`, `temp_max`, `power_system`; `controlling` is excluded.

- [ ] **Step 1: Write the failing tests** in `snapshot.rs`:
  - `picks_values_by_role`: info has `hwmon.x.fan` with role `fan.actual` = 4500, `cpu.die.max` = 61.5, `temp.max` = 70, and `hwmon.x.total` with role `power.system` = 12.3. One fan with max 7199 in `FanMode::Manual{rpm:4500,apple_at_takeover:0}`. Assert all five are `Some` with those values and `controlling == true`.
  - `missing_roles_are_none`: empty inputs → `Snapshot::default()`.
  - `pairs_skip_missing`: a snapshot with only `fan_rpm = Some(1200.)` → `pairs() == vec![("fan_rpm", 1200.)]`.
- [ ] **Step 2:** Run `cargo test -p siliconfan-core snapshot`. Expected: FAIL (does not compile).
- [ ] **Step 3:** Implement as specified.
- [ ] **Step 4:** Run `cargo test -p siliconfan-core snapshot`. Expected: 3 passed.
- [ ] **Step 5:** Commit `feat(core): snapshot of the numbers mini views need`.

### Task 2: Daemon read-only D-Bus `Snapshot`

**Files:**
- Create: `crates/daemon/src/dbus.rs`
- Create: `packaging/linux/io.github.mocodesheavy.SiliconFan1.conf`
- Modify: `crates/daemon/Cargo.toml` (add `zbus = { version = "5", default-features = false, features = ["tokio"] }`)
- Modify: `crates/daemon/src/lib.rs`, `crates/daemon/src/server.rs` (`Daemon::snapshot_source`), `crates/daemon/src/main.rs`

**Interfaces:**
- Consumes: `siliconfan_core::snapshot::{snapshot, Snapshot}`.
- Produces: `pub type SnapshotSource = Arc<dyn Fn() -> Snapshot + Send + Sync>;`
- Produces: `impl Daemon { pub fn snapshot_source(&self) -> SnapshotSource }`. It locks state and fan, then calls `snapshot(&st.info(), &st.samples, &fan.statuses())`.
- Produces: `pub struct SnapshotIface(pub SnapshotSource)`, with a `#[zbus::interface(name = "io.github.mocodesheavy.SiliconFan1")]` method `fn snapshot(&self) -> HashMap<String, zbus::zvariant::OwnedValue>`. The map holds the f64 values from `pairs()` plus `"controlling"` as a bool.
- Produces: `pub async fn serve(src: SnapshotSource) -> zbus::Result<zbus::Connection>`. It connects to the system bus, serves the object at the path, and requests the name.

- [ ] **Step 1: Write the failing tests** in `dbus.rs`:
  - `iface_returns_present_values_and_controlling`: build `SnapshotIface` from a closure returning `fan_rpm 3000`, `cpu_die 55` and `controlling true`. Assert the map has exactly the keys `fan_rpm`, `cpu_die` and `controlling`, with those values; `f64::try_from` and `bool::try_from` on the `OwnedValue`s.
  - `serve_failure_is_not_fatal`: in a `#[tokio::test]` with `DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent`, `serve(..)` returns `Err` and does not panic.
- [ ] **Step 2:** Run `cargo test -p siliconfan-daemon dbus`. Expected: FAIL.
- [ ] **Step 3:** Implement `dbus.rs` and `snapshot_source`.
  - In `main.rs`, after the daemon starts, spawn `serve(daemon.snapshot_source())`.
  - On `Err`, print `siliconfand: no D-Bus (…); the taskbar widget won't update` and continue. Keep the returned `Connection` alive in `main`.
- [ ] **Step 4:** Write the policy file.
  - `<policy user="root">` allows `own` of the name.
  - `<policy context="default">` allows `send_destination` with the interface `io.github.mocodesheavy.SiliconFan1`, member `Snapshot`, and the standard `org.freedesktop.DBus.Introspectable` and `Peer`.
- [ ] **Step 5:** Run `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`. Expected: all pass, clean.
- [ ] **Step 6:** Commit `feat(daemon): read-only D-Bus Snapshot for the taskbar widget`.

### Task 3: App single instance and tray

**Files:**
- Create: `app/src-tauri/src/tray.rs`
- Modify: `app/src-tauri/Cargo.toml` (tauri feature `tray-icon`; `tauri-plugin-single-instance = "2"`), `app/src-tauri/src/main.rs`

**Interfaces:**
- Consumes: `siliconfan_core::snapshot::{snapshot, Snapshot}` and the `Response::Metrics` stream already in `main.rs`.
- Produces: `pub fn tray_line(s: &Snapshot) -> String`. Examples:
  - `"Fan 5 791 rpm · CPU 56 °C · SiliconFan"`.
  - Uses `cpu_die`, else `temp_max` labelled `Hottest`.
  - Ends with `Apple` when `controlling` is false.
  - The thousands separator is a normal space, matching the UI's `fmtRpm`.
  - Missing parts are left out; an empty snapshot gives `"SiliconFan"`.
- Produces: `pub fn build(app: &tauri::AppHandle) -> tauri::Result<Tray>`. `Tray` holds `set_line(&str)` and `set_mode(controlling_custom: bool)`.
  - Menu, in order:
    1. A disabled readout item (the line).
    2. A separator.
    3. **Open SiliconFan**
    4. **Mini window**
    5. A **Fan** submenu with check items **Auto** and **Custom**.
    6. A separator.
    7. **Quit**
- **Behaviour:**
  - **Open:** show, unminimize and focus `main`.
  - **Mini window:** show `mini` and hide `main`.
  - **Auto/Custom:**
    1. `siliconfan_client` GetConfig.
    2. Set `mode`.
    3. SetConfig.
    4. On error, emit a `toast` event `{ text, error: true }` to `main`.
  - **Quit:**
    1. Stop any active recording (flush the file).
    2. `app.exit(0)`.
  - **The single-instance callback:** the same as Open.
  - **Every metrics event:** `set_line(&tray_line(&snapshot(..)))`. The check items follow the latest config mode, read at start and after each tray change.
  - **The tooltip:** `set_tooltip` with the same line, best effort, since Tauri ignores tooltips on Linux and the readout menu item is the reliable copy.

- [ ] **Step 1: Write the failing tests** in `tray.rs`:
  - `line_full`: `Snapshot{fan_rpm:Some(5791.4), cpu_die:Some(55.6), controlling:true, ..}` gives `"Fan 5 791 rpm · CPU 56 °C · SiliconFan"`.
  - `line_hottest_fallback_and_apple`: `{temp_max:Some(48.2), controlling:false}` gives `"Hottest 48 °C · Apple"`.
  - `line_empty`: the default gives `"SiliconFan"`.
- [ ] **Step 2:** Run `cargo test -p siliconfan-app tray`. Expected: FAIL.
- [ ] **Step 3:** Implement `tray_line`, `build` and the wiring in `main.rs`. Register the single-instance plugin first, as the plugin requires.
- [ ] **Step 4:** Run `cargo test -p siliconfan-app` and `cargo clippy -p siliconfan-app -- -D warnings`. Expected: pass, clean.
- [ ] **Step 5:** Commit `feat(app): tray icon with live readout and single instance`.

### Task 4: Close-to-tray and "Minimize goes to"

**Files:**
- Create: `app/src/lib/window-behavior.ts`, `app/src/lib/window-behavior.test.ts`
- Modify: `app/src/App.svelte` (the close handler and a minimize watcher), `app/src/sheets/SettingsSheet.svelte`, `app/src-tauri/capabilities/default.json`

**Interfaces:**
- Produces: `export type CloseSetting = "tray" | "quit"` (localStorage `sf.close`, default `"tray"`).
- Produces: `export type MinimizeSetting = "taskbar" | "mini"` (localStorage `sf.minimize`, default `"taskbar"`).
- Produces: `export function onClose(setting: CloseSetting, recording: boolean): "hide" | "confirm-quit" | "quit"`.
- Produces: `export function onMinimize(setting: MinimizeSetting): "taskbar" | "mini"`.
- Produces: `export function closeSetting(): CloseSetting` and `export function minimizeSetting(): MinimizeSetting`, which read localStorage with the defaults above.

- [ ] **Step 1: Write the failing tests:**
  - `close_hides_by_default`: `onClose("tray", false)` is `"hide"`.
  - `close_hides_even_while_recording`: `onClose("tray", true)` is `"hide"`.
  - `close_quit_confirms_when_recording`: `onClose("quit", true)` is `"confirm-quit"`; `onClose("quit", false)` is `"quit"`.
  - `minimize_setting`: `onMinimize("mini")` is `"mini"`; `minimizeSetting()` with nothing stored is `"taskbar"`.
- [ ] **Step 2:** Run `npx vitest run src/lib/window-behavior.test.ts`. Expected: FAIL.
- [ ] **Step 3:** Implement the functions and wire them:
  - **Closing:** `onCloseRequested` always calls `preventDefault()`, then acts on `onClose(...)`:
    - `hide`: `win.hide()`.
    - `confirm-quit`: the existing confirm and stop-recording path, then `exit` through a new Rust command `quit_app`.
    - `quit`: `quit_app`.
  - **Minimizing:** `win.onResized` with `await win.isMinimized()`. When it's minimized and `onMinimize(...) === "mini"`:
    1. `win.unminimize()`.
    2. `win.hide()`.
    3. Show the `mini` window.
  - **Settings:** two capsules.
    - **When closed:** Keep in tray / Quit.
    - **Minimize to:** Taskbar / Mini window.
  - **Capabilities:** add `"mini"` to `windows`, plus these permissions:
    - `core:window:allow-hide`, `core:window:allow-show`, `core:window:allow-unminimize`
    - `core:window:allow-is-minimized`, `core:window:allow-set-focus`
    - `core:window:allow-start-dragging`, `core:window:allow-set-position`
    - `core:window:allow-outer-position`, `core:window:allow-available-monitors`
  - **Capabilities test:** extend `capabilities.test.ts` to assert these permissions and that `mini` is listed.
- [ ] **Step 4:** Run `npx vitest run` and `npx svelte-check --threshold error`. Expected: all pass, 0 errors.
- [ ] **Step 5:** Commit `feat(app): close to tray and minimize-to setting`.

### Task 5: Floating mini window

**Files:**
- Create: `app/src/MiniView.svelte`, `app/src/lib/spark.ts`, `app/src/lib/spark.test.ts`, `app/src/lib/mini.ts`, `app/src/lib/mini.test.ts`
- Modify: `app/src/main.ts` (mount `MiniView` when `location.hash === "#mini"`), `app/src/sheets/SensorsSheet.svelte` (use `sparkPoints`), `app/src/components/Toolbar.svelte` (a mini button), `app/src-tauri/tauri.conf.json`, `app/src-tauri/src/main.rs` (glass for every window)

**Interfaces:**
- Produces: `export function sparkPoints(v: number[], w: number, h: number): string`. It returns `""` for fewer than 2 values. Otherwise point i is at x = `i/(n-1)*w` and y = `(h-2) - ((v-lo)/span)*(h-4)`, with `span = hi-lo || 1`. That's SensorsSheet's `spark()` with 80/18/16 generalized, and SensorsSheet then calls `sparkPoints(s.v, 80, 20)`.
- Produces: `export function startPosition(saved: {x:number;y:number} | null, monitors: {x:number;y:number;w:number;h:number}[], size: {w:number;h:number}): {x:number;y:number}`. It returns `saved` if the whole window fits on some monitor. Otherwise it returns the bottom-right corner of the first monitor, inset 24 px.
- Produces: `export function miniRows(get: (role: string) => number | undefined, up: boolean): { label: string; value: string; role: string }[]`. Three rows:
  1. **Fan:** `fan.actual`, shown with `fmtRpm` and "rpm".
  2. **CPU die:** `cpu.die.max`, or **Hottest** from `temp.max` when the CPU die is missing; shown in °C.
  3. **System:** `power.system`, in W.

  When `up` is false, or a value is missing, its `value` is `"–"`.
- **Window:** a `tauri.conf.json` entry:

  ```
  {"label":"mini","url":"index.html#mini","width":340,"height":150,"decorations":false,"transparent":true,"alwaysOnTop":true,"skipTaskbar":true,"resizable":false,"visible":false}
  ```

- [ ] **Step 1: Write the failing tests:**
  - `spark_scales_and_needs_two_points`: `sparkPoints([0,10],80,20)` is `"0,18 80,2"`. `sparkPoints([5],80,20)` is `""`.
  - `saved_position_used_when_on_screen`.
  - `offscreen_position_falls_back`: saved `{x:5000,y:5000}` with one 2560×1600 monitor at 0,0 gives `{x:2560-340-24, y:1600-150-24}`.
  - `mini_rows_values`, `mini_rows_hottest_fallback`, and `mini_shows_dash_when_service_down` (all values `"–"` when `up` is false).
- [ ] **Step 2:** Run `npx vitest run src/lib/spark.test.ts src/lib/mini.test.ts`. Expected: FAIL.
- [ ] **Step 3:** Implement `spark.ts` and `mini.ts`, then `MiniView.svelte`:
  - It calls `boot()` the same way `App` does: theme, glass, `applySeeThrough`.
  - It renders the three rows (label, number, 120×24 sparkline over the last 60 s) and a status dot coloured like the toolbar pill.
  - The whole view is `data-tauri-drag-region`.
  - Double-clicking it shows `main` and hides `mini`.
  - On `onMoved`, it saves the position to localStorage `sf.mini.pos`.
  - On show, it calls `setPosition(startPosition(...))`.
- [ ] **Step 4:** Add a toolbar round button "▭" with the title "Mini window": show `mini`, hide `main`. In Rust `setup`, run `glass::enable` for every webview window, not only `main`.
- [ ] **Step 5:** Run `npx vitest run`, `npx svelte-check --threshold error` and `cargo build -p siliconfan-app`. Expected: pass, 0 errors.
- [ ] **Step 6: Verify on the desktop** (dev build plus the vite preview, as for the glass work):
  1. Open the mini window from the toolbar.
  2. Take a `spectacle` screenshot that shows the blurred wallpaper behind it.
  3. Measure `top` on the WebKit process with the main window hidden. Expected: ≤ 1.5 % of a core.
- [ ] **Step 7:** Commit `feat(app): floating glass mini window`.

### Task 6: KDE taskbar widget

**Files:**
- Create: `widget-kde/package/metadata.json`, `widget-kde/package/contents/ui/main.qml`, `widget-kde/package/contents/ui/levels.js`

**Interfaces:**
- Consumes: the D-Bus `Snapshot` from Task 2: a `QVariantMap` with the keys `fan_rpm`, `fan_max`, `cpu_die`, `temp_max`, `power_system` and `controlling`.
- Produces: the plasmoid `io.github.mocodesheavy.siliconfan`, version 0.1, `X-Plasma-API-Minimum-Version: 6.0`.
- **`levels.js` (plain functions, no `.pragma`, so they're testable from Vitest through a direct import):**
  - `fraction(v, max) -> number`: 0–1, clamped; 0 when `v` is undefined.
  - `tempColor(c) -> string`: flat colours. Below 60 → `"#40e0c4"`; below 80 → `"#ffd060"`; otherwise `"#ff5a5a"`.
  - Fan bar: `fan_rpm / fan_max`. Temperature bar: `(cpu_die ?? temp_max) / 100`. Power bar: `power_system / 30`.

- [ ] **Step 1: Write the failing test** `app/src/lib/widget-levels.test.ts`, importing `../../../widget-kde/package/contents/ui/levels.js`:
  - `fraction` clamps (`fraction(9000,7199) === 1`, `fraction(undefined,7199) === 0`).
  - `tempColor(59)` is `"#40e0c4"`, `tempColor(60)` is `"#ffd060"`, and `tempColor(80)` is `"#ff5a5a"`.
- [ ] **Step 2:** Run `npx vitest run src/lib/widget-levels.test.ts`. Expected: FAIL (no file).
- [ ] **Step 3:** Implement `levels.js`, then `main.qml`:
  - **Data:**
    - A `Timer` at 1000 ms calls `DBus.SystemBus.asyncCall` with the service, path, interface and member above.
    - On reply it stores `value` and sets `up = true`.
    - On error it sets `up = false`.
  - **Compact representation:** three 4-px-wide rounded vertical bars, each with flat colour per level, plus a temperature label when the panel's thickness allows it.
  - **Tooltip:** `toolTipMainText` "SiliconFan", and `toolTipSubText` with the lines `Fan 5 791 rpm`, `CPU 56 °C`, `System 14.8 W` and `SiliconFan in control` / `Apple in control`. When down, it's "Service not running".
  - **Click:** start `siliconfan` through `Plasma5Support.DataSource` (engine `executable`). The single-instance plugin focuses the running app.
  - **Down state:** grey bars and "–".
- [ ] **Step 4:** Run `npx vitest run`. Expected: pass. Then validate the package with `kpackagetool6 -t Plasma/Applet --install widget-kde/package` (a user-level install, no root). Expected: "Successfully installed". Then `--remove` it again.
- [ ] **Step 5:** Commit `feat(widget): KDE taskbar widget with live fan/temp/power bars`.

### Task 7: Install, uninstall, owner acceptance

**Files:**
- Modify: `packaging/linux/install.sh`, `packaging/linux/uninstall.sh`

- [ ] **Step 1: `install.sh`.**
  - Install the D-Bus policy to `/usr/share/dbus-1/system.d/io.github.mocodesheavy.SiliconFan1.conf` before the service restart.
  - Then install the widget:

    ```bash
    kpackagetool6 -g -t Plasma/Applet -u widget-kde/package 2>/dev/null || kpackagetool6 -g -t Plasma/Applet -i widget-kde/package || echo "Note: taskbar widget not installed"
    ```

  - Everything after the policy keeps working if the widget step fails.
- [ ] **Step 2: `uninstall.sh`.** Remove the widget with `kpackagetool6 -g -t Plasma/Applet -r io.github.mocodesheavy.siliconfan`, and remove the policy file.
- [ ] **Step 3: Check the installer without root.** Run `bash -n` on both scripts, then a stub dry run under `set -euo pipefail` with `kpackagetool6` stubbed to fail. Expected: the installer reaches its end.
- [ ] **Step 4: Owner runs "Install SiliconFan".** Verify:
  - `busctl call io.github.mocodesheavy.SiliconFan1 /io/github/mocodesheavy/SiliconFan1 io.github.mocodesheavy.SiliconFan1 Snapshot` returns numbers, as the owner's user.
  - Running `siliconfan` twice leaves one process.
  - The tray menu readout updates.
- [ ] **Step 5: Owner acceptance.**
  - The owner adds the widget to the panel (right-click the panel → Add Widgets → SiliconFan).
  - They check that the close button hides to the tray, and that minimize with "Mini window" opens the mini window.
- [ ] **Step 6:** Write an Outcome section in this plan and commit `build(linux): install D-Bus policy and taskbar widget; plan 7 outcome`.
