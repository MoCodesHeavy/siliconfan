#!/bin/bash
# SiliconFan Neural Engine (experimental) — stop loading the driver at startup.
# A driver that's already loaded stays until the next restart.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
autostart_off
echo "Auto-start off. The driver no longer loads at startup (run Neural Engine setup to switch it back on)."
pause
