#!/bin/bash
# Double-click helper: installs SiliconFan (asks for your password), then offers to reboot.
cd "$(dirname "$0")/../.." || exit 1
echo "Installing SiliconFan. Enter your password when asked (it stays invisible while typing)."
echo
echo "Building the SiliconFan service..."
cargo build --release -p siliconfan-daemon || { echo "Build failed — copy the messages above into Claude."; read -r -p "Press Enter to close." _; exit 1; }
if sudo packaging/linux/install.sh; then
  echo
  read -r -p "Reboot now to switch on fan control? [y/N] " a
  if [[ "$a" =~ ^[Yy]$ ]]; then
    sudo reboot
  else
    echo "OK — reboot later to switch on fan control. You can close this window."
  fi
else
  echo
  echo "Install failed — copy the messages above into Claude."
fi
read -r -p "Press Enter to close." _
