#!/bin/bash
# Copies SiliconFan to the EFI partition for the macOS side (Plan 5). Run in Konsole:
#   sudo packaging/linux/to-mac.sh
# Writes only <ESP>/siliconfan-mac/: a git bundle of every branch, Fedora's fan config,
# HANDOFF.md, branch.txt and README.txt. Never touches anything else on the partition, and
# never deletes back/ (what the Mac sent).
# Tests: $SF_ESP (partition, skips the root check), $SF_REPO, $SF_CONFIG.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="${SF_REPO:-$(cd "$HERE/../.." && pwd)}"
ESP="${SF_ESP:-/boot/efi}"
CONFIG="${SF_CONFIG:-/etc/siliconfan/config.toml}"
OUT="$ESP/siliconfan-mac"

fail() { echo "STOPPED: $1"; exit 1; }
# git as the checkout's owner (root's git refuses a user-owned repo).
as_user() {
  if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ]; then sudo -u "$SUDO_USER" "$@"; else "$@"; fi
}

[ -n "${SF_ESP:-}" ] || [ "$(id -u)" = 0 ] || fail "run with sudo (the EFI partition is root-only)"
[ -d "$ESP" ] || fail "no EFI partition at $ESP"
# An unmounted /boot/efi is just an empty folder on the root filesystem: the Mac would see nothing.
[ -n "${SF_ESP:-}" ] || mountpoint -q "$ESP" || fail "$ESP is not mounted (the EFI partition)"

changes="$(as_user git -C "$REPO" status --porcelain --untracked-files=no)" || fail "$REPO is not a git checkout"
[ -z "$changes" ] || { echo "$changes"; fail "commit your changes first (the Mac gets only what is committed)"; }
untracked="$(as_user git -C "$REPO" status --porcelain --untracked-files=normal | grep '^??')"
if [ -n "$untracked" ]; then
  echo "Note: these untracked files stay behind (not committed):"
  echo "$untracked"
fi
branch="$(as_user git -C "$REPO" rev-parse --abbrev-ref HEAD)"

tmp="$(mktemp -d)" || fail "making a temporary folder"
trap 'rm -rf "$tmp"' EXIT
[ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && chown "$SUDO_USER" "$tmp"
as_user git -C "$REPO" bundle create "$tmp/siliconfan.bundle" --all >/dev/null 2>&1 || fail "making the git bundle"
as_user git -C "$REPO" bundle verify "$tmp/siliconfan.bundle" >/dev/null 2>&1 || fail "the git bundle did not verify"

size_kb=$(( ($(wc -c < "$tmp/siliconfan.bundle") + 1023) / 1024 ))
free_kb="$(df -Pk "$ESP" | awk 'NR == 2 {print $4}')"
# Keep 64 MB spare after the copy: m1n1's boot.bin lives here and update-m1n1 needs room.
[ "$free_kb" -ge $((size_kb * 2 + 65536)) ] || fail "not enough room on $ESP (${free_kb} KB free, bundle ${size_kb} KB, 64 MB kept spare)"

mkdir -p "$OUT" || fail "making $OUT"
cp "$tmp/siliconfan.bundle" "$OUT/siliconfan.bundle" || fail "copying the bundle"
cp "$REPO/packaging/macos/HANDOFF.md" "$OUT/HANDOFF.md" || fail "copying HANDOFF.md"
echo "$branch" > "$OUT/branch.txt"
if [ -f "$CONFIG" ]; then
  cp "$CONFIG" "$OUT/config.toml" || fail "copying $CONFIG"
else
  rm -f "$OUT/config.toml"
  echo "Note: no Fedora config at $CONFIG; the Mac starts with defaults."
fi
cat > "$OUT/README.txt" <<'TXT'
SiliconFan for macOS: start here.

1. In Terminal, find and mount this partition (the FAT "EFI" one that holds m1n1/boot.bin):
     diskutil list | grep -i efi
     sudo diskutil mount <the EFI partition, e.g. disk0s4>
   It appears under /Volumes (usually /Volumes/EFI).

2. Start Claude in Terminal or the Claude app and say:
     follow /Volumes/EFI/siliconfan-mac/HANDOFF.md
   (use the real /Volumes path if macOS named it differently)
TXT

echo "Copied to $OUT (bundle ${size_kb} KB, branch $branch)."
echo "On the Mac, read $OUT/README.txt — in short:"
sed -n '4,5p;9p' "$OUT/README.txt"
