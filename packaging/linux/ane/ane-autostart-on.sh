#!/bin/bash
# SiliconFan Neural Engine (experimental) — load the driver automatically
# during every startup, with a crash guard. Takes effect
# from the next restart; nothing loads now.
. "$(dirname "$0")/ane-common.sh"
need_root "$@"
echo "SiliconFan Neural Engine auto-start (experimental)."
[ -x "$R$HOOK" ] || die "the Neural Engine isn't installed yet — run Neural Engine setup"
st="$R/var/lib/siliconfan"
if [ -f "$st/ane-autostart-stopped" ]; then
  echo; echo "Auto-start had switched itself off:"; cat "$st/ane-autostart-stopped"
  echo "Switching it back on. If a boot goes wrong again, the guard stops it again."
  # Resuming after a stop: the old guard belongs to the boot that went wrong.
  rm -f "$st/ane-autostart-stopped" "$st/ane-loading"
fi
autostart_off  # clears any earlier version (the delayed timer) first
install -Dm755 "$HERE/ane-autoload.sh" "$R$LIBEXEC/ane-autoload.sh" || die "installing ane-autoload.sh"
install -Dm644 "$HERE/siliconfan-ane-autoload.service" "$R/etc/systemd/system/siliconfan-ane-autoload.service" || die "installing the service"
for u in siliconfan-ane-confirm.service siliconfan-ane-confirm.timer; do
  install -Dm644 "$HERE/$u" "$R/etc/systemd/system/$u" || die "installing $u"
done
systemctl daemon-reload || true
systemctl enable siliconfan-ane-autoload.service || die "enabling the service"
systemctl enable siliconfan-ane-confirm.timer || die "enabling the confirm timer"
echo
echo "On. From the next restart the Neural Engine driver loads during startup."
echo "Skip it for one boot: at the boot menu press e and add siliconfan_ane=off to the linux line."
echo "To take it off this Mac: run Neural Engine setup and type REMOVE."
pause
