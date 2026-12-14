#!/bin/bash
# SiliconFan Neural Engine auto-start: loads the driver once per boot, from a
# systemd service during startup. Self-contained (installed alone
# to /usr/libexec/siliconfan/ane).
#
# Crash guard: a marker is written (and synced) before the load and kept for
# the whole boot. It is cleared only once the boot is known good: at a clean
# shutdown (the service's ExecStop) or after a stable stretch
# (siliconfan-ane-confirm.timer), both via `ane-autoload.sh --confirm`. If a
# boot finds the marker, the previous boot froze or lost power after the load,
# so auto-start switches itself off and leaves a note. A load that fails or
# ends without /dev/accel/accel0 also switches it off; running Neural Engine setup shows it and switches auto-start back on. One-boot skip: add
# siliconfan_ane=off to the kernel command line at the boot menu.
R=${SF_ROOT:-}
MODULE=ane_t6021
STATE="$R/var/lib/siliconfan"
GUARD="$STATE/ane-loading"
STOPPED="$STATE/ane-autostart-stopped"
UNIT=siliconfan-ane-autoload.service
FW="$R/usr/lib/firmware/apple/ane/h14_ane_fw_bia_j4xx.macho"
msg() { echo "siliconfan-ane: $*"; logger -t siliconfan-ane -- "$*" 2>/dev/null || true; }
stop_autostart() { # stop_autostart REASON
  mkdir -p "$STATE"
  echo "$1 Auto-start was switched off so it can't repeat." > "$STOPPED"
  rm -f "$GUARD"; sync
  systemctl disable "$UNIT" siliconfan-ane-confirm.timer || true
  msg "auto-start switched off: $1"
}

if [ "${1:-}" = --confirm ]; then
  rm -f "$GUARD"; sync; msg "this boot is good (crash guard cleared)"; exit 0
fi

if grep -qw "siliconfan_ane=off" "$R/proc/cmdline" 2>/dev/null; then
  msg "skipped this boot (siliconfan_ane=off)"; exit 0
fi
mkdir -p "$STATE"
if [ -e "$GUARD" ]; then
  stop_autostart "The boot that loaded the Neural Engine at $(cat "$GUARD" 2>/dev/null) didn't end cleanly (the Mac froze, lost power or was forced off)."
  exit 0
fi
if grep -q "^$MODULE " "$R/proc/modules" 2>/dev/null; then
  msg "driver already loaded"; exit 0
fi
[ -d "$R/proc/device-tree/soc/ane@26a000000" ] || { msg "no Neural Engine in this boot's device tree; not loading"; exit 1; }
[ -f "$FW" ] || { msg "firmware missing; not loading"; exit 1; }

# Keep it powered while bound (as the udev rule does).
pc="$R/sys/bus/platform/devices/26a000000.ane/power/control"
[ -e "$pc" ] && echo on > "$pc"

date '+%F %T' > "$GUARD"; sync
modprobe "$MODULE" pwgate_open=1; rc=$?
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -e "$R/dev/accel/accel0" ] && break; sleep 0.5; done
if [ $rc -ne 0 ]; then stop_autostart "Loading the driver failed (modprobe $rc; see dmesg)."; exit 1; fi
if [ ! -e "$R/dev/accel/accel0" ]; then stop_autostart "The driver loaded but the Neural Engine didn't start (no /dev/accel/accel0; see dmesg)."; exit 1; fi
msg "Neural Engine driver loaded (crash guard kept until this boot is confirmed good)"
