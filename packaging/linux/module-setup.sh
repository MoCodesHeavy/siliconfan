#!/bin/bash
# Double-click helper: installs what's needed to build the read-only sensor module
# (kernel headers for the running kernel + DKMS). Asks for your password once.
fail() { echo; echo "Step failed: $1 — copy the messages above into Claude."; read -r -p "Press Enter to close." _; exit 1; }
echo "SiliconFan module setup. Enter your password when asked (it stays invisible while typing)."
echo
echo "== Installing kernel headers and DKMS…"
sudo dnf install -y kernel-16k-devel-matched dkms || fail "installing packages"
echo
ls -d "/lib/modules/$(uname -r)/build" || fail "kernel headers for $(uname -r) not found"
echo
echo "All done — tell Claude it's finished."
read -r -p "Press Enter to close." _
