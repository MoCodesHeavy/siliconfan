#!/bin/bash
# SiliconFan setup — one click, fan control only (the Neural Engine has its
# own "Neural Engine setup"). Installs the build tools if any are missing,
# builds the service and the app from this source, installs them, and offers
# a restart only if fan control isn't switched on yet. Safe to run again any
# time to update.
R=${SF_ROOT:-}
cd "$(dirname "$0")/../.." || exit 1
REPO=$(pwd)
pause() { [ -n "${SF_NO_PAUSE:-}" ] || read -r -p "Press Enter to close." _; }
fail() { echo; echo "STOPPED: $1 — copy the messages above into Claude."; pause; exit 1; }
PKGS="webkit2gtk4.1-devel openssl-devel librsvg2-devel libappindicator-gtk3-devel kernel-16k-devel-matched dkms"

echo "SiliconFan setup. Enter your password when asked (it stays invisible while typing)."
echo
echo "== 1/4 Build tools"
if rpm -q $PKGS >/dev/null 2>&1 && command -v node >/dev/null && command -v npm >/dev/null; then
  echo "already installed"
else
  sudo dnf install -y /usr/bin/node /usr/bin/npm $PKGS || fail "installing the build tools"
fi
command -v cargo >/dev/null || fail "Rust isn't installed (cargo not found)"

echo
echo "== 2/4 Building the SiliconFan service"
cargo build --release -p siliconfan-daemon || fail "building the service"

echo
echo "== 3/4 Installing (service, app, sensor module, taskbar widget)"
sudo "$REPO/packaging/linux/install.sh" || fail "installing"

echo
echo "== 4/4 Fan control"
if [ "$(cat "$R/sys/module/macsmc_hwmon/parameters/fan_control" 2>/dev/null)" = Y ]; then
  echo "Fan control is on. SiliconFan is ready: open it from the app menu (quit and reopen it to get this version)."
  pause
else
  printf "Reboot now to switch on fan control? [y/N] "; read -r a
  if [[ "$a" =~ ^[Yy]$ ]]; then sudo reboot; else echo "Reboot later to switch on fan control."; pause; fi
fi
exit 0
