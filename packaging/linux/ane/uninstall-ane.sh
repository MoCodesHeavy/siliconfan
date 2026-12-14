#!/bin/bash
# SiliconFan Neural Engine (experimental) — remove everything the install added,
# and put the boot setup back to stock. Each piece is optional: works after a
# half-finished install too.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
echo "Removing the SiliconFan Neural Engine (experimental)."
grep -q "^$MODULE " "$R/proc/modules" 2>/dev/null && echo "The driver is loaded; it stays until the next restart (it can't be unloaded once the firmware runs)."

say "Auto-start off"
autostart_off
rm -f "$R/var/lib/siliconfan/ane-loading" "$R/var/lib/siliconfan/ane-autostart-stopped"

say "Boot setup back to stock"
if [ -f "$R$SYSCONF.siliconfan-orig" ]; then
  cp -p "$R$SYSCONF.siliconfan-orig" "$R$SYSCONF" && rm -f "$R$SYSCONF.siliconfan-orig"
else
  set_dtbs /boot/dtb
fi
rm -f "$R$HOOK"
rm -rf "$R$DTB_DIR"
sync
update-m1n1 || echo "WARNING: update-m1n1 failed — tell Claude before restarting"

say "Driver, rules and firmware"
for v in $(ls -d "$R"/usr/src/$PKG-* 2>/dev/null); do
  ver=${v##*/$PKG-}
  dkms remove -m "$PKG" -v "$ver" --all || true
  rm -rf "$v"
done
rm -f "$R/etc/modprobe.d/siliconfan-ane.conf" "$R/etc/udev/rules.d/70-siliconfan-ane-pm.rules" \
      "$R/etc/systemd/journald.conf.d/siliconfan-ane.conf" "$R/usr/lib/firmware/$FW_REL"
rm -rf "$R$LIBEXEC"
udevadm control --reload || true
echo
echo "Removed. The EFI partition keeps m1n1/boot.bin.siliconfan-stock and siliconfan-ane/ (harmless)."
echo "Restart to finish."
pause
