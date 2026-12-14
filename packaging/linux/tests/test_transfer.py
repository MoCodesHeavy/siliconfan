"""Tests for the EFI-partition bridge: packaging/linux/to-mac.sh and from-mac.sh.

$SF_ESP stands in for /boot/efi (and skips the root check), $SF_REPO for the checkout, and
$SF_CONFIG for /etc/siliconfan/config.toml.
"""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

LINUX = Path(__file__).resolve().parent.parent
HANDOFF = LINUX.parent / "macos" / "HANDOFF.md"


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True, check=True).stdout


class Transfer(unittest.TestCase):
    def setUp(self):
        self.t = Path(tempfile.mkdtemp())
        self.esp = self.t / "esp"
        (self.esp / "m1n1").mkdir(parents=True)
        (self.esp / "m1n1/boot.bin").write_text("m1n1")
        self.repo = self.t / "repo"
        self.repo.mkdir()
        git(self.repo, "init", "-q", "-b", "main")
        git(self.repo, "config", "user.email", "t@example.invalid")
        git(self.repo, "config", "user.name", "t")
        (self.repo / "a.txt").write_text("a\n")
        (self.repo / "packaging/macos").mkdir(parents=True)
        (self.repo / "packaging/macos/HANDOFF.md").write_text("# hand-off\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "one")
        git(self.repo, "switch", "-q", "-c", "plan5-fedora")
        self.cfg = self.t / "config.toml"
        self.cfg.write_text("mode = 'custom'\n")

    def tearDown(self):
        shutil.rmtree(self.t)

    def run_script(self, name, **env):
        e = dict(os.environ, SF_ESP=str(self.esp), SF_REPO=str(self.repo), SF_CONFIG=str(self.cfg))
        e.pop("SUDO_USER", None)
        e.update(env)
        return subprocess.run(["bash", str(LINUX / name)], env=e, capture_output=True, text=True)

    def test_refuses_dirty_tree(self):
        (self.repo / "a.txt").write_text("changed\n")
        r = self.run_script("to-mac.sh")
        self.assertEqual(r.returncode, 1)
        self.assertIn("STOPPED: commit your changes first", r.stdout)
        self.assertFalse((self.esp / "siliconfan-mac").exists())

    def test_untracked_files_only_warn(self):
        (self.repo / "notes.txt").write_text("x\n")
        r = self.run_script("to-mac.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("notes.txt", r.stdout)

    def test_writes_only_its_folder(self):
        r = self.run_script("to-mac.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(sorted(p.name for p in self.esp.iterdir()), ["m1n1", "siliconfan-mac"])
        out = self.esp / "siliconfan-mac"
        self.assertEqual(sorted(p.name for p in out.iterdir()), ["HANDOFF.md", "README.txt", "branch.txt", "config.toml", "siliconfan.bundle"])
        self.assertEqual((out / "branch.txt").read_text().strip(), "plan5-fedora")
        self.assertEqual((out / "config.toml").read_text(), "mode = 'custom'\n")
        clone = self.t / "clone"
        subprocess.run(["git", "clone", "-q", str(out / "siliconfan.bundle"), str(clone)], check=True)
        self.assertEqual(git(clone, "rev-parse", "origin/plan5-fedora"), git(self.repo, "rev-parse", "HEAD"))
        readme = (out / "README.txt").read_text()
        self.assertIn("diskutil", readme)
        self.assertIn("follow /Volumes/EFI/siliconfan-mac/HANDOFF.md", readme)
        self.assertIn("diskutil", r.stdout)

    def test_rerun_replaces_old_copy(self):
        self.run_script("to-mac.sh")
        (self.esp / "siliconfan-mac/back").mkdir()
        (self.esp / "siliconfan-mac/back/report.md").write_text("old\n")
        r = self.run_script("to-mac.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertTrue((self.esp / "siliconfan-mac/back/report.md").exists(), "a report from the Mac is never deleted")

    def test_missing_config_is_noted(self):
        self.cfg.unlink()
        r = self.run_script("to-mac.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("no Fedora config", r.stdout)
        self.assertFalse((self.esp / "siliconfan-mac/config.toml").exists())

    def test_from_mac_copies_back(self):
        back = self.esp / "siliconfan-mac/back"
        back.mkdir(parents=True)
        (back / "report.md").write_text("report\n")
        (back / "siliconfan.bundle").write_text("bundle")
        r = self.run_script("from-mac.sh")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        dest = self.repo / ".superpowers/from-mac"
        self.assertEqual((dest / "report.md").read_text(), "report\n")
        self.assertTrue((dest / "siliconfan.bundle").exists())

    def test_from_mac_without_back_stops(self):
        r = self.run_script("from-mac.sh")
        self.assertEqual(r.returncode, 1)
        self.assertIn("STOPPED: nothing came back from the Mac yet", r.stdout)


if __name__ == "__main__":
    unittest.main()
