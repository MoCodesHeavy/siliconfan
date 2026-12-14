#!/bin/bash
# Installs SiliconFan system-wide. Run by setup.sh as: sudo install.sh [--config FILE].
# $SF_ROOT (tests only) prefixes every system path; $SF_BUILD overrides target/release.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
R="${SF_ROOT:-}"
BUILD="${SF_BUILD:-$REPO/target/release}"
APP="$BUILD/bundle/macos/SiliconFan.app"
LABEL=io.github.mocodesheavy.siliconfand
HELPERS="$R/Library/PrivilegedHelperTools"
SUPPORT="$R/Library/Application Support/SiliconFan"
CONFIG=""
if [ "${1:-}" = "--config" ] && [ -n "${2:-}" ]; then CONFIG="$2"; fi

fail() { echo "STOPPED: $1. Copy the messages above into Claude."; exit 1; }
own() { [ -z "$R" ] && chown "$1" "$2"; return 0; }

[ -n "$R" ] || [ "$(id -u)" = 0 ] || fail "install.sh must run as root (sudo)"
for f in "$BUILD/siliconfand" "$BUILD/siliconfanctl"; do
  [ -f "$f" ] || fail "$f is missing; build first (setup.sh does)"
done
[ -d "$APP" ] || fail "$APP is missing; build first (setup.sh does)"

# Stop the old service first: it hands the fan back to Apple as it exits.
launchctl bootout "system/$LABEL" >/dev/null 2>&1

mkdir -p "$HELPERS" "$R/usr/local/bin" "$R/Library/Logs/SiliconFan" "$R/Library/LaunchDaemons" || fail "making folders"
for b in siliconfand siliconfanctl; do
  rm -f "$HELPERS/$b" && cp "$BUILD/$b" "$HELPERS/$b" && chmod 755 "$HELPERS/$b" && own root:wheel "$HELPERS/$b" || fail "installing $b"
done
ln -sf /Library/PrivilegedHelperTools/siliconfanctl "$R/usr/local/bin/siliconfanctl" || fail "linking siliconfanctl"

rm -rf "$R/Applications/SiliconFan.app"
mkdir -p "$R/Applications"
ditto "$APP" "$R/Applications/SiliconFan.app" || fail "copying the app"

if [ -n "$CONFIG" ] && [ -f "$CONFIG" ] && [ ! -e "$SUPPORT/config.toml" ]; then
  mkdir -p "$SUPPORT" && cp "$CONFIG" "$SUPPORT/config.toml" || fail "importing the Fedora config"
  echo "Imported your Fedora fan settings."
fi

PL="$R/Library/LaunchDaemons/$LABEL.plist"
cp "$HERE/$LABEL.plist" "$PL" && chmod 644 "$PL" && own root:wheel "$PL" || fail "installing the service definition"
# Straight after bootout launchd can still be unloading the old job ("5: Input/output error").
started=""
for _ in 1 2 3 4 5; do
  launchctl bootstrap system "$PL" && { started=1; break; }
  sleep 1
done
[ -n "$started" ] || fail "starting the service"
echo "SiliconFan service installed and running."
