#!/usr/bin/env python3
"""
Deterministic Config-Driven 1920x1080 60fps MP4 Exporter for Pyxis Promos & Boot Animations.

Reads promo.config.json (or any --config <path>), decodes audio & 60fps capture clips via
GStreamer, composites Lumen optics & Remochi identity in Pillow/NumPy, and encodes MP4.
"""

import argparse
import math
import subprocess
import sys
import tempfile
import time
import wave
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from promo_config import (
    DEFAULT_CONFIG_PATH,
    DEFAULT_FLOW_CLICKS,
    PROMO_DIR,
    hex_to_rgb,
    hex_to_rgba,
    load_config,
    resolve_media_path,
    resolve_output_path,
)

# Canvas & Frame Constants
W, H = 1920, 1080
FPS = 60

# Viewport (16:10 uncropped 1280x800 desktop centered in 1920x1080)
VP_W, VP_H = 1556, 972
VP_X, VP_Y = (W - VP_W) // 2, (H - VP_H) // 2  # (182, 54)
VP_FRAME_BYTES = VP_W * VP_H * 3

# System Lato Typography Paths
FONT_LIGHT = "/usr/share/fonts/truetype/lato/Lato-Light.ttf"
FONT_REGULAR = "/usr/share/fonts/truetype/lato/Lato-Regular.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/lato/Lato-Bold.ttf"
FONT_BOLD_ITALIC = "/usr/share/fonts/truetype/lato/Lato-BoldItalic.ttf"

ORBIT_BASE_DEG = [-150.0, -30.0, 90.0]


# ---------------------------------------------------------------------------
# Math & Easing
# ---------------------------------------------------------------------------

def clamp01(v: float) -> float:
    return 0.0 if v < 0.0 else 1.0 if v > 1.0 else v


def smoothstep(v: float) -> float:
    x = clamp01(v)
    return x * x * (3.0 - 2.0 * x)


def ease_out_cubic(v: float) -> float:
    x = clamp01(v)
    return 1.0 - (1.0 - x) ** 3


def ease_in_out_cubic(v: float) -> float:
    x = clamp01(v)
    return 4.0 * x * x * x if x < 0.5 else 1.0 - ((-2.0 * x + 2.0) ** 3) / 2.0


def ease_out_quint(v: float) -> float:
    x = clamp01(v)
    return 1.0 - (1.0 - x) ** 5


def cubic_bezier_ease(t: float, x1: float, y1: float, x2: float, y2: float) -> float:
    """Evaluate 1D CSS cubic-bezier(x1, y1, x2, y2) at progress t in [0, 1]."""
    t = clamp01(t)
    if t <= 0.0:
        return 0.0
    if t >= 1.0:
        return 1.0
    u = t
    for _ in range(6):
        inv = 1.0 - u
        x = 3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
        dx = 3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
        if abs(dx) < 1e-6:
            break
        u = clamp01(u - (x - t) / dx)
    inv = 1.0 - u
    return 3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u


def ease_lumen(t: float) -> float:
    return cubic_bezier_ease(t, 0.22, 1.0, 0.36, 1.0)


def ease_snap(t: float) -> float:
    return cubic_bezier_ease(t, 0.16, 1.0, 0.3, 1.0)


# ---------------------------------------------------------------------------
# Sample-Accurate Audio Mixer (48 kHz Stereo Float32 -> Int16 WAV)
# ---------------------------------------------------------------------------

def _decode_audio_gstreamer(path: Path) -> np.ndarray:
    """Decode any audio file (.mp3, .flac, .ogg, .m4a, etc.) to 48 kHz stereo float32."""
    cmd = [
        "gst-launch-1.0",
        "-q",
        "filesrc",
        f"location={path}",
        "!",
        "decodebin",
        "!",
        "audioconvert",
        "!",
        "audioresample",
        "!",
        "audio/x-raw,format=S16LE,rate=48000,channels=2",
        "!",
        "fdsink",
        "fd=1",
    ]
    res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    if res.returncode != 0 or len(res.stdout) == 0:
        err = res.stderr.decode(errors="replace")
        raise RuntimeError(f"Failed to decode audio {path} via GStreamer: {err}")
    usable = (len(res.stdout) // 4) * 4
    arr = np.frombuffer(res.stdout[:usable], dtype=np.int16).astype(np.float32) / 32768.0
    return arr.reshape(-1, 2)


def load_audio_48k_stereo(path: Path) -> np.ndarray:
    """Load WAV natively when 16-bit PCM, falling back to GStreamer decodebin for other formats."""
    if path.suffix.lower() == ".wav":
        try:
            with wave.open(str(path), "rb") as w:
                sr = w.getframerate()
                nc = w.getnchannels()
                sw = w.getsampwidth()
                nframes = w.getnframes()
                if sw == 2:
                    raw = w.readframes(nframes)
                    arr = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
                    arr = arr.reshape(-1, nc)
                    if nc == 1:
                        arr = np.repeat(arr, 2, axis=1)
                    elif nc > 2:
                        arr = arr[:, :2]
                    if sr != 48000:
                        new_len = int(round(len(arr) * (48000.0 / sr)))
                        x_old = np.linspace(0.0, 1.0, len(arr), endpoint=False)
                        x_new = np.linspace(0.0, 1.0, new_len, endpoint=False)
                        out = np.empty((new_len, 2), dtype=np.float32)
                        out[:, 0] = np.interp(x_new, x_old, arr[:, 0])
                        out[:, 1] = np.interp(x_new, x_old, arr[:, 1])
                        return out
                    return arr
        except wave.Error:
            pass
    return _decode_audio_gstreamer(path)


def trim_leading_mp3_silence(samples: np.ndarray, sr: int = 48000) -> np.ndarray:
    """Trim LAME CBR encoder padding (<120ms) when decoding directly from compressed boot MP3."""
    win = max(1, int(sr * 0.001))
    max_samples = min(len(samples) - win, int(sr * 0.12))
    for i in range(0, max_samples, win):
        rms = float(np.sqrt(np.mean((0.5 * (samples[i : i + win, 0] + samples[i : i + win, 1])) ** 2)))
        if rms > 0.008:
            return samples[i:]
    return samples


def build_mixed_wav(cfg: dict, cfg_dir: Path, mode: str, out_wav: Path, duration_sec: float) -> None:
    """Mix boot sound, backing track, and configured SFX cues sample-accurately at 48 kHz."""
    sr = 48000
    total_samples = int(round(duration_sec * sr))
    mix = np.zeros((total_samples, 2), dtype=np.float32)

    boot_cfg = cfg["audio"]["boot"]
    boot_path = resolve_media_path(boot_cfg, cfg_dir, prefer_source=True)
    flow = load_audio_48k_stereo(boot_path)
    if boot_path.suffix.lower() == ".mp3":
        flow = trim_leading_mp3_silence(flow, sr)

    if mode == "boot":
        n = min(len(flow), total_samples)
        mix[:n] += flow[:n]
        fade_n = min(int(0.05 * sr), total_samples)
        if fade_n > 0:
            mix[-fade_n:] *= np.linspace(1.0, 0.0, fade_n, dtype=np.float32)[:, None]
    else:
        boot_end_sec = float(boot_cfg.get("endSec", 4.0))
        boot_fade_sec = float(boot_cfg.get("fadeStartSec", 3.7))
        n_flow = min(len(flow), int(round(boot_end_sec * sr)))
        if n_flow > 0:
            flow_seg = flow[:n_flow].copy()
            t0 = int(round(boot_fade_sec * sr))
            if n_flow > t0 >= 0:
                fade = np.linspace(1.0, 0.0, n_flow - t0, dtype=np.float32)[:, None]
                flow_seg[t0:n_flow] *= fade
            mix[:n_flow] += flow_seg

        track_cfg = cfg["audio"]["track"]
        track_path = resolve_media_path(track_cfg, cfg_dir, prefer_source=True)
        promo = load_audio_48k_stereo(track_path)
        track_start_sec = float(track_cfg.get("startSec", cfg["scenes"][0]["startSec"]))
        start_promo = max(0, int(round(track_start_sec * sr)))
        n_promo = min(len(promo), max(0, total_samples - start_promo))
        if n_promo > 0:
            promo_seg = promo[:n_promo].copy()
            track_fade_sec = float(cfg["timing"].get("trackFadeStartSec", duration_sec - 2.5))
            fade_offset = max(0, int(round((track_fade_sec - track_start_sec) * sr)))
            if n_promo > fade_offset:
                fade = np.linspace(1.0, 0.0, n_promo - fade_offset, dtype=np.float32)[:, None]
                promo_seg[fade_offset:n_promo] *= fade
            mix[start_promo : start_promo + n_promo] += promo_seg

        sfx_map = {s["id"]: s for s in cfg["audio"].get("sfx", [])}
        for scene in cfg["scenes"]:
            overlay = scene.get("buttonOverlay")
            if overlay and overlay.get("sfxId"):
                sfx_id = overlay["sfxId"]
                sfx_entry = sfx_map.get(sfx_id)
                if sfx_entry is None:
                    raise KeyError(f"Scene {scene['id']!r} references unknown sfxId {sfx_id!r}")
                sfx_samples = load_audio_48k_stereo(resolve_media_path(sfx_entry, cfg_dir, prefer_source=True))
                at_sample = max(0, int(round(float(overlay["activeAtSec"]) * sr)))
                n_sfx = min(len(sfx_samples), max(0, total_samples - at_sample))
                if n_sfx > 0:
                    mix[at_sample : at_sample + n_sfx] += sfx_samples[:n_sfx]

    pcm = np.clip(mix, -1.0, 1.0)
    pcm_i16 = (pcm * 32767.0).astype(np.int16)
    out_wav.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(out_wav), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(sr)
        w.writeframes(pcm_i16.tobytes())


# ---------------------------------------------------------------------------
# Streaming 60fps Video Clip Decoder
# ---------------------------------------------------------------------------

class ClipStream:
    """Streams decoded 1556x972 RGB frames from any video container via GStreamer."""

    def __init__(self, path: Path, skip_frames: int = 0, loop: bool = False):
        self.path = path
        self.skip_frames = skip_frames
        self.loop = loop
        self.proc = None
        self.last_frame = None
        self.ended = False

    def _open(self) -> None:
        self.close()
        cmd = [
            "gst-launch-1.0",
            "-q",
            "filesrc",
            f"location={self.path}",
            "!",
            "decodebin",
            "!",
            "videoconvert",
            "!",
            "videoscale",
            "method=lanczos",
            "!",
            f"video/x-raw,format=RGB,width={VP_W},height={VP_H}",
            "!",
            "fdsink",
            "fd=1",
        ]
        self.proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        for _ in range(self.skip_frames):
            buf = self._read_exact(VP_FRAME_BYTES)
            if buf is None:
                break

    def _read_exact(self, nbytes: int) -> bytes | None:
        if not self.proc or not self.proc.stdout:
            return None
        chunks = []
        remaining = nbytes
        while remaining > 0:
            chunk = self.proc.stdout.read(remaining)
            if not chunk:
                return None
            chunks.append(chunk)
            remaining -= len(chunk)
        return b"".join(chunks)

    def next_frame(self) -> np.ndarray:
        if self.proc is None:
            self._open()
        if self.ended and not self.loop:
            return self.last_frame
        raw = self._read_exact(VP_FRAME_BYTES)
        if raw is None:
            if self.loop:
                self._open()
                raw = self._read_exact(VP_FRAME_BYTES)
            if raw is None:
                self.ended = True
                if self.last_frame is not None:
                    return self.last_frame
                return np.zeros((VP_H, VP_W, 3), dtype=np.uint8)
        frame = np.frombuffer(raw, dtype=np.uint8).reshape((VP_H, VP_W, 3))
        self.last_frame = frame
        return frame

    def close(self) -> None:
        if self.proc is not None:
            try:
                if self.proc.stdout:
                    self.proc.stdout.close()
                self.proc.terminate()
                self.proc.wait(timeout=2)
            except Exception:
                try:
                    self.proc.kill()
                except Exception:
                    pass
            self.proc = None


# ---------------------------------------------------------------------------
# Sprite & Graphics Builders (Supersampled, Closest-Side Gradients, Zero Blur)
# ---------------------------------------------------------------------------

def composite_rgba(dst_rgb: np.ndarray, sprite_rgba: np.ndarray, cx: float, cy: float, alpha_mult: float = 1.0) -> None:
    """Fast vectorized RGBA over RGB compositing centered at (cx, cy)."""
    if alpha_mult <= 0.002:
        return
    sh, sw = sprite_rgba.shape[:2]
    x0 = int(round(cx - sw * 0.5))
    y0 = int(round(cy - sh * 0.5))
    x1 = x0 + sw
    y1 = y0 + sh

    dx0 = max(0, x0)
    dy0 = max(0, y0)
    dx1 = min(W, x1)
    dy1 = min(H, y1)
    if dx0 >= dx1 or dy0 >= dy1:
        return

    sx0 = dx0 - x0
    sy0 = dy0 - y0
    sx1 = sx0 + (dx1 - dx0)
    sy1 = sy0 + (dy1 - dy0)

    sub = sprite_rgba[sy0:sy1, sx0:sx1]
    a = sub[:, :, 3:4].astype(np.float32) * (alpha_mult / 255.0)
    inv_a = 1.0 - a
    region = dst_rgb[dy0:dy1, dx0:dx1].astype(np.float32)
    dst_rgb[dy0:dy1, dx0:dx1] = np.clip(
        region * inv_a + sub[:, :, :3].astype(np.float32) * a, 0.0, 255.0
    ).astype(np.uint8)


def paste_transformed_rgba(
    dst_rgb: np.ndarray,
    sprite_pil: Image.Image,
    cx: float,
    cy: float,
    scale_x: float = 1.0,
    scale_y: float = 1.0,
    rotate_deg: float = 0.0,
    alpha_mult: float = 1.0,
) -> None:
    """Resize/rotate an RGBA PIL sprite smoothly and composite onto dst_rgb."""
    if alpha_mult <= 0.002 or scale_x <= 0.01 or scale_y <= 0.01:
        return
    img = sprite_pil
    if abs(scale_x - 1.0) > 0.003 or abs(scale_y - 1.0) > 0.003:
        nw = max(2, int(round(img.width * scale_x)))
        nh = max(2, int(round(img.height * scale_y)))
        img = img.resize((nw, nh), Image.Resampling.BILINEAR)
    if abs(rotate_deg) > 0.05:
        img = img.rotate(-rotate_deg, resample=Image.Resampling.BILINEAR, expand=True)
    composite_rgba(dst_rgb, np.asarray(img), cx, cy, alpha_mult)


def make_radial_sprite(w: int, h: int, stops: list[tuple[float, tuple[int, int, int, int]]]) -> np.ndarray:
    """Generate a smooth closest-side radial-gradient RGBA sprite with zero edge clipping."""
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    nx = (xx + 0.5 - w * 0.5) / (w * 0.5)
    ny = (yy + 0.5 - h * 0.5) / (h * 0.5)
    r = np.sqrt(nx * nx + ny * ny)

    pos = np.array([s[0] for s in stops], dtype=np.float32)
    out = np.zeros((h, w, 4), dtype=np.uint8)
    for c in range(4):
        vals = np.array([s[1][c] for s in stops], dtype=np.float32)
        out[:, :, c] = np.clip(np.interp(r, pos, vals), 0.0, 255.0).astype(np.uint8)
    return out


def make_waterdrop_mask(w: int, h: int, radii: tuple[int, int, int, int]) -> np.ndarray:
    """4x supersampled waterdrop alpha mask (tl, tr, br, bl) -> float32 (h, w, 1)."""
    ss = 4
    sw, sh = w * ss, h * ss
    tl, tr, br, bl = [r * ss for r in radii]
    mask = Image.new("L", (sw, sh), 0)
    d = ImageDraw.Draw(mask)
    d.rectangle([tl, 0, sw - tr, sh], fill=255)
    d.rectangle([0, tl, sw, sh - bl], fill=255)
    d.rectangle([tl, 0, sw - tr, sh - br], fill=255)
    d.rectangle([bl, tl, sw, sh - br], fill=255)
    d.pieslice([0, 0, tl * 2, tl * 2], 180, 270, fill=255)
    d.pieslice([sw - tr * 2, 0, sw, tr * 2], 270, 360, fill=255)
    d.pieslice([sw - br * 2, sh - br * 2, sw, sh], 0, 90, fill=255)
    d.pieslice([0, sh - bl * 2, bl * 2, sh], 90, 180, fill=255)
    d.rectangle([tl, 0, sw - tr, max(tl, tr)], fill=255)
    d.rectangle([bl, sh - max(bl, br), sw - br, sh], fill=255)
    d.rectangle([0, tl, max(tl, bl), sh - bl], fill=255)
    d.rectangle([sw - max(tr, br), tr, sw, sh - br], fill=255)
    small = mask.resize((w, h), Image.Resampling.LANCZOS)
    return (np.asarray(small, dtype=np.float32) / 255.0)[:, :, None]


def make_waterdrop_border(
    w: int, h: int, radii: tuple[int, int, int, int], color: tuple[int, int, int, int], width_px: float = 1.5
) -> np.ndarray:
    """Render an anti-aliased waterdrop outline RGBA sprite."""
    outer = make_waterdrop_mask(w, h, radii)[:, :, 0]
    iw, ih = max(2, w - int(round(width_px * 2))), max(2, h - int(round(width_px * 2)))
    ir = tuple(max(1, int(round(r - width_px))) for r in radii)
    inner_small = make_waterdrop_mask(iw, ih, ir)[:, :, 0]
    inner = np.zeros((h, w), dtype=np.float32)
    ox = (w - iw) // 2
    oy = (h - ih) // 2
    inner[oy : oy + ih, ox : ox + iw] = inner_small
    ring_alpha = np.clip(outer - inner, 0.0, 1.0)
    rgba = np.zeros((h, w, 4), dtype=np.uint8)
    rgba[:, :, 0] = color[0]
    rgba[:, :, 1] = color[1]
    rgba[:, :, 2] = color[2]
    rgba[:, :, 3] = np.clip(ring_alpha * color[3], 0.0, 255.0).astype(np.uint8)
    return rgba


def make_remochi_shapes(size_px: int = 86) -> list[Image.Image]:
    """4x supersampled Remochi Triangle (#ffb80d), Square (#69cdff), Circle (#ff4a4a)."""
    ss = 4
    S = size_px * ss
    k = S / 64.0
    shapes = []

    tri = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    dt = ImageDraw.Draw(tri)
    pts = [(8 * k, 14 * k), (56 * k, 14 * k), (32 * k, 54 * k)]
    dt.polygon(pts, fill=(255, 184, 13, 255))
    dt.line(pts + [pts[0]], fill=(93, 67, 5, 255), width=max(2, int(round(2.0 * k))), joint="curve")
    shapes.append(tri.resize((size_px, size_px), Image.Resampling.LANCZOS))

    sq = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ds = ImageDraw.Draw(sq)
    ds.rounded_rectangle(
        [11 * k, 11 * k, 53 * k, 53 * k],
        radius=6 * k,
        fill=(105, 205, 255, 255),
        outline=(51, 100, 124, 255),
        width=max(2, int(round(2.0 * k))),
    )
    shapes.append(sq.resize((size_px, size_px), Image.Resampling.LANCZOS))

    ci = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    dc = ImageDraw.Draw(ci)
    dc.ellipse(
        [10 * k, 10 * k, 54 * k, 54 * k],
        fill=(255, 74, 74, 255),
        outline=(161, 44, 44, 255),
        width=max(2, int(round(2.0 * k))),
    )
    shapes.append(ci.resize((size_px, size_px), Image.Resampling.LANCZOS))
    return shapes


def make_circle_ring_sprite(size_px: int, color: tuple[int, int, int, int], stroke_px: float) -> Image.Image:
    """4x supersampled crisp circle outline for concentric Lumen rings / click ripples."""
    ss = 4
    S = size_px * ss
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    pad = int(round(stroke_px * ss))
    d.ellipse([pad, pad, S - pad - 1, S - pad - 1], outline=color, width=max(2, int(round(stroke_px * ss))))
    return img.resize((size_px, size_px), Image.Resampling.LANCZOS)


def render_tracked_text(
    text: str,
    font_path: str,
    font_size: int,
    tracking_em: float,
    color_rgba: tuple[int, int, int, int],
    shadow: bool = False,
) -> Image.Image:
    """Render tracked typography cleanly at 2x supersampling."""
    ss = 2
    fsize = font_size * ss
    font = ImageFont.truetype(font_path, fsize)
    tracking_px = fsize * tracking_em

    advances = [font.getlength(ch) for ch in text]
    total_w = sum(advances) + tracking_px * max(0, len(text) - 1)
    pad = 48 * ss
    cw = int(math.ceil(total_w)) + pad * 2
    ch = int(math.ceil(fsize * 1.6)) + pad * 2

    layer = Image.new("RGBA", (cw, ch), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    x = float(pad)
    y = float(pad)
    for idx, ch_str in enumerate(text):
        if shadow:
            draw.text((x, y + 4 * ss), ch_str, font=font, fill=(0, 0, 0, 150))
        draw.text((x, y), ch_str, font=font, fill=color_rgba)
        x += advances[idx] + tracking_px

    bbox = layer.getbbox()
    if bbox:
        bx0 = max(0, bbox[0] - 4)
        by0 = max(0, bbox[1] - 4)
        bx1 = min(cw, bbox[2] + 4)
        by1 = min(ch, bbox[3] + 4)
        layer = layer.crop((bx0, by0, bx1, by1))

    out_w = max(2, layer.width // ss)
    out_h = max(2, layer.height // ss)
    return layer.resize((out_w, out_h), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# Config-Driven Pre-built Assets Container
# ---------------------------------------------------------------------------

class Assets:
    def __init__(self, cfg: dict) -> None:
        self.shapes = make_remochi_shapes(88)
        self.halos = [
            make_radial_sprite(280, 280, [
                (0.0, (255, 184, 13, 138)),
                (0.26, (255, 184, 13, 74)),
                (0.54, (255, 184, 13, 28)),
                (0.76, (255, 184, 13, 8)),
                (0.98, (255, 184, 13, 0)),
            ]),
            make_radial_sprite(280, 280, [
                (0.0, (105, 205, 255, 142)),
                (0.26, (105, 205, 255, 78)),
                (0.54, (105, 205, 255, 30)),
                (0.76, (105, 205, 255, 8)),
                (0.98, (105, 205, 255, 0)),
            ]),
            make_radial_sprite(280, 280, [
                (0.0, (255, 74, 74, 138)),
                (0.26, (255, 74, 74, 74)),
                (0.54, (255, 74, 74, 28)),
                (0.76, (255, 74, 74, 8)),
                (0.98, (255, 74, 74, 0)),
            ]),
        ]
        self.ripples = [
            make_circle_ring_sprite(160, (255, 184, 13, 255), 2.0),
            make_circle_ring_sprite(160, (105, 205, 255, 255), 2.0),
            make_circle_ring_sprite(160, (255, 74, 74, 255), 2.0),
        ]
        self.core_orb = Image.fromarray(
            make_radial_sprite(180, 180, [
                (0.0, (255, 255, 255, 250)),
                (0.32, (255, 232, 175, 184)),
                (0.64, (105, 205, 255, 88)),
                (0.84, (255, 74, 74, 20)),
                (0.98, (0, 0, 0, 0)),
            ])
        )
        self.pad_glow = Image.fromarray(
            make_radial_sprite(1100, 820, [
                (0.0, (255, 224, 168, 62)),
                (0.34, (130, 198, 255, 42)),
                (0.62, (105, 205, 255, 20)),
                (0.82, (105, 205, 255, 5)),
                (0.98, (0, 0, 0, 0)),
            ])
        )
        self.ring_primary = make_circle_ring_sprite(320, (247, 246, 242, 220), 2.2)
        self.ring_shimmer = make_circle_ring_sprite(320, (105, 205, 255, 200), 1.6)
        self.sting_wave = make_circle_ring_sprite(360, (105, 205, 255, 210), 2.8)

        mote_colors = [
            (255, 184, 13),
            (255, 217, 138),
            (247, 246, 242),
            (105, 205, 255),
            (155, 224, 255),
            (255, 74, 74),
        ]
        self.motes = [
            Image.fromarray(
                make_radial_sprite(28, 28, [
                    (0.0, (*col, 255)),
                    (0.28, (*col, 190)),
                    (0.65, (*col, 50)),
                    (0.98, (*col, 0)),
                ])
            )
            for col in mote_colors
        ]

        # Soft contrast scrim for titles
        self.scrim = make_radial_sprite(1400, 520, [
            (0.0, (10, 12, 18, 145)),
            (0.55, (10, 12, 18, 65)),
            (0.98, (10, 12, 18, 0)),
        ])

        # Impact flash sprite
        self.impact_flash = Image.fromarray(
            make_radial_sprite(1400, 1400, [
                (0.0, (255, 255, 255, 245)),
                (0.38, (255, 238, 198, 158)),
                (0.70, (105, 205, 255, 56)),
                (0.98, (255, 255, 255, 0)),
            ])
        )

        # Diagonal Settle Glint strip
        glint_w, glint_h = 520, VP_H + 200
        gx = np.linspace(-1.0, 1.0, glint_w, dtype=np.float32)[None, :]
        ga = np.exp(-((gx / 0.34) ** 2)) * 56.0
        glint_arr = np.zeros((glint_h, glint_w, 4), dtype=np.uint8)
        glint_arr[:, :, :3] = 255
        glint_arr[:, :, 3] = np.clip(np.broadcast_to(ga, (glint_h, glint_w)), 0, 255).astype(np.uint8)
        self.glint_pil = Image.fromarray(glint_arr).rotate(-22, resample=Image.Resampling.BILINEAR, expand=True)

        # Shared Remochi brackets
        self.bracket_l_white = render_tracked_text("(", FONT_BOLD, 66, 0.0, (255, 255, 255, 255))
        self.bracket_r_white = render_tracked_text(")", FONT_BOLD, 66, 0.0, (255, 255, 255, 255))
        self.bracket_l_blue = render_tracked_text("(", FONT_BOLD, 66, 0.0, (105, 205, 255, 255))
        self.bracket_r_blue = render_tracked_text(")", FONT_BOLD, 66, 0.0, (105, 205, 255, 255))

        # Per-scene backgrounds, borders, titles, and optional Remochi ( BUTTON ) overlays
        vp_radii = (22, 5, 22, 22)
        self.vp_mask = make_waterdrop_mask(VP_W, VP_H, vp_radii)
        self.vp_borders = {"finale": make_waterdrop_border(VP_W, VP_H, vp_radii, (255, 255, 255, 220), 2.0)}
        self.ambient_bgs = {}
        self.scene_titles = {}
        self.button_overlays = {}

        for scene in cfg["scenes"]:
            sid = scene["id"]
            stops = [
                (float(s["pos"]), hex_to_rgba(s["color"], float(s["alpha"])))
                for s in scene["ambientStops"]
            ]
            bg = np.full((H, W, 3), (5, 6, 10), dtype=np.uint8)
            glow = make_radial_sprite(W, W, stops)
            composite_rgba(bg, glow, W * 0.5, H * 0.5, 0.9)
            self.ambient_bgs[sid] = bg

            br, bg_c, bb = hex_to_rgb(scene["borderColor"])
            self.vp_borders[sid] = make_waterdrop_border(VP_W, VP_H, vp_radii, (br, bg_c, bb, 110), 1.5)

            if scene.get("title"):
                self.scene_titles[sid] = render_tracked_text(
                    str(scene["title"]), FONT_LIGHT, 74, 0.14, (255, 255, 255, 255), shadow=True
                )

            overlay = scene.get("buttonOverlay")
            if overlay and overlay.get("label"):
                label_pil = render_tracked_text(
                    str(overlay["label"]), FONT_BOLD_ITALIC, 44, 0.04, (255, 255, 255, 255)
                )
                pill_w = max(320, label_pil.width + 168)
                pill_h = 118
                pill_mask = make_waterdrop_mask(pill_w, pill_h, (20, 5, 20, 20))
                pill_bg = np.zeros((pill_h, pill_w, 4), dtype=np.uint8)
                pill_bg[:, :, 0] = 20
                pill_bg[:, :, 1] = 22
                pill_bg[:, :, 2] = 31
                pill_bg[:, :, 3] = np.clip(pill_mask[:, :, 0] * 212.0, 0, 255).astype(np.uint8)
                pill_border = make_waterdrop_border(pill_w, pill_h, (20, 5, 20, 20), (255, 255, 255, 52), 1.2)
                pill_pil = Image.alpha_composite(Image.fromarray(pill_bg), Image.fromarray(pill_border))
                pulse_ring = Image.fromarray(
                    make_waterdrop_border(pill_w + 20, pill_h + 20, (22, 6, 22, 22), (105, 205, 255, 240), 2.5)
                )
                self.button_overlays[sid] = {
                    "label": label_pil,
                    "pill": pill_pil,
                    "pulse_ring": pulse_ring,
                }

        release = cfg["release"]
        self.sting_title = render_tracked_text(
            str(release["stingTitle"]), FONT_LIGHT, 62, 0.14, (20, 18, 24, 255), shadow=False
        )
        self.boot_wordmark = render_tracked_text(
            str(release["bootWordmark"]), FONT_LIGHT, 34, 0.36, (247, 246, 242, 235), shadow=False
        )


# ---------------------------------------------------------------------------
# Scene Renderers
# ---------------------------------------------------------------------------

def render_flow_layer(
    canvas: np.ndarray,
    assets: Assets,
    t: float,
    boot_only: bool,
    flow_clicks: list[float],
    flow_bloom_start: float,
    boot_only_dur: float,
) -> None:
    bt = max(0.0, t - flow_bloom_start)
    fade_start = max(2.0, boot_only_dur - 0.80)
    boot_fade_out = 1.0 - smoothstep((t - fade_start) / 0.70) if boot_only else 1.0

    step_deg = 360.0 / max(1, len(flow_clicks))
    ratchet_deg = 0.0
    for c in flow_clicks:
        dt = t - c
        if dt >= 0.0:
            ratchet_deg += step_deg * ease_out_cubic(clamp01(dt / 0.052))

    orbit_progress = ratchet_deg / 360.0
    orbit_radius = (76.0 * 1.28) * (1.0 - ease_in_out_cubic(clamp01(orbit_progress / 0.94)))

    merge_in = smoothstep((t - 0.40) / 0.18)
    emerge_out = smoothstep((t - flow_bloom_start) / 0.16)
    core_dip = math.sin(clamp01((t - 0.50) / 0.20) * math.pi)

    unfurl = ease_out_quint(clamp01((t - 0.60) / 0.66)) if t > 0.60 else 0.0
    liquid_stretch = math.sin(clamp01((t - 0.60) / 0.48) * math.pi) if t > 0.60 else 0.0
    breath = math.sin(clamp01(bt / 0.72) * math.pi) * 0.08 if bt > 0.0 else 0.0
    row_spacing = 136.0
    y_lift = (-32.0 * smoothstep(bt / 0.70)) if boot_only else 0.0

    bloom_rhodes = (min(1.0, bt / 0.12) * math.exp(-bt / 1.45)) if bt > 0.0 else 0.0
    bloom_pad = (smoothstep(bt / 0.60) * math.exp(-max(0.0, bt - 0.35) / 1.85)) if bt > 0.0 else 0.0
    float_blend = smoothstep((t - 0.80) / 0.58)

    cx0, cy0 = W * 0.5, H * 0.5

    if bt > 0.0:
        pad_alpha = clamp01(bloom_pad * 0.92 * boot_fade_out)
        pad_scale = 0.78 + 0.44 * smoothstep(bt / 0.75) - 0.10 * smoothstep((bt - 1.2) / 2.6)
        paste_transformed_rgba(canvas, assets.pad_glow, cx0, cy0 + y_lift, pad_scale, pad_scale, 0.0, pad_alpha)

        p_dur = 2.07
        if bt <= p_dur:
            p = bt / p_dur
            p_alpha = math.sin(min(1.0, p / 0.18) * (math.pi * 0.5)) * (1.0 - p) * 0.62 * boot_fade_out
            p_scale = 0.25 + 2.7 * ease_out_cubic(p)
            paste_transformed_rgba(canvas, assets.ring_primary, cx0, cy0 + y_lift, p_scale, p_scale, 0.0, clamp01(p_alpha))

        st = bt - 0.11
        s_dur = 2.21
        if 0.0 < st <= s_dur:
            sp = st / s_dur
            s_alpha = math.sin(min(1.0, sp / 0.20) * (math.pi * 0.5)) * (1.0 - sp) * 0.42 * boot_fade_out
            s_scale = 0.20 + 3.25 * ease_out_cubic(sp)
            paste_transformed_rgba(canvas, assets.ring_shimmer, cx0, cy0 + y_lift, s_scale, s_scale, 0.0, clamp01(s_alpha))

        m_dur = 2.25
        for m, mote_pil in enumerate(assets.motes):
            mt = bt - m * 0.045
            if 0.0 < mt <= m_dur:
                mp = mt / m_dur
                pan = (m / (len(assets.motes) - 1)) * 2.0 - 1.0
                mx = cx0 + pan * (108.0 + 166.0 * ease_out_cubic(mp))
                arc_sign = -1.0 if m % 2 == 0 else 1.0
                my = cy0 + y_lift + arc_sign * (22.0 + 48.0 * math.sin(mp * math.pi)) - 18.0 * mp
                m_alpha = math.sin(min(1.0, mp / 0.22) * (math.pi * 0.5)) * (1.0 - mp) * 0.85 * boot_fade_out
                m_scale = 0.7 + 0.85 * math.sin(mp * math.pi)
                paste_transformed_rgba(canvas, mote_pil, mx, my, m_scale, m_scale, 0.0, clamp01(m_alpha))

    if 0.48 <= t <= 0.94:
        if t <= 0.62:
            f_in = smoothstep((t - 0.48) / 0.14)
            c_scale = 0.25 + 1.1 * f_in
            c_alpha = f_in * boot_fade_out
        else:
            f_out = smoothstep((t - 0.62) / 0.30)
            c_scale = 1.35 + 0.60 * f_out
            c_alpha = (1.0 - f_out) * boot_fade_out
        paste_transformed_rgba(canvas, assets.core_orb, cx0, cy0 + y_lift, c_scale, c_scale, 0.0, clamp01(c_alpha))

    float_phases = [0.0, 1.85, 3.70]
    float_freqs = [1.85, 1.62, 1.74]
    base_levels = [0.0, 0.44, 0.66, 0.85, 1.0]

    for s in range(3):
        first_click = flow_clicks[s] if s < len(flow_clicks) else 0.0
        if t < first_click:
            continue

        base_angle = math.radians(ORBIT_BASE_DEG[s] + ratchet_deg)
        orb_x = math.cos(base_angle) * orbit_radius
        orb_y = math.sin(base_angle) * orbit_radius

        base_opacity = 0.0
        knock = 0.0
        latest_dt = -1.0
        for k in range(4):
            idx = s + k * 3
            if idx >= len(flow_clicks):
                break
            dt = t - flow_clicks[idx]
            if dt >= 0.0:
                step_t = smoothstep(dt / 0.026)
                base_opacity = base_levels[k] + (base_levels[k + 1] - base_levels[k]) * step_t
                gain_w = 0.55 + (idx / len(flow_clicks)) * 0.45
                knock += min(1.0, dt / 0.006) * math.exp(-dt / 0.056) * gain_w
                latest_dt = dt

        clamped_knock = min(1.25, knock)
        merge_dim = 1.0 - 0.42 * core_dip * (1.0 - emerge_out * 0.5)
        total_opacity = (
            (base_opacity + (1.0 - base_opacity) * smoothstep(bt / 0.24) if bt > 0.0 else base_opacity)
            * merge_dim
            * boot_fade_out
        )

        rad_x = math.cos(base_angle) * 15.0 * clamped_knock * (1.0 - unfurl) * (1.0 - merge_in * 0.5)
        rad_y = (math.sin(base_angle) * 15.0 * (1.0 - unfurl) - 11.0 * unfurl) * clamped_knock
        float_y = float_blend * math.sin(t * float_freqs[s] + float_phases[s]) * 9.5
        float_rot = float_blend * math.sin(t * (float_freqs[s] * 0.8) + float_phases[s]) * (1.8 if s == 1 else -1.4)

        target_x = (s - 1) * row_spacing
        target_y = y_lift
        sx = cx0 + orb_x + (target_x - orb_x) * unfurl + rad_x
        sy = cy0 + orb_y + (target_y - orb_y) * unfurl + rad_y + float_y

        spin_deg = 0.0
        if s == 1:
            for k in range(4):
                idx = 1 + k * 3
                if idx >= len(flow_clicks):
                    break
                dt = t - flow_clicks[idx]
                if dt >= 0.0:
                    spin_deg += 22.5 * ease_out_cubic(clamp01(dt / 0.055))
        elif s == 0:
            spin_deg = -6.0 * clamped_knock * (1.0 - unfurl)

        base_scale = (
            0.84 + 0.16 * unfurl - 0.16 * core_dip + breath + 0.20 * clamped_knock + 0.05 * bloom_pad
        ) * (0.95 + 0.05 * boot_fade_out)
        scale_x = base_scale * (1.0 + 0.24 * liquid_stretch)
        scale_y = base_scale * (1.0 - 0.14 * liquid_stretch)
        tilt = spin_deg + float_rot

        halo_alpha = clamp01((clamped_knock * 0.80 + bloom_rhodes * 0.36 + bloom_pad * 0.34) * boot_fade_out)
        halo_scale = 0.72 + 0.36 * clamped_knock + 0.40 * bloom_pad
        paste_transformed_rgba(canvas, Image.fromarray(assets.halos[s]), sx, sy, halo_scale, halo_scale, 0.0, halo_alpha)

        if 0.0 <= latest_dt <= 0.24:
            rp = latest_dt / 0.24
            r_alpha = math.sin(min(1.0, rp / 0.18) * (math.pi * 0.5)) * (1.0 - rp) * 0.78 * boot_fade_out
            r_scale = 0.45 + 1.15 * ease_out_cubic(rp)
            paste_transformed_rgba(canvas, assets.ripples[s], sx, sy, r_scale, r_scale, 0.0, clamp01(r_alpha))

        paste_transformed_rgba(canvas, assets.shapes[s], sx, sy, scale_x, scale_y, tilt, clamp01(total_opacity))

    if boot_only:
        wt = max(0.0, t - 1.0)
        w_in = smoothstep(wt / 0.85)
        w_y = cy0 + (112.0 - 16.0 * ease_out_cubic(clamp01(wt / 0.95)))
        w_alpha = clamp01(w_in * 0.92 * boot_fade_out)
        paste_transformed_rgba(canvas, assets.boot_wordmark, cx0, w_y, 1.0, 1.0, 0.0, w_alpha)


def render_title_flash(canvas: np.ndarray, title_pil: Image.Image, dt: float, flash_duration_sec: float) -> None:
    if dt < 0.0 or dt > flash_duration_sec:
        return
    p = dt / flash_duration_sec
    if p < 0.18:
        u = ease_lumen(p / 0.18)
        alpha = u
        dy = 16.0 * (1.0 - u)
        sc = 0.95 + 0.05 * u
    elif p < 0.78:
        alpha = 1.0
        dy = 0.0
        sc = 1.0
    else:
        u = ease_lumen((p - 0.78) / 0.22)
        alpha = 1.0 - u
        dy = -12.0 * u
        sc = 1.0 + 0.02 * u
    paste_transformed_rgba(canvas, title_pil, W * 0.5, H * 0.5 + dy, sc, sc, 0.0, clamp01(alpha))


def render_button_overlay(
    canvas: np.ndarray,
    assets: Assets,
    scene: dict,
    t: float,
    scene_end_sec: float,
    beat_sec: float,
    finale_buildup_sec: float,
) -> None:
    sid = scene["id"]
    if sid not in assets.button_overlays:
        return
    st = float(scene["startSec"])
    if t < st or t >= scene_end_sec:
        return

    parts = assets.button_overlays[sid]
    active_at = float(scene["buttonOverlay"]["activeAtSec"])

    enter_u = ease_lumen(clamp01((t - st) / beat_sec))
    overlay_alpha = enter_u
    overlay_y = H * 0.5 + 18.0 * (1.0 - enter_u)
    overlay_scale = 0.96 + 0.04 * enter_u

    if t >= finale_buildup_sec and finale_buildup_sec < scene_end_sec:
        bu = cubic_bezier_ease((t - finale_buildup_sec) / 0.820, 0.32, 0.0, 0.67, 0.0)
        overlay_scale *= 1.0 + 0.08 * bu

    act_u = ease_snap(clamp01((t - active_at) / 0.28)) if t >= active_at else 0.0
    if t >= active_at:
        overlay_scale *= 1.0 + 0.05 * act_u

    cx = W * 0.5
    cy = overlay_y

    if active_at <= t <= active_at + 0.82:
        pu = ease_lumen((t - active_at) / 0.82)
        p_alpha = 0.85 * (1.0 - pu)
        p_scale = (0.96 + 0.59 * pu) * overlay_scale
        paste_transformed_rgba(canvas, parts["pulse_ring"], cx, cy, p_scale, p_scale, 0.0, clamp01(p_alpha))

    paste_transformed_rgba(canvas, parts["pill"], cx, cy, overlay_scale, overlay_scale, 0.0, overlay_alpha)

    label_pil = parts["label"]
    spread = 10.0 * act_u * overlay_scale
    lbl_half_w = label_pil.width * 0.5 * overlay_scale
    brk_offset = lbl_half_w + 26.0 * overlay_scale + spread

    paste_transformed_rgba(
        canvas, label_pil, cx, cy - 2.0 * overlay_scale, overlay_scale, overlay_scale, 0.0, overlay_alpha
    )
    if act_u < 1.0:
        paste_transformed_rgba(
            canvas, assets.bracket_l_white, cx - brk_offset, cy - 5.0 * overlay_scale, overlay_scale, overlay_scale, 0.0, overlay_alpha * (1.0 - act_u)
        )
        paste_transformed_rgba(
            canvas, assets.bracket_r_white, cx + brk_offset, cy - 5.0 * overlay_scale, overlay_scale, overlay_scale, 0.0, overlay_alpha * (1.0 - act_u)
        )
    if act_u > 0.0:
        paste_transformed_rgba(
            canvas, assets.bracket_l_blue, cx - brk_offset, cy - 5.0 * overlay_scale, overlay_scale, overlay_scale, 0.0, overlay_alpha * act_u
        )
        paste_transformed_rgba(
            canvas, assets.bracket_r_blue, cx + brk_offset, cy - 5.0 * overlay_scale, overlay_scale, overlay_scale, 0.0, overlay_alpha * act_u
        )

        bar_p = clamp01((t - active_at) / beat_sec)
        bar_ease = ease_snap(bar_p)
        bar_scale_x = 1.06 * bar_ease if bar_p < 0.55 else 1.06 - 0.06 * smoothstep((bar_p - 0.55) / 0.45)
        bar_w = max(4, int(round(label_pil.width * bar_scale_x * overlay_scale)))
        bar_h = max(3, int(round(5 * overlay_scale)))
        bar_img = Image.new("RGBA", (bar_w, bar_h), (105, 205, 255, int(round(255 * overlay_alpha))))
        paste_transformed_rgba(canvas, bar_img, cx, cy + 28.0 * overlay_scale, 1.0, 1.0, 0.0, 1.0)


def render_sting_scene(canvas: np.ndarray, assets: Assets, t: float, sting_at_sec: float, beat_sec: float) -> None:
    dt = t - sting_at_sec
    if dt < 0.34:
        pu = ease_snap(dt / 0.34)
        radius = (0.02 + 1.33 * pu) * 0.6 * max(W, H)
        portal_mask = Image.new("L", (W, H), 0)
        dp = ImageDraw.Draw(portal_mask)
        dp.ellipse([W * 0.5 - radius, H * 0.5 - radius, W * 0.5 + radius, H * 0.5 + radius], fill=255)
        pm = (np.asarray(portal_mask, dtype=np.float32) / 255.0)[:, :, None]
        canvas[:] = np.clip(canvas.astype(np.float32) * (1.0 - pm) + 255.0 * pm, 0.0, 255.0).astype(np.uint8)
    else:
        canvas.fill(255)

    wt = dt - 0.06
    if 0.0 <= wt <= 0.92:
        wu = ease_lumen(wt / 0.92)
        w_alpha = 0.85 * (1.0 - wu)
        w_scale = 0.25 + 4.3 * wu
        paste_transformed_rgba(canvas, assets.sting_wave, W * 0.5, H * 0.5, w_scale, w_scale, 0.0, clamp01(w_alpha))

    row_spacing = 128.0
    target_y = H * 0.5 - 58.0
    shape_delays = [0.04, 0.09, 0.14]
    shape_durs = [0.46, 0.44, 0.46]
    start_dx = [-56.0, 0.0, 56.0]
    start_dy = [-28.0, -34.0, -28.0]
    start_rot = [-18.0, 0.0, 0.0]

    for s in range(3):
        st = dt - shape_delays[s]
        if st < 0.0:
            continue
        p = clamp01(st / shape_durs[s])
        if p < 0.65:
            u = ease_snap(p / 0.65)
            dx = start_dx[s] * (1.0 - u)
            dy = start_dy[s] * (1.0 - u)
            sc = 0.35 + 0.74 * u
            rot = start_rot[s] * (1.0 - u)
            al = u
        else:
            u = smoothstep((p - 0.65) / 0.35)
            dx, dy, rot, al = 0.0, 0.0, 0.0, 1.0
            sc = 1.09 - 0.09 * u
        paste_transformed_rgba(
            canvas, assets.shapes[s], W * 0.5 + (s - 1) * row_spacing + dx, target_y + dy, sc, sc, rot, al
        )

    tt = dt - 0.18
    if tt >= 0.0:
        tu = ease_lumen(clamp01(tt / (beat_sec * 1.8)))
        ty = H * 0.5 + 54.0 + 18.0 * (1.0 - tu)
        tsc = 0.96 + 0.04 * tu
        paste_transformed_rgba(canvas, assets.sting_title, W * 0.5, ty, tsc, tsc, 0.0, tu)


# ---------------------------------------------------------------------------
# Main Export Pipeline
# ---------------------------------------------------------------------------

def export_sequence(
    cfg: dict,
    cfg_dir: Path,
    mode: str,
    out_path: Path,
    keyframes_dir: Path | None = None,
) -> Path:
    timing = cfg["timing"]
    bpm = float(timing["bpm"])
    beat_sec = 60.0 / bpm
    video_crossfade_sec = float(timing["videoCrossfadeMs"]) / 1000.0
    flash_duration_sec = beat_sec * float(timing["titleFlashBeats"])
    sting_at_sec = float(timing["stingAtSec"])
    finale_buildup_sec = sting_at_sec - float(timing["finaleLeadBeats"]) * beat_sec
    boot_only_dur = float(timing["bootOnlyDurationSec"])
    duration_sec = boot_only_dur if mode == "boot" else float(timing["durationSec"])
    total_frames = int(round(duration_sec * FPS))

    boot_cfg = cfg["audio"]["boot"]
    flow_clicks = [float(x) for x in boot_cfg.get("flowClicks", DEFAULT_FLOW_CLICKS)]
    flow_bloom_start = float(boot_cfg.get("bloomStartSec", 0.58))

    scenes = cfg["scenes"]
    kick_sec = float(scenes[0]["startSec"])

    print(f"[{mode}] Preparing audio mix ({duration_sec:.2f}s @ {bpm:g} BPM)...")
    assets = Assets(cfg)

    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tf:
        mixed_wav = Path(tf.name)

    clips: dict[str, ClipStream] = {}
    if mode == "promo":
        for scene in scenes:
            clip_path = resolve_media_path(scene, cfg_dir, prefer_source=False)
            skip_frames = int(round(float(scene.get("startOffsetSec", 0.0)) * FPS))
            clips[scene["id"]] = ClipStream(clip_path, skip_frames=skip_frames, loop=bool(scene.get("loop", False)))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    enc_proc = None
    try:
        build_mixed_wav(cfg, cfg_dir, mode, mixed_wav, duration_sec)

        enc_cmd = [
            "gst-launch-1.0",
            "-e",
            "-q",
            "fdsrc",
            "fd=0",
            "!",
            "rawvideoparse",
            f"width={W}",
            f"height={H}",
            "format=rgb",
            f"framerate={FPS}/1",
            "!",
            "videoconvert",
            "!",
            "video/x-raw,format=I420",
            "!",
            "x264enc",
            "pass=qual",
            "quantizer=18",
            "speed-preset=medium",
            "key-int-max=60",
            "!",
            "h264parse",
            "!",
            "mux.",
            "filesrc",
            f"location={mixed_wav}",
            "!",
            "wavparse",
            "!",
            "audioconvert",
            "!",
            "audioresample",
            "!",
            "audio/x-raw,rate=48000,channels=2",
            "!",
            "avenc_aac",
            "bitrate=256000",
            "!",
            "aacparse",
            "!",
            "mux.",
            "mp4mux",
            "name=mux",
            "faststart=true",
            "!",
            "filesink",
            f"location={out_path}",
        ]
        print(f"[{mode}] Encoding {total_frames} frames ({W}x{H}@{FPS}fps) -> {out_path}")
        enc_proc = subprocess.Popen(enc_cmd, stdin=subprocess.PIPE, stderr=subprocess.PIPE)

        keyframe_targets = {}
        if keyframes_dir and mode == "promo":
            keyframes_dir.mkdir(parents=True, exist_ok=True)
            for kt in [0.60, 1.50, kick_sec + 1.0, sting_at_sec - 3.7, sting_at_sec + 1.0]:
                if 0.0 <= kt < duration_sec:
                    keyframe_targets[int(round(kt * FPS))] = keyframes_dir / f"promo_{kt:.2f}s.png"

        t0_wall = time.monotonic()
        active_scene = None
        prev_scene = None
        prev_last_frame = None
        crossfade_start = -1.0

        for frame_idx in range(total_frames):
            t = frame_idx / float(FPS)

            if mode == "boot":
                canvas = np.zeros((H, W, 3), dtype=np.uint8)
                render_flow_layer(canvas, assets, t, True, flow_clicks, flow_bloom_start, boot_only_dur)
            else:
                if t < kick_sec:
                    canvas = np.zeros((H, W, 3), dtype=np.uint8)
                    render_flow_layer(canvas, assets, t, False, flow_clicks, flow_bloom_start, boot_only_dur)
                elif t < sting_at_sec:
                    desired = scenes[0]["id"]
                    for scene in scenes:
                        if t >= float(scene["startSec"]):
                            desired = scene["id"]

                    if desired != active_scene:
                        if active_scene is not None:
                            prev_scene = active_scene
                            prev_last_frame = clips[prev_scene].last_frame
                            clips[prev_scene].close()
                        crossfade_start = t
                        active_scene = desired

                    canvas = assets.ambient_bgs[active_scene].copy()
                    cur_frame = clips[active_scene].next_frame()

                    if (
                        prev_scene is not None
                        and prev_last_frame is not None
                        and (t - crossfade_start) < video_crossfade_sec
                    ):
                        alpha_new = ease_lumen((t - crossfade_start) / video_crossfade_sec)
                        vp_rgb = np.clip(
                            prev_last_frame.astype(np.float32) * (1.0 - alpha_new)
                            + cur_frame.astype(np.float32) * alpha_new,
                            0.0,
                            255.0,
                        ).astype(np.uint8)
                    else:
                        if prev_scene is not None:
                            prev_scene = None
                            prev_last_frame = None
                        vp_rgb = cur_frame

                    vp_alpha = ease_lumen(clamp01((t - kick_sec) / 0.36))

                    vp_rgba = np.empty((VP_H, VP_W, 4), dtype=np.uint8)
                    vp_rgba[:, :, :3] = vp_rgb
                    vp_rgba[:, :, 3] = 255

                    cut_dt = t - crossfade_start
                    if 0.0 <= cut_dt <= 0.64:
                        gu = ease_lumen(cut_dt / 0.64)
                        g_alpha = math.sin(min(1.0, (cut_dt / 0.64) / 0.25) * (math.pi * 0.5)) * (1.0 - gu)
                        gx = VP_W * (-0.35 + 1.70 * gu)
                        vp_pil = Image.fromarray(vp_rgba)
                        g_img = assets.glint_pil
                        px = int(round(gx - g_img.width * 0.5))
                        py = int(round(VP_H * 0.5 - g_img.height * 0.5))
                        if g_alpha > 0.01:
                            g_scaled = g_img.copy()
                            if g_alpha < 0.99:
                                r_c, g_c, b_c, a_c = g_scaled.split()
                                a_c = a_c.point(lambda v: int(v * g_alpha))
                                g_scaled = Image.merge("RGBA", (r_c, g_c, b_c, a_c))
                            vp_pil.alpha_composite(g_scaled, dest=(px, py))
                            vp_rgba = np.asarray(vp_pil)

                    border_key = "finale" if t >= finale_buildup_sec else active_scene
                    border_arr = assets.vp_borders[border_key]
                    if t >= finale_buildup_sec:
                        bu = cubic_bezier_ease((t - finale_buildup_sec) / 0.820, 0.32, 0.0, 0.67, 0.0)
                        f_scale = 1.0 - 0.08 * bu
                        vp_masked = vp_rgba.copy()
                        vp_masked[:, :, 3] = np.clip(assets.vp_mask[:, :, 0] * 255.0 * vp_alpha, 0, 255).astype(np.uint8)
                        vp_pil = Image.alpha_composite(Image.fromarray(vp_masked), Image.fromarray(border_arr))
                        paste_transformed_rgba(canvas, vp_pil, W * 0.5, H * 0.5, f_scale, f_scale, 0.0, 1.0)
                    else:
                        m = assets.vp_mask * vp_alpha
                        region = canvas[VP_Y : VP_Y + VP_H, VP_X : VP_X + VP_W].astype(np.float32)
                        blended = region * (1.0 - m) + vp_rgba[:, :, :3].astype(np.float32) * m
                        canvas[VP_Y : VP_Y + VP_H, VP_X : VP_X + VP_W] = np.clip(blended, 0, 255).astype(np.uint8)
                        composite_rgba(canvas, border_arr, W * 0.5, H * 0.5, vp_alpha)

                    if t < kick_sec + beat_sec:
                        exit_u = ease_lumen((t - kick_sec) / beat_sec)
                        exit_alpha = 1.0 - exit_u
                        exit_sc = 1.0 + 0.05 * exit_u
                        for s in range(3):
                            paste_transformed_rgba(
                                canvas,
                                assets.shapes[s],
                                W * 0.5 + (s - 1) * 136.0 * exit_sc,
                                H * 0.5,
                                exit_sc,
                                exit_sc,
                                0.0,
                                exit_alpha,
                            )

                    for scene in scenes:
                        title_pil = assets.scene_titles.get(scene["id"])
                        if title_pil is None:
                            continue
                        dt = t - float(scene["startSec"])
                        if 0.0 <= dt <= flash_duration_sec:
                            scrim_in = ease_lumen(clamp01(dt / beat_sec))
                            scrim_out = 1.0 - ease_lumen(
                                clamp01((dt - (flash_duration_sec - beat_sec * 0.8)) / beat_sec)
                            )
                            composite_rgba(canvas, assets.scrim, W * 0.5, H * 0.5, min(scrim_in, scrim_out))
                            render_title_flash(canvas, title_pil, dt, flash_duration_sec)

                    for idx, scene in enumerate(scenes):
                        if scene["id"] in assets.button_overlays:
                            next_boundary = (
                                float(scenes[idx + 1]["startSec"]) if idx + 1 < len(scenes) else sting_at_sec
                            )
                            render_button_overlay(
                                canvas, assets, scene, t, next_boundary, beat_sec, finale_buildup_sec
                            )

                    if kick_sec <= t <= kick_sec + 0.42:
                        ku = ease_lumen((t - kick_sec) / 0.42)
                        k_alpha = 0.72 * (1.0 - ku)
                        k_sc = 0.96 + 0.12 * ku
                        paste_transformed_rgba(canvas, assets.impact_flash, W * 0.5, H * 0.5, k_sc, k_sc, 0.0, k_alpha)

                    if t >= finale_buildup_sec:
                        su = cubic_bezier_ease((t - finale_buildup_sec) / 0.880, 0.32, 0.0, 0.67, 0.0)
                        s_alpha = 0.88 * su
                        s_sc = 0.65 + 0.57 * su
                        paste_transformed_rgba(canvas, assets.impact_flash, W * 0.5, H * 0.5, s_sc, s_sc, 0.0, s_alpha)
                else:
                    if active_scene is not None:
                        last_bg = assets.ambient_bgs[active_scene].copy()
                        clips[active_scene].close()
                        active_scene = None
                    else:
                        last_bg = np.zeros((H, W, 3), dtype=np.uint8)
                    canvas = last_bg
                    render_sting_scene(canvas, assets, t, sting_at_sec, beat_sec)

            if frame_idx in keyframe_targets:
                Image.fromarray(canvas).save(keyframe_targets[frame_idx])

            enc_proc.stdin.write(canvas.tobytes())

            if (frame_idx + 1) % 300 == 0 or frame_idx + 1 == total_frames:
                elapsed_w = time.monotonic() - t0_wall
                print(f"[{mode}] Frame {frame_idx + 1}/{total_frames} ({t:5.2f}s) | wall {elapsed_w:.1f}s")

        enc_proc.stdin.close()
        ret = enc_proc.wait()
        if ret != 0:
            err = enc_proc.stderr.read().decode(errors="replace") if enc_proc.stderr else ""
            raise RuntimeError(f"GStreamer encode failed ({ret}): {err}")
        print(f"[{mode}] Export complete: {out_path} ({out_path.stat().st_size / (1024*1024):.2f} MB)")
        return out_path

    finally:
        for c in clips.values():
            c.close()
        if enc_proc is not None and enc_proc.poll() is None:
            enc_proc.kill()
        if mixed_wav.exists():
            mixed_wav.unlink()


def main() -> int:
    parser = argparse.ArgumentParser(description="Export config-driven Pyxis promo or boot sequence as 1080p60 MP4.")
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG_PATH, help="Path to promo JSON config")
    parser.add_argument("--mode", choices=["promo", "boot"], default="promo")
    parser.add_argument("--out", type=Path, default=None)
    parser.add_argument("--keyframes-dir", type=Path, default=None)
    args = parser.parse_args()

    cfg, cfg_path = load_config(args.config)
    cfg_dir = cfg_path.parent
    out_key = "bootMp4" if args.mode == "boot" else "promoMp4"
    out_path = args.out if args.out is not None else resolve_output_path(cfg["outputs"][out_key], cfg_dir, PROMO_DIR)

    export_sequence(cfg, cfg_dir, args.mode, out_path, args.keyframes_dir)
    return 0


if __name__ == "__main__":
    sys.exit(main())
