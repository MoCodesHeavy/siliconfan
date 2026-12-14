#!/bin/bash
# Copies what the Mac session sent back (<ESP>/siliconfan-mac/back/) into
# .superpowers/from-mac/ for Claude to review. Run in Konsole: sudo packaging/linux/from-mac.sh
# Never fetches or merges anything. Tests: $SF_ESP, $SF_REPO.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="${SF_REPO:-$(cd "$HERE/../.." && pwd)}"
ESP="${SF_ESP:-/boot/efi}"
BACK="$ESP/siliconfan-mac/back"
DEST="$REPO/.superpowers/from-mac"

fail() { echo "STOPPED: $1"; exit 1; }
[ -n "${SF_ESP:-}" ] || [ "$(id -u)" = 0 ] || fail "run with sudo (the EFI partition is root-only)"
[ -d "$BACK" ] || fail "nothing came back from the Mac yet ($BACK is missing)"

mkdir -p "$DEST" && cp -R "$BACK/." "$DEST/" || fail "copying $BACK"
[ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && chown -R "$SUDO_USER": "$REPO/.superpowers/from-mac"
echo "Copied to $DEST:"
ls -l "$DEST"
echo "Tell Claude: the Mac work is in .superpowers/from-mac/"
