"""list-initrd reads every archive in an initrd, not only the first."""
import subprocess, tempfile, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "list-initrd.py"


def archive(tmp, name):
    (Path(tmp) / name).write_text(name * 1000)
    return subprocess.run(["cpio", "-o", "-H", "newc", "--quiet"], input=name.encode(), cwd=tmp,
                          capture_output=True, check=True).stdout


class ListInitrd(unittest.TestCase):
    def test_archives_with_padding_between(self):
        with tempfile.TemporaryDirectory() as tmp:
            z = lambda b: subprocess.run(["zstd", "-qc"], input=b, capture_output=True, check=True).stdout
            pad = lambda b: b + b"\0" * (4 + -len(b) % 4)  # archives start on 4 bytes
            image = Path(tmp) / "initrd"
            image.write_bytes(pad(z(archive(tmp, "one"))) + pad(z(archive(tmp, "two"))) + archive(tmp, "three"))
            out = subprocess.run([SCRIPT, image], capture_output=True, text=True)
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertEqual(out.stdout.split(), ["one", "two", "three"])


if __name__ == "__main__":
    unittest.main()
