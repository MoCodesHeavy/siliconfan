"""Tests for the experimental Neural Engine setup / install / uninstall scripts.

Every absolute path the scripts touch is prefixed with $SF_ROOT; system commands
are stubs on PATH that log their argv to $SF_ROOT/calls.
"""
import hashlib
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ANE = Path(__file__).resolve().parent.parent
REPO = ANE.parents[2]
STOCK = Path(os.environ.get("SF_STOCK_DTBS", "/boot/dtb")) / "apple"
KVER = "7.3.4-401.asahi.fc44.aarch64+16k"
FW_REL = "apple/ane/h14_ane_fw_bia_j4xx.macho"

STUB = """#!/bin/bash
echo "$(basename "$0") $*" >> "$SF_ROOT/calls"
case "$(basename "$0")" in
  dkms) [ "$1" = status ] && exit 0; [ -n "$SF_DKMS_FAIL" ] && [ "$1" = build ] && exit 10 ;;
  uname) [ "$1" = -r ] && echo "%s" && exit 0 ;;
esac
exit 0
""" % KVER


@unittest.skipUnless((STOCK / "t8112-j493.dtb").exists(), "stock DTBs not readable")
class Install(unittest.TestCase):
    def setUp(self):
        self.r = Path(tempfile.mkdtemp())
        r = self.r
        (r / "bin").mkdir()
        for c in ("dkms", "update-m1n1", "udevadm", "systemctl", "dnf", "uname", "sync", "chown", "modprobe", "logger", "sleep"):
            p = r / "bin" / c
            p.write_text(STUB)
            p.chmod(0o755)
        (r / "proc/device-tree").mkdir(parents=True)
        (r / "proc/device-tree/compatible").write_bytes(b"apple,j493\0apple,t8112\0apple,arm-platform\0")
        apple = r / "usr/lib/modules" / KVER / "dtb/apple"
        apple.mkdir(parents=True)
        for n in ("t8112-j493.dtb", "t8112-j413.dtb"):
            shutil.copy(STOCK / n, apple / n)
        (r / "etc/sysconfig").mkdir(parents=True)
        self.sysconfig = r / "etc/sysconfig/update-m1n1"
        self.sysconfig.write_text('M1N1="/usr/lib64/m1n1/m1n1.bin"\n# limit DTBS\nDTBS="/boot/dtb"\n')
        (r / "boot").mkdir()
        os.symlink("dtb-" + KVER, r / "boot/dtb")  # the kernel that boots next = the running one
        self.esp = r / "boot/efi"
        (self.esp / "m1n1").mkdir(parents=True)
        (self.esp / "m1n1/boot.bin").write_bytes(b"stock boot.bin")
        # A fake firmware and its pin, so no Apple file is needed in tests.
        self.fw = r / "fw"
        (self.fw / "apple/ane").mkdir(parents=True)
        (self.fw / FW_REL).write_bytes(b"firmware bytes")
        self.fw_sha = hashlib.sha256(b"firmware bytes").hexdigest()
        self.calls = r / "calls"

    def tearDown(self):
        shutil.rmtree(self.r)

    def run_script(self, name, stdin="YES\n", **env):
        e = dict(os.environ, SF_ROOT=str(self.r), SF_TEST="1", SF_FW_DIR=str(self.fw), SF_FW_SHA256=self.fw_sha,
                 PATH=f"{self.r/'bin'}:{os.environ['PATH']}", SF_NO_PAUSE="1")
        e.update(env)
        return subprocess.run(["bash", str(ANE / name)], input=stdin, env=e, capture_output=True, text=True)

    def rehearsed(self):
        (self.esp / "m1n1/boot.bin.siliconfan-stock").write_bytes(b"stock boot.bin")
        (self.esp / "siliconfan-ane").mkdir(exist_ok=True)
        (self.esp / "siliconfan-ane/rehearsal.ok").write_text("ok\n")

    def log(self):
        return self.calls.read_text() if self.calls.exists() else ""

    def dtbs_line(self):
        return [l for l in self.sysconfig.read_text().splitlines() if l.startswith("DTBS=")]

    # --- setup ---
    def test_setup_makes_stock_copy_once(self):
        r = self.run_script("ane-setup.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual((self.esp / "m1n1/boot.bin.siliconfan-stock").read_bytes(), b"stock boot.bin")
        self.assertTrue((self.esp / "siliconfan-ane/rehearse.sh").exists())
        self.assertTrue((self.esp / "siliconfan-ane/RECOVERY.md").exists())
        (self.esp / "m1n1/boot.bin").write_bytes(b"changed later")
        self.assertEqual(self.run_script("ane-setup.sh").returncode, 0)
        self.assertEqual((self.esp / "m1n1/boot.bin.siliconfan-stock").read_bytes(), b"stock boot.bin")

    # --- install ---
    def test_install_refuses_without_rehearsal(self):
        r = self.run_script("install-ane.sh")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("rehearsal", r.stdout + r.stderr)
        self.assertNotIn("dkms", self.log())

    def test_install_refuses_on_other_model(self):
        self.rehearsed()
        (self.r / "proc/device-tree/compatible").write_bytes(b"apple,j413\0apple,t8112\0")
        r = self.run_script("install-ane.sh")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("j493", r.stdout + r.stderr)
        self.assertEqual(self.log(), "")

    def test_bad_firmware_hash_stops_before_boot_change(self):
        self.rehearsed()
        r = self.run_script("install-ane.sh", SF_FW_SHA256="0" * 64)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("firmware", (r.stdout + r.stderr).lower())
        self.assertFalse((self.r / "usr/lib/firmware" / FW_REL).exists())
        self.assertNotIn("update-m1n1", self.log())
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])

    def test_dkms_failure_stops_before_boot_change(self):
        self.rehearsed()
        r = self.run_script("install-ane.sh", SF_DKMS_FAIL="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("update-m1n1", self.log())
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])
        self.assertFalse((self.r / "etc/kernel/install.d/14-siliconfan-ane-dtb.install").exists())

    def test_install_sets_dtbs_and_runs_update_m1n1(self):
        self.rehearsed()
        r = self.run_script("install-ane.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.dtbs_line(), ['DTBS="/etc/siliconfan/dtb"'])
        self.assertIn("update-m1n1", self.log())
        self.assertTrue(b"ane@26a000000" in (self.r / "etc/siliconfan/dtb/apple/t8112-j493.dtb").read_bytes())
        self.assertEqual((self.r / "usr/lib/firmware" / FW_REL).read_bytes(), b"firmware bytes")
        self.assertIn("blacklist ane_t6021", (self.r / "etc/modprobe.d/siliconfan-ane.conf").read_text())
        self.assertIn('KERNEL=="26a000000.ane"', (self.r / "etc/udev/rules.d/70-siliconfan-ane-pm.rules").read_text())
        self.assertIn("Storage=persistent", (self.r / "etc/systemd/journald.conf.d/siliconfan-ane.conf").read_text())
        self.assertTrue(os.access(self.r / "etc/kernel/install.d/14-siliconfan-ane-dtb.install", os.X_OK))
        self.assertTrue((self.r / "usr/libexec/siliconfan/ane/ane_dtb.py").exists())
        src = list((self.r / "usr/src").glob("siliconfan-ane-*"))
        self.assertEqual(len(src), 1)
        conf = (src[0] / "dkms.conf").read_text()
        self.assertIn('BUILT_MODULE_NAME[0]="ane_t6021"', conf)
        self.assertNotIn("@VER@", conf)
        self.assertTrue((src[0] / "ane/t6021/Makefile").exists())
        self.assertIn("dkms install", self.log())
        # The boot change happens last.
        calls = [l.strip() for l in self.log().splitlines() if l.strip() != "sync"]
        self.assertEqual(calls[-1], "update-m1n1", self.log())

    def test_install_refuses_when_a_newer_kernel_boots_next(self):
        self.rehearsed()
        (self.r / "boot/dtb").unlink()
        os.symlink("dtb-9.9.9-newer", self.r / "boot/dtb")
        r = self.run_script("install-ane.sh")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("restart", r.stdout.lower())
        self.assertNotIn("dkms", self.log())
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])

    def test_hook_install_failure_stops_before_boot_change(self):
        self.rehearsed()
        (self.r / "etc/kernel").mkdir(parents=True)
        (self.r / "etc/kernel/install.d").write_text("not a dir")
        r = self.run_script("install-ane.sh")
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("update-m1n1", self.log())
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])

    def test_dkms_source_is_made_root_owned(self):
        self.rehearsed()
        self.assertEqual(self.run_script("install-ane.sh").returncode, 0)
        src = list((self.r / "usr/src").glob("siliconfan-ane-*"))[0]
        self.assertIn(f"chown -R root:root {src}", self.log())
        chown_at = self.log().index("chown -R root:root")
        self.assertLess(chown_at, self.log().index("dkms add"))

    def test_install_warns_the_first_restart_is_the_risky_one(self):
        self.rehearsed()
        r = self.run_script("install-ane.sh")
        self.assertIn("first restart", r.stdout)
        self.assertIn("first restart", (REPO / "packaging/macos/ane/RECOVERY.md").read_text())

    def test_install_without_yes_changes_no_boot_setup(self):
        self.rehearsed()
        r = self.run_script("install-ane.sh", stdin="no\n")
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])
        self.assertNotIn("update-m1n1", self.log())

    def test_install_twice_keeps_original_backup(self):
        self.rehearsed()
        self.assertEqual(self.run_script("install-ane.sh").returncode, 0)
        r = self.run_script("install-ane.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        backup = (self.r / "etc/sysconfig/update-m1n1.siliconfan-orig").read_text()
        self.assertIn('DTBS="/boot/dtb"', backup)

    # --- uninstall ---
    def test_uninstall_restores_stock(self):
        self.rehearsed()
        self.assertEqual(self.run_script("install-ane.sh").returncode, 0)
        self.calls.unlink()
        r = self.run_script("uninstall-ane.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])
        self.assertIn("update-m1n1", self.log())
        self.assertIn("dkms remove", self.log())
        for p in ("etc/siliconfan/dtb", "etc/kernel/install.d/14-siliconfan-ane-dtb.install", "etc/modprobe.d/siliconfan-ane.conf",
                  "etc/udev/rules.d/70-siliconfan-ane-pm.rules", "etc/systemd/journald.conf.d/siliconfan-ane.conf",
                  "usr/lib/firmware/" + FW_REL, "usr/libexec/siliconfan/ane"):
            self.assertFalse((self.r / p).exists(), p)
        self.assertEqual(list((self.r / "usr/src").glob("siliconfan-ane-*")), [])
        self.assertTrue((self.esp / "siliconfan-ane/rehearsal.ok").exists())  # left on purpose

    def test_uninstall_after_partial_install(self):
        (self.r / "usr/lib/firmware/apple/ane").mkdir(parents=True)
        (self.r / "usr/lib/firmware" / FW_REL).write_bytes(b"x")
        (self.r / "etc/modprobe.d").mkdir(parents=True)
        (self.r / "etc/modprobe.d/siliconfan-ane.conf").write_text("blacklist ane_t6021\n")
        self.sysconfig.write_text('DTBS="/etc/siliconfan/dtb"\n')  # no backup exists
        r = self.run_script("uninstall-ane.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertFalse((self.r / "usr/lib/firmware" / FW_REL).exists())
        self.assertFalse((self.r / "etc/modprobe.d/siliconfan-ane.conf").exists())
        self.assertEqual(self.dtbs_line(), ['DTBS="/boot/dtb"'])
        self.assertIn("update-m1n1", self.log())

    # --- load ---
    # --- driver update (patch series changed, boot setup untouched) ---
    def patches(self, *bodies):
        d = Path(tempfile.mkdtemp(dir=self.r))
        for i, b in enumerate(bodies, 1):
            (d / f"{i:04d}-x.patch").write_text(b)
        return str(d)

    def dkms_version(self):
        src = list((self.r / "usr/src").glob("siliconfan-ane-*"))
        self.assertEqual(len(src), 1, src)
        line = [l for l in (src[0] / "dkms.conf").read_text().splitlines() if l.startswith("PACKAGE_VERSION=")][0]
        return line.split("=", 1)[1].strip('"')

    def test_driver_version_follows_the_patch_series(self):
        self.rehearsed()
        self.assertEqual(self.run_script("install-ane.sh", SF_PATCHES=self.patches("one")).returncode, 0)
        v1 = self.dkms_version()
        self.assertEqual(self.run_script("update-ane-driver.sh", SF_PATCHES=self.patches("two")).returncode, 0)
        self.assertNotEqual(self.dkms_version(), v1)

    def test_update_driver_rebuilds_without_touching_boot(self):
        self.rehearsed()
        self.assertEqual(self.run_script("install-ane.sh", SF_PATCHES=self.patches("one")).returncode, 0)
        old = self.dkms_version()
        self.calls.unlink()
        before = self.sysconfig.read_text()
        r = self.run_script("update-ane-driver.sh", stdin="", SF_PATCHES=self.patches("two"))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        new = self.dkms_version()
        self.assertIn(f"dkms install -m siliconfan-ane -v {new}", self.log())
        self.assertIn(f"dkms remove -m siliconfan-ane -v {old} --all", self.log())
        self.assertNotIn("update-m1n1", self.log())
        self.assertEqual(self.sysconfig.read_text(), before)
        src = list((self.r / "usr/src").glob("siliconfan-ane-*"))[0]
        self.assertEqual((src / "patches/0001-x.patch").read_text(), "two")

    def test_update_driver_build_failure_keeps_old_driver(self):
        self.rehearsed()
        self.assertEqual(self.run_script("install-ane.sh", SF_PATCHES=self.patches("one")).returncode, 0)
        old = self.dkms_version()
        r = self.run_script("update-ane-driver.sh", SF_PATCHES=self.patches("two"), SF_DKMS_FAIL="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn(f"dkms remove -m siliconfan-ane -v {old}", self.log())
        self.assertTrue((self.r / "usr/src" / f"siliconfan-ane-{old}").exists())

    def test_update_driver_refuses_before_install(self):
        r = self.run_script("update-ane-driver.sh")
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("dkms", self.log())

    def test_the_only_launcher_is_neural_engine_setup(self):
        self.assertEqual([p.name for p in ANE.glob("*.desktop")], ["siliconfan-ane-setup.desktop"])
        d = (ANE / "siliconfan-ane-setup.desktop").read_text()
        self.assertIn("Name=Neural Engine setup", d)
        self.assertIn("ane/neural-engine-setup.sh", d)

    # --- the one-click Neural Engine setup ---
    def setup_run(self, stdin="YES\n", smoke_ok=True, **env):
        smoke = self.r / "smoke.py"
        smoke.write_text("print('smoke: 20/20 calls bit-exact')\n" if smoke_ok else "import sys; print('smoke: 0/20'); sys.exit(1)\n")
        return self.run_script("neural-engine-setup.sh", stdin=stdin, SF_SMOKE=str(smoke), **env)

    def live_dt(self):
        (self.r / "proc/device-tree/soc/ane@26a000000").mkdir(parents=True, exist_ok=True)

    def installed(self, patches):
        self.rehearsed()
        r = self.run_script("install-ane.sh", SF_PATCHES=patches)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.calls.unlink()

    def test_setup_not_rehearsed_stops_for_macos(self):
        r = self.setup_run()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("dnf install", self.log())
        self.assertNotIn("dkms add", self.log())
        self.assertNotIn("update-m1n1", self.log())
        self.assertIn("macOS", r.stdout)

    def test_setup_fresh_install_asks_for_restart(self):
        self.rehearsed()
        r = self.setup_run(SF_PATCHES=self.patches("one"))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("update-m1n1", self.log())
        self.assertIn("systemctl enable siliconfan-ane-autoload.service", self.log())
        self.assertNotIn("modprobe", self.log())
        self.assertIn("restart", r.stdout.lower())

    def test_setup_up_to_date_does_nothing_heavy(self):
        p = self.patches("one")
        self.installed(p)
        self.live_dt()
        (self.r / "proc/modules").write_text("ane_t6021 163840 0 - Live 0x0\n")
        r = self.setup_run(stdin="\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        for c in ("dkms build", "update-m1n1", "modprobe", "dnf"):
            self.assertNotIn(c, self.log())
        self.assertIn("systemctl enable siliconfan-ane-autoload.service", self.log())
        self.assertIn("20/20", r.stdout)

    def test_setup_old_driver_is_updated(self):
        self.installed(self.patches("one"))
        r = self.setup_run(stdin="\n", SF_PATCHES=self.patches("two"))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("dkms install", self.log())
        self.assertNotIn("update-m1n1", self.log())

    def test_setup_loads_when_not_loaded(self):
        p = self.patches("one")
        self.installed(p)
        self.live_dt()
        (self.r / "dev/accel").mkdir(parents=True)
        (self.r / "dev/accel/accel0").write_text("")  # what the real driver creates
        r = self.setup_run(stdin="\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("modprobe ane_t6021 pwgate_open=1", self.log())

    def test_setup_update_failure_stops(self):
        self.installed(self.patches("one"))
        self.live_dt()
        r = self.setup_run(stdin="\n", SF_PATCHES=self.patches("two"), SF_DKMS_FAIL="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("modprobe", self.log())
        self.assertNotIn("autoload.service", self.log())

    def test_setup_rerun_after_declining_yes_offers_boot_change(self):
        self.rehearsed()
        p = self.patches("one")
        self.assertNotEqual(self.run_script("install-ane.sh", stdin="no\n", SF_PATCHES=p).returncode, 0)
        self.calls.unlink()
        r = self.setup_run(stdin="YES\n\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("update-m1n1", self.log())
        self.assertEqual(self.dtbs_line(), ['DTBS="/etc/siliconfan/dtb"'])

    def test_setup_leftover_second_version_means_update(self):
        p = self.patches("one")
        self.installed(p)
        (self.r / "usr/src/siliconfan-ane-zzzzzzzzzzzz.pffffffff").mkdir()  # left by a failed update
        r = self.setup_run(stdin="\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("dkms install", self.log())
        self.assertEqual(len(list((self.r / "usr/src").glob("siliconfan-ane-*"))), 1)

    def stopped_by_guard(self):
        p = self.patches("one")
        self.installed(p)
        self.live_dt()
        st = self.r / "var/lib/siliconfan"
        st.mkdir(parents=True)
        (st / "ane-autostart-stopped").write_text("The boot that loaded the Neural Engine didn't end cleanly.\n")
        return p

    def test_setup_after_guard_stop_asks_before_loading(self):
        p = self.stopped_by_guard()
        r = self.setup_run(stdin="\n\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("didn't end cleanly", r.stdout)
        self.assertNotIn("modprobe", self.log())
        self.assertNotIn("enable siliconfan-ane-autoload.service", self.log())

    def test_setup_after_guard_stop_loads_on_yes(self):
        p = self.stopped_by_guard()
        (self.r / "dev/accel").mkdir(parents=True)
        (self.r / "dev/accel/accel0").write_text("")
        r = self.setup_run(stdin="YES\n\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("modprobe ane_t6021 pwgate_open=1", self.log())
        self.assertIn("enable siliconfan-ane-autoload.service", self.log())

    def manual_load(self, smoke_ok):
        p = self.patches("one")
        self.installed(p)
        self.live_dt()
        (self.r / "dev/accel").mkdir(parents=True)
        (self.r / "dev/accel/accel0").write_text("")
        return self.setup_run(stdin="\n", smoke_ok=smoke_ok, SF_PATCHES=p)

    def test_setup_confirms_the_boot_after_a_good_smoke(self):
        r = self.manual_load(True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertFalse((self.r / "var/lib/siliconfan/ane-loading").exists())

    def test_setup_keeps_the_guard_after_a_bad_smoke(self):
        r = self.manual_load(False)
        self.assertTrue((self.r / "var/lib/siliconfan/ane-loading").exists())
        self.assertIn("0/20", r.stdout)

    def test_setup_remove(self):
        p = self.patches("one")
        self.installed(p)
        r = self.setup_run(stdin="REMOVE\n", SF_PATCHES=p)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("dkms remove", self.log())
        self.assertFalse((self.r / "etc/kernel/install.d/14-siliconfan-ane-dtb.install").exists())

    def test_load_refuses_without_dt_node(self):
        r = self.run_script("ane-load.sh", stdin="LOAD\n")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("restart first", r.stdout)
        self.assertNotIn("modprobe", self.log())

    def test_load_refuses_when_already_loaded(self):
        (self.r / "proc/device-tree/soc/ane@26a000000").mkdir(parents=True)
        (self.r / "proc/modules").write_text("ane_t6021 1 0 - Live 0x0\n")
        r = self.run_script("ane-load.sh", stdin="LOAD\n")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("already loaded", r.stdout)


if __name__ == "__main__":
    unittest.main()
