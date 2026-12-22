"""Evo's copy of the boot animation is held to numbers recorded from the film."""
import importlib.util
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


@unittest.skipUnless(importlib.util.find_spec("numpy") and importlib.util.find_spec("PIL"), "needs numpy and Pillow")
class BootFilm(unittest.TestCase):
    def test_the_recorded_numbers_are_the_films(self):
        run = subprocess.run([sys.executable, str(ROOT / "scripts/boot-film-golden.py"), "--check"],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)


if __name__ == "__main__":
    unittest.main()
