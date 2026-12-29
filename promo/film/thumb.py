#!/usr/bin/env python3
"""The film's thumbnail: the start-up's ring opening from black onto the sky.

    promo/film/thumb.py SKY OUT.png [--name "ALPHA 8"] [--line "First impressions."]

SKY is a picture of the empty desktop (from a take); its middle fills the ring.
"""
import argparse, sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import export_video as ev  # noqa: E402

W, H, CX, CY, R = 1280, 720, 872, 360, 296


def tracked(draw, x, y, text, font, track, fill):
    for c in text:
        draw.text((x, y), c, font=font, fill=fill)
        x += font.getlength(c) + font.size * track


def main():
    p = argparse.ArgumentParser()
    p.add_argument("sky"), p.add_argument("out")
    p.add_argument("--name", default="ALPHA 8"), p.add_argument("--line", default="First impressions.")
    a = p.parse_args()
    big = 2
    yy, xx = np.mgrid[0:H * big, 0:W * big].astype(np.float32) / big
    r = np.hypot(xx - CX, yy - CY)
    sky = Image.open(a.sky).convert("RGB")
    w, h = sky.size
    sky = sky.crop((int(w * 0.1), int(h * 0.05), int(w * 0.9), int(h * 0.85))).resize((int(R * 2.2 * 1.2) * big, int(R * 2.2) * big), Image.LANCZOS)
    field = np.zeros((H * big, W * big, 3), np.float32)
    top, left = int((CY - R * 1.1) * big), int((CX - R * 1.1 * 1.2) * big)
    s = np.asarray(sky, np.float32)
    y0, x0 = max(0, top), max(0, left)
    s = s[y0 - top:y0 - top + H * big - y0, x0 - left:x0 - left + W * big - x0]
    field[y0:y0 + s.shape[0], x0:x0 + s.shape[1]] = s
    k = np.clip((R + 9 - r) / 18, 0, 1)
    k = (k * k * (3 - 2 * k))[..., None]
    halo = np.exp(-np.maximum(r - R, 0) / 70)[..., None] * 0.2          # the sky's light on the dark
    out = field * k + (np.array([112, 96, 206], np.float32) * halo + np.array([5, 6, 11], np.float32)) * (1 - k)
    for radius, light in ((R + 20, 0.42), (R + 52, 0.16)):
        line = np.clip(1.4 - np.abs(r - radius), 0, 1)[..., None] * light
        out = out * (1 - line) + np.array([196, 206, 255], np.float32) * line
    im = Image.fromarray(np.clip(out, 0, 255).astype(np.uint8)).resize((W, H), Image.LANCZOS)
    for i, shape in enumerate(ev.make_remochi_shapes(92)):
        shape = shape if isinstance(shape, Image.Image) else Image.fromarray(shape)
        im.paste(shape, (CX + (i - 1) * 118 - shape.width // 2, CY - shape.height // 2), shape)
    d = ImageDraw.Draw(im)
    tracked(d, 72, 262, "PYXIS", ImageFont.truetype(ev.FONT_LIGHT, 104), 0.1, "white")
    tracked(d, 78, 392, a.name, ImageFont.truetype(ev.FONT_REGULAR, 38), 0.2, (150, 218, 255))
    d.text((78, 458), a.line, font=ImageFont.truetype(ev.FONT_REGULAR, 27), fill=(226, 226, 240))
    im.save(a.out)


main()
