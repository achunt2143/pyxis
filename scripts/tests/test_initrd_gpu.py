"""initrd-gpu loads the driver of every display adapter, and of nothing else."""
import os, subprocess, tempfile, time, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
INITRD = ROOT / "mkosi/mkosi.images/initrd/initrd.extra/usr"


class InitrdGpu(unittest.TestCase):
    def run_with(self, devices):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            for name, (cls, alias) in devices.items():
                d = tmp / "pci" / name
                d.mkdir(parents=True)
                (d / "class").write_text(cls + "\n")
                (d / "modalias").write_text(alias + "\n")
            log = tmp / "log"
            fake = tmp / "modprobe"
            fake.write_text(f'#!/bin/sh\necho "$*" >> {log}\nexit 1\n')
            fake.chmod(0o755)
            env = dict(os.environ, PYXIS_PCI_DEVICES=str(tmp / "pci"), PYXIS_MODPROBE=str(fake))
            done = subprocess.run(["sh", INITRD / "libexec/pyxis/initrd-gpu"], env=env)
            return done.returncode, log.read_text().split("\n")[:-1] if log.exists() else []

    def test_displays_only(self):
        code, asked = self.run_with({
            "0000:00:02.0": ("0x030000", "pci:v00008086d000046A6"),
            "0000:00:14.3": ("0x028000", "pci:v00008086d000051F0"),
            "0000:01:00.0": ("0x030200", "pci:v00001002d00007340"),
        })
        # A driver that won't load never keeps the splash from starting.
        self.assertEqual(code, 0)
        self.assertEqual(asked, ["-abq pci:v00008086d000046A6", "-abq pci:v00001002d00007340"])

    def test_no_devices(self):
        self.assertEqual(self.run_with({}), (0, []))

    def snapdragon(self, loaded, card_after=None):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            dev = tmp / "platform/ae00000.display-subsystem"
            dev.mkdir(parents=True)
            (dev / "modalias").write_text("of:Ndisplay-subsystemT(null)Cqcom,sdm845-mdss\n")
            (tmp / "modules").mkdir()
            card = dev / "ae01000.display-controller/drm/card1/card1-eDP-1"
            fake = tmp / "modprobe"
            fake.write_text("#!/bin/sh\n" + (f"mkdir {tmp}/modules/msm\n" if loaded else "exit 1\n")
                            + (f"(sleep {card_after}; mkdir -p {card}) >/dev/null 2>&1 &\n" if card_after else ""))
            fake.chmod(0o755)
            env = dict(os.environ, PYXIS_PCI_DEVICES=str(tmp / "none"), PYXIS_PLATFORM_DEVICES=str(tmp / "platform"),
                       PYXIS_MODULES=str(tmp / "modules"), PYXIS_MODPROBE=str(fake), PYXIS_SCREEN_TRIES="15")
            began = time.monotonic()
            code = subprocess.run(["sh", INITRD / "libexec/pyxis/initrd-gpu"], env=env).returncode
            return code, time.monotonic() - began, card.exists()

    def test_a_phone_chip_is_waited_for(self):
        code, took, there = self.snapdragon(True, 0.5)
        self.assertEqual((code, there), (0, True))
        self.assertLess(took, 1.4)

    def test_a_screen_that_never_comes_does_not_stop_the_start(self):
        code, took, _ = self.snapdragon(True)
        self.assertEqual(code, 0)
        self.assertGreater(took, 1.4)

    def test_without_its_driver_there_is_no_wait(self):
        code, took, _ = self.snapdragon(False)
        self.assertEqual(code, 0)
        self.assertLess(took, 1)

    def test_it_runs_before_the_splash(self):
        unit = (INITRD / "lib/systemd/system/plymouth-start.service.d/10-pyxis.conf").read_text()
        self.assertIn("ExecStartPre=-/usr/libexec/pyxis/initrd-gpu", unit)


if __name__ == "__main__":
    unittest.main()
