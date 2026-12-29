"""initrd-state picks the storage on the disk the system is on, whatever else has that name."""
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = (Path(__file__).resolve().parents[2] / "mkosi/mkosi.images/initrd/initrd.extra"
          / "usr/libexec/pyxis/initrd-state")


class DataPartition(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        (self.dir / "class/block").mkdir(parents=True)
        text = SCRIPT.read_text()
        self.function = text[text.index("beside_root() {"):text.index("\nif grep -qw 'pyxis.live=1'")]

    def disk(self, name, *partitions):
        base = self.dir / "devices/host" / name
        base.mkdir(parents=True)
        (base / "uevent").write_text(f"DEVNAME={name}\n")
        (self.dir / "class/block" / name).symlink_to(base)
        for number, label in enumerate(partitions, 1):
            part = base / f"{name}{number}"
            part.mkdir()
            (part / "partition").write_text(f"{number}\n")
            (part / "uevent").write_text(f"DEVNAME={name}{number}\nPARTNAME={label}\n")
            (self.dir / "class/block" / f"{name}{number}").symlink_to(part)

    def pick(self, root):
        return subprocess.run(
            ["bash", "-euc", f'root=/sysroot; sys={self.dir}\nfindmnt() {{ echo {root}; }}\n{self.function}\n'
             'if own=$(beside_root); then echo "$own"; else echo by-name; fi'],
            capture_output=True, text=True, check=True).stdout.strip()

    def test_with_a_pyxis_stick_in_a_computer_with_pyxis(self):
        self.disk("sda", "PYXIS-ESP", "pyxis_1", "_empty", "pyxis-data")
        self.disk("sdb", "EFI system partition", "Microsoft reserved partition", "pyxis_1", "", "Recovery",
                  "_empty", "pyxis-data")
        self.assertEqual(self.pick("/dev/sdb3"), "/dev/sdb7")
        self.assertEqual(self.pick("/dev/sda2"), "/dev/sda4")

    def test_without_one_beside_the_root_the_name_decides(self):
        self.disk("sda", "PYXIS-ESP", "pyxis_1")
        self.disk("sdb", "pyxis-data")
        self.assertEqual(self.pick("/dev/sda2"), "by-name")
        self.assertEqual(self.pick("/dev/loop0"), "by-name")


if __name__ == "__main__":
    unittest.main()
