"""The generator that points the session at one account (pyxis-session-user).

Exactly one account's session may start: two PipeWires fight over the card."""
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GENERATOR = ROOT / "system/systemd/system-generators/pyxis-session-user"


def generate(name: str, uid: int) -> tuple[dict[str, str], str]:
    with tempfile.TemporaryDirectory() as tmp:
        t = Path(tmp)
        helper = t / "helper"
        helper.write_text(f"#!/bin/sh\necho SESSION_NAME={name} SESSION_UID={uid} SESSION_GID={uid} SESSION_HOME=/home/{name}\n")
        helper.chmod(0o755)
        subprocess.run(["sh", GENERATOR, t / "out"], check=True, env={
            "PATH": "/usr/bin:/bin", "PYXIS_SESSION_USER_HELPER": str(helper), "PYXIS_TMPFILES_DIR": str(t / "tmpfiles")})
        units = {str(p.relative_to(t / "out")): p.read_text() for p in (t / "out").rglob("*.conf")}
        return units, (t / "tmpfiles/pyxis-session-user.conf").read_text()


class SessionUser(unittest.TestCase):
    def test_no_unit_or_tmpfile_starts_a_fixed_account(self):
        # A drop-in can add a requirement but not remove one.
        for unit in (ROOT / "system/systemd/system").glob("*.service"):
            for line in unit.read_text().splitlines():
                if line.startswith(("Requires=", "Wants=", "BindsTo=")):
                    self.assertNotIn("user@", line, unit.name)
        lines = (ROOT / "system/tmpfiles.d/pyxis.conf").read_text().splitlines()
        self.assertFalse([l for l in lines if "linger" in l and not l.startswith("#")])

    def test_the_real_user_is_the_only_one_started(self):
        units, tmpfiles = generate("ada", 1002)
        self.assertIn("Requires=user@1002.service", units["pyxis-shell.service.d/05-session.conf"])
        self.assertNotIn("user@1000", "".join(units.values()))
        self.assertIn("f  /var/lib/systemd/linger/ada ", tmpfiles)
        self.assertIn("r  /var/lib/systemd/linger/geckouser\n", tmpfiles)

    def test_the_built_in_user_is_started_when_there_is_no_other(self):
        units, tmpfiles = generate("geckouser", 1000)
        self.assertEqual(list(units), ["pyxis-shell.service.d/05-session.conf"])
        self.assertIn("Requires=user@1000.service", units["pyxis-shell.service.d/05-session.conf"])
        self.assertEqual(tmpfiles, "f  /var/lib/systemd/linger/geckouser 0644 root root -\n")


if __name__ == "__main__":
    unittest.main()
