#!/bin/bash
# Double-click helper: installs what's needed to build the SiliconFan app (Node, WebKitGTK
# and friends) and reinstalls the SiliconFan service from the current source.
# Asks for your password once.
cd "$(dirname "$0")/../.." || exit 1
fail() { echo; echo "Step failed: $1 — copy the messages above into Claude."; read -r -p "Press Enter to close." _; exit 1; }

echo "SiliconFan dev setup. Enter your password when asked (it stays invisible while typing)."
echo
echo "== 1/3 Installing build tools (Node, WebKitGTK)…"
sudo dnf install -y /usr/bin/node /usr/bin/npm webkit2gtk4.1-devel openssl-devel \
  librsvg2-devel libappindicator-gtk3-devel || fail "installing packages"

echo
echo "== 2/3 Building the SiliconFan service…"
cargo build --release -p siliconfan-daemon || fail "building the service"

echo
echo "== 3/3 Reinstalling the SiliconFan service…"
sudo packaging/linux/install.sh || fail "reinstalling the service"

echo
echo "Node:     $(node --version)"
echo "WebKit:   $(pkg-config --modversion webkit2gtk-4.1)"
echo "Service:  $(systemctl is-active siliconfand)"
echo
echo "All done — tell Claude it's finished."
read -r -p "Press Enter to close." _
