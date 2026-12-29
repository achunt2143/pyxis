"""The Galaxy Book2 tablet's part of a system update (mkosi/w737/tree/.../update-board): two
sets of start files, a new version tried three times, and what Echo is told about it.
GRUB's half is mkosi/w737/installed.cfg; the whole runs in scripts/serial-tests/w737-install."""
import hashlib
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "mkosi/w737/tree/usr/libexec/pyxis/update-board"
MENU = (ROOT / "mkosi/w737/installed.cfg").read_text()
FILES = ("linux", "initrd", "initrd-logs", "tablet.dtb", "tablet-slow.dtb", "tablet-graphics.dtb", "installed.cfg")
# No partitions here: the disk, its names and its mounts are pretended. Something else has
# the start-up partition open for writing, as the log keeper does early in a start.
FAKES = """
own_root() { echo sda3; }
named() { case $1 in PYXIS-ESP) echo /dev/sda1 ;; pyxis_2) echo "$HERE/system" ;; *) return 1 ;; esac; }
mount() { case "$*" in *"-o rw,"*) ;; *) return 32 ;; esac; }; umount() { :; }; mountpoint() { return 1; }; blockdev() { :; }
blkid() { echo new-id; }; sync() { :; }
dd() { case "$*" in *of=*|*count=0*) : ;; *) cat "$HERE/system" ;; esac; }
"""


class UpdateBoard(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.esp, self.entries = self.dir / "esp", self.dir / "entries"
        self.entries.mkdir()
        (self.esp / "EFI/debian").mkdir(parents=True)
        (self.esp / "EFI/debian/grub.cfg").write_text("set storage=normal\n")
        for name in FILES[:4]:
            self.put(self.esp / "pyxis" / name, f"{name} of 1")
        self.grubenv("next=1")
        (self.dir / "system").write_text("the new system")
        self.version = "1"
        self.words = "ro root=PARTUUID=old-id pyxis.try=1"

    def put(self, path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def grubenv(self, *lines):
        text = "# GRUB Environment Block\n" + "".join(line + "\n" for line in lines)
        self.put(self.esp / "pyxis/grubenv", text.ljust(1024, "#"))

    def env(self):
        block = (self.esp / "pyxis/grubenv").read_text()
        self.assertEqual(len(block), 1024, "GRUB takes a block of exactly this size")
        self.assertTrue(block.startswith("# GRUB Environment Block\n"))
        return dict(line.split("=", 1) for line in block.splitlines() if "=" in line)

    def archive(self, version="2", system="the new system"):
        with tempfile.TemporaryDirectory() as tmp:
            for name in FILES:
                self.put(Path(tmp) / name, f"{name} of {version}")
            total = hashlib.sha256(system.encode()).hexdigest()
            self.put(Path(tmp) / "facts", f"label='pyxis_{version}' type='x'\nroot_bytes={len(system)} root_sum={total}\ndata_bytes=1 data_sum=2\n")
            with tarfile.open(self.entries / f"pyxis_{version}+3-0.efi", "w") as tar:
                for f in Path(tmp).iterdir():
                    tar.add(f, f.name)

    def run_board(self, *args, fakes=FAKES, **more):
        self.put(self.dir / "cmdline", self.words)
        self.put(self.dir / "os-release", f'IMAGE_VERSION="{self.version}"\n')
        env = {**os.environ, "HERE": str(self.dir), "PYXIS_BOARD_LIB": "1", "PYXIS_ESP_MOUNT": str(self.esp),
               "PYXIS_ENTRIES": str(self.entries), "PYXIS_CMDLINE": str(self.dir / "cmdline"),
               "PYXIS_OS_RELEASE": str(self.dir / "os-release"), **more}
        return subprocess.run(["bash", "-c", f'. "{SCRIPT}"; {fakes} "$@"', "-", *args], env=env, capture_output=True, text=True)

    def names(self):
        return sorted(f.name for f in self.entries.iterdir())

    def grub_starts_it(self):
        """What the start menu does (see test_the_menu...): one try less, and the words for Linux."""
        env = self.env()
        self.grubenv(*(f"{k}={v}" for k, v in {**env, "tries": int(env["tries"]) - 1}.items()))
        self.version, self.words = "2", "ro root=PARTUUID=new-id pyxis.try=1 pyxis.trial=1"

    def test_an_update_that_was_not_finished_is_offered_again(self):
        # Fetched, then the power went before its start files were in place.
        self.archive("2")
        disk = self.dir / "devices/sda"
        for n in (3, 6):
            self.put(disk / f"sda{n}/partition", f"{n}\n")
        (self.dir / "class/block").mkdir(parents=True)
        (self.dir / "class/block/sda3").symlink_to(disk / "sda3")
        fakes = FAKES + """
sfdisk() { [ "$1" != --no-reread ] || { echo "$3 $4 $5" >> "$HERE/renamed"; return; }; case $3 in 3) echo pyxis_1 ;; 6) echo pyxis_2 ;; esac; }
"""
        self.words = "ro root=PARTUUID=old-id"
        self.assertEqual(self.run_board("boot", fakes=fakes, PYXIS_SYS=str(self.dir)).returncode, 0)
        self.assertEqual(self.names(), ["pyxis_1.efi"])
        self.assertEqual((self.dir / "renamed").read_text(), "/dev/sda 6 _empty\n")
        # One that failed its three tries stays, so that it isn't offered again.
        (self.dir / "renamed").unlink()
        (self.entries / "pyxis_2+0-3.efi").write_text("")
        self.run_board("boot", fakes=fakes, PYXIS_SYS=str(self.dir))
        self.assertFalse((self.dir / "renamed").exists())

    def test_a_partition_is_found_by_the_name_on_the_disk_now(self):
        # sysupdate has just renamed it, and Linux still says the old name.
        disk = self.dir / "devices/sda"
        for n in (3, 6):
            self.put(disk / f"sda{n}/partition", f"{n}\n")
            self.put(disk / f"sda{n}/uevent", "PARTNAME=_empty\n")
        (self.dir / "class/block").mkdir(parents=True)
        (self.dir / "class/block/sda3").symlink_to(disk / "sda3")
        fake = 'own_root() { echo sda3; }; sfdisk() { [ "$2 $3" = "/dev/sda 6" ] && echo pyxis_2; }; named pyxis_2; named none || echo no'
        env = {**os.environ, "PYXIS_BOARD_LIB": "1", "PYXIS_SYS": str(self.dir)}
        out = subprocess.run(["bash", "-c", f'. "{SCRIPT}"; {fake}'], env=env, capture_output=True, text=True).stdout
        self.assertEqual(out, "/dev/sda6\nno\n")

    def test_an_update_goes_beside_what_is_in_use(self):
        self.archive()
        done = self.run_board("apply", "2")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.env(), {"next": "1", "slot": "/pyxis", "trial": "/pyxis-2", "tries": "3"})
        self.assertEqual((self.esp / "pyxis/linux").read_text(), "linux of 1", "what works stays as it is")
        for name in ("linux", "initrd", "initrd-logs", "tablet.dtb", "tablet-graphics.dtb"):
            self.assertEqual((self.esp / "pyxis-2" / name).read_text(), f"{name} of 2")
        self.assertEqual((self.esp / "pyxis/root.cfg").read_text(), "set root_id=old-id\nset storage=normal\n")
        self.assertEqual((self.esp / "pyxis-2/root.cfg").read_text(), "set root_id=new-id\nset storage=normal\n")
        self.assertEqual((self.esp / "EFI/debian/grub.cfg").read_text(), "installed.cfg of 2")

    def test_a_good_start_makes_it_the_one_in_use_and_the_next_goes_the_other_way(self):
        self.archive()
        self.run_board("apply", "2")
        self.grub_starts_it()
        self.run_board("boot")
        self.assertEqual(self.names(), ["pyxis_2+2-1.efi"])
        self.run_board("bless")
        self.assertEqual(self.names(), ["pyxis_2.efi"])
        self.assertEqual(self.env(), {"next": "1", "slot": "/pyxis-2", "trial": "", "tries": "0"})
        self.words = "ro root=PARTUUID=new-id pyxis.try=1"
        self.run_board("boot")
        self.assertEqual(self.names(), ["pyxis_2.efi"])

        self.archive("3")
        done = self.run_board("apply", "3")
        self.assertIn("not there", done.stderr, "only pyxis_2 has a partition here")
        self.assertEqual(self.names(), ["pyxis_2.efi"], "so that it is fetched again")

    def test_three_bad_starts_and_echo_hears_of_it(self):
        self.archive()
        self.run_board("apply", "2")
        for left in "210":
            self.grub_starts_it()
            self.run_board("boot")
            self.assertEqual(self.names(), [f"pyxis_2+{left}-{3 - int(left)}.efi"])
        self.version, self.words = "1", "ro root=PARTUUID=old-id pyxis.try=1"
        self.assertIn("2 did not start properly: 1 is in use again", self.run_board("boot").stdout)
        self.assertEqual(self.names(), ["pyxis_1.efi", "pyxis_2+0-3.efi"])
        self.assertEqual(self.env()["slot"], "/pyxis")

    def test_not_started_yet_is_not_a_failure(self):
        self.archive()
        self.run_board("apply", "2")
        self.run_board("boot")
        self.assertEqual(self.names(), ["pyxis_1.efi", "pyxis_2+3-0.efi"])

    def test_a_damaged_system_is_never_tried(self):
        self.archive(system="something else")
        done = self.run_board("apply", "2")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("was not written right", done.stderr)
        self.assertEqual(self.env(), {"next": "1"})
        self.assertEqual(self.names(), [])

    def test_a_slow_link_stays_slow(self):
        (self.esp / "EFI/debian/grub.cfg").write_text("set storage=slow\n")
        self.archive()
        self.assertEqual(self.run_board("apply", "2").returncode, 0)
        self.assertEqual((self.esp / "pyxis-2/tablet.dtb").read_text(), "tablet-slow.dtb of 2")
        self.assertFalse((self.esp / "pyxis-2/tablet-graphics.dtb").exists())
        self.assertIn("storage=slow", (self.esp / "pyxis-2/root.cfg").read_text())

    def test_the_menu_counts_the_tries_and_says_it_is_one(self):
        for before, after in (("3", "2"), ("2", "1"), ("1", "0")):
            self.assertIn(f'if [ "$tries" = "{before}" ]; then set left={after}; fi', MENU)
        self.assertIn("load_env --file $env next slot trial tries", MENU)
        self.assertIn('if [ -n "$left" ]; then set at=$trial; set next=1; fi\n', MENU)
        self.assertIn("if [ -f $at/root.cfg ]; then source $at/root.cfg; fi\n", MENU)
        self.assertIn('set word="pyxis.trial=1', MENU)

    def test_an_older_installer_can_still_fill_the_menu_in(self):
        # That one knows no root.cfg: it puts these in, and stops if anything else is left open.
        filled = MENU.replace("@ROOT@", "an-id").replace("@STORAGE@", "slow").replace("@INSTALLER@", "words")
        self.assertIn("set root_id=an-id\nset storage=slow\nif [ -f $at/root.cfg ]", filled)
        self.assertNotRegex(filled, "@[A-Z]*@")


if __name__ == "__main__":
    unittest.main()
