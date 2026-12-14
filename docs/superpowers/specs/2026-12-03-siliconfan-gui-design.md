# SiliconFan — GUI and Apple-silicon readings: design

Date: 2026-12-03
Status: approved by owner 2026-12-03
Extends: [2026-12-02-siliconfan-design.md](2026-12-02-siliconfan-design.md). That document still holds for everything not restated here. This one replaces its "App (Tauri, both OSes)" section and replaces its device-tree sensor patch with a read-only SMC kernel module.
Approved mockup: `.superpowers/mockups/gui-a-glass-v2.html` (git-ignored, kept locally). Earlier rounds: `gui-layouts.html` (layouts A/B/C) and `gui-a-glass.html`.

## Intent

Fan control works on Linux (Plan 3), so the owner now wants the app they will look at every day:

- It should feel like **Intel/AMD Power Gadget** from the Hackintosh world: live stacked graphs you can watch while the machine works.
- It should look **modern and Apple**, in the Liquid Glass style of macOS 26 and later.
- It should speak **Apple silicon**, not generic PC: the real chip name and codename, the core clusters by their Apple names (Avalanche and Blizzard), the GPU, the 16-core Neural Engine, and the unified memory with its type and speed.
- It should show **everything on Linux too**, as far as the hardware allows. The owner was excited to learn that the Neural Engine exists, and wants as much of the macOS picture as possible on Asahi.

## Goals

- **One main window in layout A** (owner's pick):
  - a glass sidebar of live values;
  - a toolbar;
  - three stacked live charts: Power, Clocks, Temperature;
  - a fan strip with an Auto/Custom switch.
- **Liquid Glass look:**
  - macOS uses Apple's real glass material.
  - Linux gets a CSS look-alike that matches it.
  - Light and dark both supported.
- **Apple-silicon identity:**
  - Chip card: "Apple M2", T8112, codename, process, board (J493).
  - Clusters named by their core type with a per-core load bar.
  - GPU (AGX G14G, 10 cores, max clock).
  - Neural Engine (16 cores, 15.8 TOPS).
  - Memory (8 GB LPDDR5-6400, 128-bit, 100 GB/s peak).
- **Linked hover:** pointing at any moment in any chart shows a crosshair at that second in every chart, plus one tooltip listing every value then.
- **Fan events on the timeline:** marks where SiliconFan took over and where it handed back to Apple.
- **Recording:** a Record button writes the session to CSV.
- **Fan curves:** editable by dragging points.
- **Fan control settings visible and editable:**
  - Every setting the controller uses is shown in the app, with live "why" readouts: who controls the fan, Apple's target, our demand, which curve is winning, the take-over count, the next Apple check and the ramp-down timer.
  - The settings are editable within safe bounds.
- **Everything exposed on Linux too** (owner: "whatever it takes"), including GPU clock and load and memory traffic, through the routes in "Getting everything on Linux".
- **Built-in detection, the same on both OSes:**
  - Nothing is hard-coded per Mac. The app finds the chip, clusters, fans and every SMC sensor at run time and lays itself out from what it finds.
  - Everything is live: every SMC sensor the Mac has, on Linux too, without booting macOS.

## Non-goals

- Layouts B and C, and user-built dashboards (choosing which charts exist). v1 has fixed charts with series toggles.
- **Neural Engine activity on Linux** beyond its SMC power key. There is no in-tree driver and nothing on Linux uses the engine.
- Process lists, per-app usage, network and disk graphs.
- Themes beyond system light/dark.

## Anti-goals

- **The app heats the Mac:** glass blur, glow or animation that costs noticeable CPU or GPU.
- **Glass that hurts readability:** numbers must stay legible on any wallpaper, in light and dark.
- **The app needs root.** It only talks to `siliconfand` over the socket.
- **Wrong labels:** showing a reading under a name we only guessed. Unknown SMC keys stay unnamed until confirmed on macOS.
- **Fake data:** a row with no source shows as unavailable, never as a made-up number.

## Constraints and facts (checked on this Mac, 2026-12-03)

- **Board:** device tree `apple,j493` / `apple,t8112`.
- **CPU clusters:**
  - `policy0` = cpus 0–3, MIDR part `0x032` = **Blizzard** (efficiency), max 2.424 GHz.
  - `policy4` = cpus 4–7, part `0x033` = **Avalanche** (performance), max 3.204 GHz on Linux; macOS allows about 3.5 GHz.
- **GPU:**
  - `drm/asahi`, compatible `apple,agx-g14g`, firmware 13.5.
  - Clock steps come from `/proc/device-tree/opp-table-gpu`; the top step is 1.398 GHz.
  - No fdinfo, sysfs or devfreq readings for the GPU.
- **Neural Engine:** no driver loaded (no `/sys/class/accel`).
- **Memory:** 8 GB (`/proc/meminfo` shows about 7.3 GiB usable).
- **SMC sensors now listed in the device tree:**
  - Power: Total System Power (PSTR), Heatpipe Power (PHPC), AC Input Power (PDTR), 3.8 V Rail Power (PMVR).
  - Current and voltage: AC Input Current, Charger Input Voltage, Battery Voltage.
  - Temperature: NAND Flash, Battery Hotspot, Charge Regulator, WiFi/BT Module.
  - Fan.
- **Reading SMC keys from Linux:**
  - The `macsmc` kernel driver exports `apple_smc_read`, `apple_smc_rw` and `apple_smc_get_key_info` for other kernel modules.
  - It has no "key by index" function, so the full key list can't be walked from Linux on this kernel; a key's existence and type can be checked one name at a time.
  - Module signing isn't enforced (`sig_enforce=N`).
  - `kernel-16k-devel` (Asahi repository) and `akmods`/`dkms` (Fedora) are available.
- **Liquid Glass on macOS:**
  - The `window-vibrancy` crate (tauri-apps) has `apply_liquid_glass` for macOS 26 and later. It uses private `NSGlassEffectView` and needs `"macOSPrivateApi": true`.
  - Fallback is `NSVisualEffectView`.
  - Using a private API is acceptable because the app is not distributed through the App Store.
- **Glass on Linux:**
  - WebKitGTK renders CSS `backdrop-filter` blur on the CPU and has known slow paths.
  - Tauri has no KWin window-blur hook.

## Approaches considered (how the GUI is built)

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| **1** | **Tauri 2 app: Rust side plus a Svelte 5 + TypeScript web UI. Native Liquid Glass window on macOS, CSS glass on Linux.** | One UI for both OSes and fast charts. Linux glass is imitated. | **Chosen.** It follows the owner's earlier approach A, and "modern / newest language" is met by Rust + TypeScript + Svelte 5. |
| 2 | Native SwiftUI app on macOS (true glass everywhere), Tauri on Linux | Best Mac look, but two UIs to keep in sync | Rejected: this is approach B, which the owner already turned down |
| 3 | Pure-Rust UI (egui / iced) | No web layer, but no native glass and weaker chart polish | Rejected |

How every SMC sensor reaches Linux:

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| **S1** | **Small read-only kernel module (`siliconfan_smc`) plus run-time discovery in the daemon** | Works on every Mac Asahi supports, finds keys itself, no macOS boot, no boot risk (if it fails to build, the extra sensors are missing and nothing else is affected). It does need rebuilding for each kernel, which akmods does automatically. | **Chosen:** built-in detection, universal, "whatever it takes" |
| S2 | Device-tree patch per board, with keys labelled on macOS (the earlier plan) | No kernel module, but one board at a time, needs a macOS session per model, and a bad patch can stop Linux booting | Replaced by S1 |
| S3 | Custom-built Asahi kernel | Could add anything, but means rebuilding the whole kernel on every update, with real boot risk | Rejected for SMC; it only matters for GPU clock (open question to the owner) |

Layouts considered with the owner, using mockups:
- A, Power Gadget style: **chosen**.
- B, FanControl card grid.
- C, hybrid with pages.

## Design

### Window (layout A)

- **Window:**
  - Default size 1280×820, minimum 1100×700.
  - Titlebar is hidden, with the traffic lights inset into the sidebar on macOS and the usual KDE decorations on Linux.
  - Below 1100 px the sidebar collapses to icons.
- **Sidebar** (glass, about 300 px), from top to bottom:
  1. **Chip card:** marketing name, SoC id plus codename, process and transistor count, then model and board.
  2. **Performance cluster** ("Avalanche ×4"): current clock, max clock, and four per-core load bars in Cava style.
  3. **Efficiency cluster** ("Blizzard ×4"): the same.
  4. **GPU** ("GPU · G14G"): clock and busy % where available, plus core count and max clock.
  5. **Neural Engine:** power where available, plus "16-core · 15.8 TOPS".
  6. **Unified memory:** used / total with a bar, the type, bus width and peak line, and live bandwidth where available.
  7. **Power (SMC):** whole system, heatpipe (SoC), charger in (W and A).
  8. **"All sensors ›"** opens the Sensors sheet.
- **Toolbar:**
  - time window capsule: 1 m / 5 m / 30 m / 1 h, default 5 m;
  - Record (●), which turns red and shows elapsed time while recording;
  - Pause;
  - a status pill on the right: "Apple in control", "SiliconFan in control", "Monitor only — reason" or "Service not running".
- **Charts:** each has a title, a legend that also toggles series, and a large "now" value.
  - **Power:** system, heatpipe, then CPU, GPU, ANE and DRAM once their keys exist.
  - **Clocks:** Avalanche, Blizzard, and GPU where available.
  - **Temperature:** hottest sensor, plus CPU die and GPU die once available.
- **Fan strip:**
  - big RPM readout ("Off" at 0);
  - chart of actual RPM (solid) and target (dashed);
  - Auto/Custom switch;
  - "Edit curves ›" opens the Fans sheet.
- **Unavailable rows** stay visible but dimmed, with a short reason ("not on Linux yet", "extra sensors unavailable for this kernel"). This shows the owner what is coming rather than hiding it. *(Claude's call.)*

### Sheets (glass panels that slide over the main window)

- **Fans sheet:** the curve editor from the "C · Fans & curve page" tab of `gui-layouts.html`, in glass.
  - Curve list on the left; add, delete, rename, enable or disable each curve; "highest wins".
  - Each curve has an input metric, picked from a list of the daemon's current metrics, by role where one exists.
  - A curve whose input metric isn't reported (yet) is saved but shown as "sensor missing" and never drives the fan. That is the existing `Inactive` state: a sensor never seen is not a lost sensor.
  - Chart on the right: input metric (x) against RPM (y), draggable points, add a point by double-click, remove by right-click.
  - A live dot marks where the machine is now. A dashed line shows Apple's current target.
  - Apply saves through `SetConfig`; Revert discards the edits.
- **Sensors sheet:** every metric the daemon reports, grouped by `Group`, with value, unit and a sparkline. A pin icon adds a metric as an extra series to the matching chart. Units decide the chart: W → Power, MHz → Clocks, °C → Temperature.
- **Settings sheet:**
  - appearance: system / light / dark;
  - glass: auto / reduced;
  - CSV folder;
  - about.

### Interactions

- **Linked hover:**
  - Hovering any chart draws a vertical crosshair at the same timestamp in all charts.
  - One glass tooltip shows the time ("12 s ago") and every visible series at that second.
- **Fan event marks:** an orange dashed vertical line, labelled "SiliconFan ▲" or "Apple ▼" on the taller charts.
- **Pause:** freezes the view; data keeps arriving in the background. Resume jumps back to live.
- **Time window:** changes the x-range only. It is read from the history the app already holds; nothing is refetched beyond the first load.
- **Writes** (mode switch, curve edits):
  - If the daemon refuses (user not in `wheel`/`admin`), the controls disable with the tooltip "Needs an administrator account".
  - Errors show as a toast.
- **Service not running:**
  - The charts show an empty state: "siliconfand isn't running", with a hint to install or start it.
  - The app reconnects every 2 s.

### Liquid Glass

- **macOS 26 and later:** a transparent window with `apply_liquid_glass`. The sidebar and panels are glass layers above it, with the colour tint coming from the wallpaper.
- **Older macOS:** `NSVisualEffectView`, sidebar material.
- **Linux:**
  - An opaque window. The app paints its own soft backdrop (a slow, static gradient taken from the accent colours); it does not try to see the desktop.
  - Panels use the CSS glass recipe from the mockup: translucent fill, a bright top edge, an inner hairline, and an optional `backdrop-filter` blur over that backdrop.
  - **Glass "auto" measures:** if the app's renderer uses more than the budget below with blur on, it switches to "reduced" (same look, no blur) and remembers it.
- **Contrast:** text and numbers sit on panels at least 60 % opaque in light mode and 45 % in dark mode. They must meet WCAG AA against the panel.
- **Budget:** the app uses ≤ 3 % of one core on average while visible, and about 0 % when hidden or minimised. When hidden, charts stop drawing and only the data buffers are updated.

### Data flow

```
siliconfand ──socket JSON──► Tauri Rust side ──Tauri events──► Svelte UI (stores) ──► canvas charts
                 ▲ GetHistory/SetConfig/GetSystemInfo  ◄── invoke() commands ◄──┘
```

- **Rust side:**
  - Owns one socket connection and sends `Subscribe`.
  - Forwards each `Metrics` message as a Tauri event.
  - Exposes the commands `get_history(ids, since)`, `get_config`, `set_config`, `get_system_info`, `start_recording(path)` and `stop_recording`.
  - Reconnects automatically.
- **When the app opens,** it requests 1 h of history for every charted metric, so the charts start full.
- **UI state:** a ring buffer per metric (3600 points) in Svelte stores.
- **Charts:** drawn on canvas. The library is uPlot, which is small and fast. Glow, gradients and the crosshair use its draw hooks. *(Claude's call.)*
- **CSV recording:** done by the app, not the daemon, so it writes the user's own file without root.
  - The file starts with a header row: time, then every metric id with its unit.
  - Then one row per tick.
  - Default folder: `~/Documents/SiliconFan/`.

### Daemon and core additions needed by the GUI

1. **Roles: stable names for what a reading *is*,** so the UI is the same on both OSes.
   - `MetricInfo` gains an optional `role` field (`#[serde(default)]`, so old clients and configs keep working).
   - Metrics keep their raw ids; there are no duplicate series. History, CSV and curves stay keyed by raw id.
   - The role is set by the backend, or by `core::derive` from labels or keys. Derived aggregates such as `cpu.die.max` keep their existing ids, with role equal to id.
   - The UI looks metrics up by role (plus raw ids from the Sensors sheet). Saved configs need no migration.

   | Role id | Meaning |
   |---|---|
   | `power.system` | Whole-system power |
   | `power.heatpipe` | Heatpipe / SoC power |
   | `power.cpu` | CPU power |
   | `power.gpu` | GPU power |
   | `power.ane` | Neural Engine power |
   | `power.dram` | DRAM power |
   | `power.ac_in` | Charger input power |
   | `current.ac_in` | Charger input current |
   | `clock.cluster.p` | Performance cluster clock |
   | `clock.cluster.e` | Efficiency cluster clock |
   | `clock.gpu` | GPU clock |
   | `load.core.<n>` | Per-core load |
   | `load.gpu` | GPU load |
   | `mem.used`, `mem.total` | Memory |
   | `mem.bandwidth` | Memory bandwidth |
   | `cpu.die.max`, `gpu.die.max`, `temp.max` | Already exist |
   | `fan.actual`, `fan.target` | Fan speed |

2. **Per-core load:** `procstat` adds raw id `cpu.load.core<N>` with role `load.core.<N>`; the cluster comes from cpufreq `related_cpus`. Existing `cpu.load.policyN` and `cpu.freq.policyN` ids stay; the role names their cluster (`clock.cluster.p` / `.e`).
3. **`GetSystemInfo` request** returns:
   - SoC id and board (Linux: DT `compatible`; macOS: `hw.model` and IORegistry);
   - clusters (name, core type, cpus, max clock);
   - GPU (core count, max clock);
   - ANE (cores, TOPS);
   - memory (total, type, bus width, peak bandwidth).

   Facts that can't be read live (codename, process, transistors, TOPS, LPDDR type, bandwidth, GPU core count for the board) come from a small built-in table keyed by SoC and board. It starts with `t8112`/`j493` only; unknown chips show just what can be read.
4. **Core names from MIDR part:**

   | Part | Core | Chip |
   |---|---|---|
   | `0x022`, `0x023` | Icestorm, Firestorm | M1 |
   | `0x032`, `0x033` | Blizzard, Avalanche | M2 |
   | `0x048`, `0x049` | Sawtooth, Everest | M3 |

   Unknown parts show "Efficiency" or "Performance" from the cluster's max clock.
5. **Fan control as history:** a derived metric `fan.controlling` (0 = Apple, 1 = SiliconFan) is stored in history like any other. Event marks are drawn wherever it changes, so marks exist even for the hour before the app opened.

### Hardware detection (built in, both OSes)

- **One rule:** the app draws only what the daemon reports, and the daemon reports only what it finds on this machine. Nothing is chosen by model.
  - **Sidebar:** one block per CPU cluster, however many there are (M1 Pro/Max has 3). It also shows the GPU, Neural Engine and memory if they report anything.
  - **Fan strip:** shows 0, 1 or 2 fans. With no fan (MacBook Air) it says "No fan on this Mac", curves are hidden, and the daemon is monitor-only with that reason.
  - **Charts:** a series exists only if its role exists on this machine.
- **Two-fan Macs:**
  - The curves give one demand, and each fan gets it scaled into its own min..max range.
  - "Never below Apple" applies per fan, and the controller runs per fan.
  - Unit-tested with fake fans; only the one-fan J493 is live-tested.
- **Names:**
  - Core types come from MIDR part numbers. Unknown parts show "Efficiency"/"Performance" from the cluster's max clock.
  - Chip facts that can't be read live (codename, process, ANE TOPS, memory type/peak) come from a built-in table covering M1–M4 (base/Pro/Max/Ultra).
  - Anything unknown shows only what can be read. Nothing is ever guessed.
- **Same model on both OSes:**
  - Each backend enumerates, then `core` assigns roles with the same rules (SMC key-name patterns plus labels). So a Mac shows the same rows on Linux and macOS, except where one OS truly can't read something.
- **Limits:**
  - Asahi Linux runs only on M1/M2-family Macs; macOS covers all of them.
  - Only J493 is tested; the README says "should work, untested" for the rest.

### Reading every SMC key (replaces the device-tree patch)

- **Kernel module `siliconfan_smc`** (Linux), small and **read-only**:
  - Uses the exported `apple_smc_get_key_info` / `apple_smc_read` and nothing else. It has no write path at all; fan writes stay in `macsmc_hwmon`.
  - Exposes `/sys/kernel/siliconfan_smc/`:
    - `probe`: write a list of key names, read back which exist with their type and size;
    - `read`: read many keys in one call.
  - Only root (the daemon) can use it.
  - Packaged for **akmods**, so it rebuilds automatically on every kernel update. If a build fails, the daemon falls back to the normal `macsmc_hwmon` sensors and the app shows "extra sensors unavailable for kernel X". **Boot is never affected.**
  - Installed by `install.sh`, which adds `kernel-16k-devel` and `akmods` from the repositories.
- **Key discovery** (daemon, first start and after each kernel or firmware change, cached in `/var/lib/siliconfan/keys.json`):
  1. Read `#KEY` for the total key count.
  2. Check candidate names in batches, rate-limited so the SMC stays responsive (target well under one minute in total). The candidates are:
     - built-in lists of known Apple-silicon key names, from public sources: the Stats app's per-chip lists, Asahi docs and Chromium's header;
     - a sweep of sensor-shaped names (`T???`, `P???`, `I???`, `V???`, `F???`) restricted to the characters Apple uses.
  3. Keep the keys that exist and have a numeric type (`flt`, `ioft`, `sp78`, `ui8`/`ui16`/`ui32`…).
  4. Compare the count found with `#KEY` and log the coverage.
- **Labelling:**
  - **Known names** get a label and role from the built-in list.
  - **Unknown sensor-shaped keys** are still shown and graphed, under their raw name (for example "Tp0Y"), grouped by first letter: temperature, power, current, voltage.
  - **Self-test** (optional, "Identify sensors" button in the Sensors sheet, about 2 minutes):
    - runs CPU load, then GPU load (Vulkan compute on Asahi, Metal on macOS), then memory load;
    - shows which unknown keys follow each one, so the owner can confirm "CPU", "GPU" or "DRAM" names.
    - Confirmed names are saved locally and can be contributed back to the built-in list.
- **macOS:**
  - The SMC user client can walk every key by index, so discovery there is complete.
  - IOReport adds GPU clock/load, ANE and DRAM power, and memory bandwidth where macOS 27 reports them.
  - Booting macOS is **not needed** for Linux sensors. It's only useful later, to cross-check unknown keys against `powermetrics`.
- **Fan control** is unchanged (`macsmc_hwmon` with `fan_control=1`).
- **Reading load:** up to about 150 keys at 1 Hz in one batch call. The budget is under 1 % of one core for the daemon.

### Getting everything on Linux (owner: "whatever it takes")

| Reading | Linux route | Plan |
|---|---|---|
| Every SMC sensor (die temps, CPU/GPU/ANE/DRAM power, all others) | `siliconfan_smc` read-only module plus discovery | 4 |
| CPU clocks and per-core load | cpufreq and `/proc/stat` (already there) | 6a |
| GPU load | `drm/asahi` per-client GPU time in fdinfo. A community patch exists; it's carried in our kernel, and the daemon sums it across all processes (it runs as root). | K |
| GPU clock | Our own `drm/asahi` patch: decode the G14 firmware's performance-state statistics and report `drm-curfreq` in fdinfo. A community patch already does this for M3 (G15), so it's the model to follow. | K |
| CPU memory traffic | CPU performance counters (`apple_avalanche_pmu` / `apple_blizzard_pmu` already exist) via raw events for cache-line fills, read by the daemon with `perf_event_open`. Shown as "CPU memory traffic (estimated)", in GB/s. | M |
| Whole-system memory bandwidth (CPU + GPU + ANE) | Memory-controller counters: undocumented, no Linux driver. A **research spike** with a read-only kernel module, after everything else, only once the register layout is understood from public Asahi/m1n1 work. If it can't be done safely it stays macOS-only, and the app says so. | R |
| Neural Engine | Power from the SMC (Plan 4). Linux has no in-tree ANE driver and nothing on Linux uses the engine, so its power stays about 0 W. | 4 |

- **Plan K — SiliconFan kernel** (custom Asahi kernel; the owner chose this):
  - Built locally from the Asahi kernel source package of the installed version, plus our patches: GPU fdinfo engine time and G14 `curfreq`.
  - Version-tagged `…+siliconfan`, installed **alongside** the stock kernel. The stock kernel is never removed and stays in the boot menu as the fallback.
  - **When Fedora ships a newer stock kernel,** it becomes the default. GPU clock and load then show "needs the SiliconFan kernel for X" until the owner runs a one-click rebuild launcher. A build takes about 1–2 h on this Mac; the owner can keep working meanwhile.
  - Our patches are also offered upstream to Asahi, so the custom kernel can go away once they land.
  - **Recovery** (rehearsed with the owner before the first boot): choose the stock kernel in the boot menu.
- **Plan M — CPU memory traffic estimate:**
  - Raw PMU event numbers come from public reverse-engineering notes on Apple's CPU counters.
  - Each estimate is checked against a known memcpy rate before it's shown.
- **Plan R — whole-system bandwidth research:** time-boxed. It needs the owner's go-ahead after reviewing the risk, because poking the wrong register can hang the machine. Anything learned there goes to Asahi too.

### Fan control settings (visible and editable)

- **Fan strip, main window:** status pill plus a one-line "why", for example:
  - "SiliconFan · heatpipe curve wants 3 000 rpm (Apple 1 200)";
  - "Apple · demand 1 300, needs 2/3 ticks to take over";
  - "SiliconFan · next Apple check in 42 s".
- **Fans sheet → Controller section**, with the current value, the default, the safe range, and a one-line explanation for each:

  | Setting | Default | Range |
  |---|---|---|
  | Mode | Auto (Apple) | Auto / Custom |
  | Sample rate | 1000 ms | 100–5000 ms |
  | Ramp-down delay | 10 s | 0–120 s |
  | Take-over margin | 200 rpm | 50–1000 rpm |
  | Take-over after | 3 ticks | 1–10 ticks |
  | Apple check interval | 60 s | 15–300 s |
  | Rewrite threshold | 50 rpm | 10–500 rpm |

  - The fan's min, current target, max and Apple's last target are shown read-only.
  - "Reset to defaults".
  - Changes are applied with `SetConfig`; `Config::validate` enforces the ranges.
- **Per-curve live readout:** each curve shows its input value now, the RPM it asks for, and its state (active / inactive / lost / sensor missing). The winning curve is highlighted.
- **Safety rules stay fixed and are shown, not editable:**
  - never below Apple;
  - a lost sensor means full fan;
  - Apple takes over on any exit.

  The sheet lists them under "Always on".
- **Daemon/core changes:**
  - `TAKEOVER_MARGIN_RPM`, `TAKEOVER_SUSTAIN_TICKS`, `PROBE_INTERVAL_S` and `REWRITE_THRESHOLD_RPM` move from constants into `Config`, with `#[serde(default)]` and the ranges above.
  - `FanStatus` gains:
    - `apple_target` (last Apple target);
    - `demand`;
    - `winning_curve`;
    - `over_ticks`;
    - `next_probe_s`;
    - `ramp_hold_s` (seconds left before ramping down);
    - fan `min` / `max`.

### Closing the window

- Closing the window quits the app; the daemon keeps controlling the fan either way.
- If a recording is running, closing first asks "Stop recording and quit?".
- There is no background mode on Linux; the KDE widget (Plan 7) covers glanceable readings.
- In 6a, `install.sh` also installs the app binary and a `.desktop` entry, so it shows in the app launcher.

### Build order (updates the roadmap)

- **Plan 6a — GUI on Linux** (can start now):
  - daemon roles, per-core load, `GetSystemInfo` and `fan.controlling`;
  - controller settings moved into `Config`, and the richer `FanStatus`;
  - Tauri + Svelte app with layout A, the sheets, glass, recording and linked hover;
  - tested against the live daemon on Asahi.
  - The macOS-only rows show as unavailable.
- **Plan 4 (replaced) — every SMC key on Linux:** the `siliconfan_smc` module, akmods packaging, key discovery, role rules, and the "Identify sensors" self-test. New rows light up in the app with no app change.
- **Plan 2 (now optional):** a macOS cross-check of unknown keys against `powermetrics`, folded into Plan 5.
- **Plan K — SiliconFan kernel:** GPU load and clock on Linux (custom kernel, stock kept as fallback).
- **Plan M — CPU memory traffic estimate** (PMU raw events).
- **Plan R — whole-system memory bandwidth research** (time-boxed, needs the owner's go-ahead first).
- **Plan 5 — macOS backend:** then the macOS app build, Liquid Glass window and menu-bar item.
- Plans 7 (KDE widget) and 8 (installers and publishing) are unchanged.

**Scope of the next plan:** this document is the design for all of the above. The next plan, 6a, covers only the daemon/core additions and the Linux app. Plans 4, K, M, R and 5 each get their own plan when their turn comes.

**Before 6a's app work:**
- Tauri's Linux build needs `webkit2gtk4.1-devel`, `gtk3-devel`, `libsoup3-devel` and `nodejs`/`npm` from Fedora's repositories.
- These need sudo, which Claude's shells can't use. So Claude writes `packaging/linux/dev-setup.sh` plus a desktop launcher. The owner clicks it once.
- It installs the packages, then reruns `install.sh` to put the current daemon in place (the installed one predates the Plan 3 review fixes).
- npm with a committed lockfile is accepted as a dependency source for the UI.
- The plan orders the daemon and core tasks first, so work continues until the owner has clicked it.

## Owner decisions (recorded)

- Layout A (Power Gadget style), made modern with Liquid Glass and an Apple feel.
- Show real Apple-silicon names and readings: core cluster names, chip codename, Neural Engine, memory type and speed. No generic PC labels.
- Built-in detection, not per-model sections; one universal design for both OSes.
- All live data for everything, on Linux too, "whatever it takes". So a read-only kernel module replaces the device-tree patch, and no macOS boot is needed.
- Everything exposed on Linux: a custom SiliconFan kernel for GPU clock/load (stock kernel kept as fallback), a PMU estimate of CPU memory traffic, and whole-system bandwidth as research.
- Fan control settings shown in the app.
- Clicked through the A/B/C mockups and the two glass versions; asked for the Apple naming in v2.

## Calls made by Claude (owner to check)

- Svelte 5 + TypeScript + Vite for the UI; uPlot for charts.
- Linux glass draws over the app's own backdrop rather than the desktop; it falls back to "reduced" glass if it costs too much CPU.
- Unavailable readings shown dimmed with a reason, not hidden.
- Cluster labels are core names ("Avalanche ×4"), with "performance" / "efficiency" as the subtitle. Apple uses those words too.
- CSV recording done by the app into `~/Documents/SiliconFan/`.
- Fixed three charts plus the fan strip; extra series added from the Sensors sheet.
- Roles are an optional field on each metric, not duplicate series; existing ids and saved configs are unchanged.
- Fans sheet allows adding, deleting and renaming curves and choosing their input; a missing input never drives the fan.
- Closing the window quits (asks first if recording); the app gets a launcher entry in 6a.
- Layout adapts (N clusters, 0–2 fans); chip-fact table covers M1–M4.
- The kernel module is read-only, akmods-built, and fails safe to the stock sensors.
- Unknown SMC keys are shown under their raw names rather than hidden, with an optional self-test to name them.
- Controller settings are editable within fixed safe ranges; the safety rules themselves are shown but not editable.
- The custom kernel installs beside the stock one and never replaces it; rebuilds are owner-started (1–2 h).
- Build tools are installed by a one-click setup launcher that also reinstalls the daemon.

## Left to the builder

- Svelte component structure, store design, CSS organisation.
- uPlot hook details (glow, gradient fill, crosshair sync).
- Self-test load generators and the correlation method; exact sysfs ABI of `siliconfan_smc`; the candidate-name sweep's character set and rate limit.
- Reconnect/backoff details, toast style, icon set.
- Exact Tauri window configuration per OS.
