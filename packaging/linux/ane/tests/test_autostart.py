"""Tests for the Neural Engine auto-start (boot-time load with a crash guard).

Every absolute path the scripts touch is prefixed with $SF_ROOT; system commands
are stubs on PATH that log their argv to $SF_ROOT/calls. The modprobe stub also
logs whether the crash-guard file existed when it ran.
"""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ANE = Path(__file__).resolve().parent.parent
GUARD = "var/lib/siliconfan/ane-loading"
STOPPED = "var/lib/siliconfan/ane-autostart-stopped"
UNITS = ("etc/systemd/system/siliconfan-ane-autoload.service",
         "etc/systemd/system/siliconfan-ane-confirm.service",
         "etc/systemd/system/siliconfan-ane-confirm.timer")
OLD_TIMER = "etc/systemd/system/siliconfan-ane-autoload.timer"
SCRIPT = "usr/libexec/siliconfan/ane/ane-autoload.sh"

STUB = """#!/bin/bash
echo "$(basename "$0") $*" >> "$SF_ROOT/calls"
case "$(basename "$0")" in
  modprobe) [ -e "$SF_ROOT/%s" ] && echo "guard=yes" >> "$SF_ROOT/calls"
            [ -n "$SF_MODPROBE_FAIL" ] && exit 1
            [ -n "$SF_NO_ACCEL" ] || { mkdir -p "$SF_ROOT/dev/accel"; touch "$SF_ROOT/dev/accel/accel0"; } ;;
esac
exit 0
""" % GUARD


class Autostart(unittest.TestCase):
    def setUp(self):
        self.r = r = Path(tempfile.mkdtemp())
        (r / "bin").mkdir()
        for c in ("modprobe", "systemctl", "sync", "logger", "sleep", "update-m1n1", "dkms", "udevadm"):
            p = r / "bin" / c
            p.write_text(STUB)
            p.chmod(0o755)
        (r / "proc/device-tree/soc/ane@26a000000").mkdir(parents=True)
        (r / "proc/device-tree/compatible").write_bytes(b"apple,j493\0apple,t8112\0")
        (r / "proc/cmdline").write_text("BOOT_IMAGE=/vmlinuz root=UUID=x ro rhgb quiet\n")
        (r / "proc/modules").write_text("panel_summit 49152 0 - Live 0x0\n")
        (r / "usr/lib/firmware/apple/ane").mkdir(parents=True)
        (r / "usr/lib/firmware/apple/ane/h14_ane_fw_bia_j4xx.macho").write_bytes(b"fw")
        hook = r / "etc/kernel/install.d/14-siliconfan-ane-dtb.install"
        hook.parent.mkdir(parents=True)
        hook.write_text("#!/bin/sh\n")
        hook.chmod(0o755)
        self.calls = r / "calls"

    def tearDown(self):
        shutil.rmtree(self.r)

    def run_script(self, name, **env):
        e = dict(os.environ, SF_ROOT=str(self.r), SF_TEST="1", SF_NO_PAUSE="1",
                 PATH=f"{self.r/'bin'}:{os.environ['PATH']}")
        e.update(env)
        return subprocess.run(["bash", str(ANE / name)], input="", env=e, capture_output=True, text=True)

    def log(self):
        return self.calls.read_text() if self.calls.exists() else ""

    # --- switching it on and off ---
    def test_on_installs_and_enables_the_service(self):
        r = self.run_script("ane-autostart-on.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        for u in UNITS + (SCRIPT,):
            self.assertTrue((self.r / u).exists(), u)
        svc = (self.r / UNITS[0]).read_text()
        self.assertIn("ExecStart=/usr/libexec/siliconfan/ane/ane-autoload.sh", svc)
        self.assertIn("WantedBy=multi-user.target", svc)  # loads during startup, no delay
        self.assertNotIn("OnBootSec", svc)
        # The guard lasts the whole boot: cleared at a clean shutdown or after a stable stretch.
        self.assertIn("RemainAfterExit=yes", svc)
        self.assertIn("ExecStop=/usr/libexec/siliconfan/ane/ane-autoload.sh --confirm", svc)
        self.assertIn("ane-autoload.sh --confirm", (self.r / UNITS[1]).read_text())
        self.assertIn("OnBootSec=", (self.r / UNITS[2]).read_text())
        self.assertIn("systemctl enable siliconfan-ane-autoload.service", self.log())
        self.assertIn("systemctl enable siliconfan-ane-confirm.timer", self.log())
        self.assertNotIn("modprobe", self.log())  # nothing loads now

    def test_on_replaces_the_old_delayed_timer(self):
        t = self.r / OLD_TIMER
        t.parent.mkdir(parents=True)
        t.write_text("[Timer]\nOnBootSec=60s\n")
        r = self.run_script("ane-autostart-on.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("systemctl disable siliconfan-ane-autoload.timer", self.log())
        self.assertFalse(t.exists())

    def test_on_clears_an_earlier_stop(self):
        (self.r / STOPPED).parent.mkdir(parents=True)
        (self.r / STOPPED).write_text("previous load did not finish\n")
        (self.r / GUARD).write_text("x")
        r = self.run_script("ane-autostart-on.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("did not finish", r.stdout)  # tells the owner why it had stopped
        self.assertFalse((self.r / STOPPED).exists())
        self.assertFalse((self.r / GUARD).exists())

    def test_on_keeps_a_live_guard(self):
        (self.r / GUARD).parent.mkdir(parents=True)
        (self.r / GUARD).write_text("x")  # this boot loaded the driver and isn't confirmed yet
        r = self.run_script("ane-autostart-on.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertTrue((self.r / GUARD).exists())

    def test_uninstall_removes_guard_files(self):
        (self.r / GUARD).parent.mkdir(parents=True)
        (self.r / GUARD).write_text("x")
        (self.r / STOPPED).write_text("x")
        self.run_script("uninstall-ane.sh")
        self.assertFalse((self.r / GUARD).exists())
        self.assertFalse((self.r / STOPPED).exists())

    def test_on_refuses_before_install(self):
        (self.r / "etc/kernel/install.d/14-siliconfan-ane-dtb.install").unlink()
        r = self.run_script("ane-autostart-on.sh")
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse((self.r / UNITS[0]).exists())

    def test_off_disables_and_removes(self):
        self.run_script("ane-autostart-on.sh")
        r = self.run_script("ane-autostart-off.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("systemctl disable siliconfan-ane-autoload.service", self.log())
        for u in UNITS:
            self.assertFalse((self.r / u).exists(), u)

    def test_uninstall_removes_autostart(self):
        self.run_script("ane-autostart-on.sh")
        self.run_script("uninstall-ane.sh")
        self.assertIn("systemctl disable siliconfan-ane-autoload.service", self.log())
        for u in UNITS + (SCRIPT,):
            self.assertFalse((self.r / u).exists(), u)

    # --- the boot-time load ---
    def autoload(self, **env):
        return self.run_script("ane-autoload.sh", **env)

    def confirm(self):
        e = dict(os.environ, SF_ROOT=str(self.r), PATH=f"{self.r/'bin'}:{os.environ['PATH']}")
        return subprocess.run(["bash", str(ANE / "ane-autoload.sh"), "--confirm"], env=e, capture_output=True, text=True)

    def test_load_keeps_the_engine_powered_first(self):
        d = self.r / "sys/bus/platform/devices/26a000000.ane/power"
        d.mkdir(parents=True)
        (d / "control").write_text("auto\n")
        self.assertEqual(self.autoload().returncode, 0)
        self.assertEqual((d / "control").read_text().strip(), "on")

    def test_load_opens_the_gate_inside_the_guard(self):
        r = self.autoload()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("modprobe ane_t6021 pwgate_open=1\nguard=yes", self.log())
        self.assertTrue((self.r / GUARD).exists())  # stays until this boot is confirmed good

    def test_confirm_clears_the_guard(self):
        self.assertEqual(self.autoload().returncode, 0)
        r = self.confirm()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertFalse((self.r / GUARD).exists())
        self.assertNotIn("disable", self.log())

    def test_freeze_later_in_the_boot_stops_autostart(self):
        self.assertEqual(self.autoload().returncode, 0)  # loaded, then the Mac froze: no confirm
        self.calls.unlink()
        (self.r / "proc/modules").write_text("panel_summit 49152 0 - Live 0x0\n")  # next boot
        self.autoload()
        self.assertNotIn("modprobe", self.log())
        self.assertIn("systemctl disable siliconfan-ane-autoload.service", self.log())
        self.assertTrue((self.r / STOPPED).exists())

    def test_unfinished_previous_load_stops_autostart(self):
        (self.r / GUARD).parent.mkdir(parents=True)
        (self.r / GUARD).write_text("x")
        r = self.autoload()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertNotIn("modprobe", self.log())
        self.assertIn("systemctl disable siliconfan-ane-autoload.service", self.log())
        self.assertTrue((self.r / STOPPED).exists())

    def test_boot_option_skips_the_load(self):
        (self.r / "proc/cmdline").write_text("root=UUID=x ro siliconfan_ane=off quiet\n")
        r = self.autoload()
        self.assertEqual(r.returncode, 0)
        self.assertNotIn("modprobe", self.log())
        self.assertNotIn("disable", self.log())

    def test_already_loaded_is_left_alone(self):
        (self.r / "proc/modules").write_text("ane_t6021 163840 0 - Live 0x0\n")
        r = self.autoload()
        self.assertEqual(r.returncode, 0)
        self.assertNotIn("modprobe", self.log())

    def test_failed_load_stops_autostart(self):
        r = self.autoload(SF_MODPROBE_FAIL="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse((self.r / GUARD).exists())
        self.assertIn("systemctl disable siliconfan-ane-autoload.service", self.log())
        self.assertTrue((self.r / STOPPED).exists())

    def test_refused_probe_stops_autostart(self):
        r = self.autoload(SF_NO_ACCEL="1")  # modprobe 0, but the probe deferred or refused
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse((self.r / GUARD).exists())
        self.assertIn("systemctl disable siliconfan-ane-autoload.service", self.log())
        self.assertTrue((self.r / STOPPED).exists())

    def test_missing_dt_node_skips_the_load(self):
        shutil.rmtree(self.r / "proc/device-tree/soc/ane@26a000000")
        r = self.autoload()
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("modprobe", self.log())


if __name__ == "__main__":
    unittest.main()
