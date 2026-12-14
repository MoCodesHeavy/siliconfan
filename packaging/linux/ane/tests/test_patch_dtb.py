"""Tests for the j493 ANE device-tree patcher (stdlib only: python3 -I -m unittest)."""
import filecmp
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ANE = HERE.parent
sys.path.insert(0, str(ANE))
import ane_dtb  # noqa: E402

STOCK = Path(os.environ.get("SF_STOCK_DTBS", "/boot/dtb"))
J493 = "t8112-j493.dtb"


def u32s(b):
    return list(struct.unpack(">%dI" % (len(b) // 4), b))


def run_patch(src, out):
    return subprocess.run(["bash", str(ANE / "patch-dtb.sh"), str(src), str(out)], capture_output=True, text=True)


@unittest.skipUnless((STOCK / "apple" / J493).exists(), "stock DTBs not readable")
class PatchDtb(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.src = self.tmp / "src"
        (self.src / "apple").mkdir(parents=True)
        for f in (STOCK / "apple").iterdir():
            if f.name.startswith(("t6", "t81")) and f.suffix == ".dtb":
                shutil.copy(f, self.src / "apple" / f.name)
        self.out = self.tmp / "out"

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def tree(self):
        return ane_dtb.parse((self.out / "apple" / J493).read_bytes())

    def test_roundtrip_is_byte_identical(self):
        raw = (self.src / "apple" / J493).read_bytes()
        self.assertEqual(ane_dtb.serialize(ane_dtb.parse(raw)), raw)

    def test_patched_j493_has_ane_nodes(self):
        r = run_patch(self.src, self.out)
        self.assertEqual(r.returncode, 0, r.stderr)
        t = self.tree()
        ane = t.find("/soc/ane@26a000000")
        self.assertIn(b"apple,t8112-ane\0", ane.props["compatible"])
        self.assertEqual(ane.props["status"], b"okay\0")
        self.assertEqual(u32s(ane.props["reg"])[:4], [0x2, 0x6a000000, 0x0, 0x2000000])
        self.assertEqual(ane.props["reg-names"], b"engine\0pmgr\0set\0fuse\0")
        self.assertEqual(u32s(ane.props["interrupts"]), [0, 520, 4])
        for path in ("/soc/mailbox@26b408000", "/soc/iommu@26b800000", "/soc/iommu@26b810000", "/soc/iommu@26b820000"):
            self.assertEqual(t.find(path).props["status"], b"okay\0", path)
        self.assertEqual(u32s(t.find("/soc/mailbox@26b408000").props["interrupts"]), [0, 520, 4, 0, 1000, 4])
        # Seven power states chained to ane_sys (power-controller@4a8), power-on order.
        parent = u32s(t.find("/soc/power-management@23b700000/power-controller@4a8").props["phandle"])[0]
        ps = []
        for off in range(0xc008, 0xc040, 8):
            n = t.find("/soc/power-management@23b700000/power-controller@%x" % off)
            self.assertEqual(u32s(n.props["reg"]), [off, 4])
            self.assertEqual(u32s(n.props["power-domains"]), [parent])
            parent = u32s(n.props["phandle"])[0]
            ps.append(parent)
        self.assertEqual(u32s(ane.props["power-domains"]), ps)
        darts = [u32s(t.find("/soc/iommu@26b8%s0000" % i).props["phandle"])[0] for i in "012"]
        self.assertEqual(u32s(ane.props["iommus"]), [darts[0], 0, darts[1], 0, darts[2], 0])
        mbox = u32s(t.find("/soc/mailbox@26b408000").props["phandle"])[0]
        self.assertEqual(u32s(ane.props["mboxes"]), [mbox])
        aic = u32s(t.find("/soc/interrupt-controller@23b0c0000").props["phandle"])[0]
        self.assertEqual(u32s(ane.props["interrupt-parent"]), [aic])
        # New phandles are unique across the whole tree.
        allp = [u32s(n.props["phandle"])[0] for n in t.walk() if "phandle" in n.props]
        self.assertEqual(len(allp), len(set(allp)))
        self.assertIn(b"apple,j493", t.props["compatible"])

    def test_other_dtbs_unchanged(self):
        self.assertEqual(run_patch(self.src, self.out).returncode, 0)
        names = sorted(p.name for p in (self.src / "apple").iterdir())
        self.assertEqual(names, sorted(p.name for p in (self.out / "apple").iterdir()))
        for n in names:
            if n != J493:
                self.assertTrue(filecmp.cmp(self.src / "apple" / n, self.out / "apple" / n, shallow=False), n)

    def test_patch_is_idempotent(self):
        self.assertEqual(run_patch(self.src, self.out).returncode, 0)
        first = (self.out / "apple" / J493).read_bytes()
        self.assertEqual(run_patch(self.src, self.out).returncode, 0)
        self.assertEqual((self.out / "apple" / J493).read_bytes(), first)
        self.assertEqual(sum(1 for n in self.tree().walk() if n.name == "ane@26a000000"), 1)

    def test_already_patched_source_is_refused(self):
        self.assertEqual(run_patch(self.src, self.out).returncode, 0)
        shutil.copy(self.out / "apple" / J493, self.src / "apple" / J493)
        out2 = self.tmp / "out2"
        r = run_patch(self.src, out2)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("already has", r.stderr)
        self.assertFalse(out2.exists())

    def test_missing_j493_leaves_out_dir_untouched(self):
        self.assertEqual(run_patch(self.src, self.out).returncode, 0)
        before = {p.name: p.read_bytes() for p in (self.out / "apple").iterdir()}
        (self.src / "apple" / J493).unlink()
        r = run_patch(self.src, self.out)
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual({p.name: p.read_bytes() for p in (self.out / "apple").iterdir()}, before)


if __name__ == "__main__":
    unittest.main()
