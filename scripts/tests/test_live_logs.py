"""system/libexec/live-logs on an installed system and on a stick: which disk it writes
to, and what it tells the start menu. And the Galaxy Book2 tablet's two start menus."""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "system" / "libexec" / "live-logs"
GRUB = Path(__file__).resolve().parents[2] / "mkosi" / "w737" / "installed.cfg"
PATCHES = Path(__file__).resolve().parents[1] / "kernel-patches"
INSTALL = GRUB.parent / "install" / "grub.cfg"


class LiveLogs(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        # Everything up to where it starts working, on a pretend /sys, /run and /proc.
        text = SCRIPT.read_text().split('\nif [ "${1:-}" = once ]')[0]
        for real in ("/sys/class/block", "/run/pyxis", "/proc/cmdline", "/dev/disk"):
            text = text.replace(real, f"{self.dir}{real}")
        self.text = text
        (self.dir / "proc").mkdir()
        (self.dir / "run/pyxis/stick/pyxis").mkdir(parents=True)
        (self.dir / "sys/class/block").mkdir(parents=True)

    def run_with(self, words, then):
        (self.dir / "proc/cmdline").write_text(words + "\n")
        r = subprocess.run(["bash", "-c", f"{self.text}\n{then}"], capture_output=True, text=True)
        self.assertEqual(r.stderr, "")
        return r.stdout.strip()

    def disk(self, name, path, partname):
        real = self.dir / "sys/devices" / path / name
        real.mkdir(parents=True)
        (real / "uevent").write_text(f"DEVNAME={name}\nPARTNAME={partname}\n")
        (real / "partition").touch()
        (self.dir / "sys/class/block" / name).symlink_to(real)

    def test_the_kind_of_start(self):
        for words, kind in (("ro pyxis.live=1", "live"), ("ro nomodeset pyxis.live=1", "basic"),
                            ("pyxis.recovery=1", "recovery"),
                            ("ro pyxis.save-logs=1 quiet pyxis.try=1", "start-1"),
                            ("pyxis.save-logs=1 pyxis.try=3 pyxis.basic=1", "start-3")):
            self.assertEqual(self.run_with(words, 'echo "$kind"'), kind, words)

    def by(self, kind, name, target):
        link = self.dir / "dev/disk" / kind / name
        link.parent.mkdir(parents=True, exist_ok=True)
        link.symlink_to(f"/dev/{target}")

    def test_a_stick_is_told_from_the_disk_inside(self):
        inside, usb = "platform/soc@0/1d84000.ufshc/host0/block/sdb", "platform/soc@0/a6f8800.usb/xhci/usb1/1-1/block/sdc"
        self.disk("sdb1", inside, "PYXIS-ESP")
        self.disk("sdb3", inside, "pyxis_1")
        self.by("by-partuuid", "0a-1b", "sdb3")
        words = "root=PARTUUID=0a-1b ro pyxis.save-logs=1 pyxis.try=1"
        self.assertEqual(self.run_with(words, "usb_stick || echo none; own_esp"), "none\n/dev/sdb1")
        self.disk("sdc1", usb, "PYXIS-ESP")
        self.disk("sdc2", usb, "pyxis_1")
        self.assertEqual(self.run_with(words, "usb_stick; own_esp"), "/dev/sdc1\n/dev/sdb1")
        self.assertEqual(self.run_with("root=PARTUUID=gone pyxis.save-logs=1", "own_esp || echo none"), "none")

    def test_a_stick_that_holds_other_things_too(self):
        # The Intel Pyxis's stick with the tablet's trial system in its third partition.
        usb = "platform/soc@0/a6f8800.usb/xhci/usb1/1-1/block/sdc"
        for n, name in enumerate(("PYXIS-ESP", "pyxis_1", "_empty"), 1):
            self.disk(f"sdc{n}", usb, name)
            (self.dir / "sys/devices" / usb / f"sdc{n}" / "partition").write_text(f"{n}\n")
        disk = self.dir / "sys/devices" / usb
        (self.dir / "sys/class/block/sdc").symlink_to(disk)
        (self.dir / "dev/disk/by-label").mkdir(parents=True)
        (self.dir / "dev/sdc3").touch()
        (self.dir / "dev/disk/by-label/PYXIS_W737").symlink_to(self.dir / "dev/sdc3")
        words = "ro pyxis.live=1 pyxis.try=1"
        self.assertEqual(self.run_with(words, "stick"), "/dev/sdc1")
        # The usual stick: its second partition, whatever that one is called.
        (disk / "sdc1/uevent").write_text("PARTNAME=ISO9660\n")
        self.assertEqual(self.run_with(words, "stick"), "/dev/sdc2")

    def test_a_start_from_the_stick_tells_the_sticks_menu(self):
        env = self.dir / "run/pyxis/started/pyxis-tablet/grubenv"
        env.parent.mkdir(parents=True)
        env.write_text("next=2")
        (self.dir / "run/pyxis/shell-first-paint").touch()
        fake = "own_esp() { echo wrong >&2; }; stick() { echo /dev/x; }; mount() { :; }; umount() { :; }; note_started"
        self.run_with("ro pyxis.live=1 quiet", fake)
        self.assertEqual(env.read_text(), "next=2", "the usual stick has no such menu")
        self.run_with("ro pyxis.live=1 pyxis.try=1", fake)
        self.assertTrue(env.read_bytes().startswith(b"# GRUB Environment Block\nnext=1\n#"))

    def test_the_menu_is_told_once_the_desktop_is_up(self):
        env = self.dir / "run/pyxis/started/pyxis/grubenv"
        # What two versions need to know stays (mkosi/w737/installed.cfg).
        two = "slot=/pyxis-2\ntrial=\ntries=0\n"
        env.parent.mkdir(parents=True)
        env.write_text(f"# GRUB Environment Block\nnext=2\n{two}####")
        words = "pyxis.save-logs=1 pyxis.try=3"
        fake = "own_esp() { echo /dev/x; }; mount() { :; }; umount() { :; }; note_started"
        self.run_with(words, fake)
        self.assertIn("next=2", env.read_text(), "no desktop yet")
        (self.dir / "run/pyxis/shell-first-paint").touch()
        self.run_with(words + " pyxis.trial=1", fake)
        self.assertIn("next=2", env.read_text(), "a version on trial: update-board's to say")
        self.run_with(words, fake)
        block = env.read_bytes()
        self.assertEqual(len(block), 1024, "GRUB takes a block of exactly this size")
        self.assertTrue(block.startswith(f"# GRUB Environment Block\nnext=3\n{two}#".encode()))
        env.write_text("again")
        self.run_with(words, fake)
        self.assertEqual(env.read_text(), "again", "once a start")

    def test_what_it_says_about_the_machine_never_fails(self):
        # Run on this computer, both halves: whatever is missing is left out quietly.
        out = self.run_with("pyxis.save-logs=1 pyxis.try=1", "devices; parts")
        self.assertIn("waiting:", out)
        self.assertRegex(out, r"(?m)^\S+ driver=")

    def test_every_menu_entry_names_itself_and_saves_its_logs(self):
        menu = GRUB.read_text()
        self.assertIn("pyxis.save-logs=1", re.search(r'set common="(.*)"', menu).group(1))
        self.assertEqual(re.findall(r"\bstart (\d) (\d) ", menu), [("1", "2"), ("2", "3"), ("3", "1")])

    def pretend_sound(self, state):
        """A tablet's sound card in /proc and /sys, and what the kernel tells about its chips."""
        for real in ("/proc/asound", "/sys/bus", "/sys/kernel/debug", "/proc/uptime"):
            self.text = self.text.replace(real, f"{self.dir}{real}")
        files = {"proc/uptime": "44.90 100.00", "proc/asound/card0/pcm0p/sub0/status": f"state: {state}",
                 "proc/asound/card0/pcm0p/sub0/hw_params": "rate: 48000", "proc/asound/card0/pcm1p/sub0/hw_params": "closed",
                 "sys/bus/slimbus/devices/217:250:1:0": "",
                 "sys/bus/soundwire/devices/sdw:0:0:0217:2110:00:3/power/runtime_status": "active",
                 "sys/kernel/debug/asoc/Samsung-W737/sdw:0:0:0217:2110:00:3/hardware": "3140 linux 08 chip 00\n1 of 110 settings differ",
                 "sys/kernel/debug/asoc/Samsung-W737/wcd934x-codec.3.auto/dapm/SPK1 OUT": "SPK1 OUT: On  in 1 out 1",
                 "sys/kernel/debug/asoc/Samsung-W737/wcd934x-codec.3.auto/dapm/EAR": "EAR: Off  in 0 out 1",
                 "sys/kernel/debug/regmap/sdw:0:0:0217:2110:00:3/registers": "3140: 08",
                 "sys/kernel/debug/soundwire/master-0-0/qualcomm-sdw/qualcomm-registers": "0x1124: 0x1000107"}
        for name, text in files.items():
            (self.dir / name).parent.mkdir(parents=True, exist_ok=True)
            (self.dir / name).write_text(text + "\n")

    def test_a_sound_that_plays_has_what_the_chips_hold(self):
        self.pretend_sound("RUNNING")
        said = self.run_with("pyxis.live=1", "playing && sound_chips")
        for part in ("playing, 44.90 s", "status:state: RUNNING", "rate: 48000", "runtime_status active",
                     "dapm/SPK1 OUT:SPK1 OUT: On", "3140 linux 08 chip 00", "0x1124: 0x1000107"):
            self.assertIn(part, said)
        # Reading an amplifier's whole register file takes seconds and holds up the sound.
        for part in ("closed", "EAR", "3140: 08"):
            self.assertNotIn(part, said)

    def test_the_sounds_are_watched_and_stop_being_watched(self):
        self.pretend_sound("RUNNING")
        status = self.dir / "proc/asound/card0/pcm0p/sub0/status"
        # The sleeps pass at once; the fourth ends the sound, and the clock runs out after it.
        then = f"""mountpoint() {{ :; }}; naps=0
            sleep() {{ naps=$((naps + 1)); if [ $naps = 4 ]; then echo 'state: SETUP' > {status}; echo 700 > {self.dir}/proc/uptime; fi; }}
            watch_sound; grep -c '=== playing' {self.dir}/run/pyxis/sound-playing.txt"""
        self.assertEqual(self.run_with("pyxis.live=1", then), "1")

    def test_a_click_is_too_short_to_ask_about(self):
        self.pretend_sound("RUNNING")
        status = self.dir / "proc/asound/card0/pcm0p/sub0/status"
        then = f"""mountpoint() {{ :; }}; naps=0
            sleep() {{ naps=$((naps + 1)); if [ $naps = 2 ]; then echo 'state: SETUP' > {status}; echo 700 > {self.dir}/proc/uptime; fi; }}
            watch_sound; ls {self.dir}/run/pyxis"""
        self.assertEqual(self.run_with("pyxis.live=1", then), "stick")

    def test_the_diagnostics_leave_the_codec_alone(self):
        # Its registers are in pages: read behind its driver's back, the next access is on the
        # wrong page. That broke the link to the speakers on the tablet.
        patch = next(PATCHES.glob("arm64-0014-*.patch")).read_text()
        self.assertIn("+++ b/sound/soc/codecs/wsa881x.c", patch)
        self.assertNotIn("+++ b/sound/soc/codecs/wcd934x.c", patch)

    def test_the_start_before_is_kept(self):
        logs = self.dir / "run/pyxis/stick/pyxis-logs"
        (logs / "live").mkdir(parents=True)
        (logs / "live/kernel.txt").write_text("the start that stopped")
        (logs / "live-before").mkdir()
        (logs / "live-before/old.txt").touch()
        then = """stick() { echo /dev/sdx1; }; mountpoint() { :; }; umount() { :; }; sync() { :; }
            dmesg() { echo this start; }; journalctl() { :; }; devices() { :; }; sound() { :; }
            save; save"""
        self.run_with("pyxis.live=1", then)
        self.assertEqual((logs / "live/kernel.txt").read_text(), "this start\n")
        self.assertEqual((logs / "live-before/kernel.txt").read_text(), "the start that stopped")
        self.assertFalse((logs / "live-before/old.txt").exists())

    def test_no_sound_chip_of_that_kind_no_file(self):
        self.pretend_sound("RUNNING")
        (self.dir / "sys/bus/slimbus/devices/217:250:1:0").unlink()
        then = f"sleep() {{ :; }}; watch_sound; ls {self.dir}/run/pyxis"
        self.assertEqual(self.run_with("pyxis.live=1", then), "stick")

    def test_the_link_to_the_speakers_stays_awake(self):
        rules = (GRUB.parent / "tree/usr/lib/udev/rules.d/60-pyxis-w737-sound.rules").read_text()
        for part in ('KERNEL=="wcd934x-soundwire.*"', 'SUBSYSTEM=="soundwire", KERNEL=="sdw:*"'):
            self.assertRegex(rules, re.escape(part) + r', ATTR\{power/control\}="on"')

    def lists(self, menu):
        return {name: words.split(",") for name, words in re.findall(r'set (\w+)="[^"]*modprobe\.blacklist=([^" ]*)', menu)}

    def test_no_menu_entry_lets_the_charger_start(self):
        for menu in (GRUB.read_text(), INSTALL.read_text()):
            lists = self.lists(menu)
            self.assertLessEqual({"skip", "graphics"}, set(lists))
            for name, out in lists.items():
                for driver in ("isl9238_charger", "ipa", "venus_core"):
                    self.assertIn(driver, out, name)
            # Every entry has one of them.
            for number, entry in re.findall(r"\bstart (\d) \d (.*)", menu):
                self.assertEqual(len(re.findall(r"\$(skip|graphics|text)\b", entry)), 1, entry)

    def test_the_screen_and_sound_come_with_their_description_or_not_at_all(self):
        for menu in (GRUB.read_text(), INSTALL.read_text()):
            lists = self.lists(menu)
            for driver in ("msm", "dispcc_sdm845", "qcom_q6v5_pas", "snd_soc_sdm845"):
                self.assertNotIn(driver, lists["graphics"])
                for name in set(lists) - {"graphics"}:
                    self.assertIn(driver, lists[name], name)
            for number, entry in re.findall(r"\bstart (\d) \d (.*)", menu):
                full = "tablet-graphics.dtb" in entry or "$full" in entry
                self.assertEqual("$graphics" in entry, full, entry)
                self.assertEqual(full, number == "1", "only the normal start")
        # An installation with the slow storage has no such description: both go back.
        self.assertIn("then set full=$dtb; set graphics=$skip; fi", GRUB.read_text())

    def test_the_sticks_menu(self):
        menu = INSTALL.read_text()
        self.assertEqual(re.findall(r"\bstart (\d) (\d) ", menu), [("1", "2"), ("2", "3"), ("3", "4"), ("4", "1")])
        text = re.search(r'set text="(.*)"', menu).group(1)
        self.assertIn("rd.systemd.unit=pyxis-tablet-install.target", text)
        self.assertIn("qcom_q6v5_mss", self.lists(menu)["text"], "no modem without its firmware")
        # The desktop's entries start the desktop, the others the installer.
        for number, entry in re.findall(r"\bstart (\d) \d (.*)", menu):
            live = number in "12"
            self.assertEqual("$live $common" in entry, live)
            self.assertEqual("initrd-live" in entry, live)
            self.assertEqual("$text" in entry and "initrd-install" in entry, not live)
        self.assertIn("pyxis.live=1", re.search(r'set live="(.*)"', menu).group(1))
        # All keep the storage awake.
        for words in (text, re.search(r'set common="(.*)"', menu).group(1), re.search(r'set common="(.*)"', GRUB.read_text()).group(1)):
            self.assertIn("ufs_qcom.power_saving=0", words)
        # The tablet's menu can start the installer too, with the same words, filled in by sed.
        self.assertRegex(GRUB.read_text(), r"linux \$at/linux @INSTALLER@ ")
        self.assertNotRegex(text, r"[/&]", "sed fills them in")


if __name__ == "__main__":
    unittest.main()
