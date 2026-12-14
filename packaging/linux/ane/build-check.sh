#!/bin/bash
# Builds ane_t6021.ko out of tree against the running kernel, unprivileged,
# from the pinned driver plus our patch series. Nothing is installed.
#   build-check.sh [BUILD_DIR]   (default: <repo>/.superpowers/ane-build)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
src=${SF_ANE_SRC:-$repo/third_party/linux-ane}
out=${1:-$repo/.superpowers/ane-build}
kdir=${KERNELDIR:-/lib/modules/$(uname -r)/build}
ver=$(git -C "$src" rev-parse --short=12 HEAD)

[ -d "$src/ane/t6021" ] || { echo "build-check: driver source missing at $src (Task 1)"; exit 2; }
rm -rf "$out"; mkdir -p "$out"
cp -a "$src/ane" "$out/ane"
for p in "$here"/patches/*.patch; do
  [ -e "$p" ] || continue
  echo "applying $(basename "$p")"
  patch -d "$out" -p1 --forward --batch < "$p"
done
make -C "$kdir" M="$out/ane/t6021" ANE_VERSION="siliconfan-$ver" modules
ko="$out/ane/t6021/ane_t6021.ko"
[ -f "$ko" ] || { echo "build-check: no $ko"; exit 1; }
echo "built: $ko"
