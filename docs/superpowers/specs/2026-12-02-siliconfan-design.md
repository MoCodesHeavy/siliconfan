# SiliconFan — Design

Date: 2026-12-02
Status: draft, awaiting approval
Working name: **SiliconFan** (Claude's placeholder; owner may rename)

## Intent

The owner dual-boots a MacBook Pro 13" M2 (2022, board `j493`, SoC `t8112`) between **macOS 27 developer beta** and **Fedora Asahi Remix** (KDE Plasma 6, Wayland). It runs hot: Apple keeps the single fan at its ~1,200 RPM floor until temperatures are already high. The owner wants:

1. **The fan to kick in earlier** (cooling first; noise accepted).
2. **A FanControl-like GUI on both macOS and Linux**: every sensor and metric, tracked over time as line graphs like Intel/AMD Power Gadget, plus a fan-curve editor.
3. **A live taskbar indicator** in a Cava audio-visualizer style (animated bars).
4. **Real CPU and GPU die temperatures on Linux too**, from day one.

It is the Mac/Linux counterpart of the owner's Windows project [FanControl.DellWmiPlugin](https://github.com/MoCodesHeavy/FanControl.DellWmiPlugin), to be published as a public MIT repo under MoCodesHeavy.

## Goals

- One app, same look and behavior on macOS and Linux.
- Metrics: CPU/GPU die temps; all other SMC temps; fan RPM/target/min/max; power (W) — system, CPU, GPU, heatpipe, battery, AC; current (A); voltages; CPU clocks per cluster (E 4× up to 2.424 GHz, P 4× up to 3.204 GHz); CPU load per cluster; memory (used/available/total, swap); GPU clock **where the OS exposes it** (macOS yes, Linux no).
- Line-graph history of any metric, with selectable metrics and time window; CSV logging/export (Power Gadget-style).
- Fan curves that ramp earlier than Apple's, editable by dragging points.
- Survives kernel updates (Linux) and OS updates as far as Apple allows (macOS).

## Non-goals

- Other Mac models in v1 (code must not hard-code what can be discovered, but only `j493` is tested; DT patch only for `j493`).
- Windows. Running FanControl (Rem0o) itself.
- Quieter-than-Apple operation.
- GPU clock on Linux.

## Anti-goals

- **Fan ever below what Apple's own control would choose**, or left stuck in manual when our service dies/stops/is uninstalled.
- **Mac fails to boot** (either OS) because of us; a kernel update silently drops our sensors.
- The app/indicator noticeably heats the machine (heavy polling, GPU-hungry animation).

## Facts found (Linux side, this machine)

- Kernel `7.3.4-401.asahi.fc44.aarch64+16k`; SMC hwmon driver `macsmc_hwmon` (look up hwmon by `name`, never index).
- Fan `fan1_input/min/max/target` (min 1199, max 7199), all read-only now. Module parameter `fan_control` (bool, `N`; "Override the SMC to set your own fan speeds on supported machines"). Parameter file is runtime-writable, but attribute permissions are set at probe → needs `options macsmc_hwmon fan_control=1` + module reload/reboot. Which attributes become writable and how to return to auto: unconfirmed (spike).
- Driver exposes only SMC keys listed in the device tree under `/soc/smc@23e400000/hwmon`; each sensor is a child node `temperature-XXXX { apple,key-id = "XXXX"; label = "..."; }`. Present: temps TH0x (NAND), TB0T (battery hotspot), TCHP (charge regulator), TW0P (WiFi/BT); power PSTR (system), PHPC (heatpipe), PDTR (AC in), PMVR (3.8 V rail); current ID0R (AC in); voltages VD0R, SBAV; fan F0Ac (target key F0Tg, mode key F0Md). **No CPU/GPU die sensors listed.**
- Other sources: cpufreq `policy0` (E), `policy4` (P); `power_supply/macsmc-battery`; `/proc/stat`; `/proc/meminfo` (7.3 GiB total); nvme and tas2764 hwmon temps.
- Boot chain: `update-m1n1` (run by kernel-install hook `15-update-m1n1.install`) builds `<ESP>/m1n1/boot.bin` = m1n1 + DTBs from `$DTBS` (set in `/etc/sysconfig/update-m1n1`, now `/boot/dtb` → running kernel's dtb dir) + u-boot + `/etc/m1n1.conf`; keeps `boot.bin.old` when changed.
- Recovery: macOS is installed (dual boot); owner is present for reboots.

## Approaches considered (UI architecture)

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| **A** | **Shared Rust core + per-OS backends + Tauri app (both OSes) + KDE panel widget + macOS menu-bar item** | One codebase and identical UI; charts easy in web UI; not fully native-looking | **Chosen by owner** |
| B | Two native apps (SwiftUI / Qt-Plasma), shared config format only | Most native; ~double the UI work, two apps to keep in sync | Not chosen |
| C | Qt everywhere | Reuse with Plasma; foreign on Mac; awkward Rust↔Qt | Not chosen |

Earlier owner choices still standing: Rust privileged service (over Python); real Linux die temps via device-tree patch (over proxies only).

## Design

### Architecture

```
            ┌──────── Tauri app (user) ────────┐   ┌─ KDE panel widget (QML) ─┐
            │ dashboard · graphs · curve editor │   │ Cava-style bars          │
            └────────────────┬─────────────────┘   └────────────┬─────────────┘
 macOS menu-bar item ───────┤ (part of the Tauri app, tray API) │ D-Bus (read-only)
                             │ local socket, JSON                │
            ┌────────────────┴───────────────────────────────────┴─────────────┐
            │ siliconfand — privileged service (root)                           │
            │  core: sensor model · curve engine · fail-safe · history · CSV    │
            │  backend-linux (sysfs/hwmon, cpufreq, /proc)                      │
            │  backend-macos (IOKit AppleSMC, IOReport, host_statistics)        │
            └───────────────────────────────────────────────────────────────────┘
 Linux only: DT-patch kernel-install hook → CPU/GPU SMC temp nodes for j493
```

Rust cargo workspace: `core`, `backend-linux`, `backend-macos`, `daemon`, `app` (Tauri), plus `widget-kde/` (QML) and `packaging/`.

### Core (shared)

- **Sensor model:** each metric = id, label, group (Temperature / Power / Current / Voltage / Clock / Load / Memory / Fan), unit, value. Backends discover sensors dynamically; nothing per-index.
- **History:** in the daemon, ring buffer per metric at 1 Hz for at least 1 hour, so graphs are full when the app opens. Optional CSV logging to a file (Power Gadget-style) toggled from the app.
- **Curve engine:** curve = input metric + points (x → RPM), linear interpolation. Target = max(all enabled curves, Apple's auto target), clamped to [min, max]. Immediate ramp-up; ramp-down only after staying below for N seconds (hysteresis).
- **"Never slower than Apple":** if Apple's auto target remains readable while we're in manual mode, use it directly. If not, switch modes: stay in SMC auto until a curve asks for more than current RPM; then manual; hand back to auto once every curve falls below the RPM Apple was running. (Spike decides which, per OS.)
- **Fail-safe:** on exit/signal/panic → restore SMC auto. If a sensor used by an active curve stops reading → max fan until it returns. Watchdog-restart path also restores auto first.
- **Default curves (proposal, tunable):** CPU die max: 50 °C→1200, 60→2500, 70→4000, 80→5500, 88→7199. GPU die max: same. Heatpipe power: 8 W→1200, 15 W→3000, 20 W→4500, 25 W→6000 (starts above idle spikes of 3–9 W measured on j493). CPU load: 50 %→1200, 100 %→3000. Take-over needs 3 consecutive ticks of demand. Fallback when no die temps: heatpipe power + CPU load curves.
- **Config:** TOML, written only by the daemon on request. Starts in **Auto (Apple)** after install; owner enables curves from the app.
- **IPC:** Unix domain socket, newline-delimited JSON (requests: get metrics/history/config, set config/mode; plus a 1 Hz metrics stream). Same protocol on both OSes. Read for any local user; writes allowed only for admin users (Linux: polkit check; macOS: socket peer uid in `admin` group).

### Linux backend

- Reads macsmc_hwmon (all temp/power/current/voltage/fan), nvme/tas2764 temps, battery power_supply, cpufreq per policy, `/proc/stat`, `/proc/meminfo`.
- Fan control via macsmc_hwmon once `fan_control=1` (exact attributes per spike).
- Service: systemd unit, root, `Restart=on-failure`, `WatchdogSec=`, `ExecStopPost=` restores auto.
- Also exposes a **read-only D-Bus interface** (`io.github.mocodesheavy.SiliconFan`, system bus) with a 1 Hz `MetricsUpdated` signal, because Plasma QML can reach D-Bus but not a Unix socket.

### Linux device-tree sensor patch (j493 only)

- Kernel-install hook `/etc/kernel/install.d/14-siliconfan-dtb.install` (runs before `15-update-m1n1`): copies the new kernel's `apple/*.dtb` to `/var/lib/siliconfan/dtb/<kver>/apple/`, adds `temperature-<KEY>` nodes to `t8112-j493.dtb` with `fdtput` (package `dtc`), validates (dtc round-trip; node count +N), then points `/etc/sysconfig/update-m1n1`'s `DTBS` at that set. Other DTBs copied untouched so boot.bin stays complete.
- **On patch failure:** use that kernel's **stock, unpatched** DTBs — never old DTBs on a new kernel. Daemon detects missing die sensors; app and widget show "CPU/GPU temps unavailable — DT patch failed for kernel X"; also logged to journal.
- **Which keys:** taken from the macOS key enumeration (below) — not guessed. Before the first patched boot, check how `macsmc_hwmon` handles an unreadable key (skip vs. fail device) and add keys accordingly.
- Installer saves original sysconfig; uninstaller restores it and reruns `update-m1n1`. README documents restoring `boot.bin.old` from macOS / recovery; rehearse it once with the owner before the first patched boot.

### macOS backend

- **SMC** via IOKit `AppleSMC` user client: enumerate all keys (count key `#KEY`, index read), read temps/power/current/voltage/fans. Key enumeration on macOS is also the **source of the CPU/GPU key list for the Linux DT patch** (build step 1).
- **IOReport** (as used by `powermetrics`-style tools, no root needed for reading): CPU/GPU/ANE power, per-cluster frequency and residency, GPU frequency.
- **Memory/load:** `host_statistics64`, `host_processor_info`.
- **Fan write:** SMC keys `F0Md` (mode) / `F0Tg` (target) from the root daemon; Apple Silicon may require extra steps (e.g. a test/unlock key) — spike on macOS 27 beta. If Apple blocks fan writes on this beta: macOS runs monitor-only and says so; Linux control unaffected.
- **Service:** LaunchDaemon (root), installed by a one-time `sudo` setup script that copies the daemon to `/Library/PrivilegedHelperTools/` and a plist to `/Library/LaunchDaemons/` (KeepAlive), then `launchctl bootstrap`. No `SMAppService` (needs a paid Developer ID). On stop/uninstall: restore auto, `launchctl bootout`, remove files. Builds are ad-hoc signed; the spike in step 1 must run the daemon the same way it will ship (launchd, root, ad-hoc signed) so fan-write results count.
- **App↔daemon trust:** socket peer uid must be in the `admin` group (no code-signing requirement check, since there is no Team ID).

### App (Tauri, both OSes)

- **Dashboard:** grouped live tiles (Temperatures, Power & Current, Clocks & Load, Memory, Fans) with status line (Controlling / Auto / Monitor-only + reason).
- **Graphs:** Power Gadget-style stacked line charts; pick metrics, time window (1 min–1 h), pause, CSV export.
- **Fans:** curve editor (drag points per curve, choose input metric, enable/disable), mode toggle Auto (Apple) / Custom, live marker showing current input and resulting RPM.
- **Tray / menu bar:** macOS menu-bar item with compact live readout; on Linux the KDE widget covers this.
- Charting with a lightweight web chart library; must stay cheap (canvas, 1 Hz updates, pause when hidden).

### KDE panel widget (Linux)

- QML plasmoid, Cava-style animated vertical bars (cool→hot gradient) for a few chosen metrics, plus hottest temp and fan RPM; click opens the Tauri app. Reads the daemon's D-Bus signal. Animation throttled.
- Exact look decided with owner via mockups before building.

### Packaging

- Repo `MoCodesHeavy/siliconfan` (public, MIT).
- Linux: `install.sh`/`uninstall.sh` (cargo build; daemon, unit, D-Bus + polkit policy, modprobe option, DT hook, widget via `kpackagetool6`, app). Non-j493: warn; monitor + fan control if supported, no DT patch. RPM/COPR later.
- macOS: no notarization. Release ships an ad-hoc signed `.app` plus `install-macos.sh`/`uninstall-macos.sh` (sudo) for the daemon; README explains clearing the Gatekeeper quarantine (`xattr -dr com.apple.quarantine`) or building from source. CI builds artifacts; no Apple signing pipeline.

## Build order

1. **macOS spike:** enumerate all SMC keys + read values; identify CPU/GPU die-temp keys (load the CPU/GPU, see which move); try fan write + return-to-auto on macOS 27 beta; read IOReport.
2. **Linux spike:** enable `fan_control`, find writable attrs + return-to-auto; test unreadable-key behavior; rehearse boot.bin.old recovery with owner; one patched boot with the keys from step 1.
3. Core + Linux backend + daemon (monitor-only) + IPC + D-Bus.
4. Curves + fail-safe + watchdog on Linux; kill test (fan returns to auto); DT hook with kernel-update simulation (`kernel-install add` for current kernel).
5. macOS backend + LaunchDaemon + fan control (or monitor-only per step 1).
6. App mockups with owner → Tauri app (dashboard, graphs, curve editor, menu bar).
7. KDE widget mockups → QML widget.
8. Installers, README (incl. boot recovery), publish.

## Owner decisions (recorded)

- Purpose: cooling — fan earlier; noise accepted.
- Real CPU/GPU temps on Linux via device-tree patch, day one.
- If die keys aren't found or fan control is unsupported: continue with fallbacks (proxies / monitor-only), don't stop.
- Dual boot, macOS 27 developer beta installed, owner present for reboots and recovery.
- Both OSes; FanControl-like GUI; all sensors and metrics with Power Gadget-style line-graph tracking.
- UI approach A: shared Rust core + Tauri app + KDE widget + macOS menu bar.
- Indicator style: like the Cava audio visualizer panel widget.
- No paid Apple Developer account: macOS daemon installs via a sudo script; app ad-hoc signed, not notarized.

## Calls made by Claude (owner to check)

- Working name "SiliconFan"; repo `MoCodesHeavy/siliconfan`.
- Fan never below Apple's own choice in custom mode.
- DT patch failure → boot stock DTBs of the new kernel; app/widget report it.
- Starts in Auto after install.
- Non-j493: no DT patch, rest works if supported.
- IPC: Unix socket + JSON on both OSes; extra read-only D-Bus on Linux for the widget.
- History kept in the daemon (≥1 h at 1 Hz) so graphs are full on open.

## Left to the builder

- Crate choices (`tauri`, `serde`, `toml`, `zbus`, `nix`; IOKit/IOReport bindings), chart library.
- Exact DTBS redirection mechanism, within the constraints above.
- Socket paths, JSON message shapes, sparkline/animation details.
