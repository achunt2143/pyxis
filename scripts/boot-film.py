#!/usr/bin/env python3
"""Film a boot from outside the machine.

    scripts/boot-film.py IMAGE OUTDIR [--seconds 60] [--type 30:TEXT] [--shutdown]

grim sees only what Evo draws, once Evo is up. This watches the virtual
screen itself, from the firmware on: every change QEMU reports over VNC is
kept with its time, so the splash, the handover to Evo and the reveal can be
looked at frame by frame. `gaps` in the report are stretches of black between
the first lit frame and the end. Expect one of about 0.1 s as Evo takes over
and another as it leaves: QEMU changing from a 2D to a GL scanout, not the
guest. (`--append drm.debug=0x14` shows the kernel makes no modeset there.)

egl-headless reads the GL scanout back for the VNC listener, up to about 30
times a second. The image is never written to (an overlay).
"""
import argparse, fcntl, importlib.util, json, socket, struct, sys, tempfile, threading, time
from pathlib import Path

from PIL import Image, ImageStat

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("st", ROOT / "scripts/serial-test.py")
st = importlib.util.module_from_spec(spec)
sys.modules["st"] = st
spec.loader.exec_module(st)


def recvn(s, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = s.recv(min(1 << 20, n - len(buf)))
        if not chunk:
            raise EOFError
        buf += chunk
    return bytes(buf)


class Film(threading.Thread):
    """A VNC client that keeps every frame that differs from the last."""

    def __init__(self, path):
        super().__init__(daemon=True)
        self.path, self.frames, self.stop, self.zero = path, [], False, time.monotonic()

    def run(self):
        while not self.stop:
            try:
                self.watch()
            except (OSError, EOFError):
                time.sleep(0.05)

    def watch(self):
        s = socket.socket(socket.AF_UNIX)
        s.settimeout(3)
        s.connect(str(self.path))
        recvn(s, 12); s.sendall(b"RFB 003.008\n")
        recvn(s, recvn(s, 1)[0]); s.sendall(b"\x01"); recvn(s, 4); s.sendall(b"\x01")
        w, h = struct.unpack(">HH", recvn(s, 4)); recvn(s, 16)
        recvn(s, struct.unpack(">I", recvn(s, 4))[0])
        s.sendall(struct.pack(">BxxxBBBBHHHBBBxxx", 0, 32, 24, 0, 1, 255, 255, 255, 16, 8, 0))
        s.sendall(struct.pack(">BxHii", 2, 2, 0, -223))      # raw, desktop size
        img, incremental = Image.new("RGB", (w, h)), 0
        s.settimeout(None)
        while not self.stop:
            s.sendall(struct.pack(">BBHHHH", 3, incremental, 0, 0, w, h))
            kind = recvn(s, 1)[0]
            if kind == 2:
                continue
            if kind != 0:
                raise EOFError
            incremental = 1
            recvn(s, 1)
            for _ in range(struct.unpack(">H", recvn(s, 2))[0]):
                x, y, rw, rh, enc = struct.unpack(">HHHHi", recvn(s, 12))
                if enc == -223:
                    w, h, incremental = rw, rh, 0
                    img = Image.new("RGB", (w, h))
                    continue
                data = recvn(s, rw * rh * 4)
                img.paste(Image.frombuffer("RGB", (rw, rh), data, "raw", "BGRX", 0, 1), (x, y))
            self.frames.append((time.monotonic() - self.zero, img.copy()))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("image", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--seconds", type=float, default=45)
    ap.add_argument("--memory", type=int, default=4096)
    ap.add_argument("--type", action="append", default=[], metavar="AT:TEXT", help="type TEXT and Enter AT s in")
    ap.add_argument("--append", default="", help="extra kernel arguments (systemd-stub takes them from SMBIOS)")
    ap.add_argument("--push", action="append", default=[], metavar="LOCAL:REMOTE", help="as serial-test.py")
    ap.add_argument("--run", default="", help="a command to run in the guest, output in guest.txt")
    ap.add_argument("--shutdown", action="store_true", help="power off at the end, and film that too")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    guest = st.Guest(a.image, True, a.memory, (a.out / "serial.log").open("w"),
                     [(Path(l), r) for l, r in (p.rsplit(":", 1) for p in a.push)])
    # Not beside the image: a socket's path may be 107 characters long.
    vnc = Path(tempfile.mkdtemp(prefix="film-")) / "vnc.sock"
    guest.argv += ["-vnc", f"unix:{vnc}"]
    if a.append:
        guest.argv += ["-smbios", f"type=11,value=io.systemd.stub.kernel-cmdline-extra={a.append}"]
    # One guest at a time, as serial-test.py; the clock starts once it is ours.
    lock = (ROOT / "target/serial-vm.lock").open("w")
    fcntl.flock(lock, fcntl.LOCK_EX)
    film, up = Film(vnc), float("nan")
    try:
        film.start()
        for item in a.type:
            at, text = item.split(":", 1)
            threading.Timer(float(at), lambda t=text: (guest.type_text(t), guest.key("ret"))).start()
        if a.type:
            guest.boot_quiet = max(float(t.split(":", 1)[0]) for t in a.type) + 15
        guest.boot(180)
        up = time.monotonic() - film.zero
        while time.monotonic() - film.zero < a.seconds:
            time.sleep(0.2)
        said = guest.run("export SYSTEMD_PAGER=cat; cat /run/pyxis/revealed; XDG_RUNTIME_DIR=/run/user/1000 echo-cli call org.pyxis.evo GetRevealState --interface org.pyxis.evo; "
                         "grep reveal /var/log/evo.log | tail -20; systemd-analyze; journalctl -b -o short-monotonic --no-pager | grep -iE 'splash|plymouth|Evo|seat|drm|fbcon|Switched|tty1' | cut -c1-150 | tail -50; cat /proc/cmdline; "
                         "ls -la /run/plymouth 2>&1; pgrep -a plymouthd; " + (a.run or "true"), 40)
        (a.out / "guest.txt").write_text(said if isinstance(said, str) else "\n".join(map(str, said)))
        if a.shutdown:
            down = time.monotonic() - film.zero
            print(f"power off asked at {down:.1f} s")
            guest.run("(sleep .3; XDG_RUNTIME_DIR=/run/user/1000 echo-cli call org.pyxis.power shutdown --interface org.pyxis.power) >/dev/null 2>&1 &", 5)
            time.sleep(14)
    except SystemExit as why:
        # A boot that never got there is the one most worth looking at.
        print(why)
    finally:
        film.stop = True
        guest.shutdown()

    index, black, started = [], [], None
    for i, (at, img) in enumerate(film.frames):
        light = sum(ImageStat.Stat(img.resize((64, 40))).mean) / 3
        name = f"{i:04d}-{at:07.2f}.jpg"
        img.save(a.out / name, quality=88)
        index.append({"at": round(at, 3), "light": round(light, 2), "size": img.size, "file": name})
        if light > 3 and started is None:
            started = at
        if started is not None and light < 3:
            until = film.frames[i + 1][0] if i + 1 < len(film.frames) else at
            black.append([round(at, 2), round(until - at, 2)])
    report = {"frames": len(index), "first_light": started, "serial_shell": round(up, 2), "gaps": black}
    (a.out / "film.json").write_text(json.dumps({"report": report, "index": index}, indent=1))
    print(json.dumps(report))


if __name__ == "__main__":
    main()
