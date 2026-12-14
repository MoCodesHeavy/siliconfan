"""Tests for the macOS one-click setup (setup.sh), installer and uninstaller.

PATH holds only stubs (logging argv to $SF_ROOT/calls) and links to a few basic tools, so the
scripts see exactly the tools a test gives them. $SF_ROOT prefixes every system path the
scripts write; $HOME is a temp dir.
"""
import os
import plistlib
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

MAC = Path(__file__).resolve().parent.parent
REPO = MAC.parent.parent
BASICS = ["bash", "sh", "cat", "mkdir", "cp", "chmod", "chown", "rm", "ln", "sed", "grep", "awk", "dirname",
          "basename", "mktemp", "sleep", "tr", "head", "env", "ls", "mv", "touch", "readlink"]

STUB = """#!/bin/bash
echo "$(basename "$0") $*" >> "$SF_ROOT/calls"
case "$(basename "$0")" in
  cargo) [ -n "$SF_CARGO_FAIL" ] && exit 101 ;;
  sudo) [ -n "$SF_SUDO_FAIL" ] && exit 1 ;;
  id) [ "$1" = "-u" ] && { echo 501; exit 0; } ;;
  shasum) echo "${SF_SUM:-abc123}  $3"; exit 0 ;;
  curl)
    out=""; prev=""
    for a in "$@"; do [ "$prev" = "-o" ] && out="$a"; prev="$a"; done
    case "$*" in
      *SHASUMS256*) printf 'fff  node-v24.9.0-darwin-x64.tar.gz\\nabc123  node-v24.9.0-darwin-arm64.tar.gz\\n' > "$out" ;;
      *darwin-arm64*) echo tarball > "$out" ;;
    esac ;;
esac
exit 0
"""


class Base(unittest.TestCase):
    def setUp(self):
        self.r = r = Path(tempfile.mkdtemp())
        self.home = r / "home"
        (self.home / "Desktop").mkdir(parents=True)
        (r / "bin").mkdir()
        for t in BASICS:
            p = shutil.which(t)
            if p:
                (r / "bin" / t).symlink_to(p)
        self.calls = r / "calls"

    def tearDown(self):
        shutil.rmtree(self.r)

    def stub(self, *names):
        for c in names:
            p = self.r / "bin" / c
            p.write_text(STUB)
            p.chmod(0o755)

    def run_script(self, name, *args, stdin="", **env):
        e = {"SF_ROOT": str(self.r), "PATH": str(self.r / "bin"), "HOME": str(self.home), "SF_NO_PAUSE": "1"}
        e.update(env)
        return subprocess.run(["bash", str(MAC / name), *args], input=stdin, env=e, capture_output=True, text=True)

    def lines(self):
        return self.calls.read_text().splitlines() if self.calls.exists() else []

    def idx(self, prefix):
        return next(i for i, x in enumerate(self.lines()) if x.startswith(prefix))


class Static(unittest.TestCase):
    def test_bash32_safe(self):
        for name in ["setup.sh", "install.sh", "uninstall.sh", "SiliconFan setup.command"]:
            text = (MAC / name).read_text()
            for bad in ["declare -A", "mapfile", "readarray", ",,}", "^^}", "&>>", "|&"]:
                self.assertNotIn(bad, text, f"{name}: {bad}")
            r = subprocess.run(["bash", "-n", str(MAC / name)], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, f"{name}: {r.stderr}")

    def test_plists_parse(self):
        d = plistlib.loads((MAC / "io.github.mocodesheavy.siliconfand.plist").read_bytes())
        self.assertEqual(d, {
            "Label": "io.github.mocodesheavy.siliconfand",
            "ProgramArguments": ["/Library/PrivilegedHelperTools/siliconfand"],
            "RunAtLoad": True,
            "KeepAlive": True,
            # No launchd resource limits: with them the daemon ran at priority 20, below a user
            # CPU load, and ticks stalled up to 3.6 s exactly when the fan mattered (round 2).
            "ProcessType": "Interactive",
            "StandardOutPath": "/Library/Logs/SiliconFan/siliconfand.log",
            "StandardErrorPath": "/Library/Logs/SiliconFan/siliconfand.log",
        })
        a = plistlib.loads((MAC / "io.github.mocodesheavy.siliconfan.plist").read_bytes())
        self.assertEqual(a, {
            "Label": "io.github.mocodesheavy.siliconfan",
            "ProgramArguments": ["/Applications/SiliconFan.app/Contents/MacOS/siliconfan-app", "--hidden"],
            "RunAtLoad": True,
            "KeepAlive": False,
            "LimitLoadToSessionType": "Aqua",
        })


class Setup(Base):
    def test_asks_once_before_downloads(self):
        self.stub("xcode-select", "curl", "shasum", "tar", "sudo", "launchctl", "open", "id")
        r = self.run_script("setup.sh", stdin="n\n")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("STOPPED: downloads declined", r.stdout)
        self.assertEqual(r.stdout.count("[y/N]"), 1)
        self.assertIn("Rust", r.stdout)
        self.assertIn("Node.js", r.stdout)
        self.assertFalse(any(x.startswith("curl") for x in self.lines()))

    def test_nothing_to_download_asks_nothing(self):
        self.stub("xcode-select", "cargo", "node", "npm", "npx", "sudo", "launchctl", "open", "id", "curl")
        r = self.run_script("setup.sh", "--config", "/Volumes/EFI/siliconfan-mac/config.toml")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertNotIn("[y/N]", r.stdout)
        self.assertFalse(any(x.startswith("curl") for x in self.lines()))
        order = ["cargo build --release -p siliconfan-daemon", "npm ci", "npx tauri build --bundles app", "sudo ",
                 "launchctl bootstrap gui/501", "open "]
        pos = [self.idx(p) for p in order]
        self.assertEqual(pos, sorted(pos), self.lines())
        sudo = self.lines()[self.idx("sudo ")]
        self.assertTrue(sudo.endswith("packaging/macos/install.sh --config /Volumes/EFI/siliconfan-mac/config.toml"), sudo)
        agent = self.home / "Library/LaunchAgents/io.github.mocodesheavy.siliconfan.plist"
        self.assertTrue(agent.exists())

    def test_downloads_node_with_checksum(self):
        self.stub("xcode-select", "cargo", "npm", "npx", "sudo", "launchctl", "open", "id", "curl", "shasum", "tar")
        r = self.run_script("setup.sh", stdin="y\n")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        l = self.lines()
        self.assertTrue(any("https://nodejs.org/dist/latest-v24.x/SHASUMS256.txt" in x for x in l), l)
        self.assertTrue(any("node-v24.9.0-darwin-arm64.tar.gz" in x and x.startswith("curl") for x in l), l)
        self.assertLess(self.idx("shasum"), self.idx("tar "))
        self.assertTrue(any(x.startswith("tar ") and str(self.home / ".siliconfan/node") in x for x in l), l)

    def test_node_checksum_mismatch_stops(self):
        self.stub("xcode-select", "cargo", "npm", "npx", "sudo", "launchctl", "open", "id", "curl", "shasum", "tar")
        r = self.run_script("setup.sh", stdin="y\n", SF_SUM="bad")
        self.assertEqual(r.returncode, 1)
        self.assertIn("STOPPED", r.stdout)
        self.assertIn("checksum", r.stdout)
        self.assertFalse(any(x.startswith("tar ") for x in self.lines()))
        self.assertFalse(any(x.startswith("cargo") for x in self.lines()))

    def test_build_failure_stops_before_install(self):
        self.stub("xcode-select", "cargo", "node", "npm", "npx", "sudo", "launchctl", "open", "id")
        r = self.run_script("setup.sh", SF_CARGO_FAIL="1")
        self.assertEqual(r.returncode, 1)
        self.assertIn("Copy the messages above into Claude.", r.stdout)
        self.assertFalse(any(x.startswith("sudo") for x in self.lines()))

    def test_desktop_launcher_once(self):
        self.stub("xcode-select", "cargo", "node", "npm", "npx", "sudo", "launchctl", "open", "id")
        self.run_script("setup.sh")
        cmd = self.home / "Desktop/SiliconFan setup.command"
        self.assertTrue(cmd.exists())
        self.assertTrue(os.access(cmd, os.X_OK))
        self.assertIn(str(MAC / "setup.sh"), cmd.read_text())
        cmd.write_text("mine")
        self.run_script("setup.sh")
        self.assertEqual(cmd.read_text(), "mine")


class Install(Base):
    def setUp(self):
        super().setUp()
        self.stub("launchctl", "ditto", "id")
        self.cfg = self.r / "Library/Application Support/SiliconFan/config.toml"
        self.fedora = self.r / "fedora.toml"
        self.fedora.write_text("mode = 'custom'\n")
        self.build = self.r / "build"
        (self.build / "bundle/macos/SiliconFan.app").mkdir(parents=True)
        for b in ("siliconfand", "siliconfanctl"):
            (self.build / b).write_text("bin")

    def install(self, *args):
        return self.run_script("install.sh", *args, SF_BUILD=str(self.build))

    def test_install_imports_config_first_time(self):
        r = self.install("--config", str(self.fedora))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.cfg.read_text(), "mode = 'custom'\n")
        self.assertTrue((self.r / "Library/PrivilegedHelperTools/siliconfand").exists())
        self.assertEqual(os.readlink(self.r / "usr/local/bin/siliconfanctl"), "/Library/PrivilegedHelperTools/siliconfanctl")
        self.assertTrue((self.r / "Library/LaunchDaemons/io.github.mocodesheavy.siliconfand.plist").exists())
        self.assertTrue((self.r / "Library/Logs/SiliconFan").is_dir())

    def test_install_keeps_existing_config(self):
        self.cfg.parent.mkdir(parents=True)
        self.cfg.write_text("mine\n")
        self.install("--config", str(self.fedora))
        self.assertEqual(self.cfg.read_text(), "mine\n")

    def test_install_replaces_app_and_reloads_daemon(self):
        old = self.r / "Applications/SiliconFan.app/old"
        old.parent.mkdir(parents=True)
        old.write_text("x")
        r = self.install()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertFalse(old.exists())
        self.assertLess(self.idx("launchctl bootout system/io.github.mocodesheavy.siliconfand"), self.idx("ditto"))
        self.assertLess(self.idx("ditto"), self.idx("launchctl bootstrap system"))

    def test_install_refuses_without_build(self):
        shutil.rmtree(self.build)
        r = self.install()
        self.assertEqual(r.returncode, 1)
        self.assertIn("STOPPED", r.stdout)
        self.assertFalse(any(x.startswith("launchctl") for x in self.lines()))


class Uninstall(Base):
    def setUp(self):
        super().setUp()
        self.stub("launchctl", "id")
        helper = self.r / "Library/PrivilegedHelperTools/siliconfand"
        helper.parent.mkdir(parents=True)
        helper.write_text(STUB)
        helper.chmod(0o755)
        self.cfg = self.r / "Library/Application Support/SiliconFan/config.toml"
        self.cfg.parent.mkdir(parents=True)
        self.cfg.write_text("curves\n")
        agent = self.r / "Users/owner/Library/LaunchAgents/io.github.mocodesheavy.siliconfan.plist"
        agent.parent.mkdir(parents=True)
        agent.write_text("x")
        self.agent = agent
        (self.r / "Applications/SiliconFan.app").mkdir(parents=True)

    def test_uninstall_hands_back_first(self):
        r = self.run_script("uninstall.sh", stdin="n\n")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.lines()[0], "siliconfand --restore-auto")
        self.assertIn("launchctl bootout system/io.github.mocodesheavy.siliconfand", self.lines())
        self.assertTrue(any(re.match(r"launchctl bootout gui/501/io\.github\.mocodesheavy\.siliconfan$", x) for x in self.lines()), self.lines())
        self.assertFalse(self.agent.exists())
        self.assertFalse((self.r / "Applications/SiliconFan.app").exists())
        self.assertFalse((self.r / "Library/PrivilegedHelperTools/siliconfand").exists())
        self.assertTrue(self.cfg.exists(), "curves kept on n")

    def test_uninstall_hands_back_again_once_the_service_is_gone(self):
        # A daemon still running after the first hand-back can take the fan again (seen on the
        # j493, 2026-12-05), so the last word comes after bootout, before the helper is deleted.
        self.run_script("uninstall.sh", stdin="n\n")
        lines = self.lines()
        boot = lines.index("launchctl bootout system/io.github.mocodesheavy.siliconfand")
        self.assertIn("siliconfand --restore-auto", lines[boot + 1:], lines)

    def test_uninstall_deletes_curves_on_yes(self):
        self.run_script("uninstall.sh", stdin="y\n")
        self.assertFalse(self.cfg.parent.exists())


if __name__ == "__main__":
    unittest.main()
