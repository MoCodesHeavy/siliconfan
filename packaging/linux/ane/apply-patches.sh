#!/bin/bash
# DKMS PRE_BUILD: apply SiliconFan's driver patch series, in order, to the build copy.
set -e
for p in patches/*.patch; do
  [ -e "$p" ] || continue
  patch -p1 --forward --batch < "$p"
done
