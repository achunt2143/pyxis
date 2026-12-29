#!/usr/bin/env python3
"""A camera's clip as a take, so that cut.py can use it like the filmed desktop.

    promo/film/clip.py CLIP NAME [--from S] [--to S] [--fps 60]

Turned upright as the camera meant it, its middle cut to 16:9, 2880 wide.
In releases/*.json the "device" gap becomes {"take": NAME, "map": …}.
"""
import argparse, json, shutil, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

TAKES = Path(__file__).resolve().parents[2] / "target/film/takes"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("clip", type=Path), p.add_argument("name")
    p.add_argument("--from", dest="start", type=float, default=0), p.add_argument("--to", type=float, default=60)
    p.add_argument("--fps", type=int, default=60)
    a = p.parse_args()
    out = TAKES / a.name
    if not a.clip.is_file() or "/" in a.name or a.name.startswith("."):
        sys.exit("clip.py CLIP NAME")
    if out.exists() and json.loads((out / "take.json").read_text()).get("clip") is None:
        sys.exit(f"{a.name} is a take of the desktop; choose another name")
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    # Pictures come through a pipe, so that only the ones asked for are read.
    pipe = subprocess.Popen(["gst-launch-1.0", "-q", "filesrc", f"location={a.clip}", "!", "decodebin", "!", "videoconvert", "!", "videoflip",
                             "method=automatic", "!", "videorate", "!", "videoconvert", "!", f"video/x-raw,format=RGB,framerate={a.fps}/1", "!",
                             "pnmenc", "!", "fdsink", "fd=1"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    first, last, frames, jobs = int(a.start * a.fps), int(a.to * a.fps), [], []

    def keep(im, name):
        w, h = im.size
        high = min(h, w * 9 / 16)
        wide = high * 16 / 9
        im.resize((2880, 1620), Image.LANCZOS, box=((w - wide) / 2, (h - high) / 2, (w + wide) / 2, (h + high) / 2)).save(out / name, quality=95)

    size = (0, 0)
    with ThreadPoolExecutor(6) as pool:
        for i in range(last):
            if pipe.stdout.readline().strip() != b"P6":
                break
            line = pipe.stdout.readline()
            while line.startswith(b"#"):
                line = pipe.stdout.readline()
            size = tuple(map(int, line.split()))
            pipe.stdout.readline()
            data = pipe.stdout.read(size[0] * size[1] * 3)
            if i < first or len(data) < size[0] * size[1] * 3:
                continue
            frames.append([(i - first) / a.fps, f"{i - first:05d}.jpg"])
            jobs.append(pool.submit(keep, Image.frombytes("RGB", size, data), frames[-1][1]))
            if len(jobs) > 24:                  # no more in memory than that
                jobs.pop(0).result()
        for job in jobs:
            job.result()
    pipe.kill()
    pipe.wait()
    if not frames:
        shutil.rmtree(out)
        sys.exit("nothing could be read from that clip")
    (out / "take.json").write_text(json.dumps({"clip": a.clip.name, "frames": frames, "notes": []}))
    print(f"{a.name}: {len(frames)} pictures, {len(frames) / a.fps:.1f} s, from {size[0]}x{size[1]}")


main()
