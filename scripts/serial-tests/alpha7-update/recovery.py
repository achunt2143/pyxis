#!/usr/bin/env python3
"""alpha7-update, the Recovery boot: drive Carina's serial menu to "Start another
version" and pick the slot whose version is given, then let it restart.

    recovery.py DISK NVRAM VERSION [TRANSCRIPT]

Boots DISK with NVRAM (the one-shot entry, set by run 3, picks Pyxis Recovery)
under the same QEMU as scripts/serial-test.py, minus the transfer disks: Carina
prints numbered screens with `[carina screen=<kind> ...]` tag lines and reads
one line at a time (carina/src/text.rs). Exits 0 once Carina has said
`[carina exit=...]` and the guest has gone down for its restart (QEMU runs with
-no-reboot, so the restart is QEMU exiting).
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

disk, nvram, version = sys.argv[1], sys.argv[2], sys.argv[3]
log = open(sys.argv[4], "w") if len(sys.argv) > 4 else sys.stdout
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
child = pexpect.spawn("qemu-system-x86_64", argv, encoding="utf-8",
                      codec_errors="replace", timeout=300, logfile=log, dimensions=(50, 200))
TAG = re.compile(r"\[carina (screen=(\w+)[^\]]*|exit=[^\]]*)\]")
seen = []
while True:
    i = child.expect([TAG, pexpect.EOF, pexpect.TIMEOUT])
    if i == 1:
        print(f"\n[recovery] QEMU exited after {seen}", file=sys.stderr)
        sys.exit(0 if any(s.startswith("exit=") for s in seen) else 1)
    if i == 2:
        sys.exit(f"[recovery] no Carina screen within 300 s after {seen}")
    tag = child.match.group(1)
    seen.append(tag if tag.startswith("exit=") else child.match.group(2))
    if tag.startswith("exit="):
        child.timeout = 120
        continue
    kind = child.match.group(2)
    # The screen's body follows its tag; it has stopped printing once it waits.
    try:
        child.expect(r"\n\S*> ?$|\[carina ", timeout=3)
    except pexpect.TIMEOUT:
        pass
    body = child.before or ""
    if kind == "menu" and "menu" not in seen[:-1]:
        child.sendline("1")
    elif kind == "choice":
        m = re.search(r"^\s*(\d+)\)[^\n]*" + re.escape(version), body, re.M)
        if not m:
            sys.exit(f"[recovery] no slot {version} in:\n{body}")
        child.sendline(m.group(1))
    elif kind == "confirm":
        child.sendline("y")
    elif kind in ("done", "busy"):
        if kind == "done":
            child.sendline("")
    else:
        sys.exit(f"[recovery] unexpected screen {kind} after {seen}:\n{body}")
