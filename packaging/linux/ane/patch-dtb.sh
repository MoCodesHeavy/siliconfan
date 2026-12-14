#!/bin/bash
# patch-dtb.sh SRC_DIR OUT_DIR
# Copies every Apple silicon DTB update-m1n1 bundles (apple/t6*.dtb,
# apple/t81*.dtb) from SRC_DIR to OUT_DIR, adding the Neural Engine nodes to
# t8112-j493.dtb only. Builds in OUT_DIR.new and swaps at the end, so on any
# failure OUT_DIR stays exactly as it was. Exit: 0 ok, 2 bad input, 3 the
# source already has ANE nodes.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
[ $# -eq 2 ] || { echo "usage: patch-dtb.sh SRC_DIR OUT_DIR" >&2; exit 2; }
src=$1 out=${2%/}
j493="$src/apple/t8112-j493.dtb"
[ -f "$j493" ] || { echo "patch-dtb: $j493 not found" >&2; exit 2; }
new="$out.new"
rm -rf "$new"; mkdir -p "$new/apple"
trap 'rm -rf "$new"' EXIT
shopt -s nullglob
for f in "$src"/apple/t6*.dtb "$src"/apple/t81*.dtb; do
  cp -p "$f" "$new/apple/"
done
rc=0
python3 -I "$here/ane_dtb.py" "$j493" "$new/apple/t8112-j493.dtb" || rc=$?
[ $rc -eq 0 ] || exit $rc
if [ -d "$out" ]; then
  old="$out.old.$$"
  mv "$out" "$old"; mv "$new" "$out"; rm -rf "$old"
else
  mv "$new" "$out"
fi
trap - EXIT
