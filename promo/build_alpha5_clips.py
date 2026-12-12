#!/usr/bin/env python3
"""
Generate 4 beat-synced, 1280x800 @ 60fps H.264 faststart clips for the Pyxis Alpha 5 promo
from the lossless Alpha 5 tour captures in /home/andrew/geckos/geckos/target/serial-shots/.
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image

SHOTS_DIR = Path("/home/andrew/geckos/geckos/target/serial-shots")
OUT_DIR = Path(__file__).resolve().parent / "video" / "alpha5"
W, H = 1280, 800
FPS = 60


def smoothstep(x: float) -> float:
    x = 0.0 if x < 0.0 else 1.0 if x > 1.0 else x
    return x * x * (3.0 - 2.0 * x)


def load_shot(filename: str) -> np.ndarray:
    """Load a lossless Alpha 5 capture PNG as a crisp 1280x800 RGB numpy array."""
    path = SHOTS_DIR / filename
    if not path.exists():
        raise FileNotFoundError(f"Missing Alpha 5 capture: {path}")
    with Image.open(path) as im:
        if im.size != (W, H):
            im = im.resize((W, H), Image.Resampling.LANCZOS)
        return np.asarray(im.convert("RGB"), dtype=np.uint8)


def render_clip(out_name: str, segments: list[tuple[str, float, float]]) -> Path:
    """
    Render a sequence of (png_name, segment_end_sec, dissolve_dur_sec) at 60fps.
    Dissolves overlap symmetrically across each boundary so transitions land squarely on the beat.
    """
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    out_path = OUT_DIR / out_name
    total_sec = segments[-1][1]
    total_frames = int(round(total_sec * FPS))

    frames_rgb = [load_shot(name) for name, _, _ in segments]
    frames_f32 = [arr.astype(np.float32) for arr in frames_rgb]
    boundaries = [end_s for _, end_s, _ in segments]
    dissolves = [dis_s for _, _, dis_s in segments]

    cmd = [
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
        "quantizer=16",
        "speed-preset=medium",
        "key-int-max=60",
        "!",
        "h264parse",
        "!",
        "mp4mux",
        "faststart=true",
        "!",
        "filesink",
        f"location={out_path}",
    ]

    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stderr=subprocess.PIPE)
    assert proc.stdin is not None
    try:
        for f_idx in range(total_frames):
            t = f_idx / float(FPS)

            # Determine base segment index for time t
            seg_idx = len(segments) - 1
            for i, end_t in enumerate(boundaries):
                if t < end_t:
                    seg_idx = i
                    break

            # Check if t falls inside the symmetric dissolve window around any segment transition
            out_bytes: bytes | None = None
            for i in range(len(segments) - 1):
                dis_dur = dissolves[i]
                if dis_dur <= 0.0:
                    continue
                half = dis_dur * 0.5
                center = boundaries[i]
                if (center - half) <= t <= (center + half):
                    alpha = smoothstep((t - (center - half)) / dis_dur)
                    blended = np.clip(
                        frames_f32[i] * (1.0 - alpha) + frames_f32[i + 1] * alpha,
                        0.0,
                        255.0,
                    ).astype(np.uint8)
                    out_bytes = blended.tobytes()
                    break

            if out_bytes is None:
                out_bytes = frames_rgb[seg_idx].tobytes()

            proc.stdin.write(out_bytes)

        proc.stdin.close()
        ret = proc.wait()
        if ret != 0:
            err = proc.stderr.read().decode(errors="replace") if proc.stderr else ""
            raise RuntimeError(f"GStreamer encode failed for {out_name} ({ret}): {err}")
    finally:
        if proc.poll() is None:
            proc.kill()

    size_kb = out_path.stat().st_size / 1024.0
    print(f"Built {out_path.name} ({total_sec:.2f}s, {total_frames} frames, {size_kb:.1f} KB)")
    return out_path


def main() -> int:
    # 1. 01_daylight_shell.mp4 (6.50s — plays at 0:04-0:10)
    render_clip(
        "01_daylight_shell.mp4",
        [
            ("tour-desktop-day.png", 1.78, 0.55),
            ("tour-desktop-dusk.png", 3.11, 0.50),
            ("tour-desktop-night.png", 4.44, 0.40),
            ("tour-app-drawer.png", 5.50, 0.35),
            ("tour-search.png", 6.50, 0.0),
        ],
    )

    # 2. 02_duyo_glass.mp4 (8.50s — plays at 0:10-0:18)
    render_clip(
        "02_duyo_glass.mp4",
        [
            ("tour-app-files.png", 1.78, 0.38),
            ("tour-windows-depth.png", 3.56, 0.28),
            ("tour-dark-theme.png", 5.33, 0.35),
            ("tour-left-rail.png", 6.80, 0.35),
            ("tour-app-settings.png", 8.50, 0.0),
        ],
    )

    # 3. 03_cards_vela.mp4 (6.50s — plays at 0:18-0:24)
    render_clip(
        "03_cards_vela.mp4",
        [
            ("tour-cards-overview.png", 1.78, 0.26),
            ("tour-alt-tab.png", 3.33, 0.40),
            ("tour-app-browser.png", 5.11, 0.38),
            ("tour-quick-settings.png", 6.50, 0.0),
        ],
    )

    # 4. 04_lock_security.mp4 (6.50s — plays at 0:24-0:30; dissolve centered at 2.00s = 0:26.0 unlock cue)
    render_clip(
        "04_lock_security.mp4",
        [
            ("tour-lock-screen.png", 2.00, 0.32),
            ("tour-lock-typing.png", 3.78, 0.42),
            ("tour-root-dialog.png", 6.50, 0.0),
        ],
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
