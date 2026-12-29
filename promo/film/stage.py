#!/usr/bin/env python3
"""The film set: Pyxis in a virtual machine, filmed from outside.

    promo/film/stage.py            # starts the machine and listens
    promo/film/cue.py 'say ...'    # one or more cues for it

The machine's screen is 2880x1620 at twice the size (1440x810 of Pyxis's own
pixels), so a close-up in the film stays sharp. Every change of the screen
while `rec` is on is kept as a picture with its time. Evo's animations and the
pages' clocks run slower while filming (`slow N`); `cut.py` speeds them up
again by the same N.

Cues (a line each): sh CMD | slow N | rec NAME | cut | shot NAME | wait S |
move X Y | glide X Y SECONDS | down | up | click | key A+B | hold A | let A |
type TEXT | mark NAME | quit. Places are in Pyxis's pixels.
"""
import base64, contextlib, importlib.util, json, math, os, queue, shutil, socket, sys, tempfile, threading, time, traceback
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILM = ROOT / "target/film"
SOCK = FILM / "stage.sock"
BLOOM = "/usr/share/pyxis/apps/org.pyxis.bloom/webroot"
SCALE = 2
WIDE, HIGH = 1440, 810
IMAGE = Path(os.environ.get("PYXIS_IMAGE", Path.home() / ".codex/worktrees/alpha8-design-audit/geckos/target/mkosi/pyxis.raw"))


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


bf = module("bf", ROOT / "scripts/boot-film.py")
st = bf.st
st.SCREEN_W, st.SCREEN_H = WIDE * SCALE, HIGH * SCALE


class Reel:
    """The pictures of one take, written by a few threads."""

    def __init__(self, name):
        self.dir = FILM / "takes" / name
        shutil.rmtree(self.dir, ignore_errors=True)
        self.dir.mkdir(parents=True)
        self.index, self.notes, self.jobs = [], [], queue.Queue(maxsize=90)
        self.threads = [threading.Thread(target=self.write, daemon=True) for _ in range(6)]
        for t in self.threads:
            t.start()

    def add(self, at, img):
        name = f"{len(self.index):05d}.jpg"
        self.index.append([at, name])
        self.jobs.put((name, img))

    def write(self):
        while (job := self.jobs.get()) is not None:
            job[1].save(self.dir / job[0], quality=94, subsampling=0)

    def close(self):
        for _ in self.threads:
            self.jobs.put(None)
        for t in self.threads:
            t.join()
        (self.dir / "take.json").write_text(json.dumps({"frames": self.index, "notes": self.notes}))
        return len(self.index)


class Camera(bf.Film):
    """boot-film's screen watcher, keeping only what a take asks for."""

    class Last(list):
        def __init__(self, cam):
            super().__init__()
            self.cam = cam

        def append(self, item):
            self[:] = [item]
            if self.cam.reel:
                self.cam.reel.add(*item)

    def __init__(self, path):
        super().__init__(path)
        self.reel, self.frames = None, Camera.Last(self)


class Stage:
    def __init__(self):
        (FILM / "push").mkdir(parents=True, exist_ok=True)
        self.x, self.y, self.speed = WIDE / 2, HIGH / 2, 1.0
        self.guest = st.Guest(IMAGE, True, 6144, (FILM / "serial.log").open("w"), self.pushes(), pen=False)
        vnc = Path(tempfile.mkdtemp(prefix="film-")) / "vnc.sock"
        self.guest.argv += ["-vnc", f"unix:{vnc}"]
        self.cam = Camera(vnc)

    def pushes(self):
        """Today's programs and shell over the image, with slow.js in every page."""
        px, out = ROOT.parent / "pyxis-experience", FILM / "push"
        shutil.rmtree(out)
        out.mkdir()
        pairs = [(px / "dist", BLOOM)]
        pairs += [(d, f"/usr/share/pyxis/apps/org.pyxis.{d.parent.name}/webroot")
                  for d in sorted(px.glob("packages/apps/*/dist")) if d.parent.name != "browser"]
        files = []
        for n, (src, dest) in enumerate(pairs):
            copy = out / str(n)
            shutil.copytree(src, copy)
            shutil.copy(Path(__file__).with_name("slow.js"), copy / "film-slow.js")
            (copy / "film-speed.txt").write_text("1")
            for page in copy.glob("*.html"):
                html = page.read_text()
                page.write_text(html.replace("<head>", '<head><script src="/film-slow.js"></script>', 1))
            files += [(f, f"{dest}/{f.relative_to(copy)}") for f in copy.rglob("*") if f.is_file()]
        self.pages = [dest for _, dest in pairs]
        displays = out / "displays.json"
        displays.write_text(json.dumps({"Virtual-1": {
            "name": "Virtual-1", "width": WIDE * SCALE, "height": HIGH * SCALE, "refresh_mhz": 60000,
            "scale": SCALE, "x": 0, "y": 0}}))
        files.append((displays, "/var/lib/pyxis/displays.json"))
        files += [(ROOT / f"target/release/{b}", f"/usr/bin/{b}") for b in ("evo", "echo-daemon", "echo-cli")]
        files += [(p, r) for p, r in json.loads(os.environ.get("FILM_PUSH", "[]"))]
        return [(Path(a), b) for a, b in files]

    # -- the pointer ----------------------------------------------------------
    def events(self, *events):
        res = self.guest.qmp(execute="input-send-event", arguments={"events": list(events)})
        if "error" in res:
            raise RuntimeError(res["error"])

    def note(self, what, **more):
        if self.cam.reel:
            self.cam.reel.notes.append({"at": time.monotonic() - self.cam.zero, "what": what, **more})

    def to(self, x, y):
        self.x, self.y = x, y
        self.events(*({"type": "abs", "data": {"axis": a, "value": max(0, min(st.ABS_RANGE - 1, math.ceil(v * st.ABS_RANGE / size)))}}
                      for a, v, size in (("x", x, WIDE), ("y", y, HIGH))))
        self.note("at", x=x, y=y)

    def glide(self, x, y, seconds):
        """`seconds` as in the film: slowed down like everything else."""
        x0, y0, begun, long = self.x, self.y, time.monotonic(), seconds * self.speed
        while (p := (time.monotonic() - begun) / long) < 1:
            e = p * p * p * (p * (6 * p - 15) + 10)
            self.to(x0 + (x - x0) * e, y0 + (y - y0) * e)
            time.sleep(0.012)
        self.to(x, y)

    def button(self, down):
        self.events({"type": "btn", "data": {"down": down, "button": "left"}})
        self.note("down" if down else "up")

    # -- cues -----------------------------------------------------------------
    def cue(self, line):
        word, _, rest = line.strip().partition(" ")
        nums = lambda: [float(n) for n in rest.split()]
        if word == "sh":
            if "\x1e" in rest:                   # several lines: whole, in the same shell
                rest = f"eval \"$(echo {base64.b64encode(rest.replace(chr(0x1e), chr(10)).encode()).decode()} | base64 -d)\""
            said = self.guest.run(rest, 90)
            if said.startswith("<TIMEOUT"):     # or it eats every line after it
                self.guest.child.sendcontrol("c")
                raise TimeoutError(f"still running after 90 s, stopped: {rest[:80]}")
            return said
        if word == "slow":
            self.speed = float(rest)
            self.guest.run(f"for d in {' '.join(self.pages)}; do echo {rest} > $d/film-speed.txt; done; "
                           f"echo-cli call org.pyxis.evo SetAnimationSettings --interface org.pyxis.evo --args '{{\"scale\":{rest}}}' >/dev/null")
            time.sleep(0.5)
            self.note("slow", by=self.speed)
        elif word == "rec":
            reel = Reel(rest)
            reel.notes.append({"at": time.monotonic() - self.cam.zero, "what": "slow", "by": self.speed})
            reel.notes.append({"at": time.monotonic() - self.cam.zero, "what": "at", "x": self.x, "y": self.y})
            if self.cam.frames:
                reel.add(time.monotonic() - self.cam.zero, self.cam.frames[0][1])
            self.cam.reel = reel
        elif word == "cut":
            reel, self.cam.reel = self.cam.reel, None
            reel.notes.append({"at": time.monotonic() - self.cam.zero, "what": "end"})
            span = reel.index[-1][0] - reel.index[0][0]
            return f"{reel.dir.name}: {reel.close()} pictures in {span:.1f} s"
        elif word == "shot":
            path = FILM / f"{rest}.png"
            self.cam.frames[0][1].save(path, compress_level=1)
            return str(path)
        elif word == "wait":
            time.sleep(float(rest))
        elif word == "beat":        # a wait in the film's time
            time.sleep(float(rest) * self.speed)
        elif word == "move":
            self.to(*nums())
        elif word == "glide":
            self.glide(*nums())
        elif word in ("down", "up"):
            self.button(word == "down")
        elif word == "click":
            self.button(True); time.sleep(0.09); self.button(False)
        elif word == "key":
            self.guest.key(*rest.split("+"))
            self.note("key", key=rest)
        elif word in ("hold", "let"):
            self.guest.key_hold(word == "hold", *rest.split("+"))
        elif word == "type":
            for ch in rest:
                self.guest.type_text(ch)
                time.sleep(0.09 * self.speed)
        elif word == "mark":
            self.note(rest)
        else:
            raise ValueError(f"no such cue: {line}")
        return ""

    def run(self):
        import fcntl
        lock = (ROOT / "target/serial-vm.lock").open("w")
        fcntl.flock(lock, fcntl.LOCK_EX)
        self.cam.start()
        self.guest.boot(180)
        print("up", self.guest.verify_pushes()[:3], flush=True)
        self.guest.run("export XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0")
        SOCK.unlink(missing_ok=True)
        server = socket.socket(socket.AF_UNIX)
        server.bind(str(SOCK))
        server.listen(1)
        print("listening", flush=True)
        while True:
            conn, _ = server.accept()
            with contextlib.suppress(OSError), conn, conn.makefile("rw") as f:    # whoever sent cues may go
                for line in f:
                    if line.strip() == "quit":
                        return
                    if not line.strip() or line.startswith("#"):
                        continue
                    try:
                        said = self.cue(line)
                    except Exception:
                        said = traceback.format_exc()
                    f.write(json.dumps(said) + "\n")
                    f.flush()


if __name__ == "__main__":
    stage = Stage()
    if "--film-start" in sys.argv:      # keep the machine's own start too
        stage.cam.reel = Reel("start")
    try:
        stage.run()
    finally:
        stage.cam.stop = True
        if stage.cam.reel:
            stage.cam.reel.close()
        SOCK.unlink(missing_ok=True)
        stage.guest.shutdown()
