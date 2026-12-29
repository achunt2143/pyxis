#!/usr/bin/env python3
"""place.py APP X Y W H [APP X Y W H …]: puts windows there, as a hand would.

The corner is pulled first, then the title bar. The set's shell has set.sh's
helpers (`windows`, `act`)."""
import json, socket, sys, time
from pathlib import Path

s = socket.socket(socket.AF_UNIX)
s.connect(str(Path(__file__).resolve().parents[2] / "target/film/stage.sock"))
f = s.makefile("rw")


def cue(line):
    f.write(line + "\n"), f.flush()
    return json.loads(f.readline())


def where(app):
    for row in cue("sh windows").splitlines():
        p = row.split()
        if len(p) == 7 and p[1] == f"org.pyxis.{app}":
            return [int(v) for v in p[2:6]]
    sys.exit(f"{app} is not open")


def drag(x0, y0, x1, y1):
    for c in (f"move {x0} {y0}", "wait 0.15", "down", "wait 0.1", f"glide {x1} {y1} 0.35", "wait 0.15", "up", "wait 0.35"):
        cue(c)


for app, *place in (sys.argv[1:][i:i + 5] for i in range(0, len(sys.argv) - 1, 5)):
    x, y, w, h = map(int, place)
    cue(f"sh act FocusWindow {app}"), time.sleep(0.3)
    for _ in range(3):
        a, b, c, d = where(app)
        if abs(c - w) > 3 or abs(d - h) > 3:
            drag(a + c + 5, b + d + 5, a + w + 5, b + h + 5)
        a, b, c, d = where(app)
        if abs(a - x) > 3 or abs(b - y) > 3:
            drag(a + c // 2, b + 14, x + c // 2, y + 14)
        if max(abs(p - q) for p, q in zip(where(app), (x, y, w, h))) <= 3:
            break
    print(app, where(app))
cue("move 1439 809")
