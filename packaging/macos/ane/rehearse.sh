#!/bin/bash
# SiliconFan Neural Engine — recovery rehearsal, run on macOS before the first
# boot with the patched device tree:   sudo bash rehearse.sh [--collect]
# Finds the Fedora EFI partition (the one holding m1n1/boot.bin), checks the
# SiliconFan backup of the boot file is there and can be copied, and writes
# siliconfan-ane/rehearsal.ok on that partition. Changes nothing else.
# --collect also runs the driver project's collect-macos.sh (read-only) there.
# Works with macOS's bash 3.2.
set -u
collect=""; case " $* " in *" --collect "*) collect=1;; esac
here=$(cd "$(dirname "$0")" && pwd)
say() { echo "== $*"; }
die() { echo "STOPPED: $*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || [ -n "${SF_TEST:-}" ] || die "run it with sudo: sudo bash $0"

mountpoint_of() { diskutil info "$1" | sed -n 's/^ *Mount Point: *//p'; }

say "Looking for the Fedora EFI partition"
found="" ; foundmp="" ; mounted_by_us=""
for id in $(diskutil list | awk '/EFI/ {print $NF}'); do
  mp=$(mountpoint_of "$id"); ours=""
  if [ -z "$mp" ]; then
    diskutil mount "$id" >/dev/null 2>&1 || continue
    mp=$(mountpoint_of "$id"); ours=1
  fi
  if [ -n "$mp" ] && [ -f "$mp/m1n1/boot.bin" ]; then
    found="$found $id"; foundmp=$mp
    [ -n "$ours" ] && mounted_by_us="$mounted_by_us $id"
  elif [ -n "$ours" ]; then
    diskutil unmount "$id" >/dev/null 2>&1
  fi
done
cleanup() { for id in $mounted_by_us; do diskutil unmount "$id" >/dev/null 2>&1; done; }
trap cleanup EXIT
n=$(echo $found | wc -w | tr -d ' ')
[ "$n" = 0 ] && die "no Fedora EFI partition (one with m1n1/boot.bin) found"
[ "$n" = 1 ] || die "several partitions hold m1n1/boot.bin:$found — not guessing; tell Claude"
id=$(echo $found); esp=$foundmp
say "Fedora EFI partition: $id at $esp"

stock="$esp/m1n1/boot.bin.siliconfan-stock"
[ -f "$stock" ] || die "$stock is missing — run the SiliconFan Neural Engine setup in Fedora first"

say "Rehearsing the restore (copies to a temporary folder, the partition is not changed)"
tmp=$(mktemp -d) || die "no temp folder"
cp "$esp/m1n1/boot.bin" "$tmp/boot.bin" && cp "$stock" "$tmp/boot.bin.restore" && cp "$tmp/boot.bin.restore" "$tmp/boot.bin" \
  || { rm -rf "$tmp"; die "the copy rehearsal failed"; }
sha() { if command -v shasum >/dev/null; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1; }
s_cur=$(sha "$esp/m1n1/boot.bin"); s_stock=$(sha "$stock"); s_copy=$(sha "$tmp/boot.bin")
rm -rf "$tmp"
[ "$s_copy" = "$s_stock" ] || die "rehearsed copy doesn't match the backup"

mkdir -p "$esp/siliconfan-ane" || die "can't write to $esp"
ver=$(sw_vers -productVersion 2>/dev/null || echo unknown); build=$(sw_vers -buildVersion 2>/dev/null || echo unknown)
{
  echo "date $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "macos $ver ($build)"
  echo "partition $id"
  echo "boot.bin sha256 $s_cur"
  echo "boot.bin.siliconfan-stock sha256 $s_stock"
} > "$esp/siliconfan-ane/rehearsal.ok" || die "couldn't write the marker"
say "Rehearsal OK — marker written to $esp/siliconfan-ane/rehearsal.ok"

if [ -n "$collect" ]; then
  if [ -f "$here/collect-macos.sh" ]; then
    say "Running collect-macos.sh (read-only; no serial number or UUID is saved)"
    (cd "$esp/siliconfan-ane" && bash "$here/collect-macos.sh") || echo "collect-macos.sh failed — not needed for the install"
  else
    echo "collect-macos.sh not found next to this script — skipped"
  fi
fi
echo
echo "Done. Read RECOVERY.md (next to this script) once, then restart into Fedora."
