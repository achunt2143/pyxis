"""system/libexec/splash-firmware: what it tells the splash about the maker's logo."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "system/plymouth/pyxis/pyxis.script"


class SplashFirmware(unittest.TestCase):
    def tell(self, **files):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            for name, text in files.items():
                (d / name).write_text(text)
            theme = d / "theme"
            theme.write_text(SCRIPT.read_text())
            subprocess.run(["sh", ROOT / "system/libexec/splash-firmware"], check=True,
                           env={**os.environ, "PYXIS_BGRT": str(d), "PYXIS_SPLASH_SCRIPT": str(theme),
                                "PYXIS_SPLASH_COPY": str(d / "copy"), "PYXIS_SPLASH_MOUNT": "cp"})
            return [line for line in theme.read_text().splitlines() if line.startswith("firmware = ")]

    def test_a_logo_on_the_screen(self):
        told = self.tell(image="BM", status="1\n", xoffset="543\n", yoffset="371\n")
        self.assertEqual(told, ["firmware = 1; firmware_x = 543; firmware_y = 371;"])

    def test_no_logo_kept(self):
        for files in ({},
                      {"image": "BM", "status": "0", "xoffset": "1", "yoffset": "1"},
                      {"image": "BM", "status": "3", "xoffset": "1", "yoffset": "1"},
                      {"image": "BM", "status": "1", "xoffset": "1; x", "yoffset": "1"}):
            self.assertEqual(self.tell(**files), ["firmware = 0;"], files)


if __name__ == "__main__":
    unittest.main()
