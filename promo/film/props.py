#!/usr/bin/env python3
"""Somebody lives here: Ada's files, notes, contacts and tasks on the film set.

    props.py [LOCAL:/remote …]   puts them there
    props.py --json DIR          writes film-<app>.json for a real device, as of now
"""
import base64, io, json, subprocess, sys, tarfile, time
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
NOW = 1806062400_000            # 2027-03-26, a Friday, near the equinox: as much day as night
MIN, DAY = 60_000, 86_400_000


def day(n):
    return time.strftime("%Y-%m-%d", time.localtime((NOW + n * DAY) / 1000))


def notes():
    rows = [
        ("Harbour walk", "Personal", True, 12 * MIN, "Low tide is at ten past four.\n\nBring the small lens. The light comes in under the bridge for about twenty minutes, and then it is gone until tomorrow.\n\nAsk Tomas about the boathouse key."),
        ("Things to build", "Ideas", True, 3 * 60 * MIN, "A lamp that knows when the sun is down.\nA drawer that closes itself.\nSomething with bells."),
        ("Studio meeting", "Work", False, 40 * MIN, "Three rooms, one colour each. Signs by Friday.\nMina brings the samples."),
        ("Bread, version 4", "Personal", False, 5 * 60 * MIN, "Less water. Longer sleep. 240 degrees, then 210."),
        ("Names for the boat", "Ideas", False, DAY + 90 * MIN, "Second Wind. Patience. Little Bear."),
        ("Window measurements", "General", False, 2 * DAY, "Kitchen 88 x 120. Stairs 60 x 140."),
        ("Books to find", "Personal", False, 4 * DAY, "The one with the lighthouse on the cover."),
    ]
    return {"notes": [{"id": f"n{i}", "title": t, "body": b, "pinned": p, "category": c, "updatedAt": NOW - ago}
                      for i, (t, c, p, ago, b) in enumerate(rows)]}


def contacts():
    rows = [("Ines Moreau", "Family", "", "", True), ("Tomas Lind", "Personal", "", "", True), ("Mina Okafor", "Work", "Northlight Studio", "Designer", True),
            ("Jonas Weber", "Work", "Northlight Studio", "Carpenter", False), ("Priya Raman", "Personal", "", "", False),
            ("Oskar Lind", "Family", "", "", False), ("Lea Fontaine", "Work", "Harbour Press", "Editor", False),
            ("Bea Santos", "Personal", "", "", False), ("Noor Haddad", "Work", "Harbour Press", "Photographer", False),
            ("Sam Ito", "Personal", "", "", False)]
    return {"contacts": [{"id": f"c{i}", "name": n, "email": f"{n.split()[0].lower()}@example.org", "phone": f"+1 555 01{i:02d}",
                          "starred": s, "category": c, "company": co, "jobTitle": j, "address": "12 Quay Street", "birthday": "",
                          "notes": "Always early.", "updatedAt": NOW} for i, (n, c, co, j, s) in enumerate(rows)]}


def tasks():
    rows = [("Send Mina the colours", "work", "high", day(0), False), ("Pick up the boathouse key", "personal", "medium", day(0), False),
            ("Order the oak", "work", "medium", day(1), False), ("Water the lemon tree", "personal", "low", day(0), False),
            ("Flour, salt, olives", "shopping", "none", day(1), False), ("Book the ferry", "personal", "high", day(3), False),
            ("Frame the harbour print", "inbox", "low", "", False), ("Call Ines", "personal", "medium", day(0), True),
            ("Sharpen the plane", "work", "low", "", True)]
    return {"tasks": [{"id": f"t{i}", "text": x, "done": d, "priority": p, "category": c, "notes": "", "createdAt": NOW - i * 3600_000,
                       **({"dueDate": due} if due else {})} for i, (x, c, p, due, d) in enumerate(rows)]}


def cover(size=160):
    """The cover for the promo's own track: the three shapes over an evening."""
    s = size * 4
    im = Image.new("RGB", (s, s))
    px = ImageDraw.Draw(im)
    for y in range(s):
        k = y / s
        px.line([(0, y), (s, y)], fill=tuple(int(a + (b - a) * k) for a, b in zip((30, 34, 82), (240, 128, 110))))
    glow = Image.new("RGB", (s, s))
    ImageDraw.Draw(glow).ellipse([s * .28, s * .5, s * .72, s * .94], fill=(255, 196, 120))
    im = Image.blend(im, Image.composite(glow, im, glow.convert("L")).filter(ImageFilter.GaussianBlur(s * .05)), .85)
    d, u = ImageDraw.Draw(im), s / 100
    d.polygon([(20 * u, 26 * u), (38 * u, 26 * u), (29 * u, 42 * u)], fill="#ffb80d")
    d.rounded_rectangle([42 * u, 26 * u, 58 * u, 42 * u], 2 * u, fill="#69cdff")
    d.ellipse([63 * u, 25 * u, 80 * u, 42 * u], fill="#ff4a4a")
    return im.resize((size, size), Image.Resampling.LANCZOS)


def files(tar):
    def add(path, data, mtime=NOW // 1000 - 7200, uid=1000):
        info = tarfile.TarInfo(path)
        info.size, info.mtime, info.uid, info.gid = len(data), mtime, uid, uid
        tar.addfile(info, io.BytesIO(data))
    home = "var/home/geckouser"
    sizes = {"Documents/Boathouse plan.pdf": 41, "Documents/Ferry times.txt": 1, "Documents/Letter to Ines.txt": 2, "Documents/Studio budget.csv": 6,
             "Pictures/Harbour at four.jpg": 30, "Pictures/Lemon tree.jpg": 24, "Pictures/Oak grain.jpg": 27, "Pictures/The bridge.jpg": 22,
             "Music/Harbour bells.ogg": 35, "Videos/First sail.mp4": 60, "Projects/lamp/sketch.svg": 3, "Projects/drawer/notes.txt": 1,
             "Shopping.txt": 1, "Welcome.txt": 1, "Boat names.txt": 1}
    dirs = sorted({str(Path(p).parent) for p in sizes} - {"."} | {"Projects"})
    for d in dirs:
        info = tarfile.TarInfo(f"{home}/{d}")
        info.type, info.mode, info.uid, info.gid, info.mtime = tarfile.DIRTYPE, 0o755, 1000, 1000, NOW // 1000 - 9000
        tar.addfile(info)
    for i, (p, kb) in enumerate(sizes.items()):
        add(f"{home}/{p}", b"\0" * kb * 997, NOW // 1000 - 3600 * (i * 7 + 2))
    for app, doc in (("notes", notes()), ("contacts", contacts()), ("tasks", tasks())):
        add(f"tmp/props/{app}.json", json.dumps(doc).encode())
    art = io.BytesIO()
    cover().save(art, "JPEG", quality=88)
    add("tmp/props/cover.txt", ("data:image/jpeg;base64," + base64.b64encode(art.getvalue()).decode()).encode())
    for extra in sys.argv[1:]:                       # LOCAL:/remote
        local, remote = extra.rsplit(":", 1)
        add(remote.lstrip("/"), Path(local).read_bytes(), uid=0)


if sys.argv[1:2] == ["--json"]:
    NOW = int(time.time()) * 1000
    for app, doc in (("notes", notes()), ("contacts", contacts()), ("tasks", tasks())):
        (Path(sys.argv[2]) / f"film-{app}.json").write_text(json.dumps(doc))
    sys.exit()

buf = io.BytesIO()
with tarfile.open(fileobj=buf, mode="w:xz") as tar:
    files(tar)
text = base64.b64encode(buf.getvalue()).decode()
print(f"{len(text) // 1024} KB of props")
cues = ["sh rm -f /tmp/p.b64"] + [f"sh echo {text[i:i + 3000]} >> /tmp/p.b64" for i in range(0, len(text), 3000)]
cues += ["sh base64 -d /tmp/p.b64 | xz -d | tar --warning=no-timestamp -xpf - -C / && for a in notes contacts tasks; do d=/var/lib/pyxis/data/org.pyxis.$a; "
         "cp /tmp/props/$a.json $d/$a.json && chown $(stat -c %u:%g $d) $d/$a.json && chmod 600 $d/$a.json; done; echo props''-in"]
subprocess.run([sys.executable, "-B", str(HERE / "cue.py")], input="\n".join(cues), text=True, check=True)
