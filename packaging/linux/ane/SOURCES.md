# Neural Engine (Stage A) — pinned sources and facts

## Driver
- **Repo:** https://github.com/Ophuscado/linux-ane — MIT (driver files: `GPL-2.0-only OR MIT`).
- **Commit:** `ae189112ed11f2033e0f8f2613a239d1ed5d4213` (2026-10-25), tree `99f30dd6d19d5031c0b06cb4133a2aa6f1a59519`. Checkout: `third_party/linux-ane/` (git-ignored, ~16 MB). Downloaded 2026-12-04 with the owner's OK.
- Not used: aurora commit `aa125518` was read through the GitHub API only (its values equal the overlay below).

## Facts later tasks use (each with where it's from)
- **Module that drives the M2:** `ane_t6021` (`ane/t6021/`), platform driver name `ane_t6021` — `ane_t6021_rtclient_main.c:2912`. `ane.ko` is the M1 family and isn't needed.
- **It already binds `apple,t8112-ane`** — `ane_t6021_rtclient_main.c:2905` (`ane_t8112_soc`, `ane_t6021_fwload.c:268`). Status upstream: opt-in, never run on a T8112 (`receipts/2026-10-01-t8112-optin/README.md`, "Device run: NOT RUN").
- **No capture needed:** the same receipt gives both iBoot values from Apple's 26.6.2 iBoot images: the chip revision is read by the driver from eFuse `0x23d2c8060` (8 bytes, two non-posted 32-bit reads, never written) and the 23 ASC tunables are in `ane/t6021/ane_fw_validate.h:354`.
- **DT fragment:** `packaging/dt/t8112-ane.dts` (an overlay with `target-path`s): 7 power states `power-controller@c008..c038` under `/soc/power-management@23b700000`, parent `power-controller@4a8` (ane_sys), 3 DARTs `iommu@26b800000/810000/820000` (IRQ 521), mailbox `mailbox@26b408000` (IRQs 520 + 1000 send-empty, a lab choice), `ane@26a000000` with reg-names `engine pmgr set fuse`. All `okay`.
- **`ane_stats` format:** `busy_ns %llu\njobs %llu\n` — `ane/include/ane_stats.h:465`. Device attribute on the platform device (`DEVICE_ATTR_RO(ane_stats)`, `ane_t6021_rtclient_main.c:2358`), so `/sys/class/accel/accelN/device/ane_stats`. Off when module param `stats=0` (default 1).
- **Firmware:** `apple/ane/h14_ane_fw_bia_j4xx.macho`, 0x4B5B38 bytes, SHA-256 `af587dfa96b1e01d2b2e0f9f776e5dbefebb44c7968b86fff7d2b19c4cbef0dd`, from the macOS 13.5 IPSW member `Firmware/ane/h14_ane_fw_bia_j4xx.im4p` — `packaging/omarchy-ane-firmware-fetch:58`. Fetched by that script (HTTP range reads of Apple's IPSW, ~5 MB). Needs the owner's OK.
- **Mailbox start:** off by default (`hello_wait_ms=0`, `ane_t6021_rtclient_main.c:175`); RTKit firmware needs `hello_wait_ms=1000`.
- **Smoke tool:** `packaging/omarchy-ane-smoke` (Python): runs the packaged add fixture 20× and checks bit-exact output; exit 0 pass, 1 fail, 2 missing pieces.
- **DKMS upstream:** package `omarchy-ane`, `BUILD_EXCLUSIVE_CONFIG="!CONFIG_DRM_ACCEL_ANE"` — `dkms.conf`. We package only `ane_t6021` as `siliconfan-ane`.
