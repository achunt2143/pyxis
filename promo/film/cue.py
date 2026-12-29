#!/usr/bin/env python3
"""Send cues to the film set (stage.py): from the arguments, or lines on stdin."""
import json, socket, sys
from pathlib import Path

lines = sys.argv[1:] or [l for l in sys.stdin.read().splitlines() if l.strip()]
s = socket.socket(socket.AF_UNIX)
s.connect(str(Path(__file__).resolve().parents[2] / "target/film/stage.sock"))
with s, s.makefile("rw") as f:
    for line in lines:
        f.write(line.replace("\n", "\x1e") + "\n")          # one cue, one line
        f.flush()
        if line.strip() == "quit":
            break
        if not line.strip() or line.startswith("#"):
            continue
        said = json.loads(f.readline())
        if said:
            print(said)
