"""The image must be buildable with the renders alone. No audio stack needed."""
import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest
import wave


THEME = Path(__file__).resolve().parents[2] / "sounds"


class PyxisSoundTheme(unittest.TestCase):
    def test_original_signatures(self):
        sources = {name: digest for digest, name in
                   (s.split() for s in (THEME / "originals.sha256").read_text().splitlines())}
        for cue in ("boot", "error", "horizon-alarm", "spark", "core-mnemonic"):
            original = "flow" if cue == "boot" else cue
            data = (THEME / "pyxis" / f"{cue}.wav").read_bytes()
            self.assertEqual(hashlib.sha256(data).hexdigest(), sources[f"pyxis_{original}.wav"])

    def test_staged_audio_and_desktop_aliases(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "share/sounds/pyxis"
            for _ in range(2):
                subprocess.run([THEME / "install.sh", dest], check=True)
            self.assertIn("Directories=stereo", (dest / "index.theme").read_text())
            clips = list(dest.glob("*.wav"))
            self.assertEqual(len(clips), 33)
            self.assertFalse((dest / "promo.wav").exists())
            for path in clips:
                with self.subTest(cue=path.stem), wave.open(str(path)) as stream:
                    self.assertEqual((stream.getnchannels(), stream.getsampwidth(),
                                      stream.getframerate()), (2, 2, 44100))
                    self.assertGreater(stream.getnframes(), 0)
                    if path.stem == "shutdown":
                        self.assertLessEqual(stream.getnframes(), 44100 * 1.5)
            entries = (THEME / "events").read_text().splitlines()
            self.assertEqual(len(list((dest / "stereo").glob("*.wav"))), len(entries))
            for line in entries:
                event, cue = line.split()
                link = dest / "stereo" / f"{event}.wav"
                self.assertTrue(link.is_symlink())
                self.assertFalse(link.readlink().is_absolute())
                self.assertEqual(link.resolve(strict=True), dest / f"{cue}.wav")
