#!/usr/bin/env python3
"""Draw the brand files (brand/*.svg).

    python3 brand/render.py [--font Lato-Light.ttf]

Also the square icon as SVG, PNG, ICO and ICNS, and the card shown when a page
is shared (these need Pillow).

They are the last picture of the boot animation (promo/export_video.py), at
rest: the three shapes in their row and PYXIS under them. The proportions are
the film's, in its px at 1920 wide. The letters are Lato Light (SIL OFL) as
outlines, so no file needs the font.
"""
import argparse, struct
from pathlib import Path

HERE = Path(__file__).resolve().parent
BOX = 88 / 64            # the film's px per unit of a shape's 64-unit drawing
PITCH = 136              # centre to centre
EM, TRACK = 34, 0.36     # the wordmark
DROP = 96 + 32           # from the shapes' centre to the letters' centre
COLOURS = {"t": ("#ffb80d", "#5d4305"), "s": ("#69cdff", "#33647c"), "c": ("#ff4a4a", "#a12c2c")}


class Font:
    """Just enough TrueType for five capitals."""

    def __init__(self, path):
        self.d = Path(path).read_bytes()
        n = struct.unpack(">H", self.d[4:6])[0]
        self.t = {self.d[12 + i * 16:16 + i * 16].decode(): struct.unpack(">II", self.d[20 + i * 16:28 + i * 16]) for i in range(n)}
        head = self.t["head"][0]
        self.em = self.u(">H", head + 18)
        self.long = self.u(">h", head + 50)
        self.metrics = self.u(">H", self.t["hhea"][0] + 34)
        at = self.t["cmap"][0]
        for i in range(self.u(">H", at + 2)):
            sub = at + self.u(">I", at + 8 + i * 8)
            if self.u(">H", sub) == 4:
                self.cmap = sub

    def u(self, f, at):
        return struct.unpack(f, self.d[at:at + struct.calcsize(f)])[0]

    def glyph(self, c):
        s, code = self.cmap, ord(c)
        n = self.u(">H", s + 6) // 2
        for i in range(n):
            if self.u(">H", s + 14 + i * 2) >= code:
                start = self.u(">H", s + 16 + (n + i) * 2)
                delta = self.u(">H", s + 16 + (2 * n + i) * 2)
                ro = s + 16 + (3 * n + i) * 2
                off = self.u(">H", ro)
                return (code + delta) % 65536 if not off else (self.u(">H", ro + off + (code - start) * 2) + delta) % 65536

    def advance(self, g):
        return self.u(">H", self.t["hmtx"][0] + min(g, self.metrics - 1) * 4)

    def contours(self, g):
        loca, glyf = self.t["loca"][0], self.t["glyf"][0]
        at = glyf + (self.u(">I", loca + g * 4) if self.long else self.u(">H", loca + g * 2) * 2)
        n = self.u(">h", at)
        assert n >= 0, "a composite glyph"
        ends = [self.u(">H", at + 10 + i * 2) for i in range(n)]
        p = at + 10 + n * 2
        p += 2 + self.u(">H", p)
        flags = []
        while len(flags) <= ends[-1]:
            f = self.d[p]; p += 1
            flags.append(f)
            if f & 8:
                flags += [f] * self.d[p]; p += 1
        axes = []
        for short, same in ((2, 16), (4, 32)):
            v, out = 0, []
            for f in flags:
                if f & short:
                    v += self.d[p] if f & same else -self.d[p]; p += 1
                elif not f & same:
                    v += self.u(">h", p); p += 2
                out.append(v)
            axes.append(out)
        pts = [(x, y, f & 1) for x, y, f in zip(*axes, flags)]
        return [pts[a:b + 1] for a, b in zip([0] + [e + 1 for e in ends], ends)]


def path(contour, put):
    """Quadratics with their implied points."""
    pts = []
    for i, a in enumerate(contour):
        b = contour[(i + 1) % len(contour)]
        pts.append(a)
        if not a[2] and not b[2]:
            pts.append(((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 1))
    k = next(i for i, p in enumerate(pts) if p[2])
    pts = pts[k:] + pts[:k + 1]
    out, i = "M%g %g" % put(*pts[0][:2]), 1
    while i < len(pts):
        if pts[i][2]:
            out += "L%g %g" % put(*pts[i][:2]); i += 1
        else:
            out += "Q%g %g %g %g" % (*put(*pts[i][:2]), *put(*pts[i + 1][:2])); i += 2
    return out + "Z"


def word(font, cx, cy):
    """The letters centred on (cx, cy): (path, width, height)."""
    k = EM / font.em
    x, glyphs = 0, []
    for c in "PYXIS":
        g = font.glyph(c)
        glyphs.append((x, font.contours(g)))
        x += font.advance(g) * k + EM * TRACK
    ink = [(gx + px * k, -py * k) for gx, cs in glyphs for ct in cs for px, py, _ in ct]
    x0, x1 = min(p[0] for p in ink), max(p[0] for p in ink)
    y0, y1 = min(p[1] for p in ink), max(p[1] for p in ink)
    dx, dy = cx - (x0 + x1) / 2, cy - (y0 + y1) / 2
    d = "".join(path(ct, lambda px, py, gx=gx: (round(gx + px * k + dx, 2), round(-py * k + dy, 2))) for gx, cs in glyphs for ct in cs)
    return d, x1 - x0, y1 - y0


def shapes(cx, cy, one=None, pitch=PITCH):
    """The row about (cx, cy). `one`: a single colour, without outlines."""
    out = []
    for i, kind in enumerate("tsc"):
        fill, line = (one, None) if one else COLOURS[kind]
        style = f'fill="{fill}"' + (f' stroke="{line}" stroke-width="2" stroke-linejoin="round"' if line else "")
        form = {"t": '<path d="M8 14H56L32 54Z" ', "s": '<rect x="11" y="11" width="42" height="42" rx="6" ',
                "c": '<circle cx="32" cy="32" r="22" '}[kind]
        out.append(f'  <g transform="translate({cx + (i - 1) * pitch - 44:g} {cy - 44:g}) scale({BOX:g})">{form}{style}/></g>')
    return "\n".join(out)


def write(name, w, h, body, label):
    (HERE / name).write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:g} {h:g}" role="img" aria-label="{label}">\n{body}\n</svg>\n')


# The square icon: the row on the splash's black, on a waterdrop tile. A
# square has no room for the row's own spacing, so the shapes stand closer.
TILE, NEAR = 256, 70
RADII = (64, 16, 64, 64)


def tile():
    tl, tr, br, bl = RADII
    n = TILE
    d = f"M{tl} 0H{n - tr}A{tr} {tr} 0 0 1 {n} {tr}V{n - br}A{br} {br} 0 0 1 {n - br} {n}H{bl}A{bl} {bl} 0 0 1 0 {n - bl}V{tl}A{tl} {tl} 0 0 1 {tl} 0Z"
    return f'  <path fill="#000" d="{d}"/>\n' + shapes(n / 2, n / 2, pitch=NEAR)


def picture(w, h, cx, cy, pitch, k, ground=None, radii=None):
    """The row as pixels, for the raster files. `k`: px per film px."""
    from PIL import Image, ImageDraw
    a = 4
    im = Image.new("RGBA", (w * a, h * a), ground or (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    if radii:
        # Four quarter discs and the cross between them.
        W, H = w * a - 1, h * a - 1
        r = [x * k * a for x in radii]
        d.polygon([(r[0], 0), (W - r[1], 0), (W, r[1]), (W, H - r[2]), (W - r[2], H), (r[3], H), (0, H - r[3]), (0, r[0])], fill="#000")
        for (x, y), q in zip(((0, 0), (W - 2 * r[1], 0), (W - 2 * r[2], H - 2 * r[2]), (0, H - 2 * r[3])), r):
            d.ellipse((x, y, x + 2 * q, y + 2 * q), fill="#000")
    u = BOX * k * a
    for i, kind in enumerate("tsc"):
        fill, line = COLOURS[kind]
        x, y = (cx + (i - 1) * pitch * k) * a, cy * a
        at = lambda px, py: (x + (px - 32) * u, y + (py - 32) * u)
        # The outline sits on the edge: the shape drawn a line wider, then narrower.
        for grow, colour in ((1, line), (-1, fill)):
            if kind == "t":
                # Offsetting the triangle's sides by one unit.
                gy = grow
                hyp = (40 * 40 + 24 * 24) ** 0.5
                gx, gt = grow * (hyp + 24) / 40, grow * (hyp / 24)
                d.polygon([at(8 - gx, 14 - gy), at(56 + gx, 14 - gy), at(32, 54 + gt)], fill=colour)
            elif kind == "s":
                d.rounded_rectangle((*at(11 - grow, 11 - grow), *at(53 + grow, 53 + grow)), (6 + grow) * u, fill=colour)
            else:
                d.ellipse((*at(10 - grow, 10 - grow), *at(54 + grow, 54 + grow)), fill=colour)
    return im.resize((w, h), Image.LANCZOS)


def raster(font):
    from PIL import Image, ImageDraw, ImageFont
    icon = lambda n: picture(n, n, n / 2, n / 2, NEAR, n / TILE, radii=RADII)
    for n in (32, 180, 512):
        icon(n).save(HERE / f"pyxis-icon-{n}.png", optimize=True)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    icon(256).save(HERE / "pyxis.ico", sizes=[(n, n) for n in sizes], append_images=[icon(n) for n in sizes[:-1]])
    icon(1024).save(HERE / "pyxis.icns", append_images=[icon(n) for n in (32, 64, 128, 256, 512)])
    # The share card: the logo on the splash's black.
    k = 1.6
    im = picture(1200, 630, 600, 260, PITCH, k, ground=(0, 0, 0, 255)).convert("RGB")
    d, f = ImageDraw.Draw(im), ImageFont.truetype(font, round(EM * k))
    step = [f.getlength(c) + EM * TRACK * k for c in "PYXIS"]
    x = 600 - (sum(step) - EM * TRACK * k) / 2
    for c, s in zip("PYXIS", step):
        d.text((x, 260 + DROP * k), c, font=f, fill="#f7f6f2", anchor="lm")
        x += s
    im.save(HERE / "pyxis-share-card.png", optimize=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--font", default="/usr/share/fonts/truetype/lato/Lato-Light.ttf")
    face = ap.parse_args().font
    font = Font(face)
    # Clear space all round: half a shape.
    pad = 30
    w, h = 2 * PITCH + 66 + 2 * pad, 60.5 + 2 * pad
    for name, one in (("pyxis-symbol.svg", None), ("pyxis-symbol-one-colour.svg", "currentColor")):
        write(name, w, h, shapes(w / 2, h / 2, one), "Pyxis")
    _, ww, wh = word(font, 0, 0)
    d, _, _ = word(font, ww / 2 + 12, wh / 2 + 12)
    write("pyxis-wordmark.svg", round(ww + 24, 2), round(wh + 24, 2), f'  <path fill="currentColor" d="{d}"/>', "Pyxis")
    tall = h + DROP - 30 + wh / 2
    for name, one, ink in (("pyxis-on-dark.svg", None, "#f7f6f2"), ("pyxis-on-light.svg", None, "#2a2620"),
                           ("pyxis-one-colour.svg", "currentColor", "currentColor")):
        d, _, _ = word(font, w / 2, h / 2 + DROP)
        write(name, w, round(tall, 2), shapes(w / 2, h / 2, one) + f'\n  <path fill="{ink}" d="{d}"/>', "Pyxis")
    write("pyxis-icon.svg", TILE, TILE, tile(), "Pyxis")
    raster(face)


if __name__ == "__main__":
    main()
