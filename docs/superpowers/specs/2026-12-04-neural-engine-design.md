# Neural Engine on Linux — native bring-up for real AI work (Plan K, add-on route)

**Why:** the M2's 16-core Neural Engine (15.8 TOPS) sits completely unused under Fedora Asahi: there's no driver, no device-tree entry, and its power domain is off. The owner wants it working natively for **real AI work and compute performance**, and visible in SiliconFan. They put this ahead of the memory-bandwidth research (parked).

## What we know (recon, 2026-12-04)
- **Kernel support:**
  - The running kernel 7.3.4-401.asahi.fc44 (16k) has `CONFIG_DRM_ACCEL=y`, `CONFIG_APPLE_DART=m` and `CONFIG_APPLE_MAILBOX=y`. The `kernel-16k-devel` headers are installed.
  - It has no ANE driver, and no Fedora/Asahi channel ships one: `@asahi/kernel` has none, and `@asahi/kernel-edge` is empty for F43–45/rawhide.
- **The driver:** `ane_t6021` (DRM accel, `/dev/accel/accelN`, Kconfig `DRM_ACCEL_ANE`) lives in the aurora-silicon kernel tree (PR #155, merged 2026-10-08, follow-ups #181/#191) and is packaged out-of-tree (DKMS) by Ophuscado/linux-ane.
  - It binds `apple,t8112-ane`.
  - Status for t8112: **opt-in, never run.** It has only been tested on M1, M1 Max and M2 Max.
- **The t8112 device-tree node** (aurora commit aa125518):
  - an engine range at 0x26a000000 (32 MiB), IRQ 520;
  - a mailbox at 0x26b408000;
  - three ANE DARTs (IRQ 521);
  - power states ane_sys_cpu, ane_td, ane_base, ane_set1..4 (0xc008..0xc038);
  - all shipped `disabled`.
- **Our device tree has no ANE node.** `pmp_report` has `pmp-ane-sys` disabled.
- **Firmware:** M2 needs Apple's ANE firmware, `apple/ane/h14_ane_fw_bia_j4xx.macho` under `/usr/lib/firmware/`. The kernel doesn't ship it. Ophuscado fetches it (about 5 MB, SHA-256-pinned) from the macOS 13.5 (22G74) restore image on Apple's CDN, the version the driver was tested with. The owner's macOS 27 has a newer copy that may not match.
- **Update after downloading the pinned driver (2026-12-04): no capture is needed.** Its newer receipt `receipts/2026-10-01-t8112-optin` gets both iBoot values from Apple's iBoot images: the driver reads the chip revision from eFuse itself and ships the 23 ASC tunables, and `ane_t6021` already binds `apple,t8112-ane`.
- Modules: `ane.ko` (M1 family) and `ane_t6021.ko` (M2 family). DKMS package `omarchy-ane`, built only when the kernel lacks `CONFIG_DRM_ACCEL_ANE`.
- **Telemetry once running:** `/sys/class/accel/accelN/device/ane_stats` (busy_ns, jobs), plus debugfs `ane_timeline`.
- **Userspace:**
  - `libane` (C + Python), with smoke/check/run tools;
  - `mil-hwx-compiler` (MIL → HWX);
  - an MLX port with an ANE backend (omarchy-mlx `--ane`);
  - Python/numpy primitives (gemm, softmax, attention, transformer block) verified on M1 (joshuaswarren/ane-linux-experiments).
- **Known bring-up hazards elsewhere:**
  - M1: loading the driver hard-reset the machine until runtime PM was pinned (`power/control` = `on`).
  - M2 Max: the firmware stalled before HELLO.
  - Hard resets can lose unsynced writes on btrfs.

## Goals
- **Stage A — Alive:**
  - The driver binds on the owner's M2 and the firmware boots.
  - The smoke test passes, and `/dev/accel/accel0` works.
  - SiliconFan shows a real **Neural Engine load %** (from busy_ns) and job count in its Neural Engine block and charts. Role `ane.load`; ANE power from SMC stays as is.
- **Stage B — Compute:**
  - Known ANE operations (gemm, softmax, attention, a transformer block) run correctly: results checked against the CPU.
  - Real throughput is measured on this chip (TOPS achieved, latency) next to the CPU and the GPU (Vulkan) as baselines.
  - A short benchmark report.
- **Stage C — Real work:**
  - At least one real AI workload runs with the Neural Engine doing the heavy lifting, faster or more power-efficiently than without it.
  - The runtime is picked from what Stage B shows works. The candidates are the MLX ANE backend, or llama.cpp / whisper.cpp offload.
- **Survives kernel updates:** the module rebuilds automatically (DKMS) and the device-tree change re-applies.
- **Findings written up** (what worked on t8112, what didn't), so they can go upstream to aurora-silicon/Asahi.

## Non-goals
- **A custom kernel.** The owner chose the add-on route. A custom kernel adds no Neural Engine performance (same driver code).
- **Writing our own ANE driver or compiler.** We use and fix the existing ones.
- **macOS:** Plan 5.
- **Every model running on the ANE.** Stage C targets one real workload done well.

## Anti-goals
- **The Mac failing to boot with no written way back.**
- **The driver loading automatically at boot before it has been proven.** A bad driver must never block the next boot.
- **Losing the owner's work to a hard reset:** risky steps happen only after a sync, with nothing unsaved open.
- **Silently replacing Fedora's kernel or update channel.**
- **Fan safety regressions:** SiliconFan's daemon and fan control behave exactly as before, whether the ANE works or not.
- **Gradients in any UI.**

## Constraints
- **Hardware:** MacBook Pro 13" M2 (t8112/j493), Fedora Asahi Remix 44, KDE Plasma 6.8 Wayland.
- **Root access:** Claude's shells can't use sudo. Every root step is a desktop launcher (or script) the owner double-clicks, showing what it does.
- **Downloads need the owner's OK:** downloading the driver source and the firmware is presented first (source, size, checksum) and waits for that OK.
- **The device tree comes from m1n1:**
  - The device tree is supplied by m1n1 stage 2 (`/boot/efi/m1n1/boot.bin`), built by `update-m1n1` from `/etc/sysconfig/update-m1n1` (`DTBS="/boot/dtb"` → the kernel's DTBs).
  - m1n1 adds runtime details at boot, so the DT must stay an m1n1-bundled DTB. GRUB can't load it.
  - Enabling the ANE therefore means a **patched t8112-j493 DTB bundled by update-m1n1**. That's a boot change and needs the owner's explicit OK.
- **The way back from a boot change:**
  - `update-m1n1` keeps the previous `boot.bin`, and the stock DTB path can be restored, all from a script.
  - If Linux won't boot at all, the Fedora EFI partition (FAT) can be mounted from macOS and the backup `boot.bin` put back. These steps are written down and checked **before** the first patched boot.

## Approaches (decided)
- **Add-on (picked by the owner):** the DKMS module against Fedora's kernel, a patched DTB via update-m1n1, and the firmware file. Same driver code and performance as a custom kernel, while keeping Fedora's kernels and updates.
- **Custom aurora-silicon kernel:** rejected. It's the same Neural Engine speed, with more risk and no Fedora kernel updates. It stays a fallback only if the module can't build against Fedora's kernel.
- **An update channel:** none ships the driver (checked).

## Design

### Stage A — Alive
1. **Get the pieces** (with the owner's OK for downloads; the firmware is copied, not downloaded):
   - the driver source, pinned to a known commit (Ophuscado/linux-ane, which tracks the aurora-silicon driver);
   - the t8112 DT node from aurora commit aa125518;
   - the firmware: the macOS 13.5 file from step 0, installed to `/usr/lib/firmware/apple/ane/` (see "Owner's decisions").
2. **Build:** the DKMS module against `kernel-16k-devel`, under the name `siliconfan-ane`, or the upstream name if DKMS packaging exists.
   - The module is **blacklisted from autoloading**, and only loads when a launcher asks.
   - The launcher always pins runtime PM on (`power/control` = `on`) right at probe (the M1 lesson).
3. **Device tree:**
   - A script builds a patched `t8112-j493.dtb` into `/etc/siliconfan/dtb/apple/` (all other DTBs copied unchanged), with the ANE node, DARTs and mailbox added and enabled.
   - It points `update-m1n1` there and runs it.
   - A kernel-install hook re-patches the DTB from each new kernel's DTBs, so updates keep both the new kernel's DT and the ANE.
   - Removal script: stock DTBS, `update-m1n1`, DKMS remove, firmware removed.
4. **First boot with the patched DT:** the driver is still blacklisted. Check that the machine boots and the DARTs and mailbox bind cleanly; collect `dmesg`.
5. **First load:**
   - The owner closes their work. The launcher syncs, turns on persistent journald (if it isn't already) so a crash leaves logs, loads the module, and runs the smoke test.
   - On hang/reset: read the previous boot's journal, then diagnose. Typical suspects are the firmware version, the power-state order and the mailbox.
6. **Graduate to auto-load** only after several clean loads and smoke runs, and only with the owner's OK.
7. **SiliconFan:**
   - The backend reads `ane_stats` and derives `ane.load` (busy_ns delta / wall time, %) and `ane.jobs`.
   - The Neural Engine sidebar block shows the live load instead of "run Identify sensors".
   - The charts get a Neural Engine load line, and the mini window and widget stay unchanged.
   - Missing `ane_stats` means the block shows "driver not loaded", never a fake 0 %.

### Stage B — Compute (go/no-go after A)
- Run `libane` smoke/check, then the gemm/softmax/attention/transformer-block primitives.
- Check outputs against numpy on the CPU (fp16 tolerances).
- **Benchmark:** throughput and latency at a few sizes, versus CPU (numpy/BLAS) and GPU (llama.cpp/Vulkan, or a Vulkan compute gemm).
- Record power from SMC during each run, for performance per watt.
- **Result:** `docs/research/neural-engine.md` with numbers, plus a verdict on which Stage C runtime is realistic.

### Stage C — Real work (go/no-go after B)
- Pick one workload with the owner after B. Example candidates: speech-to-text, a small LLM's matrix work, image embedding.
- Integrate the most promising runtime and measure end-to-end against CPU/GPU.
- Done when it runs reliably, and the owner can start it from a script or app.

## Risks
- **The firmware may never start on t8112** (M2 Max stalled). That would end Stage A. In that case: a write-up, the findings sent upstream, and everything removed cleanly.
- **Hard resets while debugging.** Mitigations: syncs first, a persistent journal, manual loads only.
- **Boot failure from the patched DT.** Mitigations: the macOS-side restore path, tested in writing before the first patched boot.
- **Fedora kernel updates breaking the out-of-tree build.** DKMS failure must leave the system booting normally, without the ANE, and SiliconFan shows "driver not loaded".

## Builder's calls (made by Claude; the owner may override)
- **Owner's machine first:**
  - This targets the owner's j493 only. It ships as a separate, clearly experimental installer (`packaging/linux/ane/`), not part of the main `install.sh`.
  - Apple's firmware is never redistributed: the script fetches or copies it on the machine.
  - Other t8112 Macs (j413/j415) and a public UX come later, if it works.
- **If the module won't build against Fedora's kernel:** stop and bring it to the owner. No custom-kernel branch in this plan.
- **Recovery is rehearsed for real before the first patched boot:**
  1. Boot macOS.
  2. Mount the Fedora EFI partition.
  3. Confirm the backup `boot.bin` is there and the swap commands work (dry run, no change).
  4. Boot back.

  One extra boot cycle for a real way back.
- **Findings are written up locally.** Any public issue or PR (aurora-silicon, Ophuscado) is posted only with the owner's OK for that post.

## Owner's decisions (2026-12-04)
- **Firmware (revised 2026-12-04):** the owner first chose to copy it from macOS 27. The driver requires the 13.5 file, matching the 13.5 stub iBoot preloads, so the macOS 27 copy is dropped. The 13.5 file is fetched from Apple's CDN (SHA-256-pinned, ~5 MB), with the owner's OK at the time of download.
- **Debug budget: go deep.**
  - Stage A includes patching the driver where t8112 needs it: power-state order, mailbox handshake, DART setup, firmware boot arguments.
  - Debug cycles and resets are accepted. Each risky load still needs the owner present, work saved, and a sync.
  - Patches are kept as a clean series on top of the pinned driver commit, so they can go upstream (with the owner's OK per post).
  - Stage A ends in "remove and write up" only if the owner calls it.

## Left to the builder
- Script and launcher layout.
- DT patch tooling (dtc/fdtput).
- How busy_ns becomes a %.
- Benchmark harness details.
- Chart colours within the existing flat palette.
