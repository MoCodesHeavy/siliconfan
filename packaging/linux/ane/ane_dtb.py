#!/usr/bin/env python3
"""Adds the M2 (t8112) Neural Engine nodes to a stock j493 device tree blob.

Stdlib only, so it runs from a kernel-install hook without dtc. The node
values are those of the pinned driver's overlay
third_party/linux-ane/packaging/dt/t8112-ane.dts (see SOURCES.md).

    python3 -I ane_dtb.py IN.dtb OUT.dtb
exit 0 written; 2 bad input; 3 the tree already has one of our nodes.
"""
import struct
import sys

MAGIC = 0xD00DFEED
BEGIN, END_NODE, PROP, NOP, END = 1, 2, 3, 4, 9


class Node:
    def __init__(self, name):
        self.name = name
        self.props = {}  # insertion-ordered: name -> bytes
        self.children = []

    def child(self, name):
        return next((c for c in self.children if c.name == name), None)

    def find(self, path):
        n = self
        for part in path.strip("/").split("/"):
            if part:
                n = n.child(part)
                if n is None:
                    raise KeyError(path)
        return n

    def walk(self):
        yield self
        for c in self.children:
            yield from c.walk()


class Blob:
    """Header fields kept for a faithful re-serialisation."""

    def __init__(self, root, rsv, boot_cpuid, strings, offs):
        # strings: the original strings block; offs: name -> offset used in it
        # (dtc shares suffixes, so names aren't simply listed in order).
        self.root, self.rsv, self.boot_cpuid, self.strings, self.offs = root, rsv, boot_cpuid, strings, offs

    # Tests treat the result of parse() as the tree itself.
    def __getattr__(self, k):
        return getattr(self.root, k)


def _pad(n):
    return (n + 3) & ~3


def parse(data):
    if len(data) < 40:
        raise ValueError("too short for a DTB")
    (magic, total, off_struct, off_strings, off_rsv, version, _last, boot_cpuid,
     size_strings, size_struct) = struct.unpack_from(">10I", data, 0)
    if magic != MAGIC or total > len(data) or version < 16:
        raise ValueError("not a DTB")
    strings = data[off_strings:off_strings + size_strings]
    rsv, o = [], off_rsv
    while True:
        a, s = struct.unpack_from(">QQ", data, o)
        o += 16
        if a == 0 and s == 0:
            break
        rsv.append((a, s))
    offs = {}

    def name_at(off):
        k = strings[off:strings.index(b"\0", off)].decode()
        offs.setdefault(k, off)
        return k

    stack, root, o, end = [], None, off_struct, off_struct + size_struct
    while o < end:
        (tok,) = struct.unpack_from(">I", data, o)
        o += 4
        if tok == BEGIN:
            j = data.index(b"\0", o)
            n = Node(data[o:j].decode())
            o = _pad(j + 1)
            if stack:
                stack[-1].children.append(n)
            else:
                root = n
            stack.append(n)
        elif tok == END_NODE:
            stack.pop()
        elif tok == PROP:
            ln, noff = struct.unpack_from(">II", data, o)
            o += 8
            stack[-1].props[name_at(noff)] = bytes(data[o:o + ln])
            o = _pad(o + ln)
        elif tok == NOP:
            continue
        elif tok == END:
            break
        else:
            raise ValueError("bad token %#x at %#x" % (tok, o - 4))
    if root is None or stack:
        raise ValueError("unbalanced DTB")
    return Blob(root, rsv, boot_cpuid, bytes(strings), offs)


def serialize(blob):
    offs, strings = dict(blob.offs), blob.strings
    for n in blob.root.walk():
        for k in n.props:
            if k not in offs:
                offs[k] = len(strings)
                strings += k.encode() + b"\0"

    out = bytearray()

    def emit(n):
        name = n.name.encode() + b"\0"
        out.extend(struct.pack(">I", BEGIN) + name + b"\0" * (_pad(len(name)) - len(name)))
        for k, v in n.props.items():
            out.extend(struct.pack(">III", PROP, len(v), offs[k]) + v + b"\0" * (_pad(len(v)) - len(v)))
        for c in n.children:
            emit(c)
        out.extend(struct.pack(">I", END_NODE))

    emit(blob.root)
    out.extend(struct.pack(">I", END))
    rsv = b"".join(struct.pack(">QQ", a, s) for a, s in blob.rsv) + struct.pack(">QQ", 0, 0)
    off_rsv = 40
    off_struct = off_rsv + len(rsv)
    off_strings = off_struct + len(out)
    total = off_strings + len(strings)
    hdr = struct.pack(">10I", MAGIC, total, off_struct, off_strings, off_rsv, 17, 16,
                      blob.boot_cpuid, len(strings), len(out))
    return hdr + rsv + bytes(out) + strings


# ---- the ANE nodes ---------------------------------------------------------

def _u32(*v):
    return struct.pack(">%dI" % len(v), *v)


def _str(*v):
    return b"".join(s.encode() + b"\0" for s in v)


PMGR = "/soc/power-management@23b700000"
AIC = "/soc/interrupt-controller@23b0c0000"
ANE_SYS = PMGR + "/power-controller@4a8"
PS = [(0xC008, "ane_sys_cpu"), (0xC010, "ane_td"), (0xC018, "ane_base"),
      (0xC020, "ane_set1"), (0xC028, "ane_set2"), (0xC030, "ane_set3"), (0xC038, "ane_set4")]
DARTS = [0x6B800000, 0x6B810000, 0x6B820000]
NEW_SOC = ["iommu@%x" % (0x200000000 + d) for d in DARTS] + ["mailbox@26b408000", "ane@26a000000"]


class AlreadyThere(Exception):
    pass


def _phandle(n, alloc):
    if "phandle" not in n.props:
        n.props["phandle"] = _u32(alloc())
    return struct.unpack(">I", n.props["phandle"][:4])[0]


def _node(name, props):
    n = Node(name)
    for k, v in props:
        n.props[k] = v
    return n


def add_ane(blob):
    root = blob.root
    if b"apple,j493" not in root.props.get("compatible", b""):
        raise ValueError("not a j493 device tree")
    soc, pmgr = root.find("/soc"), root.find(PMGR)
    for name in NEW_SOC:
        if soc.child(name):
            raise AlreadyThere("/soc/" + name)
    for off, _ in PS:
        if pmgr.child("power-controller@%x" % off):
            raise AlreadyThere(PMGR + "/power-controller@%x" % off)

    nxt = [max([struct.unpack(">I", n.props["phandle"][:4])[0] for n in root.walk() if "phandle" in n.props] + [0])]

    def alloc():
        nxt[0] += 1
        return nxt[0]

    aic = _phandle(root.find(AIC), alloc)
    parent = _phandle(root.find(ANE_SYS), alloc)
    ane_sys = parent
    ps = []
    for off, label in PS:
        ph = alloc()
        pmgr.children.append(_node("power-controller@%x" % off, [
            ("compatible", _str("apple,t8112-pmgr-pwrstate", "apple,pmgr-pwrstate")),
            ("reg", _u32(off, 4)),
            ("#power-domain-cells", _u32(0)),
            ("#reset-cells", _u32(0)),
            ("label", _str(label)),
            ("power-domains", _u32(parent)),
            ("status", _str("okay")),
            ("phandle", _u32(ph)),
        ]))
        ps.append(ph)
        parent = ph
    darts = []
    for d in DARTS:
        ph = alloc()
        soc.children.append(_node("iommu@%x" % (0x200000000 + d), [
            ("compatible", _str("apple,t8112-dart", "apple,t8110-dart")),
            ("reg", _u32(0x2, d, 0x0, 0x4000)),
            ("#iommu-cells", _u32(1)),
            ("interrupt-parent", _u32(aic)),
            ("interrupts", _u32(0, 521, 4)),
            ("power-domains", _u32(ane_sys)),
            ("status", _str("okay")),
            ("phandle", _u32(ph)),
        ]))
        darts.append(ph)
    mbox = alloc()
    soc.children.append(_node("mailbox@26b408000", [
        ("compatible", _str("apple,t8112-asc-mailbox", "apple,asc-mailbox-v4")),
        ("reg", _u32(0x2, 0x6B408000, 0x0, 0x4000)),
        ("interrupt-parent", _u32(aic)),
        ("interrupt-names", _str("recv-not-empty", "send-empty")),
        ("interrupts", _u32(0, 520, 4, 0, 1000, 4)),
        ("#mbox-cells", _u32(0)),
        ("status", _str("okay")),
        ("phandle", _u32(mbox)),
    ]))
    soc.children.append(_node("ane@26a000000", [
        ("compatible", _str("apple,t8112-ane")),
        ("reg-names", _str("engine", "pmgr", "set", "fuse")),
        ("reg", _u32(0x2, 0x6A000000, 0x0, 0x2000000,
                     0x2, 0x3B700000, 0x0, 0x18000,
                     0x2, 0x3B724000, 0x0, 0x4000,
                     0x2, 0x3D2C8060, 0x0, 0x8)),
        ("interrupt-parent", _u32(aic)),
        ("interrupt-names", _str("ane")),
        ("interrupts", _u32(0, 520, 4)),
        ("iommus", _u32(darts[0], 0, darts[1], 0, darts[2], 0)),
        ("power-domains", _u32(*ps)),
        ("mboxes", _u32(mbox)),
        ("status", _str("okay")),
    ]))
    return blob


def main(argv):
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        blob = add_ane(parse(open(argv[1], "rb").read()))
    except AlreadyThere as e:
        print("ane_dtb: %s: the source tree already has %s" % (argv[1], e), file=sys.stderr)
        return 3
    except (ValueError, KeyError, OSError, struct.error) as e:
        print("ane_dtb: %s: %s" % (argv[1], e), file=sys.stderr)
        return 2
    data = serialize(blob)
    parse(data)  # must read back
    with open(argv[2], "wb") as f:
        f.write(data)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
