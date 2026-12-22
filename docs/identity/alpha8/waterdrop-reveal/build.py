#!/usr/bin/env python3
"""Build compare.html: the boot animation and the waterdrop reveal, side by
side, live, to Flow.

    cd evo && EVO_SHADER_DUMP=DIR cargo test --lib reveal
    python3 docs/identity/alpha8/waterdrop-reveal/build.py DIR DESKTOP.png

The film's half is Evo's own shader and numbers, dumped by the test. The
waterdrop's shader is read out of anim-reveal.rs here, and its `Look::at` is
repeated in the page's script.
"""
import base64, io, json, re, sys
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
dump, desktop = Path(sys.argv[1]), Path(sys.argv[2])


def uri(data, kind):
    return f"data:{kind};base64," + base64.b64encode(data).decode()


rows = []
for line in (dump / "reveal-film.txt").read_text().splitlines():
    _, *told = line.split(";")
    rows.append({t.split("=")[0]: [round(float(x), 4) for x in re.findall(r"-?\d[\d.e-]*", t.split("(", 1)[1])] for t in told})
old = (HERE / "anim-reveal.rs").read_text()
old = old[old.index("REVEAL_SHADER: &str = concat!("):]
parts = re.findall(r'r#"(.*?)"#', old, re.S)[:2]
radii = re.search(r'macro_rules! radii_glsl.*?r#"(.*?)"#', (ROOT / "evo/src/shell/identity.rs").read_text(), re.S)[1]
buf = io.BytesIO()
Image.open(desktop).convert("RGB").save(buf, "JPEG", quality=88)
word = (ROOT / "brand/pyxis-wordmark.svg").read_text().replace("currentColor", "#f7f6f2")
page = (HERE / "page.html").read_text()
for key, value in {
    "__FILM__": json.dumps((dump / "reveal-film.frag").read_text()),
    "__ROWS__": json.dumps(rows, separators=(",", ":")),
    "__DROP__": json.dumps(parts[0] + radii + parts[1]),
    "__DESK__": uri(buf.getvalue(), "image/jpeg"),
    "__WORD__": uri(word.encode(), "image/svg+xml"),
    "__FLOW__": uri((ROOT / "promo/audio/boot.mp3").read_bytes(), "audio/mpeg"),
}.items():
    page = page.replace(key, value)
(HERE / "compare.html").write_text(page)
