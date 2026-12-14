#!/bin/bash
# Double-click helper: loads the read-only siliconfan_smc module, lists and reads a few SMC
# keys, compares system power with the existing sensor, saves the key list, then unloads it.
cd "$(dirname "$0")/../.." || exit 1
KO=kmod/siliconfan_smc/siliconfan_smc.ko
OUT="$HOME/siliconfan-smc-keys.txt"
step="start"
finish() {
  sudo rmmod siliconfan_smc 2>/dev/null
  echo
  if [ "$step" = "done" ]; then echo "Module test passed its steps — tell Claude it's finished."; else echo "Failed at: $step — copy the messages above into Claude."; fi
  read -r -p "Press Enter to close." _
  exit 0
}
trap finish EXIT
echo "SiliconFan module test. Enter your password when asked."
[ -f "$KO" ] || { step="module not built ($KO)"; exit 1; }
step="loading the module"
sudo rmmod siliconfan_smc 2>/dev/null
sudo insmod "$KO" || exit 1
sleep 1
step="listing keys"
smc() { sudo python3 -c 'import sys;f=open("/dev/siliconfan_smc","r+");f.write(sys.argv[1]+"\n");f.flush();f.seek(0);print(f.read(),end="")' "$1"; }
LIST=$(smc list) || exit 1
echo "$LIST" > "$OUT"
echo "$LIST" | head -1
echo "Readable keys listed: $(echo "$LIST" | grep -vc '^#')   (T/P keys: $(echo "$LIST" | grep -c '^[TP]'))"
step="reading keys"
READ=$(smc "read Tp01 Tp05 Tg0f PSTR ZZZZ") || exit 1
echo "$READ"
echo "$READ" >> "$OUT"
step="comparing system power"
H=$(dirname "$(grep -l macsmc_hwmon /sys/class/hwmon/*/name)")
SYS_HW=$(for f in "$H"/power*_label; do grep -q 'Total System Power' "$f" && cat "${f%_label}_input"; done)
python3 - "$READ" "$SYS_HW" <<'PY'
import struct, sys
vals = dict(l.split(" ", 1) for l in sys.argv[1].splitlines() if " " in l)
hw = float(sys.argv[2]) / 1e6 if sys.argv[2] else None
for k in ("Tp01", "Tp05", "Tg0f"):
    v = vals.get(k, "")
    print(f"{k}: {struct.unpack('<f', bytes.fromhex(v))[0]:.1f} °C" if len(v) == 8 else f"{k}: {v or 'missing'}")
p = vals.get("PSTR", "")
smc = struct.unpack('<f', bytes.fromhex(p))[0] if len(p) == 8 else None
print(f"PSTR via module: {smc:.2f} W, via hwmon: {hw:.2f} W" if smc is not None and hw else f"PSTR: {p}, hwmon: {hw}")
print("ZZZZ refused:", vals.get("ZZZZ", "").strip() == "!EPERM")
PY
echo
echo "Kernel log (last lines):"
sudo dmesg | tail -5
echo "Full key list saved to $OUT"
step="done"
