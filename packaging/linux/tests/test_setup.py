"""Tests for the one-click SiliconFan (fan control) setup, packaging/linux/setup.sh.

System commands are stubs on PATH that log their argv to $SF_ROOT/calls; sudo only
logs (it never runs the real installer). $SF_ROOT prefixes /sys reads.
"""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

LINUX = Path(__file__).resolve().parent.parent

STUB = """#!/bin/bash
echo "$(basename "$0") $*" >> "$SF_ROOT/calls"
case "$(basename "$0")" in
  rpm) [ -n "$SF_MISSING" ] && exit 1 ;;
  cargo) [ -n "$SF_CARGO_FAIL" ] && exit 101 ;;
  sudo) [ -n "$SF_SUDO_FAIL" ] && [ "$1" != dnf ] && exit 1 ;;
esac
exit 0
"""


class FanSetup(unittest.TestCase):
    def setUp(self):
        self.r = r = Path(tempfile.mkdtemp())
        (r / "bin").mkdir()
        for c in ("rpm", "cargo", "sudo", "node", "npm"):
            p = r / "bin" / c
            p.write_text(STUB)
            p.chmod(0o755)
        self.fc = r / "sys/module/macsmc_hwmon/parameters/fan_control"
        self.fc.parent.mkdir(parents=True)
        self.fc.write_text("Y\n")
        self.calls = r / "calls"

    def tearDown(self):
        shutil.rmtree(self.r)

    def run_setup(self, stdin="\n", **env):
        e = dict(os.environ, SF_ROOT=str(self.r), PATH=f"{self.r/'bin'}:{os.environ['PATH']}", SF_NO_PAUSE="1")
        e.update(env)
        return subprocess.run(["bash", str(LINUX / "setup.sh")], input=stdin, env=e, capture_output=True, text=True)

    def lines(self):
        return self.calls.read_text().splitlines() if self.calls.exists() else []

    def test_fan_setup_order(self):
        r = self.run_setup(SF_MISSING="1")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        l = self.lines()
        idx = lambda pre: next(i for i, x in enumerate(l) if x.startswith(pre))
        self.assertLess(idx("rpm -q"), idx("sudo dnf install"))
        self.assertLess(idx("sudo dnf install"), idx("cargo build --release -p siliconfan-daemon"))
        self.assertTrue(any(x.startswith("sudo ") and x.endswith("packaging/linux/install.sh") for x in l), l)
        self.assertLess(idx("cargo build"), max(i for i, x in enumerate(l) if x.endswith("install.sh")))

    def test_fan_setup_skips_dnf_when_present(self):
        r = self.run_setup()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertFalse(any("dnf" in x for x in self.lines()))

    def test_fan_setup_no_reboot_when_active(self):
        r = self.run_setup(stdin="y\n")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertNotIn("Reboot", r.stdout)
        self.assertFalse(any("reboot" in x for x in self.lines()))

    def test_fan_setup_offers_reboot_when_inactive(self):
        self.fc.write_text("N\n")
        r = self.run_setup(stdin="y\n")
        self.assertIn("Reboot", r.stdout)
        self.assertIn("sudo reboot", self.lines())

    def test_fan_setup_build_failure_stops(self):
        r = self.run_setup(SF_CARGO_FAIL="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse(any(x.endswith("install.sh") for x in self.lines()))

    def test_fan_setup_install_failure_is_reported(self):
        r = self.run_setup(SF_SUDO_FAIL="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("copy the messages above into Claude", r.stdout)

    def test_fan_setup_never_touches_ane(self):
        self.run_setup()
        self.assertFalse(any("ane" in x.split("/")[-1] or "/ane/" in x for x in self.lines()), self.lines())

    def test_launcher(self):
        d = (LINUX / "siliconfan-setup.desktop").read_text()
        self.assertIn("Name=SiliconFan setup", d)
        self.assertIn("packaging/linux/setup.sh", d)


if __name__ == "__main__":
    unittest.main()
