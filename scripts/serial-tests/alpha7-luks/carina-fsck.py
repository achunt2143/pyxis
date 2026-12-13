#!/usr/bin/env python3
"""alpha7-luks, Carina: boot Pyxis Recovery over a disk whose pyxis-data is LUKS2,
pick "Check my files", answer the passphrase prompt wrong and then right on the
serial mirror, and expect a finished check.

    carina-fsck.py DISK PASSPHRASE [TRANSCRIPT]     (DISK is raw; the ESP must
    hold only the recovery UKI, which run.sh's `carina` stage arranges)
"""
import importlib.util
import re
import shutil
import sys
import tempfile
from pathlib import Path

import pexpect

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location("serial_test", ROOT / "scripts/serial-test.py")
st = importlib.util.module_from_spec(spec)
sys.modules["serial_test"] = st
spec.loader.exec_module(st)

disk, passphrase = sys.argv[1], sys.argv[2]
log = open(sys.argv[3], "w") if len(sys.argv) > 3 else sys.stdout
code, vars_template = st.find_ovmf()
tmp = Path(tempfile.mkdtemp(prefix="carina-nv-", dir=ROOT / "target"))
nvram = tmp / "vars.fd"
shutil.copy(vars_template, nvram)
argv = [
    "-name", "pyxis-recovery-luks", "-machine", "q35", "-m", "2048", "-smp", "2",
    *st.kvm_args(),
    "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
    "-drive", f"if=pflash,format=raw,file={nvram}",
    "-drive", f"file={disk},if=none,id=root,format=raw,snapshot=on",
    "-device", "virtio-blk-pci,drive=root,bootindex=0",
    "-vga", "none",
    "-device", f"virtio-vga-gl,xres={st.SCREEN_W},yres={st.SCREEN_H},edid=on,max_outputs=1",
    "-display", "egl-headless,gl=on",
    "-device", "virtio-keyboard-pci",
    "-serial", "stdio", "-monitor", "none", "-no-reboot",
]
child = pexpect.spawn("qemu-system-x86_64", argv, encoding="utf-8", codec_errors="replace",
                      timeout=240, logfile=log, dimensions=(50, 200))
fail = []

def expect_screen(kind):
    child.expect(rf"\[carina screen={kind}[^\]]*\]")
    child.expect(r"(Type a number and press Enter: |\(or [^)]*\): |Press Enter[^:]*: )")

try:
    expect_screen("menu")
    child.sendline("3")                       # Check my files
    expect_screen("secret")
    print("\n[carina-test] asked for the passphrase", file=sys.stderr)
    child.sendline("not-the-passphrase")
    child.expect("did not unlock")          # the error line comes before the prompt
    expect_screen_prompt = child.expect(r"\(or [^)]*\): ")
    print("[carina-test] refused a wrong one, asked again", file=sys.stderr)
    child.sendline(passphrase)
    child.expect(r"\[carina result=(ok|failed)\]")
    result = child.match.group(1)
    print(f"[carina-test] fsck result={result}", file=sys.stderr)
    if result != "ok":
        fail.append("fsck did not finish ok")
    child.sendline("")
    expect_screen("menu")
finally:
    child.terminate(force=True)
    shutil.rmtree(tmp, ignore_errors=True)
sys.exit(1 if fail else 0)
