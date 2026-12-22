#!/usr/bin/env python3
"""Draw the splash's images (system/plymouth/pyxis/*.png).

    python3 system/plymouth/render.py [--fonts DIR] [--out DIR]

The three shapes are the window controls' (evo/src/shell/ssd.rs `shape_sdf`) at
twice their size, moving as evo/src/anim/reveal.rs `pose` says. Evo takes the
screen over from Plymouth's last frame, so the two must draw the same pixels:
a test in reveal.rs reads rest-*.png back and compares it with Evo's own
geometry. Change both together.

Text is drawn here, not by Plymouth: its label plugin would bring Pango and a
font into the initrd for six short lines. Needs numpy and Pillow; the font is
Lato, from Remochi.
"""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
SCALES = (1, 2, 3)
FRAMES = 45          # one loop, 1.8 s at 25 frames a second
SIZE = 28            # a shape's box, px at scale 1
PITCH = 48           # centre to centre
ROW = (160, 48)      # the row's image
STROKE = 2.0
REST = 0.28          # where in its third of the loop a shape stands whole
RIPPLE = 0.1         # the shapes change one after another, left to right
# Left to right as the title bar has them: minimize, maximize, close.
FILL = {"t": (0xFF, 0xB8, 0x0D), "s": (0x69, 0xCD, 0xFF), "c": (0xFF, 0x4A, 0x4A)}
LINE = {"t": (0x5D, 0x43, 0x05), "s": (0x33, 0x64, 0x7C), "c": (0xA1, 0x2C, 0x2C)}
INK = (0xEC, 0xE9, 0xE3)


def smooth(x):
    x = min(max(x, 0.0), 1.0)
    return x * x * (3 - 2 * x)


def pose(slot, phase):
    """(shape, alpha, scale, turn in degrees): reveal.rs `pose`."""
    k = ((phase + (2 - slot + RIPPLE * (1 - slot)) / 3.0) % 1.0) * 3.0
    shape = "cst"[min(int(k), 2)]
    u = k - int(k)
    if u < 0.16:
        t = smooth(u / 0.16)
        return shape, t, 0.7 + 0.3 * t, 0.0
    if u < 0.40:
        return shape, 1.0, 1.0, 0.0
    if u < 0.84:
        t = smooth((u - 0.40) / 0.44)
        return shape, 1.0, 1.0 - 0.2 * t, -12.0 * t
    t = smooth((u - 0.84) / 0.16)
    return shape, 1.0 - t, 0.8 - 0.1 * t, -12.0 - 8.0 * t


def sdf(shape, x, y):
    """Distance in the control's own 14 px box, centred on 0, 0."""
    if shape == "c":
        return np.hypot(x, y) - 7.0
    if shape == "s":
        r = 1.5
        qx, qy = np.abs(x) - (7.0 - r), np.abs(y) - (7.0 - r)
        return np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - r
    # The downward triangle (9,11.5) (23,11.5) (16,23) about its box's centre.
    pts = [(-7.0, -5.75), (7.0, -5.75), (0.0, 5.75)]
    best = np.full(np.shape(x), 1e9)
    inside = np.ones(np.shape(x), bool)
    for (ax, ay), (bx, by) in zip(pts, pts[1:] + pts[:1]):
        ex, ey = bx - ax, by - ay
        vx, vy = x - ax, y - ay
        t = np.clip((vx * ex + vy * ey) / (ex * ex + ey * ey), 0, 1)
        best = np.minimum(best, np.hypot(vx - ex * t, vy - ey * t))
        inside &= (ex * vy - ey * vx) >= 0
    return np.where(inside, -best, best)


def over(buf, rgb, a):
    """Premultiplied source-over."""
    for i in range(3):
        buf[..., i] = rgb[i] / 255.0 * a + buf[..., i] * (1 - a)
    buf[..., 3] = a + buf[..., 3] * (1 - a)


def save(buf, path):
    a = buf[..., 3:4]
    rgb = np.where(a > 0, buf[..., :3] / np.maximum(a, 1e-6), 0)
    out = np.concatenate([rgb, a], -1)
    Image.fromarray(np.rint(np.clip(out, 0, 1) * 255).astype("u1"), "RGBA").save(path, optimize=True)


def row(k, phase):
    w, h = ROW[0] * k, ROW[1] * k
    ys, xs = np.mgrid[0:h, 0:w] + 0.5
    buf = np.zeros((h, w, 4))
    for slot in range(3):
        shape, alpha, scale, turn = pose(slot, phase)
        if alpha <= 0:
            continue
        dx, dy = xs - (w / 2 + (slot - 1) * PITCH * k), ys - h / 2
        s, c = np.sin(-np.radians(turn)), np.cos(-np.radians(turn))
        unit = scale * k * SIZE / 14.0
        d = sdf(shape, (dx * c - dy * s) / unit, (dx * s + dy * c) / unit) * unit
        over(buf, FILL[shape], np.clip(0.5 - d, 0, 1) * alpha)
        over(buf, LINE[shape], np.clip(STROKE * k * max(scale, 0.6) / 2 + 0.5 - np.abs(d), 0, 1) * alpha)
    return buf


def text(line, font, k, alpha, path):
    box = font.getbbox(line)
    img = Image.new("RGBA", (box[2] + 2 * k, font.size + font.size // 2), INK + (0,))
    ImageDraw.Draw(img).text((k, 0), line, font=font, fill=INK + (round(255 * alpha),))
    # Straight alpha with the ink's colour everywhere, so edges stay clean.
    px = np.asarray(img).copy()
    px[..., :3] = INK
    Image.fromarray(px, "RGBA").save(path, optimize=True)


def field(k, path):
    w, h = 280 * k, 40 * k
    ys, xs = np.mgrid[0:h, 0:w] + 0.5
    x, y = xs - w / 2, ys - h / 2
    r = np.where(y < 0, np.where(x < 0, 14, 4), 14) * k
    qx, qy = np.abs(x) - w / 2 + r, np.abs(y) - h / 2 + r
    d = np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - r
    buf = np.zeros((h, w, 4))
    over(buf, (255, 255, 255), np.clip(0.5 - d, 0, 1) * 0.07)
    over(buf, (0x69, 0xCD, 0xFF), np.clip(0.75 * k + 0.5 - np.abs(d + 0.75 * k), 0, 1) * 0.8)
    save(buf, path)


def bullet(k, path):
    n = 8 * k
    ys, xs = np.mgrid[0:n, 0:n] + 0.5
    buf = np.zeros((n, n, 4))
    over(buf, INK, np.clip(0.5 - (np.hypot(xs - n / 2, ys - n / 2) - 3.5 * k), 0, 1))
    save(buf, path)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--fonts", type=Path,
                    default=HERE.parents[2] / "pyxis-experience/node_modules/remochi/dist/fonts")
    ap.add_argument("--out", type=Path, default=HERE / "pyxis")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    for k in SCALES:
        for i in range(FRAMES):
            save(row(k, i / FRAMES), a.out / f"row-{k}-{i}.png")
        save(row(k, REST / 3), a.out / f"rest-{k}.png")
        light = ImageFont.truetype(str(a.fonts / "lato-light.woff"), 26 * k)
        plain = ImageFont.truetype(str(a.fonts / "lato-regular.woff"), 15 * k)
        text("Unlock the disk", light, k, 1.0, a.out / f"title-{k}.png")
        text("Enter your passphrase", plain, k, 0.72, a.out / f"ask-{k}.png")
        text("That passphrase didn’t work. Try again.", plain, k, 0.95, a.out / f"wrong-{k}.png")
        text("That passphrase didn’t work. One try left.", plain, k, 0.95, a.out / f"last-{k}.png")
        text("Caps Lock is on", plain, k, 0.95, a.out / f"caps-{k}.png")
        field(k, a.out / f"field-{k}.png")
        bullet(k, a.out / f"bullet-{k}.png")


if __name__ == "__main__":
    main()
