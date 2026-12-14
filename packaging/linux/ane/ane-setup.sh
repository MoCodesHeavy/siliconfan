#!/bin/bash
# SiliconFan Neural Engine (experimental) — step 1 of 3: setup.
# Installs the packages the driver build needs, saves a copy of the current boot
# file as the way back, and puts the macOS rehearsal script on the Fedora EFI
# partition so macOS can reach it. Changes nothing about how the Mac boots.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
echo "SiliconFan Neural Engine setup (experimental). Enter your password if asked."
is_j493 || die "this is for the MacBook Pro 13\" M2 (j493) only"

say "Installing DKMS and the kernel headers (from Fedora's repositories)"
dnf install -y dkms kernel-16k-devel-matched || die "installing packages"

say "Saving the current boot file as the way back"
[ -f "$ESP/m1n1/boot.bin" ] || die "$ESP/m1n1/boot.bin not found"
if [ -f "$ESP/m1n1/boot.bin.siliconfan-stock" ]; then
  echo "already saved earlier: m1n1/boot.bin.siliconfan-stock (kept as it is)"
else
  cp -p "$ESP/m1n1/boot.bin" "$ESP/m1n1/boot.bin.siliconfan-stock" || die "copying boot.bin"
  sync
  echo "saved: m1n1/boot.bin.siliconfan-stock"
fi

say "Putting the macOS rehearsal script on the Fedora EFI partition"
mkdir -p "$ESP/siliconfan-ane" || die "creating $ESP/siliconfan-ane"
cp "$REPO/packaging/macos/ane/rehearse.sh" "$REPO/packaging/macos/ane/RECOVERY.md" "$ESP/siliconfan-ane/" || die "copying the rehearsal script"
[ -f "$DRV_SRC/tools/t8112-kit/collect-macos.sh" ] && cp "$DRV_SRC/tools/t8112-kit/collect-macos.sh" "$ESP/siliconfan-ane/"
echo
echo "Setup done. Next: restart into macOS and, in Terminal, run:"
echo "  sudo bash \"/Volumes/<the Fedora EFI partition>/siliconfan-ane/rehearse.sh\" --collect"
echo "(Claude will tell you the exact name.) Then come back to Fedora."
pause
