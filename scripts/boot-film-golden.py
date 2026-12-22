#!/usr/bin/env python3
"""The boot animation's numbers, from the film itself.

    python3 scripts/boot-film-golden.py [--check]

Runs promo/export_video.py's render_flow_layer, the code that drew
promo/pyxis_boot_animation.mp4, and writes down where it put each sprite. The
result, evo/src/anim/reveal_golden.json, is what a test in
evo/src/anim/reveal.rs holds Evo's version to. Run it after changing the
choreography or the clicks. Needs numpy and Pillow.

Each entry is opacity, x, y (from the centre), scale x, scale y, turn.
"""
import json, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "promo"))
import export_video as film  # noqa: E402

OUT = ROOT / "evo/src/anim/reveal_golden.json"


class Sprites:
    pad_glow, core_orb, ring_primary, ring_shimmer, boot_wordmark = "pad", "core", "ring0", "ring1", "word"
    motes = [f"mote{i}" for i in range(6)]
    ripples = [f"ripple{i}" for i in range(3)]
    shapes = [f"shape{i}" for i in range(3)]
    halos = [f"halo{i}" for i in range(3)]


def main():
    boot = json.loads((ROOT / "promo/promo.config.json").read_text())["audio"]["boot"]
    drawn = {}

    def note(_canvas, name, cx, cy, sx, sy, turn, alpha):
        drawn[name] = [round(v, 4) + 0.0 for v in (alpha, cx - film.W / 2, cy - film.H / 2, sx, sy, turn)]

    film.paste_transformed_rgba = note
    film.Image = type("Image", (), {"fromarray": staticmethod(lambda name: name)})
    lines = []
    for i in range(121):
        drawn = {}
        film.render_flow_layer(None, Sprites, i / 60, True, boot["flowClicks"], boot["bloomStartSec"], 5.45)
        lines.append(json.dumps({"t": i / 60, **drawn}, separators=(",", ":")))
    text = "[\n" + ",\n".join(lines) + "\n]\n"
    if "--check" in sys.argv:
        if OUT.read_text() != text:
            sys.exit("reveal_golden.json is behind promo/export_video.py: run python3 scripts/boot-film-golden.py")
    else:
        OUT.write_text(text)


main()
