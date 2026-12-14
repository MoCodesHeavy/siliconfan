# Neural Engine on Fedora Asahi — t8112 / j493 bring-up log

Driver: Ophuscado/linux-ane `ae189112ed11` (`ane_t6021`), SiliconFan add-on `packaging/linux/ane/`.
Kernel: 7.3.4-401.asahi.fc44.aarch64+16k. Stub firmware 13.5. ANE firmware: macOS 13.5 `h14_ane_fw_bia_j4xx.macho` (sha256 af587dfa…f0dd).

## Capture
Not needed (driver receipt 2026-10-01-t8112-optin: revision from eFuse, tunables in the driver).

## Setup and macOS rehearsal (2026-12-04)
- Setup: dkms 3.4.4, kernel-16k-devel-matched installed; `m1n1/boot.bin.siliconfan-stock` saved.
- macOS 27: rehearsal OK (a plain `diskutil mount disk0s4` failed without sudo; the script runs under sudo).

## Install (2026-12-04)
- DTBS → `/etc/siliconfan/dtb` (51 DTBs, j493 patched), backup of the stock config kept, `update-m1n1` rebuilt `boot.bin` on nvme0n1p4.
- DKMS `siliconfan-ane/ae189112ed11` installed for 7.3.4-401; blacklisted.

## First boot with the patched device tree (2026-12-04 15:31, driver off)
- Booted normally. First time stock drivers touched ANE hardware on a T8112.
- `apple-dart` bound all three ANE DARTs:
  `26b800000/26b810000/26b820000.iommu: DART [pagesize 4000, 16 streams, bypass support: 1, bypass forced: 0, locked: 0, AS 36 -> 36] initialized`
- `platform 26a000000.ane: Adding to iommu group 13`; no driver bound (blacklist works); `power/control` = `on` (udev rule works).
- `26b408000.mailbox` bound to `apple-mailbox`.
- All seven ANE power states (`power-controller@c008..c038`) bound to `apple-pmgr-pwrstate`.
- No new warnings or errors (the 8 error/fail lines are the same unrelated ones as earlier boots: avd firmware, kbd backlight, dcp pmu read, module signature).
- Persistent journal: previous boots readable.

## First load (2026-12-04 15:36)
Default params, owner present. The probe refused before touching the engine:

    ane_t6021 26a000000.ane: error -ENODEV: PWGATE closed (word 0x30000000,
    ane_cpu 0x1f0003ff); refusing before any engine read

No freeze, no `/dev/accel`, smoke exit 2. Log: `~/siliconfan-ane-logs/20261204-153612.log`.

Why: the gate word at set+0x8b8 (phys 0x23b7248b8) has bits 29:28 set. On
macOS the kext's `EnableANEClocksAndPower` (type 0x70) writes 0 there and waits
for 29:28 to clear before raising the power states; power-off does the
reverse and writes 0x30000000 back (upstream receipt
`2026-10-01-t8112-ane`, power-on/power-off rows). The pinned driver only reads
the gate and refuses, by design. Nobody has yet opened it on Linux on T8112.


## Gate-open patch (next load)
`packaging/linux/ane/patches/0001-t8112-pwgate-open.patch` adds the module
parameter `pwgate_open` (default 0 = read only, as upstream). With
`pwgate_open=1` the probe writes 0 to set+0x8b8 before the genpd raise of the
power states (the kext's order) and polls up to 10 ms for bits 29:28 = 0. If the
gate stays shut, the old word is written back and the probe refuses with
nothing else touched. It also maps the set window once (a second
`devm_of_iomap` of a requested region would fail). Builds clean against
7.3.4-401 (`build-check.sh`). Not tried on hardware yet.

The DKMS version now carries the patch series (`<commit>.p<sha8>`), and
`update-ane-driver.sh` ("Update Neural Engine driver" launcher) reinstalls only
the driver: no boot or device-tree change. The steps are Update, Unload (the
refused module from the first load is still resident), then "Load Neural Engine
driver, open power gate".

## Second load: it runs (2026-12-04 15:48)
`pwgate_open=1`, driver `siliconfan-ae189112ed11.p23fd993e`. No freeze.

    PWGATE opened: 0x30000000 -> 0x0
    fwload: chip revision 0x11 (fuse 0x23d2c8060: 48300000 00000002)
    BOOT-PHASE ... cpu_started=1 fw_alive=1 booted=1 CPU_STATUS=0x2c
    chman: table VALIDATED (mismatch mask 0x0)
    loaded ane_t6021 ... DRM major 2 minor 0; ABI 2; legacy_only=1 chman_ok=1 booted=1; state HELD
    omarchy-ane-smoke: add-fixture on t8112: 20/20 calls bit-exact, min 0.174 ms, median 0.180 ms

`/dev/accel/accel0` exists; `ane_stats` after the smoke: `busy_ns 3596947`,
`jobs 20`. First known run of the M2 (T8112) Neural Engine under Linux with
this driver. The module is pinned until reboot (by design), and it does not
load by itself after a restart: use the "open power gate" launcher each boot.
Log: `~/siliconfan-ane-logs/20261204-154835.log`.
(The load script prints `ane_stats` before the smoke test, so it showed 0/0.)

## Sleep test (2026-12-04, lid closed with the driver running)
s2idle entry and exit were clean (resume devices 0.142 s) and nothing froze.
But the Neural Engine no longer answers after wake: the next smoke run gave
0/20 ("output surface has 0 bytes"), with
`LEGACY timeout ch=1` and `EXCH op=0x200 failed -110` in dmesg. The driver has
no system-sleep handling (no dev_pm_ops), so whatever the ANE loses during
s2idle (firmware state, power gate, DART setup) is not rebuilt. Only a restart
brings it back. Until the driver handles resume, every sleep disables the
Neural Engine until the next boot.

## Why sleep kills it, and the fix (patch 0002)
Confirmed with genpd's own counters (`/sys/kernel/debug/pm_genpd/*/idle_states`):
one more lid close raised every ANE domain's power-off count by exactly one
(ane_sys_cpu..ane_set3 3→4, ane_set4 2→3). disp0_cpu0/disp0_fe stayed at 0.
genpd powers a domain off in `genpd_finish_suspend` unless the device is on a
wakeup path and the domain has `GENPD_FLAG_ACTIVE_WAKEUP`. The Asahi DCP driver
keeps its coprocessor alive exactly that way: `dcp_platform_suspend` calls
`device_set_wakeup_path` ("we do not support full shutdown properly yet").
The pmgr pwrstate driver sets ACTIVE_WAKEUP only on domains that were on at
its probe; the count pattern says ane_set4 was off then.

`0002-keep-power-through-sleep.patch` adds a suspend callback that marks the
ANE device and its seven per-domain virtual devices as a wakeup path and adds
ACTIVE_WAKEUP to the ANE's own domains (logged once per domain). Param
`sleep_keep_power` (default 1). Cost: the ANE stays powered while the Mac
sleeps, as the display coprocessor already does. Builds clean; not yet tried.

## Sleep fix works (2026-12-04 16:22)
Driver `…p4ae6b627` (patches 0001+0002). Lid closed ~50 s. At suspend the
driver logged `<domain> kept on for system sleep` for all seven ANE domains:
none of them had ACTIVE_WAKEUP, so the flag was needed on every one, not
only ane_set4. After wake the smoke passed 20/20 bit-exact (median 0.190 ms),
`ane_stats` jobs 20→60, with no timeouts in dmesg.

## Auto-start (opt-in)
"Neural Engine auto-start on" installs and enables the oneshot
`siliconfan-ane-autoload.service` (WantedBy=multi-user.target, after udev
coldplug; the owner asked for an instant load instead of the first 60 s
timer), which pins power/control=on and runs `ane-autoload.sh`:
`modprobe ane_t6021 pwgate_open=1`, inside a crash guard. The guard is a
synced marker `/var/lib/siliconfan/ane-loading`, written before the load and
removed after it. A boot that finds it switches auto-start off and leaves
`/var/lib/siliconfan/ane-autostart-stopped`, which the "on" launcher shows. So
a bad load costs one restart, never a loop. `siliconfan_ane=off` on the kernel
command line skips one boot. "auto-start off" and Uninstall remove it.

## Auto-start verified (2026-12-04 17:31)
Full restart with the startup service on. The kernel log shows the gate
opened at 4.7 s and the driver loaded at 5.9 s after boot. The service logged
"Neural Engine driver loaded" and exited 0, with no guard left behind. Boot
reached graphical.target 7.1 s into userspace. The smoke test passed 20/20
right after login, and SiliconFan showed jobs 20.
