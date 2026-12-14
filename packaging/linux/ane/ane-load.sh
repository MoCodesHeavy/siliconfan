#!/bin/bash
# SiliconFan Neural Engine (experimental) — load the driver by hand and run the
# smoke test. A first load can hard-reset the Mac: save your work first.
#   ane-load.sh [module parameters…]   e.g. hello_wait_ms=1000
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
is_j493 || die "this is for the MacBook Pro 13\" M2 (j493) only"
grep -q "^$MODULE " "$R/proc/modules" 2>/dev/null && die "the driver is already loaded (it stays until the next restart)"
[ -d "$R/proc/device-tree/soc/ane@26a000000" ] || die "this boot has no Neural Engine in its device tree — install, then restart first"
[ -f "$R/usr/lib/firmware/$FW_REL" ] || die "firmware missing — run the install again"
dev="$R/sys/bus/platform/devices/26a000000.ane"
[ "$(cat "$dev/power/control" 2>/dev/null)" = on ] || echo on > "$dev/power/control" 2>/dev/null || die "couldn't keep the Neural Engine powered (power/control)"

user=${SUDO_USER:-$(logname 2>/dev/null || echo root)}
home=$(getent passwd "$user" | cut -d: -f6); home=${home:-/root}
logdir="$R$home/siliconfan-ane-logs"; mkdir -p "$logdir"
log="$logdir/$(date +%Y%m%d-%H%M%S).log"
echo "This loads the Neural Engine driver. The first time, the Mac may freeze or restart."
read -r -p "Save and close your work, then type LOAD: " answer
[ "$answer" = LOAD ] || die "not loaded"
sync; sleep 1; sync

{ echo "# $(date -u) modprobe $MODULE $*"; uname -r; } > "$log"
say "Loading $MODULE $*"
modprobe "$MODULE" "$@" >> "$log" 2>&1; rc=$?
sleep 10
{ echo "# modprobe exit $rc"; dmesg | tail -n 300; } >> "$log"
stats=$(cat "$R"/sys/class/accel/accel*/device/ane_stats 2>/dev/null)
echo "# ane_stats"; echo "$stats" >> "$log"
ls -l "$R"/dev/accel/ >> "$log" 2>&1
[ $rc -eq 0 ] || { chown "$user" "$log" 2>/dev/null; die "modprobe failed (log: $log)"; }

say "Smoke test (the driver project's add test, 20 runs, must be bit-exact)"
smoke="$DRV_SRC/packaging/omarchy-ane-smoke"
if [ -f "$smoke" ]; then
  python3 -I "$smoke" >> "$log" 2>&1; s=$?
  case $s in 0) echo "SMOKE PASS";; 1) echo "SMOKE FAIL";; *) echo "SMOKE couldn't run (exit $s)";; esac
  echo "# smoke exit $s" >> "$log"
else
  echo "smoke tool not found at $smoke"
fi
echo "ane_stats: $(echo $stats)"
chown "$user" "$log" 2>/dev/null
echo "Log: $log — tell Claude."
pause
