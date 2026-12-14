"""Tests for the macOS recovery rehearsal, run on Linux with a stub diskutil."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "rehearse.sh"

# Fake diskutil: partitions are dirs under $SF_FAKE/parts/<id>; a mounted one has
# $SF_FAKE/mnt/<id> -> its dir. "list" prints one EFI line per partition.
DISKUTIL = r'''#!/bin/bash
f=$SF_FAKE
case "$1" in
  list) for p in "$f"/parts/*; do echo "   1:                        EFI EFI                     524.3 MB   $(basename "$p")"; done ;;
  info) if [ -e "$f/mnt/$2" ]; then echo "   Mount Point:               $f/mnt/$2"; else echo "   Mount Point:               "; fi ;;
  mount) ln -s "$f/parts/$2" "$f/mnt/$2"; echo mounted >> "$f/log" ;;
  unmount) rm -f "$f/mnt/$2"; echo "unmount $2" >> "$f/log" ;;
esac
'''


class Rehearse(unittest.TestCase):
    def setUp(self):
        self.f = Path(tempfile.mkdtemp())
        (self.f / "bin").mkdir()
        (self.f / "mnt").mkdir()
        d = self.f / "bin" / "diskutil"
        d.write_text(DISKUTIL)
        d.chmod(0o755)
        (self.f / "parts").mkdir()

    def part(self, pid, files):
        p = self.f / "parts" / pid
        (p / "m1n1").mkdir(parents=True)
        for n in files:
            (p / "m1n1" / n).write_bytes(n.encode() * 100)
        return p

    def run_it(self, *args):
        env = dict(os.environ, SF_FAKE=str(self.f), SF_TEST="1", PATH=f"{self.f/'bin'}:{os.environ['PATH']}")
        return subprocess.run(["bash", str(SCRIPT), *args], env=env, capture_output=True, text=True)

    def test_writes_marker_when_backup_present(self):
        esp = self.part("disk0s4", ["boot.bin", "boot.bin.siliconfan-stock"])
        r = self.run_it()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        marker = (esp / "siliconfan-ane" / "rehearsal.ok").read_text()
        self.assertIn("boot.bin.siliconfan-stock sha256", marker)
        self.assertIn("unmount disk0s4", (self.f / "log").read_text())  # it mounted it, so it unmounts it
        self.assertEqual((esp / "m1n1" / "boot.bin").read_bytes(), b"boot.bin" * 100)  # untouched

    def test_no_marker_without_backup(self):
        esp = self.part("disk0s4", ["boot.bin"])
        r = self.run_it()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("boot.bin.siliconfan-stock", r.stdout + r.stderr)
        self.assertFalse((esp / "siliconfan-ane" / "rehearsal.ok").exists())

    def test_refuses_several_esps(self):
        self.part("disk0s4", ["boot.bin", "boot.bin.siliconfan-stock"])
        self.part("disk1s1", ["boot.bin", "boot.bin.siliconfan-stock"])
        r = self.run_it()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("disk0s4", r.stdout + r.stderr)
        self.assertIn("disk1s1", r.stdout + r.stderr)

    def test_refuses_no_esp(self):
        (self.f / "parts" / "disk0s1").mkdir()  # an EFI partition without m1n1
        r = self.run_it()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("no Fedora EFI partition", r.stdout + r.stderr)
        self.assertNotIn("disk0s1", os.listdir(self.f / "mnt"))  # put back as found


if __name__ == "__main__":
    unittest.main()
