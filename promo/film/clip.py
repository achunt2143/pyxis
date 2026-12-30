#!/usr/bin/env python3
"""A camera's clip as a take, so that cut.py can use it like the filmed desktop.

    promo/film/clip.py CLIP NAME --from S --to S [--light 1.0]
    promo/film/clip.py CLIP --still S OUT.png [--light 1.0]

Its middle cut to 16:9, 2880 wide, at the camera's own times. A phone's HDR
picture (HLG) is brought to ordinary colour here: left alone it comes out pale.
In releases/*.json the "device" gap becomes {"take": NAME, "map": …}.
"""
import argparse, json, shutil, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import gi
import numpy as np
from PIL import Image

gi.require_version("Gst", "1.0")
from gi.repository import Gst  # noqa: E402

TAKES = Path(__file__).resolve().parents[2] / "target/film/takes"
# BT.2020's colours in BT.709's.
TO_709 = np.array([[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]], np.float32)


def hlg_curve():
    v = np.linspace(0, 1, 65536, dtype=np.float64)
    a, b, c = 0.17883277, 0.28466892, 0.55991073
    return np.where(v <= 0.5, v * v / 3, (np.exp((v - c) / a) + b) / 12).astype(np.float32)


HLG = hlg_curve()


def graded(raw, light):
    """HLG pixels (16 bits a colour) as ordinary ones."""
    x = HLG[raw]
    y = x @ np.array([0.2627, 0.6780, 0.0593], np.float32)
    x *= (np.maximum(y, 1e-6) ** 0.2 * 3.6 * light)[..., None]      # HLG's own contrast, then its white near ours
    x = np.maximum(x @ TO_709.T, 0)
    # The brightest colour of a pixel rolls off softly; the others keep their share.
    top = x.max(-1)
    knee = 0.6
    soft = np.where(top > knee, knee + (1 - knee) * (1 - np.exp(-(top - knee) / (1 - knee))), top)
    x *= (soft / np.maximum(top, 1e-6))[..., None]
    white = np.clip((top - 1.2) / 3, 0, 1)[..., None]               # very bright light loses its colour
    x += (soft[..., None] - x) * white
    return (np.clip(x, 0, 1) ** (1 / 2.2) * 255 + 0.5).astype(np.uint8)


def pictures(clip, start, end):
    """(seconds, pixels, is it HLG) from `start` to `end`."""
    pipe = Gst.parse_launch(f'filesrc location="{clip}" ! decodebin name=d d. ! video/x-raw ! videoconvert ! videoflip method=automatic ! '
                            "videoconvert ! video/x-raw,format=RGBA64_LE ! appsink name=s sync=false max-buffers=6")
    sink = pipe.get_by_name("s")
    pipe.set_state(Gst.State.PAUSED)
    if pipe.get_state(20 * Gst.SECOND)[0] == Gst.StateChangeReturn.FAILURE:
        sys.exit("that clip can't be read")
    pipe.seek_simple(Gst.Format.TIME, Gst.SeekFlags.FLUSH | Gst.SeekFlags.ACCURATE, int(max(0, start - 0.5) * Gst.SECOND))
    pipe.set_state(Gst.State.PLAYING)
    try:
        while (s := sink.emit("try-pull-sample", 20 * Gst.SECOND)) is not None:
            buf, caps = s.get_buffer(), s.get_caps().get_structure(0)
            at = buf.pts / Gst.SECOND
            if at > end:
                return
            if at < start:
                continue
            w, h = caps.get_value("width"), caps.get_value("height")
            ok, m = buf.map(Gst.MapFlags.READ)
            px = np.frombuffer(m.data, np.uint16).reshape(h, w, 4)[..., :3].copy()
            buf.unmap(m)
            colour = caps.get_string("colorimetry") or ""
            yield at, px, "hlg" in colour or colour.startswith("1:0:14")
    finally:
        pipe.set_state(Gst.State.NULL)


def finished(px, hlg, light):
    im = Image.fromarray(graded(px, light) if hlg else (px >> 8).astype(np.uint8))
    w, h = im.size
    high = min(h, w * 9 / 16)
    wide = high * 16 / 9
    return im.resize((2880, 1620), Image.LANCZOS, box=((w - wide) / 2, (h - high) / 2, (w + wide) / 2, (h + high) / 2))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("clip", type=Path), p.add_argument("name", nargs="?")
    p.add_argument("--from", dest="start", type=float, default=0), p.add_argument("--to", type=float, default=10)
    p.add_argument("--light", type=float, default=1.0), p.add_argument("--still", nargs=2, metavar=("S", "PNG"))
    a = p.parse_args()
    Gst.init(None)
    if not a.clip.is_file():
        sys.exit("no such clip")
    if a.still:
        for _, px, hlg in pictures(a.clip, float(a.still[0]), float(a.still[0]) + 0.5):
            finished(px, hlg, a.light).resize((1920, 1080), Image.LANCZOS).save(a.still[1])
            return
        sys.exit("nothing there")
    if not a.name or "/" in a.name or a.name.startswith("."):
        sys.exit("clip.py CLIP NAME")
    out = TAKES / a.name
    if out.exists() and json.loads((out / "take.json").read_text()).get("clip") is None:
        sys.exit(f"{a.name} is a take of the desktop; choose another name")
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    frames, jobs = [], []
    with ThreadPoolExecutor(6) as pool:
        for at, px, hlg in pictures(a.clip, a.start, a.to):
            name = f"{len(frames):05d}.jpg"
            frames.append([round(at - a.start, 4), name])
            jobs.append(pool.submit(lambda q, v, n: finished(q, v, a.light).save(out / n, quality=95), px, hlg, name))
            if len(jobs) > 12:                  # no more in memory than that
                jobs.pop(0).result()
        for job in jobs:
            job.result()
    if not frames:
        shutil.rmtree(out)
        sys.exit("nothing could be read from that clip")
    (out / "take.json").write_text(json.dumps({"clip": a.clip.name, "from": a.start, "frames": frames, "notes": []}))
    print(f"{a.name}: {len(frames)} pictures, {frames[-1][0]:.1f} s")


main()
