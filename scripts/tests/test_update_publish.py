"""Tests for scripts/pyxis-update-keygen.sh and scripts/pyxis-update-publish.py.

Run from the repo root:

    python3 -m unittest discover -s scripts/tests -v

Needs gpg, gpgv, xz and bash; the tests are skipped without them. Everything
lives in a temp directory under target/ (gitignored). The gpg homedir sits near
the top of that directory on purpose: gpg-agent's socket path has a 108-byte limit.
"""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
KEYGEN = REPO / "scripts" / "pyxis-update-keygen.sh"
PUBLISH = REPO / "scripts" / "pyxis-update-publish.py"
TMP_ROOT = REPO / "target"

NEEDED = ("gpg", "gpgv", "xz", "bash")


def run(*argv, check=True, text=True):
    return subprocess.run(argv, capture_output=True, text=text, check=check)


def publish(base, key, version, root_image, uki, homedir):
    return run(sys.executable, str(PUBLISH), "--base", str(base), "--channel", "dev",
               "--version", version, "--root-image", str(root_image), "--uki", str(uki),
               "--notes", "test", "--gpg-homedir", str(homedir), "--key", key)


def verify(base, pubring):
    return run(sys.executable, str(PUBLISH), "--base", str(base), "--channel", "dev",
               "--verify", "--pubring", str(pubring), check=False)


@unittest.skipUnless(all(shutil.which(t) for t in NEEDED), "needs " + ", ".join(NEEDED))
class UpdatePublishTest(unittest.TestCase):

    @classmethod
    def setUpClass(cls):
        TMP_ROOT.mkdir(exist_ok=True)
        cls.work = Path(tempfile.mkdtemp(prefix="upd-", dir=TMP_ROOT))
        cls.gnupg = cls.work / "gpg"
        # Registered before anything can fail, so a failed setUpClass still cleans up.
        cls.addClassCleanup(shutil.rmtree, cls.work, ignore_errors=True)
        cls.addClassCleanup(run, "gpgconf", "--homedir", str(cls.gnupg),
                            "--kill", "gpg-agent", check=False)
        cls.pubring = cls.work / "import-pubring.dev.gpg"
        cls.base = cls.work / "base"
        cls.chan = cls.base / "dev"

        keygen = run("bash", str(KEYGEN), "--keydir", str(cls.gnupg),
                     "--pubring", str(cls.pubring))
        cls.key = keygen.stdout.strip()

        # Two versions of dummy payloads. Version 2's root image is already
        # xz-compressed, so the publisher copies it rather than compressing it.
        cls.raw = {}
        cls.uki = {}
        for ver in ("1", "2"):
            cls.raw[ver] = cls.work / f"root-{ver}.raw"
            cls.raw[ver].write_bytes(os.urandom(64 * 1024) + ver.encode())
            cls.uki[ver] = cls.work / f"pyxis-{ver}.efi"
            cls.uki[ver].write_bytes(b"MZ-fake-uki-" + ver.encode())
        cls.xz2 = cls.work / "root-2.raw.xz"
        run("xz", "-q", "-f", "-k", str(cls.raw["2"]))
        (cls.work / "root-2.raw.xz").replace(cls.xz2)

        publish(cls.base, cls.key, "1", cls.raw["1"], cls.uki["1"], cls.gnupg)
        publish(cls.base, cls.key, "2", cls.xz2, cls.uki["2"], cls.gnupg)

    def test_keygen_exports_public_ring_and_is_idempotent(self):
        self.assertTrue(self.pubring.is_file())
        again = run("bash", str(KEYGEN), "--keydir", str(self.gnupg),
                    "--pubring", str(self.pubring))
        self.assertEqual(again.stdout.strip(), self.key, "keygen made a second key")

        secret = run("gpg", "--homedir", str(self.gnupg), "--batch", "--with-colons",
                     "--list-secret-keys").stdout
        self.assertEqual(sum(1 for ln in secret.splitlines() if ln.startswith("sec:")), 1)
        self.assertEqual(self.gnupg.stat().st_mode & 0o777, 0o700)

        ring = run("gpg", "--batch", "--no-default-keyring", "--keyring",
                   str(self.pubring), "--list-keys", "--with-colons").stdout
        self.assertIn(self.key, ring)

    def test_channel_layout(self):
        for name in ("pyxis_1.root.raw.xz", "pyxis_1.efi", "pyxis_1.json",
                     "pyxis_2.root.raw.xz", "pyxis_2.efi", "pyxis_2.json",
                     "SHA256SUMS", "SHA256SUMS.gpg"):
            self.assertTrue((self.chan / name).is_file(), name)
        self.assertIn('"version": "2"', (self.chan / "pyxis_2.json").read_text())

        # Both root images decompress to what went in (the .xz one was copied as-is).
        for ver in ("1", "2"):
            out = subprocess.run(["xz", "-q", "-d", "-c",
                                  str(self.chan / f"pyxis_{ver}.root.raw.xz")],
                                 capture_output=True, check=True).stdout
            self.assertEqual(out, self.raw[ver].read_bytes())

        listed = sorted(ln.split("  ", 1)[1] for ln in
                        (self.chan / "SHA256SUMS").read_text().splitlines())
        on_disk = sorted(p.name for p in self.chan.iterdir()
                         if p.name not in ("SHA256SUMS", "SHA256SUMS.gpg"))
        self.assertEqual(listed, on_disk)

    def test_signature_verifies_with_gpgv_and_sha256sum(self):
        run("gpgv", "--keyring", str(self.pubring), str(self.chan / "SHA256SUMS.gpg"),
            str(self.chan / "SHA256SUMS"))
        if shutil.which("sha256sum"):
            subprocess.run(["sha256sum", "-c", "SHA256SUMS"], cwd=self.chan, check=True,
                           capture_output=True)

    def test_verify_passes_on_untouched_channel(self):
        result = verify(self.base, self.pubring)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_tampered_file_fails_verify(self):
        efi = self.chan / "pyxis_2.efi"
        original = efi.read_bytes()
        try:
            efi.write_bytes(original + b"tampered")
            result = verify(self.base, self.pubring)
            self.assertEqual(result.returncode, 1)
            self.assertIn("pyxis_2.efi: hash mismatch", result.stderr)
        finally:
            efi.write_bytes(original)
        self.assertEqual(verify(self.base, self.pubring).returncode, 0)

    def test_tampered_sums_fails_signature(self):
        sums = self.chan / "SHA256SUMS"
        original = sums.read_bytes()
        try:
            sums.write_bytes(original.replace(b"  pyxis_2.efi", b"  pyxis_9.efi"))
            result = verify(self.base, self.pubring)
            self.assertEqual(result.returncode, 1)
            self.assertIn("signature does not verify", result.stderr)
        finally:
            sums.write_bytes(original)

    def test_unlisted_file_fails_verify(self):
        extra = self.chan / "pyxis_extra.efi"
        extra.write_bytes(b"not in the sums")
        try:
            result = verify(self.base, self.pubring)
            self.assertEqual(result.returncode, 1)
            self.assertIn("pyxis_extra.efi: not listed", result.stderr)
        finally:
            extra.unlink()


if __name__ == "__main__":
    unittest.main()
