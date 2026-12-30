#!/usr/bin/env python3
"""The cutting room: takes from stage.py + releases/*.json -> the film.

    promo/film/cut.py CONFIG [--out FILE] [--from S] [--to S] [--draft]
    promo/film/cut.py CONFIG --still S OUT.png

A shot plays a take with its slow motion taken out again: `map` pairs the
shot's beats with the take's seconds, and between two pairs the speed is even.
Where a film frame covers several of the take's pictures they are averaged over
half the frame's time, as a camera's shutter does. `camera` is beats, centre
(in Pyxis's pixels) and zoom. Times in the config are bars and beats, so every
cut and every sound is on the music.
"""
import argparse, bisect, functools, json, math, os, subprocess, sys, tempfile, wave
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import export_video as ev  # noqa: E402  (shapes, type and the closing card)

ROOT = HERE.parents[1]
TAKES = ROOT / "target/film/takes"
PX = 2                                          # take pixels in one of Pyxis's
WIDE, HIGH = 1440, 810
FPS = 60
RATE = 48000


def smoother(x):
    x = ev.clamp01(x)
    return x * x * x * (x * (6 * x - 15) + 10)


def expo_out(x):
    return 1 - 2 ** (-10 * ev.clamp01(x)) if x < 1 else 1.0


EASES = {"smooth": smoother, "out": expo_out, "linear": ev.clamp01, "in": lambda x: ev.clamp01(x) ** 3}


class Film:
    def __init__(self, path, size=None):
        self.cfg = json.loads(Path(path).read_text())
        self.beat = 60 / self.cfg["bpm"]
        self.w, self.h = size or tuple(self.cfg.get("size", (1920, 1080)))
        ev.W, ev.H = self.w, self.h
        self.shots = self.cfg["shots"]
        at = 0.0
        for s in self.shots:                    # lengths in beats, one after another
            s["start"] = at * self.beat
            at += s["beats"]
            s["end"] = at * self.beat
        self.seconds = at * self.beat

    # -- takes ----------------------------------------------------------------
    @functools.lru_cache(maxsize=None)
    def take(self, name):
        index = json.loads((TAKES / name / "take.json").read_text())
        zero = index["frames"][0][0]
        return [t - zero for t, _ in index["frames"]], [n for _, n in index["frames"]]

    @functools.lru_cache(maxsize=6)
    def picture(self, name, i):
        with Image.open(TAKES / name / self.take(name)[1][i]) as im:
            return im.convert("RGB")

    def played(self, name, t0, t1):
        """The take over [t0, t1): one picture, or up to four averaged."""
        times, _ = self.take(name)
        a = max(0, bisect.bisect_right(times, t0) - 1)
        b = max(a, bisect.bisect_left(times, t1) - 1)
        picks = sorted({round(a + (b - a) * k / 3) for k in range(4)}) if b > a else [a]
        if len(picks) == 1:
            return self.picture(name, a)
        total = np.zeros((*self.picture(name, picks[0]).size[::-1], 3), dtype=np.uint16)
        for i in picks:
            total += np.asarray(self.picture(name, i))
        return Image.fromarray((total // len(picks)).astype(np.uint8))

    @staticmethod
    def along(points, x, ease="linear"):
        """Between the points of [x, values…, ease?] around x."""
        if x <= points[0][0]:
            return [v for v in points[0][1:] if not isinstance(v, str)]
        for p, q in zip(points, points[1:]):
            if x <= q[0]:
                how = next((v for v in q[1:] if isinstance(v, str)), ease)
                k = EASES[how]((x - p[0]) / max(1e-9, q[0] - p[0]))
                P, Q = ([v for v in r[1:] if not isinstance(v, str)] for r in (p, q))
                return [u + (v - u) * k for u, v in zip(P, Q)]
        return [v for v in points[-1][1:] if not isinstance(v, str)]

    def frame_of(self, shot, beats):
        """A shot's picture at `beats` in, through its camera."""
        kind = shot.get("kind", "take")
        if kind == "device":
            return self.device(shot, beats)
        if kind == "end":
            return self.ending(shot, beats)
        step = 0.5 / FPS / self.beat
        t0, t1 = (self.along(shot["map"], b)[0] for b in (beats, beats + step))
        im = self.played(shot["take"], t0, t1)
        cx, cy, zoom = self.along(shot.get("camera", [[0, WIDE / 2, HIGH / 2, 1]]), beats, "smooth")
        wide = WIDE / zoom
        high = wide * self.h / self.w
        if high > HIGH / zoom + 1e-6 and shot.get("fit") != "width":     # an upright film shows a tall slice
            high = HIGH / zoom
            wide = high * self.w / self.h
        x = min(max(cx - wide / 2, 0), WIDE - wide)
        y = min(max(cy - high / 2, 0), HIGH - high)
        box = [v * PX for v in (x, y, x + wide, y + high)]
        how = Image.Resampling.LANCZOS if (box[2] - box[0]) < im.width * 0.98 else Image.Resampling.BICUBIC
        out = np.asarray(im.resize((self.w, self.h), how, box=box)).copy()
        if "dark" in shot:                      # [from, to] of the width: a real room falls into black there
            out = (out * self.falloff(*shot["dark"])).astype(np.uint8)
        return out

    @functools.lru_cache(maxsize=4)
    def falloff(self, a, b):
        k = np.clip((np.linspace(0, 1, self.w, dtype=np.float32) - a) / (b - a), 0, 1)
        return (1 - k * k * (3 - 2 * k))[None, :, None]

    # -- what is not a take -----------------------------------------------------
    def device(self, shot, beats):
        """The real device, once it is filmed (`clip`); its place until then."""
        out = np.zeros((self.h, self.w, 3), np.uint8)
        out[:] = (9, 10, 16)
        note = self.word(shot.get("note", "FILMED TONIGHT"), 30, 0.3, (105, 205, 255, 150))
        ev.paste_transformed_rgba(out, note, self.w / 2, self.h * 0.72)
        return out

    def ending(self, shot, beats):
        out = np.zeros((self.h, self.w, 3), np.uint8)
        assets = self.assets()
        ev.render_sting_scene(out, assets, beats * self.beat, 0.0, self.beat)
        k = smoother((beats - shot.get("line_at", 3)) / 1.5)
        if k > 0:
            line = self.word(self.cfg["line"], 46, 0.02, (70, 68, 78, 255), ev.FONT_LIGHT)
            ev.paste_transformed_rgba(out, line, self.w / 2, self.h / 2 + 150 + 14 * (1 - k), alpha_mult=k)
        return out

    @functools.lru_cache(maxsize=1)
    def assets(self):
        class A:
            pass
        a = A()
        a.shapes = ev.make_remochi_shapes(88)
        a.sting_wave = ev.make_circle_ring_sprite(360, (105, 205, 255, 210), 2.8)
        a.sting_title = self.word(self.cfg["title"], 62, 0.14, (20, 18, 24, 255), ev.FONT_LIGHT)
        return a

    @functools.lru_cache(maxsize=32)
    def word(self, text, size, track, colour, font=None):
        return ev.render_tracked_text(text, font or ev.FONT_REGULAR, size, track, tuple(colour))

    # -- titles: letters come out of a blur, one after another ------------------
    def titles(self, out, t):
        for title in self.cfg.get("titles", []):
            a, b = (v * self.beat for v in (title["at"], title["at"] + title["beats"]))
            if not a <= t < b:
                continue
            size, track = title.get("size", 76), title.get("track", 0.14)
            dark = title.get("ink") == "dark"
            ink = (24, 22, 30, 255) if dark else (255, 255, 255, 255)
            font = ImageFont.truetype(ev.FONT_LIGHT, size)
            widths = [font.getlength(c) + size * track for c in title["text"]]
            y, gone = title.get("y", self.h / 2), smoother((t - (b - 0.35)) / 0.35)
            x = title["left"] if "left" in title else title.get("x", self.w / 2) - (sum(widths) - size * track) / 2
            if title.get("shade"):
                k = title["shade"] * smoother((t - a) / 0.5) * (1 - gone)
                out[:] = (out * (1 - k * self.shade())).astype(np.uint8)
            for i, (c, w) in enumerate(zip(title["text"], widths)):
                k = expo_out((t - a - i * title.get("stagger", 0.022)) / 0.75)
                if c != " " and k > 0.004:
                    im = self.letter(c, size, ink, round((1 - k) * 12 + gone * 10))
                    ev.composite_rgba(out, im, x + w / 2 - size * track / 2, y + 16 * (1 - k) - 10 * gone, k * (1 - gone))
                x += w

    @functools.lru_cache(maxsize=1)
    def shade(self):
        """Darker towards the bottom, for a title there."""
        y = np.linspace(0, 1, self.h, dtype=np.float32)
        k = np.clip((y - 0.5) / 0.34, 0, 1)
        return (k * k * (3 - 2 * k))[:, None, None]

    @functools.lru_cache(maxsize=512)
    def letter(self, c, size, ink, blur):
        font = ImageFont.truetype(ev.FONT_LIGHT, size * 2)
        w = int(font.getlength(c)) + 120
        im = Image.new("RGBA", (w, size * 2 + 160), (*ink[:3], 0))
        glow = Image.new("L", im.size, 0)
        ImageDraw.Draw(glow).text((60, 80 - size * 0.2), c, font=font, fill=255)
        if ink[0] > 128:                         # a soft shadow keeps white readable over a picture
            shade = glow.filter(ImageFilter.GaussianBlur(14)).point(lambda v: int(v * 0.55))
            im = Image.merge("RGBA", (*Image.new("RGB", im.size, (6, 8, 18)).split(), shade))
        face = Image.merge("RGBA", (*Image.new("RGB", im.size, ink[:3]).split(), glow.filter(ImageFilter.GaussianBlur(blur * 2)) if blur else glow))
        im = Image.alpha_composite(im, face)
        return np.asarray(im.resize((im.width // 2, im.height // 2), Image.Resampling.LANCZOS))

    # -- a whole frame ----------------------------------------------------------
    def frame(self, n):
        t = n / FPS
        at = next((i for i, s in enumerate(self.shots) if t < s["end"] - 1e-9), len(self.shots) - 1)
        shot = self.shots[at]
        beats = (t - shot["start"]) / self.beat
        out = self.frame_of(shot, beats)
        into = shot.get("into")                 # {"fade": beats}: over the last picture of the shot before
        if into and at and beats < into["fade"]:
            before = self.shots[at - 1]
            old = self.frame_of(before, before["beats"] + beats)
            k = smoother(beats / into["fade"])
            out = (old * (1 - k) + out * k).astype(np.uint8)
        dim = shot.get("dim")                   # [[beats, 0..1], …]
        if dim and (k := self.along(dim, beats, "smooth")[0]) > 0.002:
            out = (out * (1 - k)).astype(np.uint8)
        self.titles(out, t)
        return out

    # -- sound --------------------------------------------------------------------
    def sound(self, path):
        n = int(round(self.seconds * RATE))
        music, own, duck = np.zeros((n, 2), np.float32), np.zeros((n, 2), np.float32), np.zeros(n, np.float32)
        a = self.cfg["audio"]
        track, bar = ev.load_audio_48k_stereo(Path(a["track"])), 4 * self.beat
        for piece in a["pieces"]:               # beats in the film, bars of the track
            i, j = int(piece["at"] * self.beat * RATE), int((a["downbeat"] + piece["bar"] * bar) * RATE)
            long = int(piece["bars"] * bar * RATE)
            cut = track[j:j + long].copy()
            edge = int(0.006 * RATE)
            cut[:edge] *= np.linspace(0, 1, edge)[:, None]
            if rise := int(piece.get("rise", 0) * RATE):     # seconds the piece swells in over
                cut[:rise] *= (np.linspace(0, 1, rise) ** 2.2)[:, None]
            tail = int(piece.get("fade", 0.006) * RATE)
            cut[-tail:] *= np.linspace(1, 0, tail)[:, None]
            cut = cut[:n - i] * piece.get("gain", 1)
            music[i:i + len(cut)] += cut
        for cue in a["cues"]:
            s = ev.load_audio_48k_stereo(Path(a["sounds"]) / f"{cue['play']}.wav") * 10 ** (cue.get("db", 0) / 20)
            if "seconds" in cue:
                s = s[:int(cue["seconds"] * RATE)].copy()
                s[-RATE // 4:] *= np.linspace(1, 0, RATE // 4)[:, None]
            i = int(round(cue["at"] * self.beat * RATE))
            s = s[:max(0, n - i)]
            own[i:i + len(s)] += s
            level = np.abs(s).max(axis=1)
            duck[i:i + len(s)] = np.maximum(duck[i:i + len(s)], np.minimum(1, level * 6))
        # The music steps back while Pyxis is heard: quick to go, slow to return.
        step = RATE // 200
        env, now = np.zeros(n // step + 2, np.float32), 0.0
        for k in range(len(env)):
            want = float(duck[k * step:(k + 1) * step].max(initial=0))
            now += (want - now) * (0.5 if want > now else 0.03)
            env[k] = now
        gain = 10 ** (-a.get("duck_db", 5) * np.interp(np.arange(n), np.arange(len(env)) * step, env) / 20)
        mix = music * gain[:, None].astype(np.float32) * 10 ** (a.get("music_db", 0) / 20) + own
        peak = float(np.abs(mix).max())
        mix *= min(1.0, 0.94 / peak)
        with wave.open(str(path), "wb") as w:
            w.setnchannels(2), w.setsampwidth(2), w.setframerate(RATE)
            w.writeframes((mix * 32767).astype(np.int16).tobytes())
        return peak


FILM = None


def begin(path, size):
    global FILM
    FILM = Film(path, size)


def work(n):
    return FILM.frame(n).tobytes()


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("config", type=Path)
    p.add_argument("--out", type=Path)
    p.add_argument("--from", dest="start", type=float, default=0)
    p.add_argument("--to", type=float)
    p.add_argument("--draft", action="store_true", help="every second frame, quick encode")
    p.add_argument("--still", nargs=2, metavar=("S", "PNG"))
    p.add_argument("--workers", type=int, default=9)
    a = p.parse_args()
    film = Film(a.config)
    if a.still:
        Image.fromarray(film.frame(int(float(a.still[0]) * FPS))).save(a.still[1])
        return
    out = a.out or HERE.parent / film.cfg["out"]
    frames = range(int(a.start * FPS), int((min(a.to, film.seconds) if a.to else film.seconds) * FPS), 2 if a.draft else 1)
    with tempfile.TemporaryDirectory(dir=ROOT / "target/film") as tmp:
        sound = Path(tmp) / "sound.wav"
        print(f"{film.seconds:.2f} s, sound peak {film.sound(sound):.2f}", flush=True)
        if a.start or a.to:
            with wave.open(str(sound)) as w:
                kept = (w.setpos(int(a.start * RATE)), w.readframes(int(len(frames) * frames.step / FPS * RATE)))[1]
            with wave.open(str(sound), "wb") as w:
                w.setnchannels(2), w.setsampwidth(2), w.setframerate(RATE), w.writeframes(kept)
        fps = FPS // frames.step
        enc = subprocess.Popen(
            ["gst-launch-1.0", "-e", "-q", "fdsrc", "fd=0", "!", "queue", "!", "rawvideoparse", f"width={film.w}", f"height={film.h}", "format=rgb",
             f"framerate={fps}/1", "!", "videoconvert", "!", "video/x-raw,format=I420,colorimetry=bt709", "!", "x264enc", "pass=qual",
             f"quantizer={24 if a.draft else 17}", "bitrate=40000",      # the cap, 2048 if not said: skies turned to blocks
             "psy-tune=grain",
             "option-string=aq-mode=3",
             f"speed-preset={'veryfast' if a.draft else 'slow'}", f"key-int-max={fps}", "!",
             "video/x-h264,profile=high", "!", "h264parse", "!", "queue", "!", "mux.", "filesrc", f"location={sound}", "!", "wavparse", "!", "audioconvert", "!",
             "avenc_aac", "bitrate=256000", "!", "aacparse", "!", "queue", "!", "mux.", "mp4mux", "name=mux", "faststart=true", "!", "filesink", f"location={out}"],
            stdin=subprocess.PIPE)
        with Pool(a.workers, begin, (a.config, None)) as pool:
            for i, data in enumerate(pool.imap(work, frames, chunksize=4)):
                enc.stdin.write(data)
                if i % 300 == 299:
                    print(f"{i + 1}/{len(frames)}", flush=True)
        enc.stdin.close()
        if enc.wait():
            sys.exit("the encoder failed")
    print(f"{out} ({out.stat().st_size / 1e6:.1f} MB)")


if __name__ == "__main__":
    main()
