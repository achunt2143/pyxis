#!/usr/bin/env python3
"""
Generate a 1920x1080 promotional thumbnail from a Pyxis promo config JSON.
"""

import argparse
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

PROMO_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(PROMO_DIR))

from export_video import (  # noqa: E402
    FONT_LIGHT,
    FONT_REGULAR,
    FPS,
    composite_rgba,
    make_radial_sprite,
    make_remochi_shapes,
    make_waterdrop_border,
    make_waterdrop_mask,
    render_tracked_text,
)
from promo_config import (  # noqa: E402
    DEFAULT_CONFIG_PATH,
    hex_to_rgba,
    load_config,
    resolve_media_path,
    resolve_output_path,
    resolve_path,
)

W, H = 1920, 1080


def extract_frame(video_path: Path, frame_index: int, out_w: int, out_h: int) -> Image.Image:
    """Decode and Lanczos-scale a specific frame from any video via GStreamer."""
    frame_bytes = out_w * out_h * 3
    cmd = [
        "gst-launch-1.0",
        "-q",
        "filesrc",
        f"location={video_path}",
        "!",
        "decodebin",
        "!",
        "videoconvert",
        "!",
        "videoscale",
        "method=lanczos",
        "!",
        f"video/x-raw,format=RGB,width={out_w},height={out_h}",
        "!",
        "fdsink",
        "fd=1",
    ]
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    raw = None
    last_good = None
    try:
        for idx in range(frame_index + 1):
            chunks = []
            rem = frame_bytes
            while rem > 0:
                c = proc.stdout.read(rem)
                if not c:
                    break
                chunks.append(c)
                rem -= len(c)
            if rem > 0:
                break
            last_good = b"".join(chunks)
            if idx == frame_index:
                raw = last_good
    finally:
        if proc.stdout:
            proc.stdout.close()
        proc.terminate()
        proc.wait()

    frame_data = raw if raw is not None else last_good
    if frame_data is None or len(frame_data) != frame_bytes:
        raise RuntimeError(f"Failed to extract frame {frame_index} from {video_path}")
    arr = np.frombuffer(frame_data, dtype=np.uint8).reshape((out_h, out_w, 3))
    return Image.fromarray(arr)


def make_waterdrop_card(
    frame_img: Image.Image,
    radii: tuple[int, int, int, int],
    border_rgba: tuple[int, int, int, int],
    add_glint: bool = False,
) -> tuple[Image.Image, Image.Image]:
    """Return (card_rgba, soft_shadow_rgba) for a framed Pyxis desktop shot."""
    cw, ch = frame_img.size
    mask = make_waterdrop_mask(cw, ch, radii)
    rgba = np.empty((ch, cw, 4), dtype=np.uint8)
    rgba[:, :, :3] = np.asarray(frame_img)
    rgba[:, :, 3] = np.clip(mask[:, :, 0] * 255.0, 0, 255).astype(np.uint8)

    card = Image.fromarray(rgba)

    if add_glint:
        glint_w, glint_h = 340, ch + 220
        gx = np.linspace(-1.0, 1.0, glint_w, dtype=np.float32)[None, :]
        ga = np.exp(-((gx / 0.34) ** 2)) * 38.0
        g_arr = np.zeros((glint_h, glint_w, 4), dtype=np.uint8)
        g_arr[:, :, :3] = 255
        g_arr[:, :, 3] = np.clip(np.broadcast_to(ga, (glint_h, glint_w)), 0, 255).astype(np.uint8)
        glint = Image.fromarray(g_arr).rotate(-22, resample=Image.Resampling.BILINEAR, expand=True)

        glint_overlay = Image.new("RGBA", (cw, ch), (0, 0, 0, 0))
        glint_overlay.alpha_composite(glint, dest=(int(cw * 0.42), -100))
        ov_arr = np.asarray(glint_overlay).copy()
        ov_arr[:, :, 3] = np.clip(ov_arr[:, :, 3].astype(np.float32) * mask[:, :, 0], 0, 255).astype(np.uint8)
        card = Image.alpha_composite(card, Image.fromarray(ov_arr))

    border = Image.fromarray(make_waterdrop_border(cw, ch, radii, border_rgba, 1.8))
    card = Image.alpha_composite(card, border)

    pad = 84
    sh_alpha = Image.new("L", (cw + pad * 2, ch + pad * 2), 0)
    mask_l = Image.fromarray(np.clip(mask[:, :, 0] * 175.0, 0, 255).astype(np.uint8))
    sh_alpha.paste(mask_l, (pad, pad + 18))
    sh_alpha = sh_alpha.filter(ImageFilter.GaussianBlur(radius=34))
    shadow = Image.new("RGBA", sh_alpha.size, (0, 0, 0, 0))
    shadow.putalpha(sh_alpha)

    return card, shadow


def _resolve_card_source(card_spec: dict, scenes_by_id: dict, cfg_dir: Path) -> tuple[Path, int]:
    """Resolve card video source path and frame index from a thumbnail card spec."""
    if card_spec.get("source"):
        vid_path = resolve_path(card_spec["source"], cfg_dir, PROMO_DIR)
        if vid_path is None or not vid_path.exists():
            raise FileNotFoundError(f"Thumbnail card source not found: {card_spec['source']}")
    else:
        sid = card_spec.get("sceneId")
        if sid not in scenes_by_id:
            raise KeyError(f"Thumbnail references unknown sceneId {sid!r}")
        vid_path = resolve_media_path(scenes_by_id[sid], cfg_dir, prefer_source=False)

    if "frameIndex" in card_spec and card_spec["frameIndex"] is not None:
        frame_idx = max(0, int(card_spec["frameIndex"]))
    elif "timestampSec" in card_spec and card_spec["timestampSec"] is not None:
        frame_idx = max(0, int(round(float(card_spec["timestampSec"]) * FPS)))
    else:
        frame_idx = 60

    return vid_path, frame_idx


def build_thumbnail(cfg: dict, cfg_dir: Path, out_path: Path | None = None) -> Path:
    """Compose the 1920x1080 release thumbnail from config and return its saved path."""
    canvas = np.full((H, W, 3), (7, 9, 17), dtype=np.uint8)

    glow_blue = make_radial_sprite(1500, 1500, [
        (0.0, (105, 205, 255, 64)),
        (0.35, (38, 128, 198, 36)),
        (0.68, (14, 28, 56, 16)),
        (0.98, (7, 9, 17, 0)),
    ])
    glow_gold = make_radial_sprite(1200, 1200, [
        (0.0, (255, 184, 13, 52)),
        (0.38, (240, 120, 96, 26)),
        (0.70, (44, 24, 48, 10)),
        (0.98, (7, 9, 17, 0)),
    ])
    glow_red = make_radial_sprite(900, 900, [
        (0.0, (255, 74, 74, 34)),
        (0.45, (140, 44, 88, 14)),
        (0.98, (7, 9, 17, 0)),
    ])
    composite_rgba(canvas, glow_blue, 1260, 260, 1.0)
    composite_rgba(canvas, glow_gold, 1380, 820, 1.0)
    composite_rgba(canvas, glow_red, 290, 840, 0.9)

    stage_pil = Image.fromarray(canvas).convert("RGBA")
    scenes_by_id = {s["id"]: s for s in cfg["scenes"]}
    thumb_cfg = cfg.get("thumbnail", {})

    back_spec = thumb_cfg.get("backCard")
    if back_spec:
        term_w, term_h = 900, 563
        back_path, back_frame = _resolve_card_source(back_spec, scenes_by_id, cfg_dir)
        back_raw = extract_frame(back_path, back_frame, term_w, term_h)
        back_border = hex_to_rgba(back_spec.get("borderColor", "#34d399"), 125.0 / 255.0)
        back_card, back_shadow = make_waterdrop_card(
            back_raw, (20, 5, 20, 20), back_border, add_glint=False
        )
        tx, ty = 955, 76
        stage_pil.alpha_composite(back_shadow, dest=(tx - 84, ty - 84))
        stage_pil.alpha_composite(back_card, dest=(tx, ty))

    front_spec = thumb_cfg.get("frontCard")
    if front_spec:
        files_w, files_h = 1000, 625
        front_path, front_frame = _resolve_card_source(front_spec, scenes_by_id, cfg_dir)
        front_raw = extract_frame(front_path, front_frame, files_w, files_h)
        front_border = hex_to_rgba(front_spec.get("borderColor", "#ffd6a5"), 145.0 / 255.0)
        front_card, front_shadow = make_waterdrop_card(
            front_raw, (22, 5, 22, 22), front_border, add_glint=True
        )
        fx, fy = (785, 378) if back_spec else (785, 227)
        stage_pil.alpha_composite(front_shadow, dest=(fx - 84, fy - 84))
        stage_pil.alpha_composite(front_card, dest=(fx, fy))

    left_scrim = np.zeros((H, 860, 4), dtype=np.uint8)
    lx = np.linspace(0.0, 1.0, 860, dtype=np.float32)[None, :]
    la = np.clip((1.0 - lx) ** 1.6 * 155.0, 0, 255).astype(np.uint8)
    left_scrim[:, :, 0] = 7
    left_scrim[:, :, 1] = 9
    left_scrim[:, :, 2] = 17
    left_scrim[:, :, 3] = np.broadcast_to(la, (H, 860))
    stage_pil.alpha_composite(Image.fromarray(left_scrim), dest=(0, 0))

    col_x = 128
    shapes = make_remochi_shapes(54)
    halo_colors = [(255, 184, 13), (105, 205, 255), (255, 74, 74)]
    base_rgb = np.asarray(stage_pil.convert("RGB")).copy()
    for i in range(3):
        cx = col_x + 27 + i * 78
        cy = 344
        halo = make_radial_sprite(150, 150, [
            (0.0, (*halo_colors[i], 125)),
            (0.32, (*halo_colors[i], 55)),
            (0.68, (*halo_colors[i], 14)),
            (0.98, (*halo_colors[i], 0)),
        ])
        composite_rgba(base_rgb, halo, cx, cy, 1.0)
        composite_rgba(base_rgb, np.asarray(shapes[i]), cx, cy, 1.0)

    stage_pil = Image.fromarray(base_rgb).convert("RGBA")

    release = cfg["release"]
    title_str = str(thumb_cfg.get("title") or release["name"])
    subtitle_str = str(thumb_cfg.get("subtitle") or release["version"])
    tagline_str = str(thumb_cfg.get("tagline") or release["tagline"])

    title_pyxis = render_tracked_text(title_str, FONT_LIGHT, 128, 0.16, (255, 255, 255, 255), shadow=True)
    title_alpha = render_tracked_text(subtitle_str, FONT_LIGHT, 46, 0.26, (105, 205, 255, 255), shadow=True)
    tagline = render_tracked_text(tagline_str, FONT_REGULAR, 26, 0.03, (247, 246, 242, 210), shadow=True)

    stage_pil.alpha_composite(title_pyxis, dest=(col_x - 6, 412))
    stage_pil.alpha_composite(title_alpha, dest=(col_x, 566))
    stage_pil.alpha_composite(tagline, dest=(col_x, 660))

    final_out = out_path or resolve_output_path(cfg["outputs"]["thumbnailPng"], cfg_dir, PROMO_DIR)
    final_out.parent.mkdir(parents=True, exist_ok=True)
    stage_pil.convert("RGB").save(final_out, format="PNG", optimize=True)
    print(f"Saved thumbnail: {final_out} ({final_out.stat().st_size / 1024:.1f} KB)")
    return final_out


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate config-driven 1920x1080 Pyxis promo thumbnail.")
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG_PATH, help="Path to promo JSON config")
    parser.add_argument("--out", type=Path, default=None, help="Output PNG path")
    args = parser.parse_args()

    cfg, cfg_path = load_config(args.config)
    build_thumbnail(cfg, cfg_path.parent, args.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
