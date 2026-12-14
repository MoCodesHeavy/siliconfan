#!/bin/bash
# Removes SiliconFan and hands the fan back to Apple:  sudo packaging/linux/uninstall.sh
set -uo pipefail
[ "$(id -u)" -eq 0 ] || { echo "Run with sudo: sudo $0"; exit 1; }

systemctl disable --now siliconfand 2>/dev/null
modprobe -r siliconfan_smc 2>/dev/null
command -v dkms >/dev/null && dkms remove siliconfan-smc/0.1 --all 2>/dev/null
rm -rf /usr/src/siliconfan-smc-0.1 /etc/modules-load.d/siliconfan-smc.conf
[ -x /usr/local/bin/siliconfand ] && /usr/local/bin/siliconfand --restore-auto
rm -f /usr/local/bin/siliconfand /usr/local/bin/siliconfanctl
rm -f /usr/local/bin/siliconfan /usr/local/share/applications/siliconfan.desktop /usr/local/share/icons/hicolor/512x512/apps/siliconfan.png
rm -f /etc/systemd/system/siliconfand.service /etc/modprobe.d/siliconfan.conf
command -v kpackagetool6 >/dev/null && kpackagetool6 -g -t Plasma/Applet -r io.github.mocodesheavy.siliconfan 2>/dev/null
rm -f /usr/share/dbus-1/system.d/io.github.mocodesheavy.SiliconFan1.conf
systemctl daemon-reload
echo "Rebuilding the boot image without the fan setting..."
dracut -f

if [ -d /etc/siliconfan ]; then
  read -r -p "Also delete your fan curves in /etc/siliconfan? [y/N] " a
  [[ "$a" =~ ^[Yy]$ ]] && rm -rf /etc/siliconfan
fi
echo "SiliconFan removed; Apple controls the fan. fan_control turns off at the next reboot."
