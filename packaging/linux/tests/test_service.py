"""Checks on the daemon's systemd unit, packaging/linux/siliconfand.service."""
import unittest
from pathlib import Path

UNIT = Path(__file__).resolve().parent.parent / "siliconfand.service"


class Service(unittest.TestCase):
    def rw_paths(self):
        line = next(l for l in UNIT.read_text().splitlines() if l.startswith("ReadWritePaths="))
        return line.split("=", 1)[1].split()

    def test_gpu_trace_instance_is_writable(self):
        # GPU usage comes from a private tracefs instance; "-" so a kernel without tracefs still starts.
        self.assertIn("-/sys/kernel/tracing", self.rw_paths())

    def test_sandbox_kept(self):
        t = UNIT.read_text()
        self.assertIn("ProtectSystem=strict", t)
        self.assertIn("NoNewPrivileges=yes", t)


if __name__ == "__main__":
    unittest.main()
