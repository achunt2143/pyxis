#!/usr/bin/env python3
"""Drive a booted Pyxis guest over the serial console and capture results.

Serial is the command channel for this project: `/etc/inittab` gives `ttyS0`
a root shell with no login. This harness boots the image, waits for that
shell, runs a list of commands, and prints each one's output. That makes an
on-device check a script that can be re-run, not a manual session that has
to be retyped.

It can also look at the screen. QMP `screendump` cannot: it reports "no
surface" on the virgl GL scanout Evo needs. What works is `grim` inside the
guest. It asks Evo for a copy of the output over wlr-screencopy, so the
picture is what Evo composited, and the PNG comes back out through a
transfer disk (below). A `#!shot <name>` line in a suite saves one to
target/serial-shots/<name>.png. Open that file and look at it: a capture
that succeeds says nothing about whether the screen is right.

It encodes the gotchas that each cost real time to find:

  * Boot-script output never reaches serial. The kernel cmdline ends
    `console=ttyS0,115200 console=tty0`, and the LAST `console=` owns
    /dev/console — so pyxis-boot, rcS and the initramfs all log to tty0.
    Silence on serial is not evidence that nothing ran; read /var/log/*.log.
  * The shell echoes each command before running it, so a plain marker matches
    its own echo and every result lands one section late. Markers are sent
    split (`echo PYX''BEGIN`) so the echoed line cannot match.
  * `echo-cli` needs XDG_RUNTIME_DIR=/run/user/<session uid> (else it looks in /tmp and
    reports "Failed to connect" while the daemon is fine; the harness exports
    it, 1000 on the dev image) and the FULL
    destination name (`org.pyxis.nova`, not `nova`, which returns the very
    misleading "Service not registered").

By default the guest runs on a qcow2 overlay, so the pristine image is never
mutated and every run starts from the same state. Pass --no-overlay to write
through to the real image.

Suites may assert. A `#!must <text>` or `#!must-not <text>` line applies to
the next command and fails the run (non-zero exit) if unmet — otherwise a
suite only prints, and a run where every step errored still exits 0.

Matching is a plain SUBSTRING test, not a regex: `#!must-not ^[0-4]$` looks
for those literal characters, never matches, and so passes vacuously. To
assert a numeric condition, make the command say it in words —
`test $(...) -gt 10 && echo MANY || echo TOO-FEW` with `#!must MANY`.

Any sentinel length works. Until 2026-09-25, one of 8 or more characters
was eaten: command echo is stripped from the head of the output, and a
sentinel is by definition a substring of its own command (`LATE-COUNT-3`,
`MEASURED` and `USERNS-OK` each cost a run). The stripper now reassembles
the echo and stops at its end; see _clean.

It can also move the mouse. A virtio tablet takes absolute pointer events
over QMP (`input-send-event`), so `#!pointer click X Y`,
`#!pointer move X Y` and `#!pointer drag X1 Y1 X2 Y2` in a suite act at
those output pixels, on the 1280x800 screen. A coordinate may be `$NAME`,
which is read from the guest shell, so a suite can aim at a window it has
just measured. Pointer bugs like #7's
press/release double-dispatch no longer need a human at `make run`.

`#!touch tap X Y` and `#!touch drag X1 Y1 X2 Y2` do the same with one finger,
and `#!pen tap ...` / `#!pen drag ...` with a pen (QEMU's Wacom tablet).
Only a suite that uses them boots with a touchscreen.

And type: the virtio keyboard takes key events the same way. `#!type TEXT`
types the rest of the line one key at a time (letters, digits, space and a
little punctuation), and `#!key QCODE...` presses one chord of QEMU qcodes,
such as `#!key ret`, `#!key esc` or `#!key ctrl a`. `#!keydown QCODE...`
and `#!keyup QCODE...` press and release keys separately, to hold a modifier
across steps (`#!keydown alt`, `#!key tab`, `#!keyup alt` is Alt+Tab with
Alt held in between, which opens the switcher). Keys go wherever Evo
has put keyboard focus, so click into a field first.

It can hear, too. The guest's sound card (an ICH9 HDA, as in emulate.sh)
plays into a WAV file on the host. `#!listen <name>` measures whatever the
guest played since the previous listen, saves it as
target/serial-shots/<name>.wav, and reports its peak and RMS level. The
report says `silent` when nothing got through, so `#!must-not silent`
asserts that something did.

Files move through two virtio disks rather than the console. They are
faster, and nothing the tty or a stray kernel message does can corrupt them:

  * `--push LOCAL:REMOTE` files (a directory is its files, under REMOTE, so a
    built Bloom goes in with
    `--push ../pyxis-experience/dist:/usr/share/pyxis/apps/bloom/webroot`)
    are packed into a tar on a read-only disk
    (serial `pyxisin`). pyxis-boot extracts it over the rootfs before it
    starts a single daemon, so a pushed binary (`target/release/evo:/usr/bin/evo`)
    is what the whole boot runs. There is no sudo rootfs rebuild per
    iteration. An image built before that hook existed gets the files after
    boot instead, with a warning, and daemons already running keep their old
    binaries.
  * Pulls (the screenshots) go the other way on a writable disk (serial
    `pyxisout`). The guest writes a tar to the raw device and syncs, and the
    host reads it back. Both directions are sha256-checked.

Install and update tests (alpha 7) need hardware the root image alone does
not give them:

  * `--cdrom ISO` attaches a CD-ROM. With no explicit `--image` the root
    image is then NOT attached, so the guest boots the ISO (`--image none`
    drops it without a cdrom, to boot an installed `--disk`). Give `--image`
    as well to keep it: the image boots first and the ISO second, unless
    `--boot cdrom` says otherwise. A guest booted from the ISO is not
    checked for the Pyxis root (an installer has none to find).
  * `--usb IMG` attaches IMG as a read-only USB mass-storage disk (xHCI), the
    other way an install medium boots; the same rules as `--cdrom` apply (no
    root image unless `--image`, boots first with `--boot cdrom`).
  * `--disk blank:SIZE[:NAME]` (e.g. `blank:24G`) is a fresh qcow2 under
    target/serial-disks/ (never /tmp, which is RAM), attached as a virtio
    disk. `--disk PATH` attaches an existing image, written through (it is
    the thing under test: an installed disk, booted a second time). Repeat
    the flag for more disks. The serials are `pyxdisk0`, `pyxdisk1`, ...
    in order, so the guest sees `/dev/disk/by-id/virtio-pyxdisk0` and the
    shell has `$PYXDISK0`, `$PYXDISK1`, ... set to those paths. A blank disk
    is deleted when the run ends, unless `--keep-disk`: it is then named
    target/serial-disks/blank-<time>.qcow2 (or `NAME.qcow2`), printed at
    the end, and handed back with `--disk PATH` in the next run.
    The two transfer disks (`pyxisin`, `pyxisout`) are virtio disks too, and
    a CD-ROM is `/dev/sr0`: a program that picks "the" disk must go by serial.
  * `--nvram PATH` keeps the UEFI variables between runs (made from the
    firmware's template if PATH is absent). An installer adds an EFI boot
    entry; without this the next run starts with none.
  * `--update-server DIR` serves DIR over HTTP (ranges supported) on a free
    host port, for the length of the run. The guest reaches it at
    `http://10.0.2.2:<port>`, which the shell has as `$UPDATE_URL`, so a suite
    line is `curl -fsS $UPDATE_URL/SHA256SUMS`. The server logs what the
    guest fetched and says so at the end.
  * Boot order is explicit (`bootindex`) for every one of these, so the
    firmware's own order never decides what boots.
  * `--boot-answer 'REGEX=TEXT'` (repeatable, in order) answers a question
    the guest asks on serial BEFORE its shell exists: the harness waits for
    REGEX, then types TEXT and Enter. An encrypted data partition asks for its
    passphrase in the initrd, and without this the harness's shell probes
    would be typed into the prompt as wrong passphrases. `--boot-watch REGEX`
    then ends the run as soon as REGEX appears (exit 0; 1 if it never does),
    for a boot that is meant not to reach a shell (three wrong passphrases).
    The prompts reach ttyS0 through an ask-password agent the initrd starts for
    each `console=` (mkosi/mkosi.images/initrd, initrd-luks).

Usage:
    scripts/serial-test.py --script scripts/serial-tests/alpha4-ipk-e2e.txt
    scripts/serial-test.py -c 'uname -a' -c 'opkg list-installed | head'
    scripts/serial-test.py --push local.ipk:/tmp/local.ipk -c 'ls -l /tmp'
    scripts/serial-test.py --push target/release/evo:/usr/bin/evo --screenshot desk.png
    scripts/serial-test.py --cdrom pyxis.iso --disk blank:24G --keep-disk --nvram nv.fd --script install.txt
    scripts/serial-test.py --image none --disk target/serial-disks/blank-….qcow2 --nvram nv.fd --script booted.txt
"""

from __future__ import annotations

import argparse
import fcntl
import hashlib
import http.server
import io
import json
import os
import shlex
import shutil
import struct
import subprocess
import sys
import re
import tarfile
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path

try:
    import pexpect
except ImportError:
    sys.exit("pexpect is required: pip install pexpect")

PROJECT_ROOT = Path(__file__).resolve().parent.parent
def _default_image() -> Path:
    env_img = os.environ.get("PYXIS_IMAGE")
    if env_img:
        return Path(env_img)
    mkosi_raw = PROJECT_ROOT / "target/mkosi/pyxis.raw"
    if mkosi_raw.exists():
        return mkosi_raw
    raws = sorted((PROJECT_ROOT / "target/mkosi").glob("pyxis*.raw"), key=lambda p: p.stat().st_mtime, reverse=True)
    if raws:
        return raws[0]
    return PROJECT_ROOT / "target/build/images/pyxis.img"

IMAGE = _default_image()
SHOT_DIR = PROJECT_ROOT / "target/serial-shots"
# Blank disks (`--disk blank:SIZE`) live here: on real disk, never in /tmp.
DISK_DIR = PROJECT_ROOT / "target/serial-disks"
# Blank disks the run did not keep are named tmp-*; one left by a run that was
# killed is swept after this long.
STALE_DISK_SECONDS = 24 * 3600
# virtio-blk serial of the Nth `--disk`; virtio serials hold 20 characters.
DISK_SERIAL = "pyxdisk{}"
# The host as slirp's guest sees it.
HOST_FROM_GUEST = "10.0.2.2"

# virtio-blk serials of the two transfer disks, which the guest finds under
# /sys/block/vd*/serial. pyxis-boot applies XFER_IN before starting any
# daemon (see create-rootfs.sh), and XFER_OUT is scratch for pulls.
XFER_IN_SERIAL = "pyxisin"
XFER_OUT_SERIAL = "pyxisout"
XFER_OUT_BYTES = 256 * 1024 * 1024  # sparse, so free until written

# The guest's one output (the virtio-vga-gl xres/yres below), which is also
# the space `#!pointer` coordinates are in.
SCREEN_W, SCREEN_H = 1280, 800
# The virtio tablet's absolute axis range (QEMU's INPUT_EVENT_ABS_MAX).
ABS_RANGE = 0x8000
# The QEMU qcodes `#!type` uses for characters other than a-z and 0-9, as
# (qcode, shifted) on a US layout.
TYPE_QCODES = {
    " ": ("spc", False), "-": ("minus", False), "_": ("minus", True),
    ".": ("dot", False), ",": ("comma", False), "/": ("slash", False),
    ":": ("semicolon", True), "'": ("apostrophe", False), '"': ("apostrophe", True),
}

# What QEMU's wav audiodev records: fixed here, so #!listen knows how to
# read it without trusting a header QEMU only finalises when it exits.
AUDIO_RATE, AUDIO_CHANNELS, AUDIO_WAV_HEADER = 44100, 2, 44
# Quieter than this, in dBFS, and a clip counts as silence.
SILENCE_DBFS = -60.0

# Markers are split at the call site so the shell's own echo of the command
# cannot match them. See the module docstring.
BEGIN = "PYXBEGIN"
END = "PYXEND"

# CSI/OSC sequences, including readline's bracketed-paste toggles.
ANSI_RE = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07")
PROMPT_RE = re.compile(r"^[\w.-]+@\(?[\w.()-]*\)?:[^#$]*[#$]\s?")
# A prompt followed by the echo of a split marker (`echo PYX''END`), found
# anywhere in a line. See _clean for why it can sit mid-line.
# Anchored on `root@`, the serial shell's user: a generic `[\w.-]+@` also
# swallowed the tail of output it followed ("abcroot@..." lost the "abc").
MARKER_ECHO_RE = re.compile(r"root@\(?[\w.()-]*\)?:[^#$]*[#$]\s?echo \w+''\w+")

# Run once, before the first command, in the guest's shell. The runtime dir
# is echo-cli's socket path, and PATH covers the Pyxis binaries, which are not
# on BusyBox's default PATH. `pyxdev <serial>` names a transfer disk's device
# node.
GUEST_ENV = (
    # 1000 columns, so readline never wraps a command's echo. At the serial
    # default of 80 it wrapped with a `\r` and redrew the character at the
    # wrap, and the echo then no longer spelled the command (see _clean).
    "stty cols 1000 rows 50; "
    # The session user's runtime dir: geckouser's (1000) on the dev image, the
    # installer's account on an installed disk (/var/lib/pyxis/session-user).
    "export XDG_RUNTIME_DIR=/run/user/$(id -u \"$(cat /var/lib/pyxis/session-user 2>/dev/null || echo geckouser)\" 2>/dev/null || echo 1000) "
    "PATH=$PATH:/usr/bin:/usr/sbin:/usr/local/bin; "
    "pyxdev() { for b in /sys/block/vd*; do "
    '[ "$(cat $b/serial 2>/dev/null)" = "$1" ] && echo /dev/${b##*/}; done; }'
)


def sha256_of(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_overlay_tar(dest: Path, pushes: list[tuple[Path, str]]) -> None:
    """Pack the --push files into a tar laid out from /, owned by root.

    Built by hand rather than with TarInfo-from-lstat, so that a symlinked
    source contributes its target's bytes and a hardlinked one (cargo
    hardlinks target/release binaries) is never recorded as a link.
    """
    with tarfile.open(dest, "w", format=tarfile.GNU_FORMAT) as tar:
        for local, remote in pushes:
            st = local.stat()
            info = tarfile.TarInfo(remote.lstrip("/"))
            info.size = st.st_size
            info.mode = st.st_mode & 0o7777
            info.mtime = int(st.st_mtime)
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            with local.open("rb") as fh:
                tar.addfile(info, fh)


def describe_png(data: bytes) -> str:
    """Size, and with Pillow, how varied the picture is.

    One colour across the whole frame is how a capture that silently copied
    nothing looks, so that case says `uniform`, which a suite can assert
    against with `#!must-not uniform`. (The stub this project shipped until
    2026-09-25 filled every frame with zeros.) Anything more than that needs
    looking at.
    """
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        return "not a PNG"
    width, height = struct.unpack(">II", data[16:24])
    try:
        from PIL import Image
    except ImportError:
        return f"{width}x{height} (install Pillow for colour stats)"
    img = Image.open(io.BytesIO(data)).convert("RGB")
    colors = img.getcolors(maxcolors=width * height)
    count, (r, g, b) = max(colors)
    report = (f"{width}x{height}, {len(colors)} colours, "
              f"#{r:02x}{g:02x}{b:02x} covers {count / (width * height):.0%}")
    return report + (" — uniform" if len(colors) == 1 else "")


def image_cmdline(image: Path) -> str:
    """The kernel command line the image boots with, for `--kernel`.

    `--kernel` boots a kernel directly (QEMU -kernel), so it skips GRUB and
    the command line GRUB would have passed. The root= in that command line
    must name THIS image's root filesystem. That UUID changes with every
    package.sh run, so it is read from the partition itself. The GRUB config
    that boots is on the vfat ESP, which debugfs cannot read, and the copy
    in the root fs's /boot/grub is a stale leftover. Trusting it booted into
    the initramfs's "could not resolve root device" rescue shell (found
    2026-09-25).
    """
    import json as _json
    table = _json.loads(subprocess.run(["sfdisk", "--json", str(image)], capture_output=True,
                                       text=True, check=True).stdout)["partitiontable"]
    sector = table.get("sectorsize", 512)
    for part in table["partitions"]:
        probe = subprocess.run(
            ["blkid", "--probe", "--offset", str(part["start"] * sector), "-o", "export", str(image)],
            capture_output=True, text=True).stdout
        tags = dict(line.split("=", 1) for line in probe.splitlines() if "=" in line)
        if tags.get("TYPE") == "ext4" and tags.get("UUID"):
            return f"root=UUID={tags['UUID']} rw console=ttyS0,115200 console=tty0 loglevel=7 splash plymouth.ignore-serial-consoles plymouth.use-simpledrm"
    sys.exit(f"--kernel: no ext4 root partition found in {image}")


def find_ovmf() -> tuple[str, str]:
    for base in ("/usr/share/OVMF", "/usr/share/ovmf"):
        for variant in ("_4M", ""):
            code = f"{base}/OVMF_CODE{variant}.fd"
            varsf = f"{base}/OVMF_VARS{variant}.fd"
            if os.path.isfile(code) and os.path.isfile(varsf):
                return code, varsf
    sys.exit("OVMF firmware not found (apt install ovmf)")


# PYXIS_ARCH=arm64: an ARM image in an emulated ARM machine. Every instruction is
# translated, so allow several times the usual --boot-timeout and --timeout.
# PYXIS_CMDLINE adds words to its kernel command line.
# Drawing still goes through this computer's graphics card, unless
# PYXIS_DISPLAY=firmware: then the only screen is the one the firmware sets up and
# every pixel is drawn in software, as on a machine whose driver isn't there.
# PYXIS_ROOT_BUS=usb puts the root image on a USB stick, usb4k on one with 4096-byte
# sectors. PYXIS_QEMU_ARGS adds devices.
ARM = os.environ.get("PYXIS_ARCH") == "arm64"


def arm_tools() -> tuple[str, list[str], str, str]:
    """The ARM emulator, its data folder, and the firmware with its variables.

    Installed (qemu-system-arm, qemu-efi-aarch64), or Debian's packages of them
    unpacked into target/w737/tools/root.
    """
    for root in (Path("/"), PROJECT_ROOT / "target/w737/tools/root"):
        qemu, fw = root / "usr/bin/qemu-system-aarch64", root / "usr/share/AAVMF"
        code = next((fw / n for n in ("AAVMF_CODE.no-secboot.fd", "AAVMF_CODE.fd") if (fw / n).is_file()), None)
        if qemu.is_file() and code:
            return str(qemu), [] if root == Path("/") else ["-L", str(root / "usr/share/qemu")], str(code), str(fw / "AAVMF_VARS.fd")
    sys.exit("no ARM emulator (apt install qemu-system-arm qemu-efi-aarch64)")


def kvm_args() -> list[str]:
    if os.access("/dev/kvm", os.R_OK):
        return ["-enable-kvm", "-cpu", "host"]
    print("[warn] /dev/kvm unreadable — software emulation, expect a slow boot")
    return []


@dataclass
class Disk:
    """One `--disk`: an image the guest sees as a virtio disk."""
    path: Path
    fmt: str
    serial: str
    blank: bool = False   # made by this run
    keep: bool = True     # survives the run


def parse_disk(spec: str, index: int, keep: bool) -> Disk:
    """`blank:SIZE[:NAME]` makes a fresh qcow2; anything else is an image path."""
    serial = DISK_SERIAL.format(index)
    if spec.startswith("blank:"):
        size, _, name = spec[len("blank:"):].partition(":")
        if not re.fullmatch(r"\d+(\.\d+)?[KMGT]?", size):
            sys.exit(f"--disk blank:SIZE wants a size like 24G, got {spec!r}")
        DISK_DIR.mkdir(parents=True, exist_ok=True)
        if name:
            if not re.fullmatch(r"[\w.-]+", name):
                sys.exit(f"--disk blank:SIZE:NAME wants a plain name, got {name!r}")
            path, keep = DISK_DIR / f"{name}.qcow2", True
        elif keep:
            path = DISK_DIR / f"blank-{time.strftime('%Y%m%d-%H%M%S')}-{index}.qcow2"
        else:
            path = DISK_DIR / f"tmp-{int(time.time())}-{os.getpid()}-{index}.qcow2"
        path.unlink(missing_ok=True)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", str(path), size], check=True)
        return Disk(path, "qcow2", serial, blank=True, keep=keep)
    path = Path(spec)
    if not path.is_file():
        sys.exit(f"--disk: no such image {path} (use blank:SIZE for a new one)")
    info = subprocess.run(["qemu-img", "info", "--output=json", str(path)],
                          capture_output=True, text=True)
    if info.returncode != 0:
        sys.exit(f"--disk: qemu-img cannot read {path}: {info.stderr.strip()}")
    return Disk(path.resolve(), json.loads(info.stdout)["format"], serial)


def sweep_stale_disks() -> None:
    """Remove unkept blank disks that a killed run left behind."""
    for old in DISK_DIR.glob("tmp-*.qcow2"):
        try:
            if time.time() - old.stat().st_mtime > STALE_DISK_SECONDS:
                old.unlink()
        except OSError:
            pass


class UpdateServer:
    """`--update-server DIR`: DIR over HTTP on a free loopback port.

    Loopback only: slirp forwards the guest's 10.0.2.2 to the host's
    127.0.0.1, so nothing on the LAN can see it. Byte ranges are served
    (http.server has none, and curl resumes with them). Every request is
    recorded as (path, status), for a suite or the end-of-run report.
    """

    def __init__(self, root: Path) -> None:
        self.requests: list[tuple[str, int]] = []
        requests = self.requests

        class Handler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *a, **kw):
                super().__init__(*a, directory=str(root), **kw)

            def log_message(self, fmt, *a):  # quiet: the run prints a summary
                pass

            def send_head(self):
                path = Path(self.translate_path(self.path))
                if not path.is_file():
                    requests.append((self.path, 404))
                    return super().send_head() if path.is_dir() else self._missing()
                size = path.stat().st_size
                start, end, status = 0, size - 1, 200
                match = re.fullmatch(r"bytes=(\d*)-(\d*)", self.headers.get("Range", ""))
                if match and (match[1] or match[2]):
                    if match[1]:
                        start = int(match[1])
                        end = min(int(match[2]), size - 1) if match[2] else size - 1
                    else:  # the last N bytes
                        start = max(size - int(match[2]), 0)
                    if start >= size or start > end:
                        requests.append((self.path, 416))
                        self.send_response(416)
                        self.send_header("Content-Range", f"bytes */{size}")
                        self.send_header("Content-Length", "0")
                        self.end_headers()
                        return None
                    status = 206
                requests.append((self.path, status))
                self.send_response(status)
                self.send_header("Content-Type", self.guess_type(str(path)))
                self.send_header("Accept-Ranges", "bytes")
                self.send_header("Content-Length", str(end - start + 1))
                if status == 206:
                    self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
                self.end_headers()
                fh = path.open("rb")
                fh.seek(start)
                return _Limited(fh, end - start + 1)

            def _missing(self):
                self.send_error(404, "File not found")
                return None

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        self.url = f"http://{HOST_FROM_GUEST}:{self.port}"
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def stop(self) -> None:
        self.httpd.shutdown()
        self.httpd.server_close()


class _Limited(io.RawIOBase):
    """The first `n` bytes of a file object, for SimpleHTTPRequestHandler to copy."""

    def __init__(self, fh, n: int) -> None:
        self.fh, self.left = fh, n

    def read(self, size: int = -1) -> bytes:
        size = self.left if size < 0 else min(size, self.left)
        data = self.fh.read(size)
        self.left -= len(data)
        return data

    def readable(self) -> bool:
        return True

    def close(self) -> None:
        self.fh.close()
        super().close()


class Guest:
    def __init__(self, image: Path | None, overlay: bool, memory: int, logfile,
                 pushes: list[tuple[Path, str]], kernel: Path | None = None,
                 initrd: Path | None = None, append: str = "",
                 cdrom: Path | None = None, disks: list[Disk] | None = None,
                 nvram_path: Path | None = None, boot_cdrom_first: bool = False,
                 usb: Path | None = None, touch: bool = False, pen: bool = False) -> None:
        # Next to the image, NOT tempfile.mkdtemp(). /tmp is a 16 GB tmpfs on
        # this machine — i.e. RAM — so putting a qcow2 overlay there means the
        # guest's writes are backed by the host's memory, competing with the
        # 4 GB the guest itself wants. Learned the hard way: image copies and
        # overlays left in /tmp reached 13 GB of a 16 GB tmpfs and took the
        # host down to 3 GB free, at which point subprocesses started failing
        # outright. The image directory is on real disk and already holds
        # multi-GB artefacts.
        # With no root image (an ISO or an installed disk boots instead) the
        # scratch goes beside the blank disks, in target/.
        if image is not None:
            image = image.resolve()
        scratch = (image.parent if image else PROJECT_ROOT / "target") / ".serial-test"
        scratch.mkdir(parents=True, exist_ok=True)
        self.tmp = Path(tempfile.mkdtemp(prefix="run-", dir=scratch))
        self.logfile = logfile

        disks = disks or []
        drive = None
        if image is None:
            pass
        elif overlay:
            self.disk = self.tmp / "overlay.qcow2"
            subprocess.run(
                ["qemu-img", "create", "-f", "qcow2", "-F", "raw",
                 "-b", str(image), str(self.disk)],
                check=True, stdout=subprocess.DEVNULL,
            )
            drive = f"file={self.disk},format=qcow2,media=disk,if=none,id=root"
            # A slow disk (a tired laptop's, a USB stick's), in operations a
            # second: PYXIS_DISK_IOPS for all, or (not with it)
            # PYXIS_DISK_READ_IOPS and PYXIS_DISK_WRITE_IOPS. Bugs in the order the shell starts in show up here.
            for name, kind in (("PYXIS_DISK_IOPS", "total"), ("PYXIS_DISK_READ_IOPS", "read"), ("PYXIS_DISK_WRITE_IOPS", "write")):
                if os.environ.get(name):
                    drive += f",throttling.iops-{kind}={int(os.environ[name])}"
            # PYXIS_DISK_CACHE=unsafe: flushes return at once, so what is left
            # is the boot itself and not this computer's disk.
            if os.environ.get("PYXIS_DISK_CACHE"):
                drive += f",cache={os.environ['PYXIS_DISK_CACHE']}"
        else:
            drive = f"file={image},format=raw,media=disk,if=none,id=root"

        # Every boot device gets an explicit bootindex, in this order: the root
        # image, the CD-ROM, then the --disk images (the CD-ROM first when
        # asked, or when there is no root image, which is the same order).
        # The firmware's own order never decides.
        media = (["cdrom"] if cdrom else []) + (["usb"] if usb else [])
        order = (media if boot_cdrom_first else []) \
            + (["root"] if image else []) + ([] if boot_cdrom_first else media) \
            + [d.serial for d in disks]
        bootindex = {name: i for i, name in enumerate(order)}
        self.boots_cdrom = order[0] in ("cdrom", "usb")
        extra: list[str] = []
        if usb:
            # The same ISO (or any raw disk image) as a USB mass-storage disk,
            # read-only: what a stick looks like to the firmware and kernel.
            extra += ["-device", "qemu-xhci,id=xhci",
                      "-drive", f"file={usb},format=raw,if=none,id=usb0,readonly=on",
                      "-device", f"usb-storage,bus=xhci.0,drive=usb0,bootindex={bootindex['usb']}"]
        if cdrom:
            extra += ["-drive", f"file={cdrom},media=cdrom,if=none,id=cd0,format=raw,readonly=on",
                      "-device", f"ide-cd,drive=cd0,bootindex={bootindex['cdrom']}"]
        for n, d in enumerate(disks):
            extra += ["-drive", f"file={d.path},format={d.fmt},if=none,id=extra{n}",
                      "-device", f"virtio-blk-pci,drive=extra{n},serial={d.serial},"
                                 f"bootindex={bootindex[d.serial]}"]
        self.extra_disks = disks

        self.pushes = pushes
        self.xfer_out = self.tmp / "xfer-out.img"
        with self.xfer_out.open("wb") as fh:
            fh.truncate(XFER_OUT_BYTES)
        xfer = ["-drive", f"file={self.xfer_out},if=none,id=xout,format=raw",
                "-device", f"virtio-blk-pci,drive=xout,serial={XFER_OUT_SERIAL}"]
        if pushes:
            xfer_in = self.tmp / "xfer-in.img"
            write_overlay_tar(xfer_in, pushes)
            xfer += ["-drive", f"file={xfer_in},if=none,id=xin,format=raw,readonly=on",
                     "-device", f"virtio-blk-pci,drive=xin,serial={XFER_IN_SERIAL}"]

        # The sound card, recorded to a file (see #!listen).
        self.audio = self.tmp / "audio.wav"
        self.audio_mark = AUDIO_WAV_HEADER
        sound = ["-audiodev", f"wav,id=snd0,path={self.audio},out.frequency={AUDIO_RATE},"
                              f"out.channels={AUDIO_CHANNELS},out.format=s16",
                 "-device", "ich9-intel-hda",
                 "-device", "hda-output,audiodev=snd0"]

        # A Unix socket path is capped at 108 bytes, which a worktree's
        # target/.serial-test/run-XXXX/ can exceed, so the socket (and only
        # it: a few bytes, not the multi-GB scratch) lives in a short dir.
        self.qmp_dir = Path(tempfile.mkdtemp(prefix="pyxis-qmp-",
                                             dir=os.environ.get("XDG_RUNTIME_DIR") or None))
        self.qmp_path = self.qmp_dir / "qmp.sock"
        if ARM:
            qemu, qemu_data, code, vars_template = arm_tools()
            machine = [qemu, *qemu_data, "-name", "pyxis-serial-test", "-machine", "virt",
                       "-cpu", "cortex-a76", "-accel", "tcg,thread=multi", "-m", str(memory), "-smp", "6",
                       # Translated, a healthy start outlasts the limits meant for a real machine, and the
                       # health check would restart it. The boot stub adds this to the image's command line.
                       "-smbios", "type=11,value=io.systemd.stub.kernel-cmdline-extra="
                                  "systemd.setenv=PYXIS_HEALTH_NO_REBOOT=1 systemd.default_timeout_start_sec=900 "
                                  "systemd.default_device_timeout_sec=900 " + os.environ.get("PYXIS_CMDLINE", "")]
            gpu = "virtio-gpu-gl-pci"
        else:
            code, vars_template = find_ovmf()
            machine = ["qemu-system-x86_64", "-name", "pyxis-serial-test", "-machine", "q35",
                       "-m", str(memory), "-smp", "4", *kvm_args()]
            gpu = "virtio-vga-gl"
        root_bus = os.environ.get("PYXIS_ROOT_BUS", "virtio")
        if nvram_path:
            # Kept between runs: an installer's EFI boot entry lives here.
            nvram = nvram_path
            if not nvram.exists():
                nvram.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(vars_template, nvram)
        else:
            nvram = self.tmp / "OVMF_VARS.fd"
            shutil.copy(vars_template, nvram)

        self.argv = [
            *machine,
            "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive", f"if=pflash,format=raw,file={nvram}",
            *(["-device", "qemu-xhci,id=rootxhci"] if image and root_bus.startswith("usb") else []),
            # bootindex: the firmware boots the root disk, never a transfer
            # disk or the NIC, whatever PCI slots the devices land in. See
            # emulate.sh, where a moved slot left the VM at a PXE prompt.
            *(["-drive", drive,
               "-device", ("usb-storage,bus=rootxhci.0," if root_bus.startswith("usb") else "virtio-blk-pci,")
                          + ("logical_block_size=4096,physical_block_size=4096," if root_bus.endswith("4k") else "")
                          + f"drive=root,bootindex={bootindex['root']}"] if image else []),
            *xfer,
            *extra,
            # egl-headless + virtio-vga-gl: Evo will not start without a GL
            # backend, and a guest whose compositor died answers every Echo
            # call with a timeout that looks like an IPC bug.
            "-vga", "none",
            *(["-device", "ramfb", "-display", "none"] if os.environ.get("PYXIS_DISPLAY") == "firmware" else
              ["-device", f"{gpu},xres={SCREEN_W},yres={SCREEN_H},edid=on,max_outputs=1",
               "-display", "egl-headless,gl=on"]),
            "-device", "virtio-keyboard-pci",
            # Absolute pointer for `#!pointer` (see Guest.pointer). Evo sees
            # it through libinput like any mouse; nothing moves until a suite
            # sends an event.
            "-device", "virtio-tablet-pci",
            *(["-device", "virtio-multitouch-pci"] if touch else []),
            *(["-device", "qemu-xhci,id=penxhci", "-device", "usb-wacom-tablet,bus=penxhci.0"] if pen else []),
            # PYXIS_SSH_PORT: this computer's port that leads to the guest's SSH.
            "-netdev", "user,id=net0" + (f",hostfwd=tcp:127.0.0.1:{os.environ['PYXIS_SSH_PORT']}-:22"
                                         if os.environ.get("PYXIS_SSH_PORT") else ""),
            "-device", "e1000,netdev=net0",
            # Everything the guest sends and receives, for whoever asks what a
            # boot talks to: PYXIS_NET_DUMP=file.pcap.
            *(["-object", f"filter-dump,id=netdump,netdev=net0,file={os.environ['PYXIS_NET_DUMP']}"]
              if os.environ.get("PYXIS_NET_DUMP") else []),
            *sound,
            *shlex.split(os.environ.get("PYXIS_QEMU_ARGS", "")),
            "-serial", "stdio",
            "-monitor", "none",
            "-qmp", f"unix:{self.qmp_path},server=on,wait=off",
            "-no-reboot",
            # PYXIS_RTC=1970-01-01T00:20:00: a machine whose clock forgets the time.
            "-rtc", f"base={os.environ.get('PYXIS_RTC', 'utc')},driftfix=slew",
        ]
        if kernel:
            if image is None:
                sys.exit("--kernel needs a root image (the command line names its root)")
            # Boot this kernel instead of the image's, with the image's own
            # command line. A kernel change can then be tested without a
            # rootfs rebuild. The image's modules still come from the image,
            # so this suits a kernel whose drivers are built in (=y).
            self.argv += ["-kernel", str(kernel), "-append", f"{image_cmdline(image)} {append}".strip()]
            if initrd:
                self.argv += ["-initrd", str(initrd)]
        self.child: pexpect.spawn | None = None
        # Questions the guest asks before its shell exists (--boot-answer),
        # and a line that ends the run early (--boot-watch).
        self.boot_answers: list[tuple[str, str]] = []
        # Seconds to say nothing on the serial line after power-on: a passphrase
        # prompt there takes the shell probe below for an answer.
        self.boot_quiet = 0.0
        self.boot_watch: str | None = None
        self.boot_watched = False

    def boot(self, timeout: int) -> None:
        print(f"[boot] {' '.join(self.argv[:6])} …")
        self.child = pexpect.spawn(
            self.argv[0], self.argv[1:], encoding="utf-8",
            codec_errors="replace", timeout=timeout, logfile=self.logfile,
            dimensions=(50, 200),
        )
        for pattern, text in self.boot_answers:
            try:
                self.child.expect(pattern, timeout=timeout)
            except pexpect.TIMEOUT:
                sys.exit(f"[fail] the guest never asked {pattern!r} within {timeout}s")
            except pexpect.EOF:
                sys.exit(f"[fail] QEMU exited before the guest asked {pattern!r}")
            print(f"[boot] saw {pattern!r}, answering")
            # The answer may be a passphrase: the host's pty must not echo it
            # into the transcript (the guest's prompt does not either).
            try:
                self.child.setecho(False)
            except OSError:
                pass
            self.child.sendline(text)
        if self.boot_watch:
            try:
                self.child.expect(self.boot_watch, timeout=timeout)
            except pexpect.TIMEOUT:
                sys.exit(f"[fail] {self.boot_watch!r} never appeared within {timeout}s")
            except pexpect.EOF:
                sys.exit(f"[fail] QEMU exited without {self.boot_watch!r}")
            print(f"[boot] \033[32m✓ saw {self.boot_watch!r}\033[0m")
            self.boot_watched = True
            return
        if self.boot_quiet:
            self.child.expect([pexpect.TIMEOUT, pexpect.EOF], timeout=self.boot_quiet)
        # Nothing the boot scripts print reaches ttyS0 (see docstring), so
        # there is no banner to wait for. Poke the shell until it answers.
        deadline = time.time() + timeout
        probe = 0
        while time.time() < deadline:
            probe += 1
            self.child.sendline(f"echo SHELL''UP{probe}")
            try:
                self.child.expect(f"SHELLUP{probe}", timeout=10)
                print(f"[boot] serial shell responded after ~{probe * 10}s")
                return
            except pexpect.TIMEOUT:
                continue
            except pexpect.EOF:
                sys.exit("[fail] QEMU exited during boot — see the transcript above")
        sys.exit(f"[fail] no serial shell within {timeout}s")

    def run(self, command: str, timeout: int = 60) -> str:  # noqa: D401
        """Run one command, return everything it printed."""
        assert self.child is not None
        self.child.sendline(f"echo {BEGIN[:3]}''{BEGIN[3:]}")
        self.child.expect(BEGIN, timeout=timeout)
        self.child.sendline(command)
        self.child.sendline(f"echo {END[:3]}''{END[3:]}")
        try:
            self.child.expect(END, timeout=timeout)
        except pexpect.TIMEOUT:
            return f"<TIMEOUT after {timeout}s>\n{self.child.before}"
        except pexpect.EOF:  # the command turned it off or restarted it (-no-reboot)
            return self._clean(self.child.before or "", command) + "\n<GUEST ENDED>"
        return self._clean(self.child.before or "", command)

    @staticmethod
    def _clean(raw: str, command: str) -> str:
        """Strip the terminal noise a bash-on-serial session wraps output in.

        Readline emits bracketed-paste toggles (\\e[?2004h/l) around every
        line and echoes both the prompt and the command, none of which is the
        command's output.
        """
        text = ANSI_RE.sub("", raw)
        # The console echoes the command back, and WRAPS it at the terminal
        # width — so the echo arrives as several lines, none of which equals
        # the command. Comparing whole lines therefore leaves fragments in
        # the "output", which breaks any assertion whose text also appears
        # in the command itself (asserting `must-not unavailable` on a
        # `grep unavailable ...` line was the case that found this).
        # Matching on the whitespace-stripped command handles the wrap.
        flat_cmd = "".join(command.split())
        lines: list[str] = []
        # The echo is always at the HEAD of the stream, so only strip there.
        # Matching echo fragments anywhere ate real output: a command like
        # `... && echo SEES-IN-PROCESS-SERVICES` has its own result as a
        # substring of itself, so the result vanished and the assertion
        # failed on a command that had worked. Once a line is not part of
        # the echo, everything after it is output, verbatim.
        in_echo = True
        # Readline's echo (prompt + command), reassembled: once it spells the
        # whole command, the echo is over, and every later line is output, even
        # one that is a substring of the command. A sentinel like
        # `echo USERNS-OK` is exactly that, and the fragment rule below used to
        # eat any of 8+ characters. It starts at a PROMPT line only. The tty
        # also echoes the typed command before readline takes over, and that
        # raw copy must not count as the end of the echo.
        echoed: str | None = None
        for ln in text.splitlines():
            ln = ln.rstrip("\r").rstrip()
            if not ln:
                continue
            # The split-marker echo, e.g. "echo PYX''END" — these bracket
            # the command and can appear at either end. Output that ends
            # WITHOUT a newline (`... | tr -d '\n'`, `printf x`) runs straight
            # into the next prompt and that echo, all on one line: keep what
            # came before the prompt. Dropping the whole line is how such
            # output used to vanish and fail its assertion.
            if "''" in ln:
                marker = MARKER_ECHO_RE.search(ln)
                head = ln[:marker.start()].rstrip() if marker else ""
                if head and not PROMPT_RE.match(head):
                    lines.append(head)
                    in_echo = False
                continue
            if in_echo:
                # 'root@(none):/# uname -a' — prompt plus the echoed command.
                prompt = PROMPT_RE.match(ln)
                if prompt:
                    echoed = "".join(ln[prompt.end():].split())
                    in_echo = echoed != flat_cmd
                    continue
                flat = "".join(ln.split())
                # Before readline's echo, the tty's raw copy of what was typed.
                # Its first letter or so can be missing: it lands in the
                # middle of readline's `\e[?2004h`, and ANSI_RE takes the
                # letter as the escape's final byte ("uname -r" arrives as
                # "name -r", and the stray "h" joins the prompt as "hroot@").
                if echoed is None and flat and flat_cmd.endswith(flat):
                    continue
                # A wrapped continuation of the echo. Readline redraws the
                # character it wrapped at (`--user --\r-map-root-user`), so
                # allow the continuation to repeat the echo's last few.
                continuation = echoed is not None and next(
                    (flat[k:] for k in range(0, 4)
                     if flat and echoed.endswith(flat[:k]) and flat_cmd.startswith(echoed + flat[k:])),
                    None)
                if continuation:
                    echoed += continuation
                    in_echo = echoed != flat_cmd
                    continue
                # A whole echo, or a wrapped fragment of one. Length guard
                # so a short genuine result ("16") is not eaten.
                if flat and len(flat) >= 8 and flat in flat_cmd:
                    continue
                if ln.strip() == command.strip():
                    continue
                in_echo = False
            lines.append(ln)
        return "\n".join(lines).strip()

    def verify_pushes(self) -> list[str]:
        """Check the --push files landed, and return any failures.

        pyxis-boot normally applied them before any daemon started. An
        image built before that hook existed did not, so apply them now, and
        say what that costs.
        """
        if not self.pushes:
            return []
        applied = self.run("cat /run/pyxis-xfer-applied 2>/dev/null")
        if any(remote.lstrip("/") not in applied for _, remote in self.pushes):
            print("[push] \033[33mthis image has no boot-time overlay hook, so the "
                  "files go in now, after boot. A daemon that is already running "
                  "keeps its old binary. Rebuild the rootfs to fix that.\033[0m")
            # `tar=$?`, not a word like "extracted": a sentinel of 8+
            # characters is a substring of its own command, and the echo
            # stripper eats it (see the module docstring).
            print("[push] " + self.run(
                f'tar -xpf "$(pyxdev {XFER_IN_SERIAL})" -C / 2>&1; echo tar=$?'))
        failures = []
        for local, remote in self.pushes:
            want = sha256_of(local.read_bytes())
            got = self.run(f"sha256sum {shlex.quote(remote)} 2>/dev/null | cut -c1-64")
            if want in got:
                print(f"[push] {local} -> {remote} ok sha256={want[:16]}…")
            else:
                failures.append(f"{remote}: host={want} guest={got or 'missing'}")
        return failures

    def pull(self, remote: str) -> bytes:
        """Copy a guest file out through the transfer disk, sha256-checked.

        The guest writes a tar straight onto the raw device and syncs. The
        host can then read the disk image while QEMU is still running,
        because QEMU has already written the guest's writes through to the
        file. tarfile stops at the end-of-archive marker, so whatever a
        longer, earlier pull left behind it is never read.
        """
        member = remote.lstrip("/")
        out = self.run(
            f'D=$(pyxdev {XFER_OUT_SERIAL}); [ -b "$D" ] && '
            f"tar -cf \"$D\" -C / {shlex.quote(member)} && sync && "
            f"sha256sum {shlex.quote(remote)} | cut -c1-64", timeout=120)
        match = re.search(r"\b[0-9a-f]{64}\b", out)
        if not match:
            raise RuntimeError(f"guest could not archive {remote}: {out or '(no output)'}")
        with self.xfer_out.open("rb") as fh, tarfile.open(fileobj=fh, mode="r:") as tar:
            extracted = tar.extractfile(tar.getmember(member))
            data = extracted.read() if extracted else b""
        if sha256_of(data) != match.group(0):
            raise RuntimeError(f"{remote}: sha256 mismatch after pull "
                               f"(guest {match.group(0)[:16]}…, host {sha256_of(data)[:16]}…)")
        return data

    def screenshot(self, dest: Path, grim_args: str = "") -> tuple[bool, str]:
        """Capture what Evo composited, via grim, into `dest` as a PNG.
        `grim_args` go before the filename, e.g. `-c` to include the cursor
        or `-g "X,Y WxH"` for a region.

        grim talks wlr-screencopy to Evo (evo/src/enhancements/screencopy.rs),
        which draws the current frame's elements again, offscreen, and reads
        them back. Returns (ok, report). The report ends in "uniform" when
        every pixel is the same colour, which is how an empty capture looks.
        """
        # grim allocates its buffer with shm_open(), which needs /dev/shm.
        # Images from before alpha 5's rcS fix never mounted one, and grim
        # dies there with a bare "failed to create buffer". Mount one for the
        # capture, and say so: it is a bug in the image, not in the harness.
        if "NO-SHM" in self.run("test -d /dev/shm || echo NO-SHM"):
            print("[shot] \033[33mthe guest has no /dev/shm (image predates the "
                  "rcS fix); mounting one for this capture\033[0m")
            self.run("mkdir -p /dev/shm && mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /dev/shm")
        out = self.run(
            "command -v grim >/dev/null || echo NO-GRIM; rm -f /tmp/pyxshot.png; "
            f"WAYLAND_DISPLAY=wayland-0 grim {grim_args} /tmp/pyxshot.png 2>&1; echo grim=$?")
        if "NO-GRIM" in out:
            return False, "grim is not in this image: rebuild the rootfs (create-rootfs.sh installs it)"
        if "grim=0" not in out:
            return False, f"grim failed: {out}"
        try:
            data = self.pull("/tmp/pyxshot.png")
        except (RuntimeError, KeyError, tarfile.TarError) as err:
            return False, f"pull failed: {err}"
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        return True, f"{dest} — {describe_png(data)}"

    def qmp(self, **cmd) -> dict:
        """One QMP command over the monitor socket."""
        import json as _json
        import socket as _socket

        with _socket.socket(_socket.AF_UNIX, _socket.SOCK_STREAM) as sock:
            sock.settimeout(20)
            sock.connect(str(self.qmp_path))
            fh = sock.makefile("rw", encoding="utf-8", newline="\n")
            fh.readline()  # greeting
            for payload in ({"execute": "qmp_capabilities"}, cmd):
                fh.write(_json.dumps(payload) + "\n")
                fh.flush()
                while True:
                    line = fh.readline()
                    if not line:
                        return {"error": "qmp closed"}
                    msg = _json.loads(line)
                    if "event" in msg:
                        continue  # async event, not our reply
                    break
            return msg

    def pointer(self, spec: str) -> tuple[bool, str]:
        """Drive the virtio tablet: `move X Y`, `click X Y` or
        `drag X1 Y1 X2 Y2`, in output pixels. Returns (ok, report).
        `down X Y` moves and presses, `up` releases: with `move` between
        them, a suite can look at a window while it is held (a move grab).
        `menu X Y` clicks the right button.

        A drag moves first and pauses before pressing. A press on Evo's
        frame hit-tests against where the pointer was last *seen*, and a grab
        a press starts is installed from an idle callback, so each step has
        to land in its own compositor dispatch or it lands on the wrong thing.
        """
        words = spec.split()
        # `$NAME` is read from the guest shell, so a suite can compute a
        # coordinate (say, from `evo.ListWindows`) and then point at it.
        for i, word in enumerate(words):
            if word.startswith("$") and re.fullmatch(r"\$\w+", word):
                words[i] = self.run(f'echo "{word}"').strip()
        try:
            action, nums = words[0], [int(n) for n in words[1:]]
        except (IndexError, ValueError):
            return False, f"bad pointer step {spec!r} (resolved: {' '.join(words)})"
        want = {"move": 2, "click": 2, "drag": 4, "down": 2, "up": 0, "menu": 2}.get(action)
        if want != len(nums):
            return False, f"bad pointer step {spec!r}: move/click/menu/down X Y, drag X1 Y1 X2 Y2, up"

        def at(x: int, y: int) -> list[dict]:
            # libinput maps value v to v * size / ABS_RANGE; the ceiling puts
            # the pointer on pixel (x, y) itself, not the one before it.
            return [{"type": "abs", "data": {"axis": axis, "value": min(-(-v * ABS_RANGE // size), ABS_RANGE - 1)}}
                    for axis, v, size in (("x", x, SCREEN_W), ("y", y, SCREEN_H))]

        def button(down: bool) -> list[dict]:
            return [{"type": "btn", "data": {"down": down, "button": "right" if action == "menu" else "left"}}]

        steps: list[list[dict]] = [] if action == "up" else [at(nums[0], nums[1])]
        if action in ("click", "drag", "down", "menu"):
            steps.append(button(True))
        if action == "drag":
            (x1, y1, x2, y2), n = nums, 12
            steps += [at(x1 + (x2 - x1) * i // n, y1 + (y2 - y1) * i // n) for i in range(1, n + 1)]
        if action in ("click", "drag", "up", "menu"):
            steps.append(button(False))

        for events in steps:
            res = self.qmp(execute="input-send-event", arguments={"events": events})
            if "error" in res:
                return False, f"pointer {spec}: {res['error'].get('desc', res['error'])}"
            time.sleep(0.1)
        return True, f"pointer {spec}: ok"

    def touch(self, spec: str) -> tuple[bool, str]:
        """One finger on the virtio touchscreen: `tap X Y` or
        `drag X1 Y1 X2 Y2`, paced like `pointer`. `$NAME` works too."""
        words = [self.run(f'echo "{w}"').strip() if re.fullmatch(r"\$\w+", w) else w for w in spec.split()]
        try:
            action, nums = words[0], [int(n) for n in words[1:]]
        except (IndexError, ValueError):
            return False, f"bad touch step {spec!r} (resolved: {' '.join(words)})"
        if {"tap": 2, "drag": 4}.get(action) != len(nums):
            return False, f"bad touch step {spec!r}: tap X Y, drag X1 Y1 X2 Y2"

        def mtt(kind: str, tracking: int = 0, axis: str = "x", value: int = 0) -> dict:
            return {"type": "mtt", "data": {"type": kind, "slot": 0, "tracking-id": tracking,
                                            "axis": axis, "value": value}}

        def at(x: int, y: int) -> list[dict]:
            return [mtt("data", axis=axis, value=min(-(-v * ABS_RANGE // size), ABS_RANGE - 1))
                    for axis, v, size in (("x", x, SCREEN_W), ("y", y, SCREEN_H))]

        def finger(down: bool) -> dict:
            return {"type": "btn", "data": {"down": down, "button": "touch"}}

        steps = [[mtt("begin"), *at(nums[0], nums[1]), finger(True)]]
        if action == "drag":
            (x1, y1, x2, y2), n = nums, 12
            steps += [[mtt("update"), *at(x1 + (x2 - x1) * i // n, y1 + (y2 - y1) * i // n)]
                      for i in range(1, n + 1)]
        steps.append([mtt("end", tracking=-1), finger(False)])
        for events in steps:
            res = self.qmp(execute="input-send-event", arguments={"events": events})
            if "error" in res:
                return False, f"touch {spec}: {res['error'].get('desc', res['error'])}"
            time.sleep(0.1)
        return True, f"touch {spec}: ok"

    def use_mouse(self, name: str) -> bool:
        """QEMU hands pointer events to one device: the one named (`info mice`)."""
        listed = self.qmp(execute="human-monitor-command", arguments={"command-line": "info mice"})
        found = re.search(rf"#(\d+): [^\n]*{name}", listed.get("return", ""))
        if found:
            self.qmp(execute="human-monitor-command", arguments={"command-line": f"mouse_set {found[1]}"})
        return bool(found)

    def pen_step(self, spec: str) -> tuple[bool, str]:
        """The Wacom pen: `move X Y`, `tap X Y` or `drag X1 Y1 X2 Y2`. `$NAME` works too."""
        words = [self.run(f'echo "{w}"').strip() if re.fullmatch(r"\$\w+", w) else w for w in spec.split()]
        try:
            action, nums = words[0], [int(n) for n in words[1:]]
        except (IndexError, ValueError):
            return False, f"bad pen step {spec!r} (resolved: {' '.join(words)})"
        if {"move": 2, "tap": 2, "drag": 4}.get(action) != len(nums):
            return False, f"bad pen step {spec!r}: move X Y, tap X Y, drag X1 Y1 X2 Y2"
        if not self.use_mouse("PenPartner"):
            return False, f"pen {spec}: the guest has not taken the pen"

        def at(x: int, y: int) -> list[dict]:
            return [{"type": "abs", "data": {"axis": axis, "value": min(-(-v * ABS_RANGE // size), ABS_RANGE - 1)}}
                    for axis, v, size in (("x", x, SCREEN_W), ("y", y, SCREEN_H))]

        def tip(down: bool) -> list[dict]:
            return [{"type": "btn", "data": {"down": down, "button": "left"}}]

        # libinput reports the average of a pen's last four places, so it has to rest a moment
        # where it lands and before it lifts, as a hand does. Steps under 3 px are noise to the
        # kernel's driver, which drops them.
        def rest(x: int, y: int) -> list[list[dict]]:
            return [at(x + 3 * (i % 2), y) for i in range(5, -1, -1)]

        steps = rest(nums[0], nums[1])
        if action != "move":
            steps.append(tip(True))
        if action == "drag":
            (x1, y1, x2, y2), n = nums, 12
            steps += [at(x1 + (x2 - x1) * i // n, y1 + (y2 - y1) * i // n) for i in range(1, n + 1)]
            steps += rest(x2, y2)
        if action != "move":
            steps.append(tip(False))
        problem = None
        for events in steps:
            res = self.qmp(execute="input-send-event", arguments={"events": events})
            problem = problem or res.get("error", {}).get("desc")
            time.sleep(0.1)
        self.use_mouse("[Vv]irtio.*[Tt]ablet")
        return problem is None, f"pen {spec}: {problem or 'ok'}"

    def key(self, *qcodes: str) -> tuple[bool, str]:
        """Press `qcodes` together as one chord, then release them."""
        def event(code: str, down: bool) -> dict:
            return {"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": code}}}

        for events in ([event(c, True) for c in qcodes], [event(c, False) for c in reversed(qcodes)]):
            res = self.qmp(execute="input-send-event", arguments={"events": events})
            if "error" in res:
                return False, f"key {' '.join(qcodes)}: {res['error'].get('desc', res['error'])}"
            time.sleep(0.03)
        return True, f"key {' '.join(qcodes)}: ok"

    def key_hold(self, down: bool, *qcodes: str) -> tuple[bool, str]:
        """Press (`down`) or release `qcodes` and leave them so: a held
        modifier, as Alt+Tab's switcher needs. `#!key` taps a chord whole."""
        events = [{"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": c}}}
                  for c in (qcodes if down else reversed(qcodes))]
        res = self.qmp(execute="input-send-event", arguments={"events": events})
        verb = "keydown" if down else "keyup"
        if "error" in res:
            return False, f"{verb} {' '.join(qcodes)}: {res['error'].get('desc', res['error'])}"
        time.sleep(0.03)
        return True, f"{verb} {' '.join(qcodes)}: ok"

    def type_text(self, text: str) -> tuple[bool, str]:
        """Type `text` on the virtio keyboard, one key at a time."""
        for ch in text:
            if ch.isascii() and ch.isalnum():
                chord = ("shift", ch.lower()) if ch.isupper() else (ch,)
            elif ch in TYPE_QCODES:
                code, shifted = TYPE_QCODES[ch]
                chord = ("shift", code) if shifted else (code,)
            else:
                return False, f"type: no key for {ch!r}"
            ok, out = self.key(*chord)
            if not ok:
                return False, out
        return True, f"typed {text!r}"

    def listen(self, dest: Path) -> tuple[bool, str]:
        """Save and measure what the guest played since the last listen.

        Reads the raw s16 samples QEMU appended to its WAV recording after
        the previous mark, writes them to `dest` as a proper WAV, and reports
        the level. The report says `silent` below SILENCE_DBFS.
        """
        import math
        import wave

        try:
            data = self.audio.read_bytes()[self.audio_mark:]
        except FileNotFoundError:
            return False, "no audio recording (QEMU has not opened the sound card)"
        data = data[: len(data) - len(data) % (2 * AUDIO_CHANNELS)]
        self.audio_mark += len(data)
        dest.parent.mkdir(parents=True, exist_ok=True)
        with wave.open(str(dest), "wb") as out:
            out.setnchannels(AUDIO_CHANNELS)
            out.setsampwidth(2)
            out.setframerate(AUDIO_RATE)
            out.writeframes(data)
        samples = struct.unpack(f"<{len(data) // 2}h", data) if data else ()
        seconds = len(samples) / AUDIO_CHANNELS / AUDIO_RATE
        peak = max((abs(v) for v in samples), default=0)
        rms = math.sqrt(sum(v * v for v in samples) / len(samples)) if samples else 0.0

        def dbfs(v: float) -> float:
            return 20 * math.log10(v / 32768) if v > 0 else float("-inf")

        report = (f"{dest} — {seconds:.1f} s, peak {dbfs(peak):.1f} dBFS, "
                  f"rms {dbfs(rms):.1f} dBFS")
        return True, report + (" — silent" if dbfs(peak) < SILENCE_DBFS else "")

    def shutdown(self) -> None:
        if self.child and self.child.isalive():
            self.child.sendline("poweroff -f")
            try:
                self.child.expect(pexpect.EOF, timeout=30)
            except (pexpect.TIMEOUT, pexpect.EOF):
                self.child.terminate(force=True)
        shutil.rmtree(self.tmp, ignore_errors=True)
        shutil.rmtree(self.qmp_dir, ignore_errors=True)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--image", default=None,
                    help=f"root image (default {IMAGE}; with --cdrom, none), or `none` "
                         "to attach no root image")
    ap.add_argument("--cdrom", type=Path, metavar="ISO",
                    help="attach a CD-ROM; with no --image the guest boots it")
    ap.add_argument("--usb", type=Path, metavar="IMG",
                    help="attach IMG (an ISO or raw disk image) as a read-only USB disk; "
                         "like --cdrom it replaces the root image unless --image is given")
    ap.add_argument("--disk", action="append", default=[], metavar="blank:SIZE[:NAME]|PATH",
                    help="attach a virtio disk (repeatable): a fresh qcow2, or an existing "
                         "image written through; serials pyxdisk0, pyxdisk1, ...")
    ap.add_argument("--keep-disk", action="store_true",
                    help="keep the blank disks after the run (the path is printed)")
    ap.add_argument("--nvram", type=Path, metavar="PATH",
                    help="keep the UEFI variables in PATH between runs")
    ap.add_argument("--boot", choices=("auto", "cdrom"), default="auto",
                    help="`cdrom` boots the CD-ROM before the root image")
    ap.add_argument("--boot-answer", action="append", default=[], metavar="REGEX=TEXT",
                    help="answer a question on serial before the shell exists: wait for REGEX, "
                         "type TEXT and Enter (repeatable, in order)")
    ap.add_argument("--boot-watch", metavar="REGEX",
                    help="after the --boot-answer steps, end the run (exit 0) once REGEX "
                         "appears on serial, without waiting for a shell")
    ap.add_argument("--update-server", type=Path, metavar="DIR",
                    help="serve DIR over HTTP; the guest sees it at $UPDATE_URL "
                         "(http://10.0.2.2:<port>)")
    ap.add_argument("-c", "--command", action="append", default=[],
                    help="command to run (repeatable)")
    ap.add_argument("--script", type=Path,
                    help="file of commands, one per line; # comments and blanks skipped")
    ap.add_argument("--push", action="append", default=[], metavar="LOCAL:REMOTE",
                    help="lay a file (or every file of a directory) over the rootfs "
                         "before the guest boots its daemons")
    ap.add_argument("--boot-timeout", type=int, default=300)
    ap.add_argument("--timeout", type=int, default=60, help="per-command timeout")
    ap.add_argument("--settle", type=int, default=25,
                    help="seconds to wait after the shell appears, for daemons to come up")
    ap.add_argument("--memory", type=int, default=4096,
                    help="guest RAM in MB, matching emulate.sh's default. "
                         "Eight concurrent vela apps need ~2.8GB; at 2048 the "
                         "late ones stay alive but never map a surface.")
    ap.add_argument("--kernel", type=Path,
                    help="boot this kernel directly (QEMU -kernel) with the image's own cmdline")
    ap.add_argument("--initrd", type=Path, default=PROJECT_ROOT / "target/boot/init.cpio.gz",
                    help="initramfs for --kernel (default: target/boot/init.cpio.gz)")
    ap.add_argument("--append", default="",
                    help="extra kernel args for --kernel, e.g. a trailing console=ttyS0,115200 "
                         "to put the initramfs's own output on serial")
    ap.add_argument("--no-overlay", action="store_true",
                    help="write directly to the image instead of a qcow2 overlay")
    ap.add_argument("--transcript", type=Path, help="write the raw serial log here")
    ap.add_argument("--pull", action="append", default=[], metavar="REMOTE:LOCAL",
                    help="copy a guest file out after the commands run (e.g. a log)")
    ap.add_argument("--screenshot", type=Path,
                    help="capture the screen (grim) to this PNG after the commands run")
    ap.add_argument("--shot-dir", type=Path, default=SHOT_DIR,
                    help="where `#!shot <name>` lines save <name>.png")
    ap.add_argument("--keep-running", action="store_true",
                    help="leave the guest up and hand over an interactive console")
    args = ap.parse_args()

    # The root image: explicit, `none`, or the default unless a CD-ROM is the
    # thing to boot.
    if args.image == "none" or (args.image is None and (args.cdrom or args.usb)):
        image = None
    else:
        image = Path(args.image) if args.image else IMAGE
        if not image.exists():
            sys.exit(f"image not found: {image}\nRun: make build-release")
    if args.cdrom and not args.cdrom.is_file():
        sys.exit(f"--cdrom: no such file {args.cdrom}")
    if args.usb and not args.usb.is_file():
        sys.exit(f"--usb: no such file {args.usb}")
    if image is None and not (args.cdrom or args.usb or args.disk):
        sys.exit("--image none leaves nothing to boot: pass --cdrom, --usb or --disk")
    if args.update_server and not args.update_server.is_dir():
        sys.exit(f"--update-server: not a directory: {args.update_server}")
    if args.keep_disk and not any(d.startswith("blank:") for d in args.disk):
        sys.exit("--keep-disk is for --disk blank:SIZE (an existing --disk is always kept)")

    commands = list(args.command)
    if args.script:
        for line in args.script.read_text().splitlines():
            line = line.strip()
            # `#!must <text>` / `#!must-not <text>` assert on the NEXT
            # command's output, and `#!shot <name>` is a step of its own;
            # every other `#` line is a comment.
            if line.startswith("#!"):
                # A misspelt directive must not quietly become a no-op or,
                # worse, a vacuous must-not (anything not "must" was one).
                kind = line[2:].split(" ", 1)[0]
                if kind not in ("must", "must-not", "shot", "pointer", "touch", "pen", "listen", "type", "key",
                                "keydown", "keyup"):
                    sys.exit(f"{args.script}: unknown directive {line!r}")
                commands.append(line)
            elif line and not line.startswith("#"):
                commands.append(line)
    # Refuse to boot for a line bash cannot parse. An unclosed quote leaves
    # the guest shell waiting for more input, and the whole run then hangs
    # into timeouts, two minutes of boot later.
    for cmd in commands:
        if cmd.startswith("#!"):
            continue
        check = subprocess.run(["bash", "-n"], input=cmd + "\n", text=True,
                               capture_output=True)
        if check.returncode != 0:
            sys.exit(f"bash cannot parse this command:\n  {cmd}\n{check.stderr.strip()}")

    if not (commands or args.keep_running or args.screenshot or args.pull or args.boot_watch):
        sys.exit("nothing to do: pass -c/--script/--screenshot/--pull (or --keep-running)")

    # One VM at a time on this host. Each takes 4 GB and a GPU context, and
    # several sessions may run suites at once; polling for "no qemu running"
    # races and starves whichever poller waits longer. The kernel drops the
    # lock when this process exits, however it exits.
    # PYXIS_VM_SLOT=2 is a place of its own, for a run that needs no graphics card.
    lock_path = PROJECT_ROOT / "target" / f"serial-vm{os.environ.get('PYXIS_VM_SLOT', '')}.lock"
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    lock_fd = os.open(lock_path, os.O_RDWR | os.O_CREAT, 0o644)
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print(f"waiting for another serial-test run to finish ({lock_path}) ...", flush=True)
        fcntl.flock(lock_fd, fcntl.LOCK_EX)

    pushes = []
    for spec in args.push:
        local, _, remote = spec.partition(":")
        source = Path(local)
        if not remote.startswith("/") or not (source.is_file() or source.is_dir()):
            sys.exit(f"--push wants LOCAL_FILE_OR_DIR:/ABSOLUTE/REMOTE, got {spec!r}")
        if source.is_dir():
            # A directory is its files, laid out under REMOTE (a built web
            # app, say: ../pyxis-experience/dist:/usr/share/pyxis/apps/bloom/webroot).
            # Source maps are only for a debugger and are the bulk of a build.
            for path in sorted(p for p in source.rglob("*") if p.is_file() and p.suffix != ".map"):
                pushes.append((path, remote.rstrip("/") + "/" + path.relative_to(source).as_posix()))
        else:
            pushes.append((source, remote))

    log = args.transcript.open("w") if args.transcript else None
    sweep_stale_disks()
    disks = [parse_disk(spec, n, args.keep_disk) for n, spec in enumerate(args.disk)]
    server = UpdateServer(args.update_server) if args.update_server else None
    if server:
        print(f"[update-server] {args.update_server} at {server.url}")
    guest = Guest(image, not args.no_overlay, args.memory, log, pushes,
                  args.kernel, args.initrd if args.kernel else None, args.append,
                  args.cdrom, disks, args.nvram, args.boot == "cdrom", args.usb,
                  touch=any(c.startswith("#!touch") for c in commands),
                  pen=any(c.startswith("#!pen ") for c in commands))
    failures = 0
    for spec in args.boot_answer:
        pattern, sep, text = spec.partition("=")
        if not sep or not pattern:
            sys.exit(f"--boot-answer wants REGEX=TEXT, got {spec!r}")
        guest.boot_answers.append((pattern, text))
    guest.boot_watch = args.boot_watch
    try:
        guest.boot(args.boot_timeout)
        if guest.boot_watched:
            return 0
        # Any shell answers the probe, including the initramfs's rescue
        # shell after "could not resolve root device". Make sure this is the
        # Pyxis root before a suite runs in the wrong system and "fails".
        if guest.boots_cdrom:
            print("[boot] booted from the CD-ROM: not checking for the Pyxis root")
        elif "PYX-OS" not in guest.run("test -x /usr/bin/echo-daemon -o -x /usr/sbin/pyxis-boot && echo PYX-OS"):
            sys.exit("[fail] booted, but not into the Pyxis root: no echo-daemon or pyxis-boot "
                     "(an initramfs rescue shell? see --transcript)")
        guest.run(GUEST_ENV)
        # What the harness attached, as the shell's `$VAR`s (which is also how
        # `#!pointer` coordinates are read, so a suite can use them anywhere).
        exports = [f"UPDATE_URL={server.url}"] if server else []
        exports += [f"PYXDISK{n}=/dev/disk/by-id/virtio-{d.serial}" for n, d in enumerate(disks)]
        if exports:
            guest.run("export " + " ".join(exports))
            print("[boot] guest env: " + " ".join(exports))
        if args.settle:
            print(f"[boot] settling {args.settle}s for daemons")
            guest.run(f"sleep {args.settle}", timeout=args.settle + 30)

        for failure in guest.verify_pushes():
            print(f"[push] \033[31m✗ {failure}\033[0m")
            failures += 1

        # Directives accumulated from `#!must` / `#!must-not` comment lines,
        # applied to the next real command. Without them these suites only
        # *print* — a run where every step errored still exited 0, which is
        # how a stale hardcoded filename in a suite went unnoticed.
        pending: list[tuple[str, str]] = []
        for cmd in commands:
            # A step that could not run has no output to assert on. Without
            # this, a failed shot's error text sailed past `#!must-not
            # uniform`, and printed a green tick for a picture that was never
            # taken.
            step_ok = True
            if cmd.startswith("#!shot"):
                # A step, not an assertion. Its report is its output, so a
                # `#!must-not uniform` above it asserts on the picture.
                # `#!shot <name> [grim args]`, e.g. `#!shot desk-cursor -c`.
                name, _, grim_args = (cmd[len("#!shot"):].strip() or "shot").partition(" ")
                print(f"\n\033[1m[shot] {name}\033[0m")
                step_ok, out = guest.screenshot(args.shot_dir / f"{name}.png", grim_args)
                print(out)
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!listen"):
                name = cmd[len("#!listen"):].strip() or "listen"
                print(f"\n\033[1m[listen] {name}\033[0m")
                step_ok, out = guest.listen(args.shot_dir / f"{name}.wav")
                print(out)
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!pointer"):
                step_ok, out = guest.pointer(cmd[len("#!pointer"):].strip())
                print(f"\n\033[1m[{out}]\033[0m")
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!pen "):
                step_ok, out = guest.pen_step(cmd[len("#!pen"):].strip())
                print(f"\n\033[1m[{out}]\033[0m")
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!touch"):
                step_ok, out = guest.touch(cmd[len("#!touch"):].strip())
                print(f"\n\033[1m[{out}]\033[0m")
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!type "):
                step_ok, out = guest.type_text(cmd[len("#!type "):])
                print(f"\n\033[1m[{out}]\033[0m")
                if not step_ok:
                    failures += 1
            elif cmd.startswith(("#!keydown ", "#!keyup ")):
                verb, _, rest = cmd[2:].partition(" ")
                step_ok, out = guest.key_hold(verb == "keydown", *rest.split())
                print(f"\n\033[1m[{out}]\033[0m")
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!key "):
                step_ok, out = guest.key(*cmd[len("#!key "):].split())
                print(f"\n\033[1m[{out}]\033[0m")
                if not step_ok:
                    failures += 1
            elif cmd.startswith("#!"):
                kind, _, needle = cmd[2:].partition(" ")
                pending.append((kind.strip(), needle.strip()))
                continue
            else:
                print(f"\n\033[1m$ {cmd}\033[0m")
                out = guest.run(cmd, timeout=args.timeout)
                print(out if out else "(no output)")
                if "<TIMEOUT" in out:
                    failures += 1

            for kind, needle in pending:
                hit = needle in out
                ok = step_ok and (hit if kind == "must" else not hit)
                if ok:
                    print(f"  \033[32m✓ {kind}: {needle}\033[0m")
                else:
                    print(f"  \033[31m✗ {kind}: {needle}\033[0m")
                    failures += 1
            pending = []

        for spec in args.pull:
            remote, _, local = spec.partition(":")
            try:
                data = guest.pull(remote)
            except (RuntimeError, KeyError, tarfile.TarError) as err:
                print(f"[pull] \033[31m✗ {remote}: {err}\033[0m")
                failures += 1
                continue
            Path(local).parent.mkdir(parents=True, exist_ok=True)
            Path(local).write_bytes(data)
            print(f"[pull] {remote} -> {local} ({len(data)} bytes)")

        if args.screenshot:
            ok, out = guest.screenshot(args.screenshot)
            print(f"\n[shot] {out}")
            if not ok:
                failures += 1

        if args.keep_running:
            print("\n[hand-off] interactive serial console; Ctrl-] to detach\n")
            guest.child.interact(escape_character="\x1d")
    finally:
        if not args.keep_running:
            guest.shutdown()
        if server:
            server.stop()
            fetched = ", ".join(f"{path} {status}" for path, status in server.requests) or "nothing"
            print(f"\n[update-server] the guest fetched: {fetched}")
        for d in disks:
            if d.blank and not d.keep:
                d.path.unlink(missing_ok=True)
            elif d.blank:
                print(f"[disk] kept {d.path} (next run: --disk {d.path})")
        if log:
            log.close()
            print(f"\n[transcript] {args.transcript}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
