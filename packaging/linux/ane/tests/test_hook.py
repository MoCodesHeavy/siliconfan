"""Tests for the kernel-install hook that re-patches DTBs on kernel updates."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ANE = Path(__file__).resolve().parent.parent
HOOK = ANE / "14-siliconfan-ane-dtb.install"
STOCK = Path(os.environ.get("SF_STOCK_DTBS", "/boot/dtb")) / "apple"
KVER = "9.9.9-test"


@unittest.skipUnless((STOCK / "t8112-j493.dtb").exists(), "stock DTBs not readable")
class Hook(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.mods = self.tmp / "modules"
        apple = self.mods / KVER / "dtb" / "apple"
        apple.mkdir(parents=True)
        for n in ("t8112-j493.dtb", "t8112-j413.dtb", "t6000-j314s.dtb"):
            if (STOCK / n).exists():
                shutil.copy(STOCK / n, apple / n)
        self.out = self.tmp / "etc-dtb"

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def run_hook(self, cmd, patch=None):
        env = dict(os.environ, SF_MODULES_DIR=str(self.mods), SF_DTB_DIR=str(self.out))
        env["SF_PATCH"] = patch or str(ANE / "patch-dtb.sh")
        return subprocess.run(["bash", str(HOOK), cmd, KVER, "/boot", "/boot/vmlinuz"], env=env, capture_output=True, text=True)

    def j493(self):
        return (self.out / "apple" / "t8112-j493.dtb").read_bytes()

    def test_hook_patches_new_kernel_dtbs(self):
        r = self.run_hook("add")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(b"ane@26a000000" in self.j493(), "j493 not patched")

    def test_hook_falls_back_to_stock_on_patch_failure(self):
        r = self.run_hook("add", patch="false")
        self.assertEqual(r.returncode, 0)
        self.assertIn("DTB patch failed, using stock DTBs (no Neural Engine)", r.stderr)
        self.assertEqual(self.j493(), (self.mods / KVER / "dtb/apple/t8112-j493.dtb").read_bytes())
        self.assertTrue((self.out / "apple" / "t8112-j413.dtb").exists())

    def test_hook_ignores_remove(self):
        r = self.run_hook("remove")
        self.assertEqual(r.returncode, 0)
        self.assertFalse(self.out.exists())

    def test_missing_kernel_dtbs_changes_nothing(self):
        shutil.rmtree(self.mods / KVER / "dtb")
        self.out.mkdir()
        (self.out / "keep").write_text("x")
        r = self.run_hook("add")
        self.assertEqual(r.returncode, 0)
        self.assertEqual([p.name for p in self.out.iterdir()], ["keep"])


if __name__ == "__main__":
    unittest.main()
