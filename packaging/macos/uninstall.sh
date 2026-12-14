#!/bin/bash
# Removes SiliconFan from this Mac: hands the fan back to Apple first. Run: sudo uninstall.sh
# $SF_ROOT (tests only) prefixes every system path.
set -u
R="${SF_ROOT:-}"
LABEL=io.github.mocodesheavy.siliconfand
AGENT=io.github.mocodesheavy.siliconfan
HELPER="$R/Library/PrivilegedHelperTools/siliconfand"

[ -n "$R" ] || [ "$(id -u)" = 0 ] || { echo "STOPPED: run as root (sudo)."; exit 1; }

[ -x "$HELPER" ] && "$HELPER" --restore-auto
launchctl bootout "system/$LABEL" >/dev/null 2>&1
# Again now that the service is gone: a daemon that was mid-tick could have taken the fan back.
[ -x "$HELPER" ] && "$HELPER" --restore-auto >/dev/null
for home in "$R"/Users/*; do
  pl="$home/Library/LaunchAgents/$AGENT.plist"
  [ -e "$pl" ] || continue
  uid="$(id -u "$(basename "$home")" 2>/dev/null)"
  [ -n "$uid" ] && launchctl bootout "gui/$uid/$AGENT" >/dev/null 2>&1
  rm -f "$pl"
done
rm -f "$HELPER" "$R/Library/PrivilegedHelperTools/siliconfanctl" "$R/usr/local/bin/siliconfanctl" \
  "$R/Library/LaunchDaemons/$LABEL.plist"
rm -rf "$R/var/run/siliconfan" "$R/Applications/SiliconFan.app" "$R/Library/Logs/SiliconFan"
echo "SiliconFan removed; the fan is back under Apple's control."

SUPPORT="$R/Library/Application Support/SiliconFan"
if [ -d "$SUPPORT" ]; then
  printf "Delete your fan curves in /Library/Application Support/SiliconFan too? [y/N] "
  read -r ans
  case "$ans" in y|Y) rm -rf "$SUPPORT"; echo "Fan curves deleted." ;; *) echo "Fan curves kept." ;; esac
fi
