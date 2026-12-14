#!/bin/bash
# SiliconFan Neural Engine (experimental) — step 2 of 3: install.
# Order matters: everything that can fail comes before the one boot change,
# which happens last and only after you type YES. The driver is NOT loaded
# here and never loads by itself; "Load Neural Engine driver" does that.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
echo "SiliconFan Neural Engine install (experimental)."
is_j493 || die "this is for the MacBook Pro 13\" M2 (j493) only"
[ -f "$ESP/siliconfan-ane/rehearsal.ok" ] || die "the macOS recovery rehearsal hasn't been done yet (no siliconfan-ane/rehearsal.ok on the EFI partition)"
[ -f "$ESP/m1n1/boot.bin.siliconfan-stock" ] || die "the saved boot file is missing — run the Neural Engine setup first"
KVER=$(uname -r)
# update-m1n1 bundles the DTBs of the kernel /boot/dtb points at (the one that
# boots next). Patching and building for the running kernel is only right if
# that's the same one.
next=$(readlink "$R/boot/dtb" 2>/dev/null); next=${next#dtb-}
[ "$next" = "$KVER" ] || die "a newer kernel ($next) is installed but not running yet — restart into it first, then run this again"
VER=$(drv_ver)

say "1/6 Firmware (Apple's macOS 13.5 Neural Engine firmware, checked against its pinned SHA-256)"
fw="$FW_DIR/$FW_REL"
[ -f "$fw" ] || die "firmware not found at $fw — Claude fetches it first (with your OK)"
got=$(sha256sum "$fw" | cut -d' ' -f1)
[ "$got" = "$FW_SHA256" ] || die "firmware checksum doesn't match (got $got)"
install -Dm644 "$fw" "$R/usr/lib/firmware/$FW_REL" || die "installing the firmware"

say "2/6 Driver $MODULE (DKMS package $PKG/$VER, rebuilt automatically for new kernels)"
install_dkms "$VER" "$KVER"

say "3/6 Never load it automatically; keep it powered while bound; keep logs across resets"
install -Dm644 "$HERE/siliconfan-ane-modprobe.conf" "$R/etc/modprobe.d/siliconfan-ane.conf" || die "installing the no-autoload rule"
install -Dm644 "$HERE/70-siliconfan-ane-pm.rules" "$R/etc/udev/rules.d/70-siliconfan-ane-pm.rules" || die "installing the power rule"
install -Dm644 "$HERE/siliconfan-ane-journald.conf" "$R/etc/systemd/journald.conf.d/siliconfan-ane.conf" || die "installing the journal setting"
udevadm control --reload || true
systemctl restart systemd-journald || true

say "4/6 Device trees with the Neural Engine added (t8112-j493 only; all others unchanged)"
install -Dm755 "$HERE/patch-dtb.sh" "$R$LIBEXEC/patch-dtb.sh" || die "installing the patcher"
install -Dm644 "$HERE/ane_dtb.py" "$R$LIBEXEC/ane_dtb.py" || die "installing the patcher"
"$R$LIBEXEC/patch-dtb.sh" "$R/usr/lib/modules/$KVER/dtb" "$R$DTB_DIR" || die "patching the device tree"

say "5/6 Kernel-update hook (re-adds the Neural Engine to each new kernel's device tree)"
install -Dm755 "$HERE/14-siliconfan-ane-dtb.install" "$R$HOOK" || die "installing the kernel-update hook"

say "6/6 Boot change"
echo "Fedora's boot loader file (m1n1/boot.bin) will be rebuilt from $DTB_DIR instead of /boot/dtb."
echo "Way back: Neural Engine setup, then type REMOVE; or from macOS, put m1n1/boot.bin.siliconfan-stock back (RECOVERY.md)."
read -r -p "Type YES to change the boot setup: " answer
[ "$answer" = YES ] || die "boot setup not changed (you didn't type YES). Everything else is installed; run this again when ready."
[ -f "$R$SYSCONF.siliconfan-orig" ] || cp -p "$R$SYSCONF" "$R$SYSCONF.siliconfan-orig" || die "backing up $SYSCONF"
set_dtbs "$DTB_DIR"
grep -qx "DTBS=\"$DTB_DIR\"" "$R$SYSCONF" || die "couldn't set DTBS in $SYSCONF"
sync
update-m1n1 || die "update-m1n1 failed — run Neural Engine setup and type REMOVE before rebooting"
sync
echo
echo "Installed. The driver stays off, but at the first restart Linux's standard drivers start"
echo "talking to the Neural Engine's memory units and power switches for the first time on an M2."
echo "If the first restart hangs (black screen or stuck for over 2 minutes): hold the power"
echo "button to turn off, start macOS, and follow RECOVERY.md part B. Otherwise tell Claude"
echo "once Fedora is up; the first driver load comes after that."
pause
