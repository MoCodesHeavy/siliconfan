# Neural Engine Stage A (Alive) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Get the M2's Neural Engine driver bound and its firmware booted on the owner's j493 under Fedora Asahi, through an experimental add-on installer, and show its live load in SiliconFan.

**Architecture:** An out-of-tree DKMS build of the pinned upstream `ane` driver (blacklisted from autoload), a j493 DTB patched with the aurora t8112 ANE nodes and bundled by `update-m1n1` from `/etc/siliconfan/dtb`, a kernel-install hook that re-patches on each kernel, Apple's macOS 13.5 ANE firmware (SHA-pinned fetch), and launchers for every root step. SiliconFan's Linux backend reads `ane_stats` and derives `ane.load` / `ane.jobs`; the UI shows them or "driver not loaded".

**Tech Stack:** bash (launchers, hook, tests), `dtc` from Fedora repos, DKMS, upstream `tools/t8112-kit`, Rust (backend), Svelte 5 + Vitest (UI).

**Spec:** `docs/superpowers/specs/2026-12-04-neural-engine-design.md`

## Global Constraints
- Hardware target: MacBook Pro 13" M2, `apple,j493` / t8112 only. Every script refuses on any other model (`/proc/device-tree/compatible` must contain `apple,j493`).
- Claude's shells cannot sudo. Every root step is a script under `packaging/linux/ane/` that the owner double-clicks via a `.desktop` launcher, prints what it will do, and ends with "Press Enter to close." (same style as `packaging/linux/module-setup.sh`).
- Downloads need the owner's OK: driver source after Task 1's OK; the macOS 13.5 ANE firmware (~5 MB, Apple CDN, SHA-256 as pinned upstream) only with its own OK in Task 10. The macOS 27 firmware copy is dropped (spec, revised owner decision).
- Apple firmware is never committed or redistributed. `.gitignore` covers `third_party/` and `*.macho`, `*.im4p`.
- The module is never auto-loaded in this plan: `/etc/modprobe.d/siliconfan-ane.conf` contains `blacklist <module>`. Graduating to autoload is out of scope (needs the owner's OK later).
- Runtime PM is pinned on (`power/control` = `on`) for the ANE platform device before the driver probes it (udev rule).
- Boot changes need the owner's explicit OK and a written way back; the installer refuses to change boot until the macOS rehearsal marker exists.
- The stock config and DTBs are restorable: `/etc/sysconfig/update-m1n1` is backed up to `/etc/sysconfig/update-m1n1.siliconfan-orig`; `update-m1n1` itself keeps `boot.bin.old`.
- Fan safety: daemon and fan control unchanged whether `ane_stats` exists or not. No gradients in UI.
- Public issues/PRs only with the owner's OK per post. No GitHub publish of this repo.
- Driver patches live as a numbered series in `packaging/linux/ane/patches/NNNN-<slug>.patch`, applied by DKMS `PRE_BUILD`, on top of the pinned commit.

**Execution order:** Tasks 1–5 and 7–9 are code and run first. Task 10 Step 1 (firmware, with OK) is needed. Task 11 needs the firmware.

## Review Focus
1. A kernel update when `dtc` or the patch fails: the new kernel must still get its own stock DTBs bundled (boot keeps working, just no ANE) — pinned by `hook_falls_back_to_stock_on_patch_failure` (Task 4).
2. Running the installer twice, or the patcher on an already-patched DTB: no duplicate nodes, backup of the *original* sysconfig is not overwritten — pinned by `patch_is_idempotent` (Task 3) and `install_twice_keeps_original_backup` (Task 7).
3. Uninstall after a partial install (e.g. DKMS step failed): restores stock `DTBS`, runs `update-m1n1`, removes whatever exists, never errors out early — pinned by `uninstall_after_partial_install` (Task 7).
4. `ane_stats` disappearing mid-run (module unloaded) or the counter going backwards (reload): no fake 0 %, no negative %, re-baselines — pinned by `counter_reset_rebaselines` and `vanishing_stats_drop_samples` (Task 8).
5. Firmware file present but wrong (truncated download, other version): the installer must refuse before any boot change — pinned by `bad_firmware_hash_stops_before_boot_change` (Task 7).

---

### Task 1: Pin sources (owner OK gate) and record facts

**Files:**
- Create: `packaging/linux/ane/SOURCES.md`
- Modify: `.gitignore` (add `third_party/`, `*.macho`, `*.im4p`)

**Interfaces:**
- Produces: `third_party/linux-ane/` at `ae189112ed11f2033e0f8f2613a239d1ed5d4213` (Ophuscado/linux-ane, MIT, ~10 MB; contains the driver, `tools/t8112-kit`, `packaging/dt/overlays/t8112-ane.dts`, `packaging/omarchy-ane-firmware-fetch`, `packaging/omarchy-ane-smoke`); `SOURCES.md` recording URL, commit, size, licence, and the facts later tasks consume: **module that binds M2** (`ane_t6021`), the **compatible** it binds, **`ane_stats` exact text format** (`ane/ane_stats_show.c`), **firmware path and SHA-256** it requests, **smoke tool** name and how to run it.

- [ ] **Step 1:** Present to the owner: the repo, commit, size and licence above. Wait for an explicit OK. **Stop here without it.**
- [ ] **Step 2:** `git clone` into `third_party/linux-ane`, checkout the commit, record the tree SHA.
- [ ] **Step 3:** Read the sources and fill in the facts in `SOURCES.md`. Verify each fact with a `grep -n` cited in the file.
- [ ] **Step 4:** Commit `docs(ane): pin driver sources and record facts for Stage A`.

### Task 2: Prove the module builds against Fedora's kernel (unprivileged)

**Files:**
- Create: `packaging/linux/ane/build-check.sh` (runs `make -C /lib/modules/$(uname -r)/build M=<copy of third_party/linux-ane/<driver dir>> modules`, out of tree in the plan workspace, applying `patches/*.patch` first)
- Create: `packaging/linux/ane/patches/.keep`

- [ ] **Step 1:** Run `bash packaging/linux/ane/build-check.sh > <workspace>/build.log 2>&1; echo EXIT $?`.
  Expected: `EXIT 0` and a `<module>.ko` built. `modinfo <module>.ko | grep -E 'vermagic|alias'` shows `7.3.4-401.asahi.fc44.aarch64+16k` and `ane_t6021.ko` built (it won't list `apple,t8112-ane` until Task 10's patch; that's expected here).
- [ ] **Step 2:** If it fails for a reason a small, upstreamable patch fixes (missing symbol export alternatives, API rename), write `patches/0001-<slug>.patch`, ledger it, retry. If it needs kernel symbols Fedora doesn't export or a kernel rebuild: **stop and bring it to the owner** (spec: no custom-kernel branch).
- [ ] **Step 3:** Commit `build(ane): out-of-tree build check against Fedora kernel`.

### Task 3: DTB patcher

**Files:**
- Create: `packaging/linux/ane/t8112-j493-ane.dtsi` — the upstream `packaging/dt/overlays/t8112-ane.dts` values (cross-checked against aurora commit `aa125518`, read via the GitHub API) rewritten so every label reference becomes a path reference (`&{/soc/power-management@23b700000}` style, `&{/soc/interrupt-controller@23b0c0000}`), adding the `ps_ane_sys_cpu`, `ps_ane_td`, `ps_ane_base`, `ps_ane_set1..4` power-controller nodes (0xc008..0xc038) under `/soc/power-management@23b700000`, the three ANE DARTs, the mailbox at `0x26b408000`, and the ANE node at `0x26a000000` (32 MiB, IRQ 520; DART IRQ 521), all with `status = "okay"`. Our live DT has no `__symbols__`, so overlays/labels can't be used.
- Create: `packaging/linux/ane/patch-dtb.sh SRC_DIR OUT_DIR`
- Test: `packaging/linux/ane/tests/patch-dtb.test.sh` (plain bash, `assert` helper, exits non-zero on first failure; uses the real `/boot/dtb/apple/` as input and a temp OUT_DIR; skips with a clear message if `dtc` is missing)

**Interfaces:**
- Produces: `patch-dtb.sh SRC_DIR OUT_DIR` → exit 0: `OUT_DIR/apple/` holds every `t6*.dtb` and `t81*.dtb` from `SRC_DIR/apple/`, all byte-identical except `t8112-j493.dtb`, which gains the nodes. Exit ≠ 0: `OUT_DIR` is left exactly as it was (build in `OUT_DIR.new`, then swap).

Algorithm (the part the signature doesn't decide): `dtc -I dtb -O dts` the j493 DTB; if it already contains `ane@26a000000`, strip nothing and fail with "already patched" only when the *source* is patched (sources are always stock kernel DTBs); append the dtsi; `dtc -I dts -O dtb`; verify with `fdtget` that `/soc/ane@26a000000` status is `okay` and `/compatible` still contains `apple,j493`.

- [ ] **Step 1: Write the failing tests** — `patched_j493_has_ane_nodes` (fdtget: `/soc/ane@26a000000 compatible` contains `apple,t8112-ane`; `reg` starts at `0x26a000000`; mailbox and 3 DART nodes exist with `okay`), `other_dtbs_unchanged` (`cmp` each non-j493 file), `patch_is_idempotent` (run twice into the same OUT_DIR → identical j493 output, one `ane@` node), `missing_j493_leaves_out_dir_untouched` (SRC without j493 → non-zero exit, previous OUT_DIR contents intact).
- [ ] **Step 2:** Run `bash packaging/linux/ane/tests/patch-dtb.test.sh`. Expected: FAIL (`patch-dtb.sh: No such file`).
- [ ] **Step 3:** Implement `patch-dtb.sh` and the dtsi.
- [ ] **Step 4:** Run tests. Expected: all PASS. Also `dtc -I dtb -O dts OUT/apple/t8112-j493.dtb 2>&1 | grep -c Warning` — record warnings in the ledger; none may be errors.
- [ ] **Step 5:** Commit `feat(ane): j493 DTB patcher with t8112 ANE nodes`.

Note: `dtc` isn't installed yet. If it's missing when this task starts, ledger it and ask the owner to double-click the Task 7 setup launcher's `dnf install dtc` part early (Task 7 Step 1 can be done first).

### Task 4: Kernel-install hook

**Files:**
- Create: `packaging/linux/ane/14-siliconfan-ane-dtb.install` (installed to `/etc/kernel/install.d/`; runs before `15-update-m1n1.install`)
- Test: `packaging/linux/ane/tests/hook.test.sh`

**Interfaces:**
- Consumes: `patch-dtb.sh SRC_DIR OUT_DIR` (Task 3).
- Produces: hook `COMMAND KVER ...`; on `add`: `patch-dtb.sh /usr/lib/modules/$KVER/dtb $SF_DTB_DIR` (default `/etc/siliconfan/dtb`); on patch failure, copies the new kernel's stock `t6*`/`t81*` DTBs into `$SF_DTB_DIR/apple/` and logs `siliconfan-ane: DTB patch failed, using stock DTBs (no Neural Engine)` to stderr; always exits 0. On `remove`: no-op. Paths overridable by env `SF_MODULES_DIR`, `SF_DTB_DIR`, `SF_PATCH` for tests.

- [ ] **Step 1: Failing tests** — `hook_patches_new_kernel_dtbs`, `hook_falls_back_to_stock_on_patch_failure` (`SF_PATCH=false` → stock j493 copied, exit 0, message on stderr), `hook_ignores_remove`.
- [ ] **Step 2:** Run. Expected: FAIL (hook missing).
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ane): kernel-install hook re-patches DTBs on kernel updates`.

### Task 5: macOS recovery rehearsal script

**Files:**
- Create: `packaging/macos/ane/rehearse.sh` (run by the owner in Terminal on macOS, with `sudo`)
- Create: `packaging/macos/ane/RECOVERY.md` — the written way back: from macOS, `diskutil list` → find the Fedora EFI partition (the FAT one holding `m1n1/boot.bin`), `diskutil mount`, `cp m1n1/boot.bin m1n1/boot.bin.siliconfan-bad; cp m1n1/boot.bin.old m1n1/boot.bin`, unmount, reboot; plus the Linux-side `uninstall-ane.sh` path; plus how to undo a Fedora-volume security-policy change.
- Test: `packaging/macos/ane/tests/rehearse.test.sh` (runs on Linux with env override `SF_ESP` and a stub `diskutil`)

**Interfaces:**
- Produces on the ESP: `siliconfan-ane/rehearsal.ok` (date, macOS build, `boot.bin`/`boot.bin.old` SHA-256s), written only if `m1n1/boot.bin` **and** `m1n1/boot.bin.old` both exist and a dry-run copy of the swap to a temp path succeeds. Optionally (flag `--collect`) runs the upstream `collect-macos.sh` (no sudo needed for it, no network) and leaves its tarball in `siliconfan-ane/`.

- [ ] **Step 1: Failing tests** — `writes_marker_when_backup_present`, `no_marker_without_boot_bin_old`, `refuses_zero_or_several_esps` (stub `diskutil` listing two FAT partitions with `m1n1/boot.bin` → non-zero, both listed).
- [ ] **Step 2:** Run `bash packaging/macos/ane/tests/rehearse.test.sh`. Expected: FAIL.
- [ ] **Step 3:** Implement (bash 3.2 compatible: no associative arrays, no `mapfile`).
- [ ] **Step 4:** Run. Expected: PASS. `bash -n` clean.
- [ ] **Step 5:** Commit `feat(ane): macOS recovery rehearsal`.

### Task 6: (Removed: an optional capture fallback that was never needed.)

### Task 7: Setup, install and uninstall launchers

**Files:**
- Create: `packaging/linux/ane/ane-setup.sh` — `sudo dnf install -y dtc dkms kernel-16k-devel-matched` (prints the list first), then copies `packaging/macos/ane/rehearse.sh`, `RECOVERY.md` and upstream `collect-macos.sh` to the Fedora ESP's `siliconfan-ane/` so they're reachable from macOS.
- Create: `packaging/linux/ane/apply-patches.sh` (DKMS `PRE_BUILD`: `patch -p1` each `patches/*.patch` in order, fail on the first that doesn't apply)
- Create: `packaging/linux/ane/ane-load.sh` (behaviour in Task 10 Step 5; refuses if the module is already loaded) and `packaging/linux/ane/ane-unload.sh` (`modprobe -r`)
- Create: `packaging/linux/ane/install-ane.sh`, `packaging/linux/ane/uninstall-ane.sh`
- Create: `packaging/linux/ane/dkms.conf` (`PACKAGE_NAME="siliconfan-ane"`, `PACKAGE_VERSION=<pinned short sha>`, `BUILT_MODULE_NAME[0]=<module from Task 1>`, `DEST_MODULE_LOCATION[0]="/extra"`, `AUTOINSTALL="yes"`, `PRE_BUILD="apply-patches.sh"`)
- Create: `packaging/linux/ane/siliconfan-ane-modprobe.conf` (`blacklist <module>`), `packaging/linux/ane/70-siliconfan-ane-pm.rules` (`ACTION=="add", SUBSYSTEM=="platform", ATTR{of_node/compatible}=="*apple,t8112-ane*", ATTR{power/control}="on"` — match form confirmed against Task 1's compatible), `packaging/linux/ane/siliconfan-ane-journald.conf` (`[Journal]\nStorage=persistent`)
- Create: `packaging/linux/ane/*.desktop` launchers for setup, install, uninstall, load, unload (Konsole `--hold`-free style used by existing launchers)
- Test: `packaging/linux/ane/tests/install.test.sh` — runs both scripts with `SF_ROOT=<tmp>` (every absolute path is prefixed) and stub `sudo`/`dkms`/`update-m1n1`/`udevadm`/`systemctl`/`dtc` on `PATH` that log their argv.

**Interfaces:**
- Consumes: `patch-dtb.sh` (T3), hook (T4), `$SF_ESP/siliconfan-ane/rehearsal.ok` (T5), the firmware file (T10).
- Produces, in order, each printed before it happens:
  1. refuse unless model is j493 and `$SF_ESP/siliconfan-ane/rehearsal.ok` exists;
  2. firmware: verify `third_party/fw/<name>` against the SHA-256 in `SOURCES.md`, copy → `/usr/lib/firmware/<path from Task 1>`; mismatch stops before anything else changes;
  3. DKMS: copy source + patches to `/usr/src/siliconfan-ane-<ver>/`, `dkms add/build/install`; on failure stop **before** any boot change;
  4. modprobe blacklist, udev rule, journald drop-in (`systemctl restart systemd-journald`);
  5. DTBs: `patch-dtb.sh /usr/lib/modules/$(uname -r)/dtb /etc/siliconfan/dtb`; hook to `/etc/kernel/install.d/`;
  6. boot change — asks "Type YES to change the boot setup": back up `/etc/sysconfig/update-m1n1` to `.siliconfan-orig` **only if no backup exists**, set `DTBS="/etc/siliconfan/dtb"`, run `update-m1n1`; print the RECOVERY.md summary.
  `uninstall-ane.sh` does the reverse and tolerates each piece being absent: restore sysconfig from backup (or set `DTBS="/boot/dtb"` if no backup), `update-m1n1`, remove hook, `/etc/siliconfan/dtb`, rule, blacklist, journald drop-in, `dkms remove siliconfan-ane/<ver> --all`, firmware file; leaves the ESP marker.

- [ ] **Step 1: Failing tests** — `bad_firmware_hash_stops_before_boot_change`, `install_refuses_without_rehearsal`, `install_refuses_on_other_model`, `dkms_failure_stops_before_boot_change` (stub dkms exits 1 → sysconfig untouched, update-m1n1 never called), `install_sets_dtbs_and_runs_update_m1n1`, `install_twice_keeps_original_backup`, `uninstall_restores_stock`, `uninstall_after_partial_install` (only firmware + blacklist present → exit 0, both removed, sysconfig DTBS=/boot/dtb, update-m1n1 called).
- [ ] **Step 2:** Run `bash packaging/linux/ane/tests/install.test.sh`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run. Expected: PASS; `bash -n` on every script.
- [ ] **Step 5:** Commit `feat(ane): experimental installer, uninstaller and launchers`.

### Task 8: Backend — `ane.load` / `ane.jobs`

**Files:**
- Create: `crates/backend-linux/src/ane.rs`; Modify: `crates/backend-linux/src/lib.rs` (discover + read), `crates/core/src/metric.rs` (`Unit::Count`, serde `"count"`), `crates/core/src/roles.rs` if roles are assigned there
- Test: unit tests in `ane.rs`; one in `lib.rs`

**Interfaces:**
- Produces:
  - `pub fn find_stats(sys: &Path) -> Option<PathBuf>` — first `class/accel/accel*/device/ane_stats` (sorted).
  - `pub fn parse_stats(s: &str) -> Option<(u64, u64)>` — `(busy_ns, jobs)` in the format recorded in Task 1.
  - `pub struct AneLoad { prev: Option<(u64, Instant)> }` with `pub fn update(&mut self, busy_ns: u64, now: Instant) -> Option<f64>` → `Δbusy_ns / Δwall_ns × 100`, clamped to 0..=100; `None` on the first call and when `busy_ns` < previous (re-baseline).
  - `pub fn ane_infos() -> Vec<MetricInfo>`: `ane.load` "Neural Engine load", `Group::Load`, `Unit::Percent`, role `ane.load`; `ane.jobs` "Neural Engine jobs", `Group::Load`, `Unit::Count`, role `ane.jobs`.
  - `LinuxBackend` field `ane: Option<(PathBuf, AneLoad)>` set in `discover()` (infos only when stats exist); `read()` drops the field and emits nothing if the read fails.
  - Frontend role constants `aneLoad: "ane.load"`, `aneJobs: "ane.jobs"` (Task 9).

- [ ] **Step 1: Failing tests** — `parses_stats` (exact Task 1 format; e.g. busy_ns 1500000000, jobs 42), `garbage_stats_none`, `load_is_busy_over_wall` (0 then 250 ms busy over 1 s → `Some(25.0)`), `first_update_is_none`, `counter_reset_rebaselines` (lower busy → `None`, next → valid), `load_clamped_to_100`, `no_accel_means_no_ane_metrics` (lib.rs: temp sys without accel → no `ane.` ids), `vanishing_stats_drop_samples` (discover with stats, delete file, read → no `ane.` samples, no panic).
- [ ] **Step 2:** `cargo test -p siliconfan-backend-linux ane > <workspace>/t8.log 2>&1; tail -20 <workspace>/t8.log`. Expected: FAIL (unresolved module).
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --workspace` → all PASS.
- [ ] **Step 5:** Commit `feat(linux): Neural Engine load and jobs from ane_stats`.

### Task 9: UI — Neural Engine load

**Files:**
- Modify: `app/src/lib/roles.ts` (`aneLoad`, `aneJobs`), `app/src/lib/format.ts` (+test: `"count"` → integer with grouping, unit text `""`), `app/src/components/Sidebar.svelte` (ANE block), `app/src/App.svelte` (chart)
- Test: `app/src/lib/format.test.ts`, `app/src/lib/sensors.test.ts` or a new `app/src/lib/ane.test.ts`

**Interfaces:**
- Produces: `aneHeadline(load: number | undefined, power: number | undefined): { value?: string; tag?: string; sub?: string }` in `app/src/lib/ane.ts` — `{value: "37 %", sub: "0.42 W"}` when load present (sub omitted when no power); `{tag: "driver not loaded", sub: "0.42 W"}` when load missing.

UI: the sidebar ANE block shows `aneHeadline` (header right: value or tag; second line keeps `16-core · 15.8 TOPS` and appends `· <sub>`). `.off` when load missing. A fourth `ChartPanel` "Neural Engine", unit `percent`, wants `[{ role: R.aneLoad, label: "Load", color: "--ane", fill: true, missing: "driver not loaded" }]`. Flat colours only.

- [ ] **Step 1: Failing tests** — `aneHeadline` three cases above; `fmtNum(1234, "count")` → `"1 234"` (match the existing grouping style used for rpm).
- [ ] **Step 2:** `cd app && npx vitest run > <workspace>/t9.log 2>&1; tail -20 <workspace>/t9.log`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `npx vitest run` and `npx svelte-check` → PASS / 0 errors. In the mock (`app/src/lib/mock.ts`) add an `ane.load` series so the preview shows it; check in the dev preview that the block and chart render, and that with the series removed the block reads "driver not loaded".
- [ ] **Step 5:** Commit `feat(ui): Neural Engine load in sidebar and chart`.

### Task 10: Firmware (owner OK)

**Files:**
- Create: `docs/research/neural-engine.md` (sections: Setup, macOS rehearsal, First boot, First load, Debug log, Outcome)

- [ ] **Step 1: Firmware OK.** Present the 13.5 firmware fetch (source, ~5 MB, SHA-256 from `SOURCES.md`); on OK run upstream `omarchy-ane-firmware-fetch` with its output in `third_party/fw/`. Expected: SHA-256 matches. **No OK → stop.**
- (Removed: the optional capture-and-ingest fallback steps, never needed.)

### Task 11: Bring-up with the owner (no new code unless debugging needs it)

Each step is done by the owner, guided in chat; results go into `docs/research/neural-engine.md` (created in Task 10).

- [ ] **Step 1: Setup.** Owner double-clicks "SiliconFan ANE setup". Expected: `dtc`, `dkms` installed.
- [ ] **Step 2: macOS visit.** Owner boots macOS 27, runs `sudo bash rehearse.sh --collect` from the Fedora ESP's `siliconfan-ane/` (copied there by the setup launcher), reads RECOVERY.md, boots back. Expected: `rehearsal.ok` on the ESP.
- [ ] **Step 3: Install.** Owner double-clicks "Install Neural Engine (experimental)" and types YES. Expected: all six steps OK; `update-m1n1` prints `m1n1 updated`.
- [ ] **Step 4: First boot (driver still blacklisted).** Reboot. Expected: boots normally; `ls /proc/device-tree/soc | grep ane@26a000000`; `cat .../power/control` is `on`; `dmesg | grep -i -E 'dart|mbox|ane'` shows the 3 DARTs and the mailbox probing without errors. Save the dmesg excerpt to the research doc. If it doesn't boot: RECOVERY.md from macOS.
- [ ] **Step 5: First load.** Owner saves work and double-clicks "Load Neural Engine driver" (`ane-load.sh`: `sync`, `modprobe <module>`, waits 10 s, saves `dmesg` + `ane_stats` to `~/siliconfan-ane-logs/<timestamp>.log`, runs the smoke tool from Task 1, prints PASS/FAIL). Expected: `/dev/accel/accel0` exists, smoke PASS, SiliconFan shows a Neural Engine load % that moves during the smoke run.
- [ ] **Step 6: Go-deep debug loop** (only if Step 5 fails): read `journalctl -b -1 -k` after a reset; suspects in order: firmware version, power-state order, mailbox handshake, DART setup, firmware boot args. Each fix is a `patches/NNNN-*.patch` (header: what, why, t8112 evidence), rebuilt via `build-check.sh`, reinstalled via DKMS (`install-ane.sh` re-run skips the boot step when unchanged), re-loaded with the owner present. Ledger each attempt. Ending Stage A without success is the owner's call only.
- [ ] **Step 7: Outcome.** Write the Outcome section (what works on t8112, patches needed, numbers from `ane_stats` during smoke) and commit `docs(ane): Stage A outcome`. Stage B gets its own plan.
