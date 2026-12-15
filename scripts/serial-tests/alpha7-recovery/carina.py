#!/usr/bin/env python3
"""alpha7-recovery: drive Pyxis Recovery (Carina) over its serial mirror.

    carina.py DISK NVRAM TRANSCRIPT [--usb IMG] STEP...

Boots DISK with NVRAM under the same QEMU as scripts/serial-test.py, with no
one-shot assumed: whatever systemd-boot picks must be Recovery, or this fails.
Each STEP is KIND=REPLY: the next screen must be KIND (`menu`, `choice`,
`confirm`, `typed`, `secret`, `done`, `log`), and REPLY is typed there.
`choice=@TEXT` picks the numbered line containing TEXT. A `done` screen must
say `[carina result=ok]`. The last step may be `exit=WHAT` (`reboot`,
`bootslot`), which waits for `[carina exit=WHAT]` and the guest going down.
`busy` screens and progress lines are passed over. Carina's text mirror:
carina/src/text.rs.

--usb IMG attaches IMG, writable, as a USB mass-storage disk (xHCI).
"""
import importlib.util
import re
import sys
from pathlib import Path

import pexpect

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location("serial_test", ROOT / "scripts/serial-test.py")
st = importlib.util.module_from_spec(spec)
sys.modules["serial_test"] = st  # its dataclasses look themselves up there
spec.loader.exec_module(st)

args = sys.argv[1:]
usb = None
if "--usb" in args:
    i = args.index("--usb")
    usb = args[i + 1]
    del args[i:i + 2]
disk, nvram, transcript, *steps = args
log = open(transcript, "w")
code, _ = st.find_ovmf()
argv = [
    "-name", "pyxis-recovery-test", "-machine", "q35", "-m", "4096", "-smp", "4",
    *st.kvm_args(),
    "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
    "-drive", f"if=pflash,format=raw,file={nvram}",
    "-drive", f"file={disk},if=none,id=root,format=qcow2",
    "-device", "virtio-blk-pci,drive=root,bootindex=0",
    "-vga", "none",
    "-device", f"virtio-vga-gl,xres={st.SCREEN_W},yres={st.SCREEN_H},edid=on,max_outputs=1",
    "-display", "egl-headless,gl=on",
    "-device", "virtio-keyboard-pci",
    "-netdev", "user,id=net0", "-device", "e1000,netdev=net0",
    "-serial", "stdio", "-monitor", "none", "-no-reboot",
]
if usb:
    argv += ["-device", "qemu-xhci,id=xhci",
             "-drive", f"file={usb},format=raw,if=none,id=usb0",
             "-device", "usb-storage,bus=xhci.0,drive=usb0,serial=PYXISUSB"]


def fail(msg: str) -> None:
    print(f"\n[carina.py] FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


child = pexpect.spawn("qemu-system-x86_64", argv, encoding="utf-8",
                      codec_errors="replace", timeout=300, logfile=log, dimensions=(50, 200))
TAG = re.compile(r"\[carina (screen=(\w+)[^\]]*|exit=(\w+))\]")
PROMPT = r"(?:Enter|back|cancel\)|\"|menu): "
done_steps = []
for step in steps:
    kind, _, reply = step.partition("=")
    while True:
        i = child.expect([TAG, pexpect.EOF, pexpect.TIMEOUT], timeout=600)
        if i == 1:
            fail(f"QEMU exited waiting for {step} after {done_steps}")
        if i == 2:
            fail(f"no Carina screen within 600 s waiting for {step} after {done_steps}")
        if child.match.group(3):
            got, is_exit = child.match.group(3), True
        else:
            got, is_exit = child.match.group(2), False
        if not is_exit and got == "busy":
            continue
        break
    if kind == "exit":
        if not is_exit or got != reply:
            fail(f"expected exit={reply}, got {'exit' if is_exit else 'screen'}={got}")
        i = child.expect([pexpect.EOF, pexpect.TIMEOUT], timeout=180)
        if i == 1:
            fail("the guest did not go down after Carina exited")
        done_steps.append(step)
        print(f"[carina.py] {step}", file=sys.stderr)
        break
    if is_exit or got != kind:
        fail(f"expected screen {kind}, got {'exit' if is_exit else 'screen'}={got} after {done_steps}")
    # The screen's body follows its tag and ends at its prompt.
    try:
        child.expect(PROMPT, timeout=10)
    except pexpect.TIMEOUT:
        fail(f"screen {kind} drew no prompt")
    body = child.before or ""
    if kind == "done" and "[carina result=ok]" not in body:
        fail(f"{step}: the action failed:\n{body}")
    if reply.startswith("@"):
        m = re.search(r"^\s*(\d+)\)[^\n]*" + re.escape(reply[1:]), body, re.M)
        if not m:
            fail(f"no line with {reply[1:]!r} in:\n{body}")
        reply = m.group(1)
    child.sendline(reply)
    done_steps.append(step)
    print(f"[carina.py] {step}", file=sys.stderr)
else:
    # No exit step: leave Carina where it is and stop the VM.
    child.terminate(force=True)
print(f"[carina.py] passed: {' '.join(done_steps)}", file=sys.stderr)
