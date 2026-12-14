# SiliconFan on macOS: hand-off for the Mac Claude session

You are a Claude session on the owner's M2 MacBook Pro (j493, t8112), running macOS 27.
SiliconFan is the owner's fan-control and sensor app. It already runs on Fedora Asahi Linux on
this same Mac. A Claude session in Fedora wrote everything that could be written and tested
without a Mac. Your job is the macOS-only code, the build, the tests with the owner, and sending
the work back. Read this file to the end before you start.

## Round 3 (2026-12-05): CPU again. Do this, not round 2 or sections 1–8

Round 2 is merged into `main` (34a4189). Fedora then made these changes:

- `08436e3`, `dfab050`: app: a window gets metrics only while it is visible and not minimized
  (an error from `is_visible()` now counts as hidden), and each page listens only for its own
  window's metrics. Before `dfab050`, every page got every window's metrics, so the hidden main
  page re-rendered while the mini window was open. Visibility changes are logged
  (`siliconfan: window main shown`).
- `08436e3`: the mini window, while hidden, is parked on `about:blank` (its page is unloaded)
  and reloads when shown. The toolbar's clock runs only while recording.
- `b7d125c`: a chart scrolled out of view skips its redraw.
- `fd14330`: `SILICONFAN_PROFILE=1` makes the daemon log, once a minute, its per-tick wall time
  split into discover / read / rest and its own CPU %.
- `69db5fb`: review fixes (guard in its own process group, setup and install retries).

Section 0's rules still apply. Steps:

1. **Code:** `git fetch origin && git switch plan5-macos && git merge --ff-only origin/main`.
2. **Build and install:** `cargo test --workspace`, then `packaging/macos/setup.sh`.
3. **CPU, same method as round 2** (CPU-time deltas per pid over 30 s windows, app = app + its
   WebKit helpers, listing each). Fill in:

   | | Round 2 | Now | Target |
   |---|---|---|---|
   | App, all windows hidden (login item) | 1.1–1.6 % (sometimes ~6 %) | | ~0 % |
   | App, main window visible | 6.8–7.3 % | | ≤ 3 % |
   | App, mini window visible | — | | ≤ 2 % |
   | Daemon | 1.5–1.7 % | | < 1 % |

   For the hidden case, check the app log for `window … shown` lines: there must be none
   while no window is on screen. If the ~6 % comes back, `sample` the app and WebContent
   processes for 10 s and keep the output.
4. **Daemon profile:** boot out the service (admin dialog, as in round 2), run the release
   daemon by hand as root with `SILICONFAN_PROFILE=1` and the cpu-load curve active, for
   3 minutes, then put the service back. Copy the three `siliconfand profile:` lines into the
   report. If `rest` is most of the time, `sample siliconfand 10` during the run and keep it;
   if `discover` is large, say so (the 10 s rediscovery is the suspect).
5. **Look checks still open from round 2, with the owner watching:**
   - menu bar follows the fan within ~2 s during a 20 s CPU load;
   - "–" in the menu bar at once when the daemon stops (stop it with the service bootout in
     step 4, while the app runs).
6. **Send back** as section 7 (`back/report.md` with the table, profile lines and samples).

## Round 2 (2026-12-05): CPU re-test (done, see its report)

Round 1 is merged into `main` on Fedora. Fedora then made these changes (the first four for test 9, CPU budget):

- `1edc819`: chart fills are a flat tint (the gradient is gone).
- `b368591`: app, all windows hidden: a moving menu-bar bar redraws at most once per 2 s
  (`MIN_GAP_S`); a lost or new reading still redraws at once. No metrics JSON is built while no
  window is shown.
- `325aaa2` and `228e47b`: daemon: SMC keys outside a "fresh" set are read every 5th tick
  (`SLOW_EVERY`) and repeat their last value in between. The fresh set, read every tick: curve
  inputs, CPU/GPU die temperatures (labels starting "CPU " / "GPU "), metrics with a role, and
  "CPU power (…)" parts. The other temperatures feed `temp.max` up to 4 s late (owner's choice).
  A key that fails to read is lost at once; an SMC error drops every held value.
- `2f3e9e3`: a window that missed the metric list (its page wasn't listening yet) asks for it
  with `get_info`, so it never opens with no sensors.

Section 0's rules still apply. Steps:

1. **Code:** in the existing `~/Ai/siliconfan` (its `origin` is this bundle's path):
   ```bash
   git fetch origin
   git switch plan5-macos
   git merge --ff-only origin/main
   ```
   (`main` contains round 1's commits, so this fast-forwards.) If the clone is gone, use
   section 1 with `branch.txt`, which now says `main`.
2. **Build and install:** `cargo test --workspace`, then `packaging/macos/setup.sh` (section 4;
   the Mac config already exists, so it is kept).
3. **CPU, same method as round 1** (`top -l 2 -stats pid,command,cpu`, several samples, with the
   cpu-load curve active as before). Fill in this table for `back/report.md`:

   | | Round 1 | Now | Target |
   |---|---|---|---|
   | App, window hidden | 0.8–1.9 % | | ~0 % |
   | App, window visible | 3.0–3.2 % | | ≤ 3 % |
   | Daemon | 1.9–2.4 % | | < 1 % |

   Also measure `Backend::read` per tick again (round 1: 10–11 ms CPU). The `read_cost`
   example doesn't call `keep_fresh`, so as it stands it reads every temperature each tick;
   give it the daemon's set (or time the daemon itself) and count keys read on a normal tick
   and on a 5th tick.
4. **Safety re-checks** (from test 5, the parts this change touches):
   - In Custom, `siliconfanctl history temp.max` and `history cpu.die.max` have a point every
     second, and the fan follows a CPU load within ~1–2 s as before.
   - Point a curve at a slow key (any `smc.V…` voltage from `siliconfanctl metrics`) in Custom: `history` for it now
     has a point every second (curve inputs become fresh). Then point the curve at a
     nonexistent `smc.Txxx` after it was seen once: the fan goes to max.
   - `sudo kill -9 $(pgrep -x siliconfand)` in Custom: the fan is back with Apple within 1 s.
5. **Look:** chart fills are flat (no fade). Open the window from the menu bar after a
   login (app started hidden): every sensor is listed. The menu bar still follows the fan within ~2 s,
   and a lost reading shows "–" at once.
6. *(Removed: the Plan R memory-bandwidth research step is no longer used.)*
7. **Send back** as section 7, but with the range from `main`:
   ```bash
   mkdir -p "$EFI/back"
   git bundle create "$EFI/back/siliconfan.bundle" origin/main..plan5-macos
   ```
   (only if you committed anything; otherwise skip the bundle), and overwrite
   `$EFI/back/report.md` with this round's results, listing the `research/` files. The old `back/` files are round 1's and
   were already imported. Then the owner boots Fedora and runs
   `sudo packaging/linux/from-mac.sh`.

## 0. Rules (the owner's, not negotiable)

- No GitHub repo, no `git push`, no remote of any kind. The work travels only as git bundles on
  the EFI partition.
- Downloads need the owner's OK first (the setup script asks; anything else, ask in chat).
- **Fan safety:** a curve whose input sensor goes missing sets the fan to max, and Apple gets
  the fan back on every exit (normal stop, signal, panic, crash, hang, uninstall). Never weaken
  this to make a test pass.
- No gradients anywhere in the UI.
- No Neural Engine controls in the fan app. Neural Engine stats on macOS are out of scope
  unless the owner asks. The ANE *power key* measurement in section 6 is in scope.
- Root steps run through scripts the owner starts with `sudo` in Terminal; ask them to run the
  command and paste the output back.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (or your
  own model's line, if you are a different model).

## 1. Get the code

The partition is mounted (README.txt explains how); below, `$EFI` is its folder, e.g.
`/Volumes/EFI/siliconfan-mac`.

```bash
git clone "$EFI/siliconfan.bundle" ~/Ai/siliconfan
cd ~/Ai/siliconfan
git switch -c plan5-macos "origin/$(cat "$EFI/branch.txt")"
```

Then read, in this order:
- `docs/superpowers/specs/2026-12-05-macos-version-design.md` (the design the owner approved),
- `docs/superpowers/plans/2026-12-05-plan5-macos.md` (what Fedora built; its "Global
  Constraints" bind you too),
- `.superpowers/sdd/…` is not in the bundle; the "Rulings" the Fedora session made are listed
  in its final commit messages and in section 8 below.

## 2. What already exists (tested on Linux)

- `crates/core/src/smc_sensors.rs`: the shared SMC sensor layer (`SmcPort` with `list`/`read`,
  `SmcSensors`, held readings for sleeping GPU keys).
- `crates/core/src/hwmon_keys.rs`: the 11 Asahi keys reported as `hwmon.macsmc_hwmon.*`, plus
  fan naming.
- `crates/backend-macos/`: `MacBackend`, `MacFan`, `IokitSmcPort`, cluster/load/memory/board
  logic, all against the traits in `src/os.rs`, with fakes in `src/fake.rs`. **Only
  `src/os_stub.rs` talks to macOS**, and every function there returns "MAC: not written yet".
- `crates/daemon/src/guard.rs`: the guard process (heartbeat pipe, lock file, panic hook),
  already wired for macOS in `crates/daemon/src/main.rs` (`mod os`, macOS branch).
- `crates/daemon/src/platform.rs`: the macOS paths; `auth.rs`: the `admin` check via
  `mbr_check_membership`.
- `app/src-tauri/src/menubar.rs`: the menu-bar title (`47° · 3 980 rpm · 6.4 W`) and the
  coloured bars image (option B, the owner's pick); `tray.rs` shows them on macOS.
- `packaging/macos/`: `setup.sh`, `install.sh`, `uninstall.sh`, both launchd plists, the Desktop
  `.command` template, and their tests (`tests/test_mac_setup.py`).

None of the macOS-only code has ever been compiled. Expect compile errors in the
`#[cfg(target_os = "macos")]` parts; fixing them is part of your job.

## 3. Write the macOS parts

`grep -rn "MAC:" crates app/src-tauri/src` lists every place. Each has a comment naming the
API. The full list:

1. `crates/backend-macos/src/os_stub.rs`, `RealSmc`: open `AppleSMC`, then key count, key by
   index, key info, read, write through `IOConnectCallStructMethod` selector 2 with the 80-byte
   `SMCKeyData_t`. Confirm the attribute bits `ATTR_READ` (0x80) and `ATTR_FUNCTION` (0x10)
   in `src/os.rs` against real keys. Writing needs root (the daemon is root).
2. `os_stub.rs`, `RealHost`: `hw.perflevel*` sysctls (confirm CPUs 0–3 are the efficiency
   cores, so `policy0` is the E cluster as on Fedora), `host_processor_info`,
   `host_statistics64`, `vm.swapusage`, `AppleSmartBattery`, IOReport clocks and GPU busy (with
   the DVFS tables from `pmgr`), and the IODeviceTree `compatible` strings (root, then
   `arm-io`).
3. `crates/daemon/src/auth.rs`: compile the `mbr_check_membership` path; check the owner is
   allowed and a standard user is not.
4. `crates/daemon/src/main.rs`, macOS `mod os`: compile; nothing else should be needed.
5. `crates/backend-macos/src/fan.rs`, `NEEDS_FTST`: set it from test 4 below.
6. `app/src-tauri/src/main.rs`: the Dock icon (`ActivationPolicy::Accessory` while no window is
   shown, `Regular` with one) and Liquid Glass (`window-vibrancy`'s `apply_liquid_glass` on
   macOS 26+, `NSVisualEffectView` before; `glass_on` returns `"macos-glass"`, which the UI
   already treats as see-through). Adding `window-vibrancy` is a download: ask first.
7. `app/src-tauri/src/menubar.rs`, `menu_bar_is_dark`: read the real menu-bar appearance and
   redraw when it changes.
8. `app/src-tauri/src/commands.rs`, `renderer_cpu`: a macOS branch with `proc_pid_rusage`.
9. `app/src-tauri/tauri.conf.json`: macOS bundle settings: `"macOS": { "signingIdentity": "-" }`
   under `bundle`, identifier `io.github.mocodesheavy.siliconfan` (already set), and the
   `siliconfan-app` binary name the LaunchAgent starts
   (`/Applications/SiliconFan.app/Contents/MacOS/siliconfan-app`).

Work test-first where the logic is yours (new parsing, new maths); for raw OS calls, a test
that runs on this Mac and checks a plausible range is enough (for example, `#KEY` > 1000, the
efficiency cluster's max clock between 2000 and 2500 MHz).

## 4. Build and install

```bash
cargo test --workspace
packaging/macos/setup.sh --config "$EFI/config.toml"
```

`setup.sh` lists any missing build tools, asks once (y/N) before downloading, builds, then runs
`sudo packaging/macos/install.sh` (the owner types their password), installs the login item and
opens the app. `config.toml` is the owner's Fedora fan setup (Custom mode, a "cpu" curve on
`temp.max`); it is imported only if no Mac config exists yet.

## 5. Test list (with the owner)

Record every result, with numbers, for `back/report.md`.

1. **Build and tests:** the build passes; `cargo test --workspace` passes on macOS;
   `python3 -m unittest discover -s packaging/macos/tests` passes.
2. **Sensors:** `siliconfanctl metrics` lists every SMC sensor. The 11 table keys and the fan
   appear as `hwmon.macsmc_hwmon.*` (e.g. `hwmon.macsmc_hwmon.heatpipe-power`,
   `hwmon.macsmc_hwmon.fan`), never as `smc.PHPC` etc.; everything else as `smc.<KEY>`. Compare
   the number of keys with `#KEY`.
3. **Readings vs macOS's own:** cluster clocks, CPU loads, memory, battery, GPU clock and GPU
   load next to Activity Monitor and `sudo powermetrics --samplers cpu_power,gpu_power -i 1000 -n 5`.
4. **Fan control under the real LaunchDaemon:**
   - `siliconfanctl mode custom`: `siliconfanctl status` shows SiliconFan in control.
   - Hold: sample `siliconfanctl history hwmon.macsmc_hwmon.fan-target` and `…fan` every 10 s
     for 2 minutes. The target must stay where the curve puts it.
   - `siliconfanctl mode auto` hands back (status shows Apple).
   - **`Ftst` test:** with `NEEDS_FTST = false`, does a manual target hold for 2 minutes? If
     macOS takes the fan back (`F0Md` returns to 0 or the target drifts), set `NEEDS_FTST = true`
     and repeat. Keep only what is needed, and say which in the report.
   - If macOS refuses fan writes altogether, the daemon must run monitor-only with the reason
     shown; report that instead.
5. **Safety:**
   - `sudo kill -9 $(pgrep -x siliconfand)` while in Custom: within 1 s the guard hands the fan
     back (`F0Md` = 0); `sudo launchctl print system/io.github.mocodesheavy.siliconfand` shows a
     new pid within ~10 s.
   - `sudo kill -STOP $(pgrep -x siliconfand)`: after 10 s the guard kills the daemon and hands
     back; launchd restarts it.
   - `sudo kill -9 <guard pid>` (the second `siliconfand`, `pgrep -fl "siliconfand --guard"`)
     while in Custom: at the next tick the daemon hands the fan back and exits; launchd restarts
     it with a new guard.
   - `sudo launchctl bootout system/io.github.mocodesheavy.siliconfand` while in Custom: the fan
     is back with Apple (the daemon's own hand-back, and the guard's when the pipe closes).
     Check the guard survived launchd's process-group kill long enough to do it (its log line
     "DaemonGone; hand-back done" in `/Library/Logs/SiliconFan/siliconfand.log`).
   - Lost sensor: point a curve at a sensor ID that then disappears (for example, edit the
     config to use a nonexistent `smc.Txxx` after it was seen once, or stop a key in a test
     build). The fan must go to max.
   - `sudo packaging/macos/uninstall.sh`: the fan is back with Apple, everything is removed,
     and the curves are kept unless the owner says y. Reinstall with `setup.sh` afterwards.
6. **Menu bar and login:** the menu bar shows the three bars and `47° · 3 980 rpm · 6.4 W`
   (option B), in colour, in light and dark menu bars. The menu matches Fedora's tray. After a
   logout and login, SiliconFan is in the menu bar with no window and no Dock icon. Closing the
   window keeps the menu bar item.
7. **Config import:** the Fedora curves are there and run on the same inputs (`temp.max`).
8. **Measurements** (section 6).
9. **CPU budget:** app ≤ 3 % with the window visible and ~0 % hidden; daemon < 1 %
   (Activity Monitor or `top -l 2 -stats pid,command,cpu`).

## 6. Measurements for the GPU / Neural Engine work

These go into `crates/core/src/smc_keys.rs`, the `T8112_NAMED` table, each with a comment
giving the numbers and the date. The Fedora GPU/ANE session has finished with that file, so
editing it is fine.

**Neural Engine power key.**
1. Write a small Swift script that runs a Vision request on the Neural Engine in a loop for 60 s
   (for example `VNClassifyImageRequest` on a bundled or generated image; Vision is part of
   macOS, so this needs no download). Then run it again for 60 s with CPU only (set the
   request's compute device to the CPU, or `usesCPUOnly = true` on older SDKs).
2. During both runs and during 60 s of idle, log
   `sudo powermetrics --samplers ane_power,cpu_power,gpu_power -i 1000` and every `P***` key
   from `siliconfanctl metrics` (once per second).
3. The key that follows powermetrics' "ANE Power" in the Neural Engine run, and stays flat in
   the CPU-only run, is the ANE power key. Add it as `("PPxx", "ANE power")` with the
   measurement comment.

**GPU cross-check.** Under a GPU load (any Metal demo or a browser WebGL page the owner picks),
compare powermetrics `gpu_power` frequency and power with `PP1b` and `Tg0e`, `Tg0f`, `Tg0m`,
`Tg0n`, `Tg0q`, `Tg0r`. Also record whether those `Tg` keys read about 4.6 °C while the GPU
sleeps (as they do on Fedora). Note the agreed GPU IDs: `gpu.load` (role `load.gpu`) and
`gpu.freq` (role `clock.gpu`); the Clocks chart shows a GPU line only when there is data.

## 7. Send the work back

1. Commit everything on `plan5-macos` (small commits are fine).
2. Write the bundle and the report:
   ```bash
   mkdir -p "$EFI/back"
   git bundle create "$EFI/back/siliconfan.bundle" "origin/$(cat "$EFI/branch.txt")..plan5-macos"
   ```
   and `$EFI/back/report.md`: what you built, each test item's result with numbers, the
   measurements, the `NEEDS_FTST` finding, and anything left undone.
3. Tell the owner to boot Fedora and run `sudo packaging/linux/from-mac.sh` there; the Fedora
   Claude session reviews and merges from that bundle.

## 8. Calls the Fedora session made (check them on the real machine)

- Core names on macOS come from the SoC (t8112 → Blizzard/Avalanche); macOS has no MIDR.
- `Host::compatible` returns the root's strings, then `arm-io`'s (the SoC id is on `arm-io`).
- `fan_count` uses `FNum`, else probes `F<i>Ac`; `restore_apple` writes `F<i>Md=0` for every fan,
  then `Ftst=0` if that key exists.
- The guard confirms it holds its lock (one byte on its stdout) before the daemon may take the
  fan; if it can't, the daemon stays monitor-only. If the guard dies later, the daemon hands
  back and exits so launchd restarts both. The lock file is 0600. A lock still held after 5 s:
  the new daemon kills that pid only if it is a `siliconfand`, and hands back either way.
- The guard allows 60 s for the first heartbeat (the first discovery lists every SMC key), then
  10 s.
- `MacFan::read` reports an error while manual if `F<i>Md` is no longer 1 or the target moved,
  so the daemon notices macOS taking the fan back. After 3 fan errors in a row the daemon stays
  monitor-only (reason shown) until the fan mode or config changes; this applies on Fedora too.
- SIGHUP also stops the daemon cleanly (with hand-back), on both systems.
- `setup.sh` installs rustup with `--no-modify-path` and puts `~/.cargo/bin` and
  `~/.siliconfan/node/bin` on its own PATH only.
- The Fedora-only readings (NVMe, speaker amps, USB-C controllers, Neural Engine driver stats)
  are left out on the Mac: those rows simply don't appear. Readings the UI already marks as
  missing now say "not available on this system".
