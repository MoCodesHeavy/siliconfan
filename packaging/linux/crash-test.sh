#!/bin/bash
# Fail-safe test: hard-kills siliconfand (like a crash) and shows that the fan goes back to Apple.
H=$(dirname "$(grep -l macsmc_hwmon /sys/class/hwmon/*/name)")
show() { echo "$1: fan $(cat "$H/fan1_input") RPM, target $(cat "$H/fan1_target")  [$(systemctl is-active siliconfand)]"; }
echo "SiliconFan crash test — enter your password when asked."
show "before kill -9"
sudo systemctl kill -s KILL siliconfand || { read -r -p "Failed. Press Enter to close." _; exit 1; }
for i in 1 2 3 4 5 6; do sleep 1; show "after ${i}s"; done
echo
echo "Expected: target drops to Apple's value (0 or ~1200) within a few seconds, then the service restarts."
read -r -p "Press Enter to close." _
