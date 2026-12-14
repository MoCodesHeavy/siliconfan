#!/bin/bash
# SiliconFan Neural Engine (experimental) — rebuild the driver after its patch
# series changed. Touches only the DKMS package: no boot change, no device
# tree change, nothing loaded. The old version is removed only after the new
# one is installed.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
echo "SiliconFan Neural Engine driver update (experimental)."
is_j493 || die "this is for the MacBook Pro 13\" M2 (j493) only"
[ -x "$R$HOOK" ] || die "the Neural Engine isn't installed yet — run Neural Engine setup"
KVER=$(uname -r)
VER=$(drv_ver)

say "1/2 Driver $MODULE (DKMS package $PKG/$VER)"
install_dkms "$VER" "$KVER"

say "2/2 Removing older driver versions"
for v in $(ls -d "$R"/usr/src/$PKG-* 2>/dev/null); do
  old=${v##*/$PKG-}
  [ "$old" = "$VER" ] && continue
  dkms remove -m "$PKG" -v "$old" --all || true
  rm -rf "$v"
done
echo
echo "Updated to $VER. If the driver is loaded now, use \"Unload Neural Engine driver\" first;"
echo "the new one is used from the next load."
pause
