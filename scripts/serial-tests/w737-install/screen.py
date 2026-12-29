#!/usr/bin/env python3
"""The installer as the tablet's owner meets it: on the screen, answered on a keyboard.
Pictures go to target/serial-shots/w737-install-*.png. run.sh makes DIR and calls this:

    screen.py DIR "erase window" ""     what is typed at each question, Enter after it
"""
import importlib.util
import subprocess
import sys
import time
from pathlib import Path

import pexpect

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location("serial_test", ROOT / "scripts/serial-test.py")
harness = sys.modules["serial_test"] = importlib.util.module_from_spec(spec)
spec.loader.exec_module(harness)
KEYS = {" ": "spc", "\n": "ret"}


def main():
    where, answers = Path(sys.argv[1]), sys.argv[2:]
    guest = harness.Guest(where / "stick.img", False, 4096, None, [], None, None, "", None, [], None, False, None)
    shots = ROOT / "target/serial-shots"
    shots.mkdir(parents=True, exist_ok=True)

    def shot(name):
        print(name, guest.qmp(execute="screendump", arguments={"format": "png",
              "filename": str(shots / f"w737-install-{name}.png")}), flush=True)

    def keys(text):
        for letter in text:
            guest.qmp(execute="send-key", arguments={"keys": [{"type": "qcode", "data": KEYS.get(letter, letter)}]})
            time.sleep(0.15)

    child = pexpect.spawn(guest.argv[0], guest.argv[1:], encoding="utf-8", codec_errors="replace", timeout=900,
                          logfile=(where / "screen.serial").open("w"))
    try:
        time.sleep(9)
        shot("menu")
        time.sleep(40)
        shot("testing")
        # Nothing on the serial line says when it asks. The log it keeps on the stick does.
        for _ in range(100):
            time.sleep(3)
            log = subprocess.run(["mcopy", "-n", "-i", f"{where}/stick.img@@1M", "::/pyxis-logs/install/install.txt", "-"],
                                 capture_output=True, text=True).stdout
            if "Everything is ready" in log:
                break
        time.sleep(3)
        shot("question")
        for number, answer in enumerate(answers, 1):
            keys(answer + "\n")
            time.sleep(4)
            shot(f"answer-{number}")
        keys("\n")
        child.expect("reboot: Power down")
        # The emulator ends by itself, once it has saved what the tablet wrote.
        child.expect(pexpect.EOF, timeout=120)
        print("switched off")
    finally:
        child.close(force=True)


main()
