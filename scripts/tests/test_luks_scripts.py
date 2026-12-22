"""Tests for system/libexec/data-luks and the initrd's unlock function.

Run from the repo root:

    python3 -m unittest discover -s scripts/tests -v

Needs only bash. cryptsetup, mkfs.ext4 and systemd-ask-password are fakes on
PATH (a stateful cryptsetup keeps "the passphrase", "open" and a log in a
directory), so what is checked is the logic: which commands, with which
arguments, with the passphrase where it must be (stdin) and nowhere else (no
argument, no environment).
Plan: docs/internal/pyxis-install-update-recovery-plan.md section 5.3.
"""

import os
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DATA_LUKS = REPO / "system/libexec/data-luks"
INITRD = REPO / "mkosi/mkosi.images/initrd/initrd.extra/usr/libexec/pyxis"
INITRD_STATE = INITRD / "initrd-state"
INITRD_LUKS = INITRD / "initrd-luks"
TMP_ROOT = REPO / "target"

FAKE_CRYPTSETUP = r"""#!/bin/bash
# state dir: $FAKE_STATE (log, pass, open)
printf '%s\n' "$*" >> "$FAKE_STATE/log"
env > "$FAKE_STATE/env-$1"
case $1 in
isLuks) grep -q LUKS "${2}" 2>/dev/null; exit $? ;;
luksFormat)
    for a; do dev=$a; done
    cat > "$FAKE_STATE/pass"
    cp "$FAKE_STATE/pass" "$FAKE_STATE/stdin-luksFormat"
    echo LUKS > "$dev"
    ;;
open)
    cat > "$FAKE_STATE/stdin-open"
    dev=${@: -2:1}
    if [ "$(cat "$FAKE_STATE/stdin-open")" != "$(cat "$FAKE_STATE/pass")" ]; then exit 2; fi
    echo "$dev" > "$FAKE_STATE/open"
    ;;
status)
    [ -e "$FAKE_STATE/open" ] || exit 4
    echo "  device:  $(cat "$FAKE_STATE/open")"
    ;;
close) rm -f "$FAKE_STATE/open" ;;
esac
"""

FAKE_MKFS = r"""#!/bin/bash
printf 'mkfs.ext4 %s\n' "$*" >> "$FAKE_STATE/log"
[ -e "$FAKE_STATE/open" ] || { echo "mkfs on a closed volume" >&2; exit 1; }
"""

# Answers come one per line from $FAKE_STATE/answers; an empty file is a user
# who gives up (non-zero).
FAKE_ASK = r"""#!/bin/bash
printf 'ask %s\n' "$*" >> "$FAKE_STATE/log"
ans=$FAKE_STATE/answers
[ -s "$ans" ] || exit 1
head -n1 "$ans"
tail -n +2 "$ans" > "$ans.new"; mv "$ans.new" "$ans"
"""

FAKE_AGENT = r"""#!/bin/bash
printf 'agent %s\n' "$*" >> "$FAKE_STATE/log"
sleep 30
"""

HAVE_BASH = shutil.which("bash") is not None


def write_exe(path, text):
    path.write_text(text)
    path.chmod(0o755)


@unittest.skipUnless(HAVE_BASH, "bash is required")
class Fixture(unittest.TestCase):
    def setUp(self):
        TMP_ROOT.mkdir(exist_ok=True)
        self.tmp = Path(tempfile.mkdtemp(prefix="luks-test-", dir=TMP_ROOT))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.state = self.tmp / "state"
        self.state.mkdir()
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        write_exe(self.bin / "cryptsetup", FAKE_CRYPTSETUP)
        write_exe(self.bin / "mkfs.ext4", FAKE_MKFS)
        write_exe(self.bin / "systemd-ask-password", FAKE_ASK)
        write_exe(self.bin / "systemd-tty-ask-password-agent", FAKE_AGENT)
        self.env = dict(os.environ, PATH=f"{self.bin}:{os.environ['PATH']}",
                        FAKE_STATE=str(self.state))
        self.dev = self.tmp / "dev.img"
        self.dev.write_text("plain\n")

    def log(self):
        p = self.state / "log"
        return p.read_text().splitlines() if p.exists() else []

    def run_script(self, script, *args, stdin="", env=None):
        return subprocess.run(["bash", str(script), *args], input=stdin,
                              capture_output=True, text=True,
                              env=env or self.env)

    def make_luks(self, passphrase):
        (self.state / "pass").write_text(passphrase)
        self.dev.write_text("LUKS\n")


class DataLuks(Fixture):
    def luks(self, *args, stdin=""):
        return self.run_script(DATA_LUKS, *args, stdin=stdin)

    def test_syntax(self):
        subprocess.run(["bash", "-n", str(DATA_LUKS)], check=True)

    def test_format_uses_the_contracted_parameters(self):
        r = self.luks("format", str(self.dev), stdin="correct horse\n")
        self.assertEqual(r.returncode, 0, r.stderr)
        fmt = next(l for l in self.log() if l.startswith("luksFormat"))
        for want in ("--type luks2", "--label pyxis-data", "--pbkdf argon2id",
                     "--pbkdf-memory 524288", "--key-file=-", "--batch-mode"):
            self.assertIn(want, fmt)

    def test_format_makes_ext4_inside_and_leaves_it_closed(self):
        r = self.luks("format", str(self.dev), stdin="pw")
        self.assertEqual(r.returncode, 0, r.stderr)
        log = self.log()
        order = [next(i for i, l in enumerate(log) if l.startswith(p))
                 for p in ("luksFormat", "open", "mkfs.ext4", "close")]
        self.assertEqual(order, sorted(order))
        mkfs = next(l for l in log if l.startswith("mkfs.ext4"))
        self.assertIn("-L pyxis-data /dev/mapper/pyxis-data", mkfs)
        self.assertFalse((self.state / "open").exists())

    def test_the_passphrase_is_on_stdin_only(self):
        secret = "s3cret-pass-phrase-xyzzy"
        self.luks("format", str(self.dev), stdin=secret + "\n")
        self.assertEqual((self.state / "stdin-luksFormat").read_text(), secret)
        self.assertEqual((self.state / "stdin-open").read_text(), secret)
        for line in self.log():
            self.assertNotIn(secret, line)
        for envfile in self.state.glob("env-*"):
            self.assertNotIn(secret, envfile.read_text())

    def test_only_one_trailing_newline_is_dropped(self):
        self.luks("format", str(self.dev), stdin="two\n\n")
        self.assertEqual((self.state / "stdin-luksFormat").read_text(), "two\n")

    def test_an_empty_passphrase_is_refused(self):
        for stdin in ("", "\n"):
            r = self.luks("format", str(self.dev), stdin=stdin)
            self.assertEqual(r.returncode, 1)
            self.assertIn("no passphrase", r.stderr)
        self.assertEqual(self.log(), [])

    def test_open_with_the_right_passphrase(self):
        self.make_luks("pw")
        r = self.luks("open", str(self.dev), stdin="pw\n")
        self.assertEqual(r.returncode, 0, r.stderr)
        op = next(l for l in self.log() if l.startswith("open"))
        self.assertEqual(op, f"open --type luks2 --key-file=- {self.dev} pyxis-data")

    def test_open_with_a_wrong_passphrase_exits_2(self):
        self.make_luks("pw")
        r = self.luks("open", str(self.dev), stdin="nope\n")
        self.assertEqual(r.returncode, 2)
        self.assertIn("does not open", r.stderr)

    def test_open_of_something_that_is_not_luks_exits_3(self):
        r = self.luks("open", str(self.dev), stdin="pw\n")
        self.assertEqual(r.returncode, 3)

    def test_open_twice_from_the_same_device_is_fine(self):
        self.make_luks("pw")
        self.luks("open", str(self.dev), stdin="pw")
        r = self.luks("open", str(self.dev), stdin="pw")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sum(1 for l in self.log() if l.startswith("open")), 1)

    def test_open_refuses_when_another_device_holds_the_name(self):
        self.make_luks("pw")
        (self.state / "open").write_text("/dev/other\n")
        r = self.luks("open", str(self.dev), stdin="pw")
        self.assertEqual(r.returncode, 1)
        self.assertIn("already open", r.stderr)

    def test_close_and_close_when_closed(self):
        self.assertEqual(self.luks("close").returncode, 0)
        self.assertFalse(any(l.startswith("close") for l in self.log()))
        (self.state / "open").write_text(f"{self.dev}\n")
        self.assertEqual(self.luks("close").returncode, 0)
        self.assertFalse((self.state / "open").exists())

    def test_is_luks(self):
        self.assertEqual(self.luks("is-luks", str(self.dev)).returncode, 1)
        self.make_luks("pw")
        self.assertEqual(self.luks("is-luks", str(self.dev)).returncode, 0)

    def test_usage_errors(self):
        for args in ((), ("bogus",), ("open",), ("format",), ("close", "x")):
            self.assertEqual(self.luks(*args).returncode, 1, args)


class InitrdUnlock(Fixture):
    """initrd-luks's unlock_luks_data, sourced into a shell like initrd-state."""

    def setUp(self):
        super().setUp()
        self.cmdline = self.tmp / "cmdline"
        self.cmdline.write_text("root=PARTLABEL=pyxis_1 ro console=ttyS0,115200 console=tty0\n")
        self.env.update(PYXIS_DATA_LUKS=str(DATA_LUKS),
                        PYXIS_CMDLINE=str(self.cmdline))

    def answers(self, *lines):
        (self.state / "answers").write_text("".join(l + "\n" for l in lines))

    def unlock(self, func="unlock_luks_data"):
        script = (f'. "{INITRD_LUKS}"; dev="{self.dev}"; {func}; rc=$?; '
                  'echo "rc=$rc dev=$dev"')
        r = subprocess.run(["bash", "-c", script], capture_output=True, text=True,
                           env=self.env)
        return r

    def test_syntax(self):
        subprocess.run(["bash", "-n", str(INITRD_LUKS)], check=True)
        subprocess.run(["bash", "-n", str(INITRD_STATE)], check=True)

    def test_initrd_state_calls_it_in_the_non_live_branch_only(self):
        text = INITRD_STATE.read_text()
        live, _, rest = text.partition("else\n")
        self.assertNotIn("unlock_luks_data", live.split("initrd-luks")[-1])
        # Still locked: restart (from the splash, not at an emergency shell whose
        # root account is locked), and never go on to boot.
        locked = rest[rest.index("if ! unlock_luks_data"):rest.index("e2fsck")]
        self.assertRegex(locked, r"(?s)pyxis-boot-failed.*locked.*sleep.*exit 1")
        self.assertLess(rest.index("unlock_luks_data"), rest.index("e2fsck"))

    def test_a_plain_partition_is_left_alone(self):
        r = self.unlock()
        self.assertIn(f"rc=0 dev={self.dev}", r.stdout)
        self.assertFalse(any(l.startswith("ask") for l in self.log()))

    def test_the_right_passphrase_opens_it_and_moves_dev(self):
        self.make_luks("open sesame")
        self.answers("open sesame")
        r = self.unlock()
        self.assertIn("rc=0 dev=/dev/mapper/pyxis-data", r.stdout)
        self.assertEqual((self.state / "stdin-open").read_text(), "open sesame")

    def test_a_second_try_after_a_wrong_one(self):
        self.make_luks("open sesame")
        self.answers("wrong", "open sesame")
        r = self.unlock()
        self.assertIn("rc=0 dev=/dev/mapper/pyxis-data", r.stdout)
        self.assertEqual(sum(1 for l in self.log() if l.startswith("ask")), 2)
        self.assertIn("(1 of 3)", r.stdout)

    def test_three_wrong_passphrases_fail_without_a_fourth_ask(self):
        self.make_luks("open sesame")
        self.answers("a", "b", "c", "open sesame")
        r = self.unlock()
        self.assertIn(f"rc=1 dev={self.dev}", r.stdout)
        self.assertEqual(sum(1 for l in self.log() if l.startswith("ask")), 3)
        self.assertFalse((self.state / "open").exists())

    def test_the_prompt_asks_without_a_timeout_and_without_echo(self):
        self.make_luks("p")
        self.answers("p")
        self.unlock()
        ask = next(l for l in self.log() if l.startswith("ask"))
        self.assertIn("--timeout=0", ask)
        self.assertIn("--echo=no", ask)
        self.assertNotIn("--no-output", ask)

    def test_passphrase_never_reaches_a_command_line_or_environment(self):
        secret = "zebra-quartz-9981"
        self.make_luks(secret)
        self.answers(secret)
        self.unlock()
        for line in self.log():
            if line.startswith("ask"):
                continue
            self.assertNotIn(secret, line)
        for envfile in self.state.glob("env-*"):
            self.assertNotIn(secret, envfile.read_text())

    def test_serial_console_gets_its_own_agent_and_the_last_one_does_not(self):
        # /dev/ttyS0 is a character device on any host; the fake agent logs.
        if not os.path.exists("/dev/ttyS0") or not stat.S_ISCHR(os.stat("/dev/ttyS0").st_mode):
            self.skipTest("no /dev/ttyS0 on this host")
        self.make_luks("p")
        self.answers("p")
        self.unlock()
        agents = [l for l in self.log() if l.startswith("agent")]
        self.assertEqual(agents, ["agent --watch --console=/dev/ttyS0"])

    def test_console_selection(self):
        cases = {
            "console=ttyS0,115200 console=tty0": ["/dev/ttyS0"],
            "console=tty0 console=ttyS0,115200": ["/dev/tty0"][:0],
            "console=ttyS0": [],
            "console=ttyS1 console=ttyS0 console=tty0": ["/dev/ttyS1", "/dev/ttyS0"],
            "quiet": [],
        }
        for cmdline, want in cases.items():
            self.cmdline.write_text(cmdline + "\n")
            r = self.unlock("luks_extra_consoles")
            got = [l for l in r.stdout.splitlines() if l.startswith("/dev/")]
            self.assertEqual(got, want, cmdline)


if __name__ == "__main__":
    unittest.main()
