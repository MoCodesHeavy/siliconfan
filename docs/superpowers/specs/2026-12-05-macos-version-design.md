# SiliconFan for macOS (Plan 5) — design

Date: 2026-12-05
Status: approved by the owner 2026-12-05
Extends: [2026-12-02-siliconfan-design.md](2026-12-02-siliconfan-design.md) (macOS backend, LaunchDaemon, unnotarized app) and [2026-12-03-siliconfan-gui-design.md](2026-12-03-siliconfan-gui-design.md) (Liquid Glass on macOS, built-in detection on both OSes). Where this document differs, it wins.

## Intent

The owner dual-boots the MacBook Pro 13" M2 (j493, t8112) between Fedora Asahi 44 and macOS 27 beta. SiliconFan works on Fedora: the fan kicks in earlier on their own curves, and the app, tray, mini window and KDE widget show every sensor. They want the same on macOS: the same app, the same curves and sensor names, a background service, and a one-click setup like Fedora's "SiliconFan setup".

## Goals

1. **Same readings, same IDs.** The Mac reports every metric Fedora reports, under the same metric IDs, so curves, confirmed sensor names, the UI's roles and CSV columns carry over unchanged. Plus what macOS can read and Fedora can't: GPU clock and GPU load.
2. **Same fan behaviour.** Auto (Apple) and Custom (the curves hold the fan), with the existing safety rules: a lost sensor sends the fan to maximum; Apple gets the fan back on every exit.
3. **Menu bar (owner's pick, option B of the mockups):** the KDE widget's three flat bars (fan, temperature, power), then `47° · 3 980 rpm · 6.4 W`. Same colours as the widget: fan `#40e0c4`, temperature by level (`#40e0c4` below 60 °C, `#ffd060` below 80 °C, `#ff5a5a` above), power `#ffd060`; scales fan 0–max, temperature 0–100 °C, power 0–30 W. The numbers keep a fixed width. Clicking opens the same menu as the Fedora tray.
4. **Starts at login, menu bar only;** closing the main window keeps it in the menu bar (as on Fedora).
5. **Main window and mini window as on Fedora,** with Apple's own Liquid Glass behind them on macOS 26+ (Clear/Tinted chooses Apple's clear or regular glass), `NSVisualEffectView` before that.
6. **One-click setup on the Mac** ("SiliconFan setup" on the Desktop, safe to rerun to update), plus an uninstall script.
7. **Fedora settings come along once:** the first Mac install imports Fedora's `config.toml` (curves, mode, tunables, sensor names) when the Mac has none.
8. **The Mac visit also measures** (owner's add-on via the GPU/ANE session): which SMC key carries Neural Engine power, macOS's GPU clock and power against `PP1b` and `Tg0e…Tg0r`, and whether the `Tg` keys read ~4.6 °C while the GPU sleeps on macOS too.

## Non-goals

- Neural Engine controls of any kind. Neural Engine *stats* on macOS only through the SMC key, if the Mac visit finds it (then it's named for both OSes).
- Notarization, a Developer ID, `SMAppService`, the App Store, a `.dmg`. (No paid Apple account.)
- Macs other than the j493 tested live. Code stays generic (built-in detection), untested elsewhere.
- GitHub. The code moves over the Fedora EFI partition until the owner says otherwise.
- Changes to Fedora behaviour, apart from the refactors below (which keep it identical).

## Anti-goals

- The fan left in manual mode after the service stops, crashes or hangs.
- Any write to the SMC other than the fan keys (`F<n>Md`, `F<n>Tg`) and, only if the Mac test proves it's needed, the unlock key `Ftst`.
- A Fedora regression from the shared refactors.
- The app or menu bar costing noticeable CPU (budget as on Fedora: ≤ 3 % of a core with the window visible, ~0 hidden; menu bar redraw once a second).
- Gradients anywhere (owner's rule).

## Constraints and facts

- **This machine can't build or run macOS code.** Rust here is Fedora's package (no rustup, no `aarch64-apple-darwin` target). The owner chose to write the Mac-only code on the Mac (approach C).
- **Claude runs on the Mac too.** A Claude session there writes the Mac-only code, builds, tests with the owner, and sends the work back.
- **Bridge:** the Fedora EFI partition (`/dev/nvme0n1p4`, FAT32, 499 MB, 344 MB free, mounted root-only at `/boot/efi` on Fedora). The Neural Engine rehearsal already used it both ways (`siliconfan-ane/`). From macOS: `diskutil list`, find the FAT `EFI` partition holding `m1n1/boot.bin`, `diskutil mount` it.
- **Root:** Claude's shells on Fedora can't sudo (owner runs root steps in Konsole). On macOS, root steps go through scripts the owner runs with `sudo` in Terminal.
- **Asahi's SMC sensors for this Mac** (from the live device tree, `/proc/device-tree/soc/smc@23e400000/hwmon`). On Fedora they appear as `hwmon.macsmc_hwmon.<slug(label)>`:

  | Key | Label | Group |
  |---|---|---|
  | ID0R | AC Input Current | current |
  | PDTR | AC Input Power | power |
  | PHPC | Heatpipe Power | power |
  | PMVR | 3.8 V Rail Power | power |
  | PSTR | Total System Power | power |
  | TB0T | Battery Hotspot | temperature |
  | TCHP | Charge Regulator Temp | temperature |
  | TH0x | NAND Flash Temperature | temperature |
  | TW0P | WiFi/BT Module Temp | temperature |
  | SBAV | Battery Voltage | voltage |
  | VD0R | Charger Input Voltage | voltage |
  | F0Ac (min F0Mn, max F0Mx, target F0Tg, mode F0Md) | Fan | fan |

- **All other SMC sensors** are `smc.<KEY>` on Fedora (the `siliconfan_smc` module lists every readable key; `core::smc::select` keeps sensor-shaped numeric ones; `smc_keys::known_label` names the measured t8112 ones; `asleep_below` holds the last reading of sleeping GPU die keys).
- **Other Fedora IDs the Mac must match:** `cpu.freq.policy<first cpu>` and `-max` (role `clock.cluster.e/p`), `cpu.load.total`, `cpu.load.policy<N>` (role `load.cluster.e/p`), `cpu.load.core<N>` (role `load.core.<N>`), `mem.total`, `mem.available`, `mem.used`, `swap.used`, `battery.voltage/current/power/temp`, `gpu.load` (role `load.gpu`). New on the Mac, agreed with the GPU/ANE session: `gpu.freq` (role `clock.gpu`). Cluster labels as on Fedora ("Avalanche ×4 clock").
- **Fedora-only readings the Mac leaves out** (Claude's call): the non-SMC hwmon chips (`nvme` "Composite", four `tas2764` speaker-amp temps, `macsmc_battery`, `macsmc_ac`, `tps6598x`) and the Neural Engine driver's `ane.load`/`ane.jobs`. macOS has no matching source without extra work, and they hardly affect the fans: `temp.max` (the owner's hottest-sensor curve) is driven by the CPU die keys, which read 42–54 °C at idle while those chips read 29–36 °C (measured on Fedora 2026-12-05). The UI shows them as unavailable on the Mac.
- **The daemon's Linux-only parts:** `notify.rs` (systemd, `std::os::linux`), `dbus.rs` (KDE widget), `auth.rs` (`nix::getgrouplist`, not on Apple targets; group `wheel`), paths `/run/siliconfan/siliconfan.sock` and `/etc/siliconfan/config.toml`, `main.rs` (picks `LinuxBackend`, `/sys/class/hwmon`). Everything else (`server.rs`, core, client) is portable; tokio's `peer_cred` works on macOS.
- **The app's Linux-only parts:** `glass.rs`/`kwin.rs` (already `cfg(target_os = "linux")`), `commands::SOCK`, `renderer_cpu` (reads `/proc`), and UI tags reading "not on Linux yet".
- **macOS SMC access (for the Mac session; to be confirmed there):** IOKit service `AppleSMC`, `IOServiceOpen`, `IOConnectCallStructMethod` selector 2 with an 80-byte `SMCKeyData_t`; commands 5 read bytes, 6 write bytes, 8 key by index, 9 key info; `#KEY` is the key count. Reading needs no root; writing needs root. Fan mode `F0Md` (0 auto, 1 manual), target `F0Tg` (`flt`). On recent Apple-silicon macOS, manual fan writes reportedly don't stick unless `Ftst` is set to 1 first (thermalmonitord otherwise takes the fan back); hand-back then also clears `Ftst`. Unverified on macOS 27.
- **IOReport** (`/usr/lib/libIOReport.dylib`, private, no root): "CPU Stats"/"CPU Core Performance States" and "GPU Stats"/"GPU Performance States" residencies give cluster and GPU clocks with the DVFS tables from the `pmgr` IORegistry entry; "Energy Model" gives CPU/GPU energy. Channel names on macOS 27 to be confirmed on the Mac.
- **launchd** restarts a crashed job (`KeepAlive`, throttled ~10 s) and sends SIGTERM on `bootout`, but has no "after stop" hook and no watchdog; when a job's main process exits it kills the rest of its process group unless `AbandonProcessGroup` is set.
- **Signing:** binaries linked on Apple-silicon macOS are ad-hoc signed automatically; locally built files carry no quarantine flag, so Gatekeeper doesn't block them.

## Approaches (how the work is split)

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| A | Write everything in Fedora, one Mac visit to build, fix and test | Fewest reboots, but the Mac-only code is written without a compiler | Not chosen |
| B | A probe visit first, then build in Fedora, then a second visit | Code written against real data, but two visits | Not chosen |
| **C** | **Fedora: shared code, refactors, scripts, hand-off notes. Mac: Claude there writes the Mac-only code with a compiler at hand, builds, tests with the owner** | The Mac-only code is compiled as it's written; the owner stays in macOS for a longer session; two Claudes, linked only by the hand-off notes | **Chosen by the owner** |

## Design

### Split of work

**In Fedora (this session),** all tested here:
1. Shared SMC sensor layer in core (below), Linux switched to it with identical IDs and behaviour.
2. The Asahi key table in core, so the Mac reports the 12 sensors above as `hwmon.macsmc_hwmon.*`.
3. The daemon split into shared and per-OS parts, with the Mac's paths, admin check, guard and signal handling written as portable Rust where possible (Unix APIs available on both) and unit-tested here; only the truly Mac-only calls are left as stubs for the Mac session.
4. A `crates/backend-macos` crate skeleton: the pure parts (key → metric mapping, cluster naming from core counts and DVFS tables, fan reading from raw keys, `Ftst` sequencing as a state machine) with tests; the IOKit/IOReport/Mach calls as clearly marked stubs behind small traits.
5. App: the menu-bar title and bars icon (pure Rust: text formatting and an RGBA image), `--hidden` start, OS-neutral wording in the UI, per-OS socket path.
6. Scripts: `packaging/linux/to-mac.sh`, `packaging/linux/from-mac.sh`, `packaging/macos/setup.sh` (+ Desktop launcher), `install.sh`, `uninstall.sh`, the LaunchDaemon and LaunchAgent plists; tested here with stub commands, like `test_setup.py` and the rehearsal tests.
7. `packaging/macos/HANDOFF.md`: the Mac session's instructions and test list.

**On the Mac (the Mac Claude session),** following `HANDOFF.md`: write the IOKit SMC port, fan device, IOReport, Mach CPU/memory, battery and system-info calls; the Liquid Glass hookup; build; run the setup; work through the test list with the owner; commit; send a bundle and report back.

### Shared SMC sensor layer (core)

- New `core::smc_sensors`, moved from `backend-linux/src/smc.rs`: `SmcSensors` (discover, infos, read, count), the held-reading logic for sleeping keys, and a port trait:
  ```rust
  pub trait SmcPort: Send {
      /// Every readable, non-function key with type and size.
      fn list(&mut self) -> io::Result<Vec<ListedKey>>;
      /// Raw bytes for each key that could be read; others are absent.
      fn read(&mut self, keys: &[&str]) -> io::Result<HashMap<String, Vec<u8>>>;
  }
  ```
  Linux implements it over the `/dev/siliconfan_smc` text protocol (batches of 256, as now). The Mac implements it over IOKit.
- New `core::hwmon_keys`: the table above (key, label, group, unit) and `hwmon_id(key)` → `hwmon.macsmc_hwmon.<slug(label)>`. Used only by the Mac backend; Fedora keeps reading these from hwmon. `slug` moves to core so both use one function.
- Fan IDs on the Mac: `hwmon.macsmc_hwmon.fan`, `-target`, `-min`, `-max` from `F0Ac`, `F0Tg`, `F0Mn`, `F0Mx`. A second fan (`F1Ac`…) gets the label "Fan 2" (and the first stays "Fan"); untested.

### Mac backend (`crates/backend-macos`)

- `MacBackend: Backend`. Discovery: SMC keys through the shared layer (skipping the table's keys, which it reports under their hwmon IDs), CPU clusters from `hw.perflevel*` sysctls and IORegistry (E cluster first, so cpus 0–3 = `policy0`, 4–7 = `policy4` on the j493; the Mac session confirms the order), per-core and total load from `host_processor_info`, memory from `host_statistics64` (`mem.available` = free + inactive + speculative + purgeable pages, an approximation documented in the code), swap from `vm.swapusage`, battery from `AppleSmartBattery`, cluster and GPU clocks and GPU load from IOReport.
- `system_info()`: SoC and board from IORegistry (`IODeviceTree` root `compatible`, e.g. `J493AP` → `j493`, plus `t8112`), so the existing chip and board tables apply; `SmcStatus::Active { keys }` once the SMC opens.
- Fan: `MacFan: FanDevice` over the SMC port. `read` = `F0Tg`, `F0Mn`, `F0Mx`. `set_manual` = (if needed) `Ftst=1`, `F0Md=1`, `F0Tg=rpm`, then read back; `set_apple` = `F0Md=0`, then `Ftst=0` if it was set. A write that doesn't hold on read-back is an error, which the existing `FanCtl::fail` turns into "hand back to Apple, monitor-only, with the reason". If macOS refuses fan writes altogether, the daemon runs monitor-only with the reason "macOS refused fan control" (the original spec's fallback).

### Daemon on macOS

- Same binary names: `siliconfand`, `siliconfanctl`. Same socket protocol.
- Paths: socket `/var/run/siliconfan/siliconfan.sock`; config `/Library/Application Support/SiliconFan/config.toml`; log `/Library/Logs/SiliconFan/siliconfand.log`.
- Write access: root, or a member of `admin` (`mbr_check_membership`, so nested and directory groups count). Fedora stays on `wheel`.
- LaunchDaemon `io.github.mocodesheavy.siliconfand` in `/Library/LaunchDaemons/`: `RunAtLoad`, `KeepAlive`, `ProgramArguments` `/Library/PrivilegedHelperTools/siliconfand`, log paths above.
- **Hand-back on every exit:**
  - On start: hand every fan back to Apple before anything else (as `ExecStartPre` does on Fedora; the existing `FanCtl::acquire` already does this).
  - SIGTERM/SIGINT/SIGHUP: stop, hand back (existing `Drop`).
  - Panic: a panic hook hands the fan back, then the process aborts; launchd restarts it.
  - **Guard process** (replaces systemd's `ExecStopPost` and `WatchdogSec`): at start the daemon spawns `siliconfand --guard`, which calls `setsid()` (so launchd's process-group kill doesn't take it) and reads a pipe from the daemon. The daemon writes one byte per sample tick. If the pipe closes (daemon died, any cause) the guard hands every fan back to Apple and exits. If no byte arrives for 10 s (daemon hung) it kills the daemon (SIGKILL), hands back and exits; launchd then restarts the daemon. A guard holds a lock file (`/var/run/siliconfan/guard.lock`, containing its PID), and a new daemon waits up to 5 s for an old guard's lock to clear before taking the fan, so an old guard can never undo a new daemon's take-over. If the lock is still held after 5 s, the new daemon kills that PID (SIGKILL), hands every fan back to Apple itself, then starts normally (Claude's call).
  - `siliconfand --restore-auto` as on Fedora (used by the uninstaller).
- D-Bus and systemd notifications are Linux-only and compiled out on macOS.

### App on macOS

- **Menu bar:** the existing tray (Tauri tray-icon = `NSStatusItem`) with:
  - an icon image drawn by SiliconFan each second: three 4 pt × 15 pt bars with 3 pt gaps, rounded, level-coloured, on a track (`rgba(255,255,255,.2)` in a dark menu bar, `rgba(0,0,0,.16)` in a light one), at 2× resolution. Not a template image (so colours show).
  - a title: `47° · 3 980 rpm · 6.4 W` (temperature = CPU die, else hottest sensor, as the widget does; parts the Mac doesn't have are left out; "SiliconFan" with no data; the existing `DOWN_LINE` when the service is down). Digits use a monospaced-digit font where the title API allows; otherwise numbers are padded to stable widths.
  - the same menu as on Fedora.
- **Start at login:** a LaunchAgent `~/Library/LaunchAgents/io.github.mocodesheavy.siliconfan.plist` runs `/Applications/SiliconFan.app/Contents/MacOS/siliconfan-app --hidden` at login; `--hidden` starts with no window (menu bar only). The setup installs it; the uninstaller removes it. The app hides its Dock icon while no window is open (`ActivationPolicy::Accessory`), shows it with a window (`Regular`).
- **Glass:** `window-vibrancy`'s `apply_liquid_glass` on macOS 26+, `NSVisualEffectView` otherwise; `glass_backend` returns `"macos-glass"`, which the UI treats like `"kde-blur"` (see-through). Written on the Mac.
- **Bundle:** `tauri build --bundles app`, ad-hoc signed (`signingIdentity "-"`), bundle id `io.github.mocodesheavy.siliconfan`, copied to `/Applications/SiliconFan.app`.
- `renderer_cpu`: macOS version via `proc_pid_rusage` over the app's process tree (Mac session), else 0.
- UI wording: "not on Linux yet" becomes "not available on this system".

### Getting the code over and back

- **Fedora → Mac:** `packaging/linux/to-mac.sh`, run by the owner in Konsole with sudo. Writes to `<ESP>/siliconfan-mac/`: `siliconfan.bundle` (`git bundle create … --all`), `config.toml` (copy of Fedora's), `HANDOFF.md`, `README.txt` (the two Terminal lines to start). Refuses if the work tree has uncommitted changes. Never touches anything outside `siliconfan-mac/`.
- **On the Mac:** the owner mounts the partition (one `diskutil` line from `README.txt`), starts Claude in Terminal or the desktop app and says "follow /Volumes/…/siliconfan-mac/HANDOFF.md". The Mac session clones the bundle to `~/Ai/siliconfan` (branch `plan5-macos`), works there, and commits there.
- **Mac → Fedora:** at the end the Mac session writes `<ESP>/siliconfan-mac/back/siliconfan.bundle` and `back/report.md` (what was built, test results with numbers, the ANE/GPU findings, anything left). Back in Fedora, `packaging/linux/from-mac.sh` (sudo) copies `back/` into `.superpowers/from-mac/`; Claude in Fedora fetches the branch from the bundle, reviews it and merges with the owner's OK.

### Setup on the Mac (`packaging/macos/setup.sh`)

Equivalent of Fedora's `setup.sh`. Runs as the user, asks for the password where needed; bash 3.2 compatible (macOS's own bash). Prints numbered steps; on failure: "STOPPED: … copy the messages above into Claude."
1. **Build tools,** each only if missing:
   - Apple's command-line tools: `xcode-select --install` (Apple's own installer dialog), then wait until `xcode-select -p` works.
   - Rust: rustup's official installer from `https://sh.rustup.rs` (downloads ~300 MB).
   - Node.js: the official macOS arm64 tarball from nodejs.org, checked against nodejs.org's published SHA-256, unpacked into `~/.siliconfan/node`.
   It lists what it will download and asks once (y/N) before downloading anything.
2. `cargo build --release -p siliconfan-daemon`.
3. `npm ci` and `npx tauri build --bundles app` in `app/`.
4. `sudo packaging/macos/install.sh`:
   - installs `siliconfand`, `siliconfanctl` to `/Library/PrivilegedHelperTools/` (root:wheel 755), a `/usr/local/bin/siliconfanctl` link;
   - the LaunchDaemon plist; `launchctl bootout` the old one if loaded, then `launchctl bootstrap system …`;
   - `/Applications/SiliconFan.app` (replaced);
   - the first time only: Fedora's `config.toml` from the EFI partition copy, if given, into `/Library/Application Support/SiliconFan/`.
5. As the user: the LaunchAgent (login item), then opens the app.
6. Puts "SiliconFan setup.command" on the Desktop the first time (reruns this script).
`packaging/macos/uninstall.sh` (sudo): `siliconfand --restore-auto`, bootout and remove the daemon, guard lock, plists, app, links, logs; asks before deleting `/Library/Application Support/SiliconFan` (curves).

### Mac visit test list (in `HANDOFF.md`)

1. Build passes; `cargo test` passes on macOS.
2. `siliconfanctl` lists every SMC sensor; the 12 table keys appear under their `hwmon.macsmc_hwmon.*` IDs, all others under `smc.*`; key count compared with `#KEY`.
3. Clocks, loads, memory, battery, GPU clock and load look right next to Activity Monitor and `sudo powermetrics`.
4. Fan control under the real LaunchDaemon: Custom takes the fan; the target holds for 2 minutes; Auto hands back; a direct write test tells whether `Ftst` is needed (and the code keeps only what is needed).
5. Safety: `kill -9` the daemon → the guard hands the fan back within 1 s and launchd restarts the daemon; `kill -STOP` the daemon → after 10 s the guard kills it and hands back; a lost-sensor simulation sends the fan to max; uninstall hands back.
6. Menu bar matches option B; login item works after a logout/login; window close keeps the menu bar.
7. The Fedora config was imported; curves run with the same inputs.
8. Measurements for the GPU/ANE work: the ANE power key (a Vision-framework loop on the Neural Engine vs a CPU-only loop, against `powermetrics` "ANE Power" and every `P***` key); GPU clock and power vs `PP1b` and `Tg0e…Tg0r`; whether those `Tg` keys read ~4.6 °C while the GPU sleeps. Findings go into `smc_keys.rs`' t8112 table with a measurement comment (the GPU/ANE session has finished with that file).
9. CPU budget: app ≤ 3 % visible, ~0 hidden; daemon < 1 %.

## Owner decisions (recorded)

- Claude runs on macOS; the Mac session builds and tests there (2026-12-05).
- Approach C: the Mac-only code is written on the Mac.
- Menu bar: option B (bars, then CPU °C, fan rpm and system watts).
- Add-on via the GPU/ANE session: find the Neural Engine power key and cross-check the GPU readings on the Mac.

## Calls made by Claude (owner to check)

- The EFI partition as the bridge (git bundles both ways); GitHub stays out.
- Fedora's config is imported once on the first Mac install.
- The app starts at login, menu bar only; no Dock icon without a window.
- The guard process with a 10 s heartbeat replaces systemd's watchdog and after-stop hook.
- `Ftst` is used only if the Mac test shows manual writes don't hold without it.
- Paths: `/Library/PrivilegedHelperTools/siliconfand`, `/var/run/siliconfan/`, `/Library/Application Support/SiliconFan/`, `/Library/Logs/SiliconFan/`.
- Write access on macOS: the `admin` group via `mbr_check_membership`.
- Build tools come from Apple, rustup and nodejs.org (checksum-checked), not Homebrew; the setup asks before downloading.
- Coloured menu-bar bars (not a template image).
- A second fan, if ever present, is "Fan 2"; untested.
- Fedora-only readings (NVMe, speaker amps, USB-C controllers, Neural Engine driver stats) are left out on the Mac.
- A guard lock still held after 5 s: the new daemon kills the old guard and hands back before starting.

## Left to the builder

- The exact `SmcPort` method shapes, crate layout inside `backend-macos`, and how stubs are marked.
- IOReport channel matching and DVFS-table parsing (the Mac session, against the real machine).
- How the menu-bar image is drawn (any pure-Rust RGBA drawing is fine) and refreshed.
- Test harness details for the shell scripts.
