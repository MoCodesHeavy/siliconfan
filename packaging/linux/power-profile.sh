#!/bin/bash
# Double-click helper: switches the tuned power profile. Usage: power-profile.sh balanced|throughput-performance
# "balanced" lets the CPU clocks drop when idle (governor schedutil); "throughput-performance"
# pins every core at its maximum clock (governor performance).
profile="${1:-balanced}"
case "$profile" in balanced|throughput-performance) ;; *) echo "unknown profile: $profile"; read -r -p "Press Enter to close." _; exit 1;; esac
echo "Switching the power profile to '$profile'. Enter your password when asked."
echo "Before: $(tuned-adm active 2>/dev/null | sed 's/Current active profile: //')"
if sudo tuned-adm profile "$profile"; then
  sleep 1
  echo "After:  $(tuned-adm active 2>/dev/null | sed 's/Current active profile: //')"
  for p in /sys/devices/system/cpu/cpufreq/policy*; do
    echo "  $(basename "$p"): governor $(cat "$p/scaling_governor"), now $(( $(cat "$p/scaling_cur_freq") / 1000 )) MHz"
  done
else
  echo "Failed — copy the messages above into Claude."
fi
read -r -p "Press Enter to close." _
