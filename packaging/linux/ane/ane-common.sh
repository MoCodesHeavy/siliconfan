# Shared by the SiliconFan Neural Engine scripts (sourced, not run).
# SF_ROOT prefixes every system path (tests); empty on a real install.
R=${SF_ROOT:-}
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=$(cd "$HERE/../../.." && pwd)
ESP="$R${SF_ESP:-/boot/efi}"
DRV_SRC=${SF_ANE_SRC:-$REPO/third_party/linux-ane}
FW_REL="apple/ane/h14_ane_fw_bia_j4xx.macho"
FW_DIR=${SF_FW_DIR:-$REPO/third_party/fw}
FW_SHA256=${SF_FW_SHA256:-af587dfa96b1e01d2b2e0f9f776e5dbefebb44c7968b86fff7d2b19c4cbef0dd}
DTB_DIR="/etc/siliconfan/dtb"
LIBEXEC="/usr/libexec/siliconfan/ane"
HOOK="/etc/kernel/install.d/14-siliconfan-ane-dtb.install"
SYSCONF="/etc/sysconfig/update-m1n1"
MODULE="ane_t6021"
PKG="siliconfan-ane"
PATCHES=${SF_PATCHES:-$HERE/patches}
SMOKE=${SF_SMOKE:-$DRV_SRC/packaging/omarchy-ane-smoke}

say() { echo; echo "== $*"; }
pause() { [ -n "${SF_NO_PAUSE:-}" ] || read -r -p "Press Enter to close." _; }
die() { echo; echo "STOPPED: $*"; echo "Nothing after this point was changed. Copy the messages above into Claude."; pause; exit 1; }
need_root() {
  [ -n "${SF_TEST:-}" ] && return 0
  [ "$(id -u)" -eq 0 ] || exec sudo "$0" "$@"
}
is_j493() { tr '\0' '\n' < "$R/proc/device-tree/compatible" 2>/dev/null | grep -qx 'apple,j493'; }
drv_base() { git -C "$DRV_SRC" rev-parse --short=12 HEAD 2>/dev/null || cat "$HERE/DRIVER_VERSION" 2>/dev/null || echo unknown; }
# The DKMS version names the driver commit and our patch series, so a changed
# series is a new version rather than a silent rebuild of the old one.
drv_ver() {
  local ps; ps=$(ls "$PATCHES"/*.patch 2>/dev/null)
  if [ -n "$ps" ]; then echo "$(drv_base).p$(cat $ps | sha256sum | cut -c1-8)"; else drv_base; fi
}
install_dkms() { # install_dkms VER KVER — copy source + patches, dkms add/build/install
  local dst="$R/usr/src/$PKG-$1"
  rm -rf "$dst"; mkdir -p "$dst" || die "creating $dst"
  cp -r "$DRV_SRC/ane" "$dst/ane" || die "copying the driver source"
  mkdir -p "$dst/patches"; cp "$PATCHES"/*.patch "$dst/patches/" 2>/dev/null
  install -m755 "$HERE/apply-patches.sh" "$dst/apply-patches.sh" || die "copying apply-patches.sh"
  sed "s/@VER@/$1/" "$HERE/dkms.conf" > "$dst/dkms.conf" || die "writing dkms.conf"
  # Root rebuilds this on every kernel update: only root may change it.
  chown -R root:root "$dst" || die "making the driver source root-owned"
  dkms status -m "$PKG" -v "$1" 2>/dev/null | grep -q . || dkms add -m "$PKG" -v "$1" || die "dkms add"
  dkms build -m "$PKG" -v "$1" -k "$2" || die "the driver didn't build for $2 (log: /var/lib/dkms/$PKG/$1/build/make.log)"
  dkms install -m "$PKG" -v "$1" -k "$2" --force || die "dkms install"
}
set_dtbs() { # set_dtbs VALUE — replaces the DTBS= line of update-m1n1's config, or adds one
  local f="$R$SYSCONF"
  if grep -q '^DTBS=' "$f" 2>/dev/null; then
    sed -i "s|^DTBS=.*|DTBS=\"$1\"|" "$f"
  else
    echo "DTBS=\"$1\"" >> "$f"
  fi
}
autostart_off() { # disable and remove the boot-time load (tolerant: may not be installed)
  systemctl disable siliconfan-ane-autoload.service 2>/dev/null || true
  systemctl disable siliconfan-ane-confirm.timer 2>/dev/null || true
  systemctl disable siliconfan-ane-autoload.timer 2>/dev/null || true  # the earlier delayed version
  rm -f "$R/etc/systemd/system/siliconfan-ane-autoload.service" "$R/etc/systemd/system/siliconfan-ane-autoload.timer" \
        "$R/etc/systemd/system/siliconfan-ane-confirm.service" "$R/etc/systemd/system/siliconfan-ane-confirm.timer" \
        "$R$LIBEXEC/ane-autoload.sh"
  systemctl daemon-reload 2>/dev/null || true
}
