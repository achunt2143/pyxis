"""No sound is out of proportion to the others. Limits: sounds/README.md."""
import sys
import unittest
from pathlib import Path

SOUNDS = Path(__file__).resolve().parents[2] / "sounds"
sys.path.insert(0, str(SOUNDS))
import loudness  # noqa: E402

import numpy as np  # noqa: E402

GESTURES = {"click", "swipe", "screen-lock", "screen-capture", "window-close", "window-minimize",
            "window-restore", "window-maximize", "window-unmaximize"}
ON_REQUEST = {"core-mnemonic"}


class Loudness(unittest.TestCase):
    def test_the_meter_reads_a_known_tone(self):
        # BS.1770: a 997 Hz sine at 0 dBFS in one channel reads -3.01 LUFS.
        rate = 48000
        t = np.arange(rate * 2) / rate
        tone = np.zeros((len(t), 2))
        tone[:, 0] = np.sin(2 * np.pi * 997 * t)
        self.assertAlmostEqual(loudness.momentary(tone, rate), -3.01, delta=0.1)
        self.assertAlmostEqual(loudness.true_peak(tone[: rate // 2]), 0.0, delta=0.1)

    def test_every_sound_is_within_its_limits(self):
        clips = sorted((SOUNDS / "pyxis").glob("*.wav"))
        self.assertGreater(len(clips), 30)
        for path in clips:
            data, rate = loudness.read(path)
            with self.subTest(cue=path.stem):
                self.assertLessEqual(loudness.true_peak(data), -1.0)
                level = loudness.momentary(data, rate)
                if path.stem in GESTURES:
                    self.assertTrue(-37 <= level <= -25, level)
                elif path.stem not in ON_REQUEST:
                    self.assertTrue(-24 <= level <= -14, level)


if __name__ == "__main__":
    unittest.main()
