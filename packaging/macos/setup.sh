#!/bin/bash
# SiliconFan one-click setup for macOS: build tools (asks first), build, install, login item.
# Runs as you; asks for your password once, for the system install. bash 3.2 compatible.
# Usage: packaging/macos/setup.sh [--config FEDORA_CONFIG.toml]
set -u
# A failed download piped into an installer must fail the step, not show up later.
set -o pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
NODE_DIR="$HOME/.siliconfan/node"
NODE_SUMS="https://nodejs.org/dist/latest-v24.x/SHASUMS256.txt"
AGENT=io.github.mocodesheavy.siliconfan
CONFIG=""
if [ "${1:-}" = "--config" ] && [ -n "${2:-}" ]; then CONFIG="$2"; fi

fail() {
  echo
  echo "STOPPED: $1. Copy the messages above into Claude."
  exit 1
}
step() { echo; echo "== $1/6 $2 =="; }

export PATH="$NODE_DIR/bin:$HOME/.cargo/bin:$PATH"
have() { command -v "$1" >/dev/null 2>&1; }

step 1 "Build tools"
need_xcode=0; need_rust=0; need_node=0
xcode-select -p >/dev/null 2>&1 || need_xcode=1
have cargo || need_rust=1
have node || need_node=1
if [ $need_xcode = 1 ] || [ $need_rust = 1 ] || [ $need_node = 1 ]; then
  echo "These are missing and will be downloaded:"
  [ $need_xcode = 1 ] && echo "  - Apple's command-line tools (Apple's own installer window)"
  [ $need_rust = 1 ] && echo "  - Rust, from https://sh.rustup.rs (about 300 MB)"
  [ $need_node = 1 ] && echo "  - Node.js, the macOS arm64 build from nodejs.org (checksum-checked, about 50 MB)"
  printf "Download these now? [y/N] "
  read -r ans
  case "$ans" in y|Y) ;; *) fail "downloads declined" ;; esac
fi
if [ $need_xcode = 1 ]; then
  xcode-select --install
  echo "Finish Apple's installer window; waiting for it..."
  n=0
  until xcode-select -p >/dev/null 2>&1; do
    n=$((n + 1)); [ $n -gt 360 ] && fail "Apple's command-line tools did not finish installing"
    sleep 5
  done
fi
if [ $need_rust = 1 ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path || fail "installing Rust"
fi
if [ $need_node = 1 ]; then
  tmp="$(mktemp -d)" || fail "making a temporary folder"
  curl -fsSL "$NODE_SUMS" -o "$tmp/SHASUMS256.txt" || fail "downloading Node.js checksums"
  line="$(grep 'darwin-arm64\.tar\.gz$' "$tmp/SHASUMS256.txt" | head -n 1)"
  sum="$(echo "$line" | awk '{print $1}')"
  file="$(echo "$line" | awk '{print $2}')"
  [ -n "$sum" ] && [ -n "$file" ] || fail "no macOS arm64 Node.js in $NODE_SUMS"
  curl -fsSL "$(dirname "$NODE_SUMS")/$file" -o "$tmp/$file" || fail "downloading $file"
  got="$(shasum -a 256 "$tmp/$file" | awk '{print $1}')"
  [ "$got" = "$sum" ] || fail "the Node.js download failed its checksum (expected $sum, got $got)"
  mkdir -p "$NODE_DIR" && tar -xzf "$tmp/$file" -C "$NODE_DIR" --strip-components 1 || fail "unpacking Node.js"
  rm -rf "$tmp"
fi

step 2 "Build the service"
(cd "$REPO" && cargo build --release -p siliconfan-daemon) || fail "building the service"

step 3 "Build the app"
(cd "$REPO/app" && npm ci && npx tauri build --bundles app) || fail "building the app"

step 4 "Install (asks for your password)"
if [ -n "$CONFIG" ]; then
  sudo "$HERE/install.sh" --config "$CONFIG" || fail "installing"
else
  sudo "$HERE/install.sh" || fail "installing"
fi

step 5 "Start at login"
LA="$HOME/Library/LaunchAgents"
mkdir -p "$LA" && cp "$HERE/$AGENT.plist" "$LA/$AGENT.plist" || fail "installing the login item"
uid="$(id -u)"
launchctl bootout "gui/$uid/$AGENT" >/dev/null 2>&1
# Straight after bootout launchd can still be unloading the old job ("5: Input/output error").
loaded=""
for _ in 1 2 3 4 5; do
  launchctl bootstrap "gui/$uid" "$LA/$AGENT.plist" && { loaded=1; break; }
  sleep 1
done
[ -n "$loaded" ] || fail "loading the login item"
open -a "${SF_ROOT:-}/Applications/SiliconFan.app"

step 6 "Desktop shortcut"
DESK="$HOME/Desktop/SiliconFan setup.command"
if [ ! -e "$DESK" ]; then
  # The template's comment lines, then this checkout's setup.sh, shell-quoted (any path works).
  { grep -v '^exec ' "$HERE/SiliconFan setup.command"; printf 'exec %q\n' "$HERE/setup.sh"; } > "$DESK" && chmod 755 "$DESK"
  echo "Put \"SiliconFan setup\" on the Desktop (double-click to rebuild and reinstall)."
fi

echo
echo "Done. SiliconFan is in the menu bar and starts at login."
