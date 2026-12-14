#!/bin/bash
# SiliconFan Neural Engine (experimental) — try to unload the driver.
# Once the firmware has started, only a restart stops it; this then says so.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
if modprobe -r "$MODULE"; then echo "Unloaded."; else echo "Couldn't unload (normal once the firmware runs) — restart to stop it."; fi
pause
