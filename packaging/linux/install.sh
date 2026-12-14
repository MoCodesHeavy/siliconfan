#!/bin/bash
# SiliconFan installer (Linux / Asahi). Run from the repo root after `cargo build --release`:
#   sudo packaging/linux/install.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
[ "$(id -u)" -eq 0 ] || { echo "Run with sudo: sudo $0"; exit 1; }
for b in siliconfand siliconfanctl; do
  [ -x "target/release/$b" ] || { echo "target/release/$b missing — run 'cargo build --release' first (as your user)"; exit 1; }
done

install -m755 target/release/siliconfand target/release/siliconfanctl /usr/local/bin/

# The desktop app (needs Node/npm and WebKitGTK from 'SiliconFan dev setup'). Built as the
# invoking user so node_modules and target/ stay theirs.
APP_USER="${SUDO_USER:-$(logname 2>/dev/null || echo root)}"
if command -v npm >/dev/null && pkg-config --exists webkit2gtk-4.1; then
  echo "Building the SiliconFan app (a minute or two)..."
  if sudo -u "$APP_USER" sh -c 'cd app && npm ci --prefer-offline --no-audit --no-fund && npx tauri build --no-bundle'; then
    install -m755 target/release/siliconfan-app /usr/local/bin/siliconfan
    install -Dm644 packaging/linux/siliconfan.desktop /usr/local/share/applications/siliconfan.desktop
    install -Dm644 app/src-tauri/icons/icon.png /usr/local/share/icons/hicolor/512x512/apps/siliconfan.png
    gtk-update-icon-cache -q /usr/local/share/icons/hicolor 2>/dev/null || true
  else
    echo "Note: the app failed to build; the service is still installed. Copy the messages above into Claude."
  fi
else
  echo "Note: skipping the desktop app (run 'SiliconFan dev setup' first to install Node and WebKitGTK)."
fi
# Read-only SMC sensor module (die temps, power split). Built by DKMS so every new kernel
# gets it automatically. Optional: any failure leaves everything else working.
smc_note() { echo "Note: extra sensors module not installed ($1); everything else works."; }
if command -v dkms >/dev/null; then
  SRC=/usr/src/siliconfan-smc-0.1
  dkms remove siliconfan-smc/0.1 --all >/dev/null 2>&1 || true  # none yet on a first install (set -e!)
  rm -rf "$SRC"; cp -r kmod/siliconfan_smc "$SRC"
  rm -f "$SRC"/*.ko "$SRC"/*.o "$SRC"/*.mod "$SRC"/*.mod.c "$SRC"/modules.order "$SRC"/Module.symvers "$SRC"/.*.cmd || true
  if dkms add siliconfan-smc/0.1 && dkms build siliconfan-smc/0.1 && dkms install siliconfan-smc/0.1; then
    install -Dm644 packaging/linux/siliconfan-smc.conf /etc/modules-load.d/siliconfan-smc.conf
    modprobe siliconfan_smc || smc_note "modprobe failed"
  else
    smc_note "dkms build failed — see /var/lib/dkms/siliconfan-smc/0.1/build/make.log"
  fi
else
  smc_note "run 'SiliconFan module setup' first"
fi
# Read-only D-Bus Snapshot for the taskbar widget (the daemon owns the name as root).
install -Dm644 packaging/linux/io.github.mocodesheavy.SiliconFan1.conf /usr/share/dbus-1/system.d/io.github.mocodesheavy.SiliconFan1.conf
systemctl reload dbus 2>/dev/null || true # the bus picks policy files up by itself too
# KDE taskbar widget (Plasma 6). Optional: everything else works without it.
if command -v kpackagetool6 >/dev/null; then
  kpackagetool6 -g -t Plasma/Applet -u widget-kde/package 2>/dev/null \
    || kpackagetool6 -g -t Plasma/Applet -i widget-kde/package \
    || echo "Note: taskbar widget not installed"
else
  echo "Note: taskbar widget not installed (no kpackagetool6: not KDE Plasma 6)"
fi
install -Dm644 packaging/linux/siliconfand.service /etc/systemd/system/siliconfand.service
install -Dm644 packaging/linux/siliconfan-modprobe.conf /etc/modprobe.d/siliconfan.conf
install -d -m755 /etc/siliconfan
# macsmc_hwmon loads from the initramfs on Apple Silicon, so the initramfs must carry the
# modprobe option too. dracut copies /etc/modprobe.d into it (future kernels included).
if [ "$(cat /sys/module/macsmc_hwmon/parameters/fan_control 2>/dev/null)" != "Y" ]; then
  echo "Rebuilding the boot image (initramfs) so fan control turns on at boot — about a minute..."
  dracut -f
fi
systemctl daemon-reload
systemctl enable siliconfand
systemctl restart siliconfand

echo
echo "SiliconFan installed and running (starts in Auto: Apple keeps control until you run 'siliconfanctl mode custom')."
echo "Taskbar widget: right-click the panel → Add Widgets → SiliconFan. Quit and reopen the app (tray → Quit) to get the new version."
if [ "$(cat /sys/module/macsmc_hwmon/parameters/fan_control 2>/dev/null)" != "Y" ]; then
  echo "Fan control is not active yet: reboot once so the fan driver loads with fan_control=1."
fi
