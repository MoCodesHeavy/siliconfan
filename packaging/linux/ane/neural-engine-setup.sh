#!/bin/bash
# SiliconFan Neural Engine setup — one click. Works out what's missing and does
# only that: first-time setup and install, driver update, load at every
# startup, load now. Safe to run again any time. Fan control is separate
# ("SiliconFan setup").
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
export SF_NO_PAUSE=1   # the steps below run without their own "Press Enter"
step() { "$HERE/$1" || { echo; echo "STOPPED in $1 — copy the messages above into Claude."; SF_NO_PAUSE= pause; exit 1; }; }
echo "Neural Engine setup (SiliconFan, experimental)."
is_j493 || die "this is for the MacBook Pro 13\" M2 (j493) only"
VER=$(drv_ver)
srcs=$(ls -d "$R"/usr/src/$PKG-* 2>/dev/null)
# Set up = the hook is installed AND the boot setup points at our device trees
# (the install's last step, after its YES prompt).
boot_ready() { [ -x "$R$HOOK" ] && grep -qx "DTBS=\"$DTB_DIR\"" "$R$SYSCONF" 2>/dev/null; }

if ! boot_ready; then
  say "First-time setup"
  [ -x "$R$HOOK" ] || step ane-setup.sh
  if [ ! -f "$ESP/siliconfan-ane/rehearsal.ok" ]; then
    echo
    echo "One trip to macOS is needed first, to prove the way back works (about five minutes):"
    echo "restart into macOS, open Terminal and run"
    echo "  diskutil mount disk0s4"
    echo "  sudo bash \"/Volumes/EFI - MACOS/siliconfan-ane/rehearse.sh\""
    echo "then come back to Fedora and run Neural Engine setup again."
    SF_NO_PAUSE= pause; exit 1
  fi
  step install-ane.sh
elif [ "$srcs" != "$R/usr/src/$PKG-$VER" ]; then
  # Another version, or more than one (a failed update leaves both).
  say "Updating the driver to $VER"
  step update-ane-driver.sh
fi

stopped="$R/var/lib/siliconfan/ane-autostart-stopped"
if [ -f "$stopped" ]; then
  echo; echo "Auto-start switched itself off after a problem:"; cat "$stopped"
  printf "Type YES to switch it back on and load the Neural Engine now (Enter leaves it off): "
  read -r a
  if [ "$a" != YES ]; then
    echo "Left off. Run Neural Engine setup again when you want it back."
    printf "Press Enter to close. "; read -r _; exit 0
  fi
fi

say "Load at every startup"
step ane-autostart-on.sh

say "Loading now"
loaded_now=
loaded=$(cat "$R/sys/module/$MODULE/version" 2>/dev/null)
if grep -q "^$MODULE " "$R/proc/modules" 2>/dev/null; then
  if [ -n "$loaded" ] && [ "$loaded" != "siliconfan-$VER" ]; then
    echo "Running an older driver ($loaded); the new one is used from the next restart."
  else
    echo "Already running."
  fi
elif [ ! -d "$R/proc/device-tree/soc/ane@26a000000" ]; then
  echo "Restart once to finish: the Neural Engine then starts by itself during startup."
else
  "$HERE/ane-autoload.sh" || { echo "The driver didn't load — copy the messages above into Claude."; SF_NO_PAUSE= pause; exit 1; }
  loaded_now=1
fi

if grep -q "^$MODULE " "$R/proc/modules" 2>/dev/null || [ -e "$R/dev/accel/accel0" ]; then
  say "Status"
  out=$(python3 -I "$SMOKE" 2>&1); ok=$?
  echo "$out" | head -n1
  cat "$R"/sys/class/accel/accel*/device/ane_stats 2>/dev/null
  # Loaded by hand and the test job passed: this boot is good, clear the guard.
  [ -n "$loaded_now" ] && [ $ok -eq 0 ] && "$HERE/ane-autoload.sh" --confirm >/dev/null
fi
echo
echo "Neural Engine setup is done. It starts by itself at every startup and stays on through sleep."
read -r -p "Press Enter to close (or type REMOVE to take the Neural Engine setup off this Mac): " a
if [ "$a" = REMOVE ]; then
  step uninstall-ane.sh
fi
exit 0
