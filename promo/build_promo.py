#!/usr/bin/env python3
"""
Unified CLI Stager, Validator, Release Scaffolder, and Exporter for the Pyxis Promo Kit.

Usage examples:
  python3 build_promo.py --validate
  python3 build_promo.py --stage --all
  python3 build_promo.py --init releases/alpha7.json --version "ALPHA 7" \
      --track /path/to/track.wav --clips clip1.mp4 clip2.mp4 clip3.mp4 \
      --titles "A DESKTOP..." "...THAT BEHAVES LIKE LIGHT." "" --button-label "SYSTEMD"
  python3 build_promo.py --config releases/alpha7.json --stage --activate --all
"""

import argparse
import copy
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

PROMO_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(PROMO_DIR))

from export_video import export_sequence  # noqa: E402
from make_thumbnail import build_thumbnail  # noqa: E402
from promo_config import (  # noqa: E402
    DEFAULT_CONFIG_PATH,
    DEFAULT_FLOW_CLICKS,
    DEFAULT_PALETTES,
    format_mmss,
    load_config,
    resolve_media_path,
    resolve_output_path,
    resolve_path,
    slugify_release_id,
)

DEFAULT_BOOT_WAV = Path("/home/andrew/geckos/pyxis-sounds/pyxis_flow.wav")
DEFAULT_SFX_WAV = Path("/home/andrew/geckos/pyxis-sounds/pyxis_notification.wav")
REMOCHI_FONTS_DIR = Path("/home/andrew/Development/remochi/dist/fonts")
REQUIRED_FONTS = ("Lato-Light.woff", "Lato-Regular.woff", "Lato-BoldItalic.woff")


# ---------------------------------------------------------------------------
# Media Discovery & Staging Helpers
# ---------------------------------------------------------------------------

def probe_duration_sec(media_path: Path) -> float | None:
    """Inspect container duration in seconds via gst-discoverer-1.0."""
    try:
        res = subprocess.run(
            ["gst-discoverer-1.0", str(media_path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            check=False,
        )
        m = re.search(r"Duration:\s*(\d+):(\d+):(\d+(?:\.\d+)?)", res.stdout)
        if m:
            hrs, mins, secs = int(m.group(1)), int(m.group(2)), float(m.group(3))
            return hrs * 3600.0 + mins * 60.0 + secs
    except Exception:
        pass
    return None


def _needs_update(src: Path, dst: Path, force: bool) -> bool:
    if force or not dst.exists():
        return True
    try:
        return src.stat().st_mtime > dst.stat().st_mtime
    except OSError:
        return True


def _run_gst(args: list[str]) -> tuple[int, str]:
    res = subprocess.run(["gst-launch-1.0", "-e", "-q", *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    return res.returncode, res.stderr


def stage_video(src: Path, dst: Path, force: bool = False) -> str:
    """Remux H.264 MP4 with faststart=true, falling back to high-quality H.264 transcode if needed."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    if src.resolve() == dst.resolve():
        return "in-place"
    if not _needs_update(src, dst, force):
        return "up-to-date"

    if src.suffix.lower() == ".mp4":
        rc, _ = _run_gst([
            "filesrc", f"location={src}",
            "!", "qtdemux",
            "!", "h264parse",
            "!", "mp4mux", "faststart=true",
            "!", "filesink", f"location={dst}",
        ])
        if rc == 0 and dst.exists() and dst.stat().st_size > 0:
            return "remuxed (faststart)"

    rc, err = _run_gst([
        "filesrc", f"location={src}",
        "!", "decodebin",
        "!", "videoconvert",
        "!", "video/x-raw,format=I420",
        "!", "x264enc", "pass=qual", "quantizer=16", "speed-preset=medium", "key-int-max=60",
        "!", "h264parse",
        "!", "mp4mux", "faststart=true",
        "!", "filesink", f"location={dst}",
    ])
    if rc != 0:
        raise RuntimeError(f"Failed staging video {src} -> {dst}: {err}")
    return "transcoded (H.264 faststart)"


def stage_audio(src: Path, dst: Path, force: bool = False) -> str:
    """Encode audio to 320 kbps CBR MP3 or copy/convert to WAV matching webPath extension."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    if src.resolve() == dst.resolve():
        return "in-place"
    if not _needs_update(src, dst, force):
        return "up-to-date"

    ext = dst.suffix.lower()
    if ext == ".mp3":
        if src.suffix.lower() == ".mp3":
            shutil.copy2(src, dst)
            return "copied (mp3)"
        rc, err = _run_gst([
            "filesrc", f"location={src}",
            "!", "decodebin",
            "!", "audioconvert",
            "!", "audioresample",
            "!", "audio/x-raw,rate=44100,channels=2",
            "!", "lamemp3enc", "target=bitrate", "bitrate=320", "cbr=true",
            "!", "filesink", f"location={dst}",
        ])
        if rc != 0:
            raise RuntimeError(f"Failed encoding MP3 {src} -> {dst}: {err}")
        return "encoded (320k CBR mp3)"

    if ext == ".wav" and src.suffix.lower() == ".wav":
        shutil.copy2(src, dst)
        return "copied (wav)"

    if ext == ".wav":
        rc, err = _run_gst([
            "filesrc", f"location={src}",
            "!", "decodebin",
            "!", "audioconvert",
            "!", "audioresample",
            "!", "audio/x-raw,format=S16LE,rate=48000,channels=2",
            "!", "wavenc",
            "!", "filesink", f"location={dst}",
        ])
        if rc != 0:
            raise RuntimeError(f"Failed converting WAV {src} -> {dst}: {err}")
        return "converted (wav)"

    shutil.copy2(src, dst)
    return "copied"


def stage_fonts() -> list[str]:
    """Ensure required Lato .woff fonts exist under promo/fonts/."""
    fonts_dir = PROMO_DIR / "fonts"
    fonts_dir.mkdir(parents=True, exist_ok=True)
    actions = []
    for fname in REQUIRED_FONTS:
        dst = fonts_dir / fname
        if dst.exists():
            actions.append(f"{fname}: present")
        else:
            src = REMOCHI_FONTS_DIR / fname
            if src.exists():
                shutil.copy2(src, dst)
                actions.append(f"{fname}: copied")
            else:
                actions.append(f"{fname}: MISSING (install under {fonts_dir})")
    return actions


def stage_assets(cfg: dict, cfg_path: Path, force: bool = False, activate: bool = False) -> None:
    """Stage all configured videos, audio files, fonts, and optionally activate promo.config.json."""
    cfg_dir = cfg_path.parent
    print(f"Staging assets for {cfg['release']['stingTitle']} ({cfg_path}):")

    for msg in stage_fonts():
        print(f"  [font]  {msg}")

    for key, label in (("boot", "boot"), ("track", "track")):
        entry = cfg["audio"][key]
        src = resolve_media_path(entry, cfg_dir, prefer_source=True)
        dst = resolve_path(entry["webPath"], PROMO_DIR, cfg_dir)
        status = stage_audio(src, dst, force=force)
        print(f"  [audio] {label:<8} {src.name} -> {dst.relative_to(PROMO_DIR) if dst.is_relative_to(PROMO_DIR) else dst} [{status}]")

    for sfx in cfg["audio"].get("sfx", []):
        src = resolve_media_path(sfx, cfg_dir, prefer_source=True)
        dst = resolve_path(sfx["webPath"], PROMO_DIR, cfg_dir)
        status = stage_audio(src, dst, force=force)
        print(f"  [sfx]   {sfx['id']:<8} {src.name} -> {dst.relative_to(PROMO_DIR) if dst.is_relative_to(PROMO_DIR) else dst} [{status}]")

    for scene in cfg["scenes"]:
        src = resolve_media_path(scene, cfg_dir, prefer_source=True)
        dst = resolve_path(scene["webPath"], PROMO_DIR, cfg_dir)
        status = stage_video(src, dst, force=force)
        print(f"  [video] {scene['id']:<8} {src.name} -> {dst.relative_to(PROMO_DIR) if dst.is_relative_to(PROMO_DIR) else dst} [{status}]")

    if activate and cfg_path.resolve() != DEFAULT_CONFIG_PATH.resolve():
        shutil.copy2(cfg_path, DEFAULT_CONFIG_PATH)
        print(f"  [active] Copied {cfg_path.name} -> {DEFAULT_CONFIG_PATH}")


# ---------------------------------------------------------------------------
# Validation & Timeline Summary
# ---------------------------------------------------------------------------

def validate_config(cfg: dict, cfg_path: Path) -> bool:
    """Print full timeline summary and check whether source and staged media exist."""
    cfg_dir = cfg_path.parent
    rel = cfg["release"]
    timing = cfg["timing"]
    bpm = float(timing["bpm"])
    beat_sec = 60.0 / bpm

    print(f"Config   : {cfg_path}")
    print(f"Release  : {rel['stingTitle']} (id={rel['id']}, tagline={rel['tagline']!r})")
    print(
        f"Timing   : {bpm:g} BPM (beat={beat_sec*1000:.1f}ms) | "
        f"Promo={timing['durationSec']}s | Sting={timing['stingAtSec']}s | "
        f"Boot={timing['bootOnlyDurationSec']}s"
    )
    print("\nTimeline & Assets:")
    ok = True

    def check_entry(kind: str, ident: str, entry: dict) -> str:
        nonlocal ok
        src_p = resolve_path(entry.get("source"), cfg_dir, PROMO_DIR) if entry.get("source") else None
        web_p = resolve_path(entry.get("webPath"), PROMO_DIR, cfg_dir) if entry.get("webPath") else None
        src_ok = src_p is not None and src_p.exists()
        web_ok = web_p is not None and web_p.exists()
        if not src_ok and not web_ok:
            ok = False
            return "MISSING"
        tags = []
        if src_ok:
            tags.append(f"src:{src_p.name}")
        if web_ok:
            tags.append(f"web:{web_p.name}")
        return ", ".join(tags)

    print(f"  0:00.0  [boot ] {'flow':<10} | {check_entry('audio', 'boot', cfg['audio']['boot'])}")
    trk_start = float(cfg["audio"]["track"]["startSec"])
    print(f"  {format_mmss(trk_start):<6}  [track] {'main':<10} | {check_entry('audio', 'track', cfg['audio']['track'])}")
    for sfx in cfg["audio"].get("sfx", []):
        print(f"  cue     [sfx  ] {sfx['id']:<10} | {check_entry('audio', sfx['id'], sfx)}")

    for scene in cfg["scenes"]:
        st = float(scene["startSec"])
        beat = st / beat_sec
        extras = []
        if scene.get("title"):
            extras.append(f"title={scene['title']!r}")
        if scene.get("buttonOverlay"):
            bo = scene["buttonOverlay"]
            extras.append(f"button=({bo['label']})@{bo['activeAtSec']}s")
        if scene.get("startOffsetSec"):
            extras.append(f"offset={scene['startOffsetSec']}s")
        if scene.get("loop"):
            extras.append("loop")
        extra_str = " | " + " ".join(extras) if extras else ""
        print(
            f"  {format_mmss(st):<6} (b{beat:4.1f}) [scene] {scene['id']:<10} | "
            f"{check_entry('video', scene['id'], scene)}{extra_str}"
        )

    sting_sec = float(timing["stingAtSec"])
    print(f"  {format_mmss(sting_sec):<6} (b{sting_sec/beat_sec:4.1f}) [sting] -> {rel['stingTitle']!r}")

    print("\nOutputs:")
    for k in ("promoMp4", "bootMp4", "thumbnailPng"):
        p = resolve_output_path(cfg["outputs"][k], cfg_dir, PROMO_DIR)
        state = "exists" if p.exists() else "not built yet"
        print(f"  {k:<13}: {p} ({state})")

    if not ok:
        print("\nValidation FAILED: one or more media files are missing.", file=sys.stderr)
    else:
        print("\nValidation PASSED.")
    return ok


# ---------------------------------------------------------------------------
# Release Scaffolder (--init)
# ---------------------------------------------------------------------------

def _sanitize_scene_id(path: Path, idx: int) -> str:
    stem = re.sub(r"[^a-z0-9]+", "_", path.stem.lower()).strip("_")
    return stem or f"clip_{idx + 1}"


def init_release_config(args: argparse.Namespace) -> Path:
    """Scaffold a new release JSON config from raw clips, track, and release metadata."""
    out_cfg = Path(args.init).expanduser().resolve()
    version = args.version.strip()
    name = (args.name or "PYXIS").strip()
    rel_id = slugify_release_id(version)
    bpm = float(args.bpm)
    duration_sec = float(args.duration)
    kick_sec = 4.0
    sting_at_sec = max(kick_sec + 4.0 * len(args.clips), duration_sec - 6.0)
    bar_sec = (60.0 / bpm) * 4.0

    clips = [Path(c).expanduser().resolve() for c in args.clips]
    if not clips:
        raise ValueError("--init requires at least one clip via --clips")

    titles = list(args.titles or [])
    default_titles = ["A DESKTOP...", "...THAT BEHAVES LIKE LIGHT.", "REAL TIME. REAL DAY."]

    span = sting_at_sec - kick_sec
    slot_raw = span / len(clips)

    scenes = []
    seen_ids: set[str] = set()
    for idx, clip_path in enumerate(clips):
        if idx == 0:
            st = kick_sec
        else:
            raw_t = kick_sec + idx * slot_raw
            # Snap softly to half-bar grid while keeping strictly increasing times
            snapped = round((raw_t - kick_sec) / (bar_sec * 0.5)) * (bar_sec * 0.5) + kick_sec
            st = max(scenes[-1]["startSec"] + 2.0, min(sting_at_sec - 2.0, round(snapped, 3)))
        next_t = sting_at_sec if idx == len(clips) - 1 else (kick_sec + (idx + 1) * slot_raw)
        slot_dur = next_t - st

        base_id = _sanitize_scene_id(clip_path, idx)
        sid = base_id if base_id not in seen_ids else f"{base_id}_{idx + 1}"
        seen_ids.add(sid)

        clip_dur = probe_duration_sec(clip_path)
        should_loop = bool(clip_dur is not None and clip_dur < slot_dur + 0.5)

        if idx < len(titles):
            title_val = titles[idx].strip() or None
        elif args.button_label and idx == len(clips) - 1:
            title_val = None
        elif idx < len(default_titles):
            title_val = default_titles[idx]
        else:
            title_val = None

        palette = copy.deepcopy(DEFAULT_PALETTES[idx % len(DEFAULT_PALETTES)])
        scene_entry = {
            "id": sid,
            "label": f"SCENE {idx + 1}",
            "startSec": st,
            "source": str(clip_path),
            "webPath": f"./video/{rel_id}/{idx + 1:02d}_{sid}.mp4",
            "startOffsetSec": 0.0,
            "loop": should_loop,
            "title": title_val,
            "borderColor": palette["borderColor"],
            "ambientStops": palette["ambientStops"],
        }

        if args.button_label and idx == len(clips) - 1:
            active_at = round(min(sting_at_sec - 1.2, st + min(2.0, slot_dur * 0.45)), 3)
            scene_entry["buttonOverlay"] = {
                "label": args.button_label.strip(),
                "activeAtSec": active_at,
                "sfxId": "notif",
            }

        scenes.append(scene_entry)

    boot_src = Path(args.boot_sound).expanduser().resolve()
    track_src = Path(args.track).expanduser().resolve()
    sfx_src = Path(args.sfx_sound).expanduser().resolve()

    # Safely pick thumbnail frame indices inside clip lengths
    front_idx = min(1, len(scenes) - 1)
    front_dur = probe_duration_sec(Path(scenes[front_idx]["source"])) or 4.0
    front_frame = min(60, max(0, int((front_dur - 0.5) * 30)))

    thumb = {
        "frontCard": {
            "sceneId": scenes[front_idx]["id"],
            "frameIndex": front_frame,
            "borderColor": "#ffd6a5",
        }
    }
    if len(scenes) >= 2:
        back_idx = len(scenes) - 1
        back_dur = probe_duration_sec(Path(scenes[back_idx]["source"])) or 4.0
        back_frame = min(180, max(0, int((back_dur - 0.5) * 30)))
        thumb["backCard"] = {
            "sceneId": scenes[back_idx]["id"],
            "frameIndex": back_frame,
            "borderColor": scenes[back_idx]["borderColor"],
        }

    cfg = {
        "schemaVersion": 1,
        "release": {
            "id": rel_id,
            "name": name,
            "version": version.upper(),
            "stingTitle": f"{name} {version.upper()}".strip(),
            "bootWordmark": name,
            "tagline": args.tagline or "A desktop that behaves like light.",
        },
        "timing": {
            "bpm": bpm,
            "durationSec": duration_sec,
            "stingAtSec": sting_at_sec,
            "finaleLeadBeats": 2,
            "trackFadeStartSec": round(duration_sec - 2.5, 3),
            "bootOnlyDurationSec": 5.45,
            "videoCrossfadeMs": 320,
            "titleFlashBeats": 5.5,
        },
        "audio": {
            "boot": {
                "source": str(boot_src),
                "webPath": f"./audio/{rel_id}/boot{boot_src.suffix if boot_src.suffix == '.wav' else '.mp3'}"
                if boot_src.suffix != ".wav"
                else f"./audio/{rel_id}/boot.mp3",
                "fadeStartSec": 3.7,
                "endSec": 4.0,
                "flowClicks": list(DEFAULT_FLOW_CLICKS),
                "bloomStartSec": 0.58,
            },
            "track": {
                "source": str(track_src),
                "webPath": f"./audio/{rel_id}/promo_track.mp3",
                "startSec": kick_sec,
            },
            "sfx": [
                {
                    "id": "notif",
                    "source": str(sfx_src),
                    "webPath": f"./audio/{rel_id}/notification.wav",
                }
            ],
        },
        "scenes": scenes,
        "thumbnail": thumb,
        "outputs": {
            "promoMp4": f"pyxis_{rel_id}_promo.mp4",
            "bootMp4": "pyxis_boot_animation.mp4",
            "thumbnailPng": f"pyxis_{rel_id}_thumbnail.png",
        },
    }

    out_cfg.parent.mkdir(parents=True, exist_ok=True)
    with out_cfg.open("w", encoding="utf-8") as f:
        json.dump(cfg, f, indent=2)
        f.write("\n")

    print(f"Created release config: {out_cfg}")
    print(f"Next step: python3 {Path(__file__).name} --config {out_cfg} --stage --all")
    return out_cfg


# ---------------------------------------------------------------------------
# Entry Point
# ---------------------------------------------------------------------------

def main() -> int:
    parser = argparse.ArgumentParser(description="Pyxis Promo Kit unified CLI stager, scaffolder, and exporter.")
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG_PATH, help="Promo JSON config path")
    parser.add_argument("--validate", "--check", action="store_true", help="Validate config and print timeline")
    parser.add_argument("--stage", action="store_true", help="Stage source clips, audio, and fonts for web playback")
    parser.add_argument("--force", action="store_true", help="Force re-staging even if targets look up-to-date")
    parser.add_argument("--activate", action="store_true", help="Copy --config to promo.config.json for default web playback")
    parser.add_argument("--promo", action="store_true", help="Export full 1080p60 promo MP4")
    parser.add_argument("--boot", action="store_true", help="Export standalone 1080p60 boot animation MP4")
    parser.add_argument("--thumbnail", action="store_true", help="Generate 1920x1080 release thumbnail PNG")
    parser.add_argument("--all", action="store_true", help="Run --stage, --promo, --boot, and --thumbnail")
    parser.add_argument("--keyframes-dir", type=Path, default=None, help="Optional PNG keyframe dump dir during --promo")

    # Release scaffolder options (--init)
    parser.add_argument("--init", type=Path, default=None, help="Scaffold a new release config JSON at this path")
    parser.add_argument("--version", type=str, default=None, help="Release version string for --init (e.g. 'ALPHA 7')")
    parser.add_argument("--name", type=str, default="PYXIS", help="Product name for --init (default: PYXIS)")
    parser.add_argument("--tagline", type=str, default="A desktop that behaves like light.", help="Thumbnail tagline")
    parser.add_argument("--bpm", type=float, default=135.0, help="Track tempo in BPM (default: 135)")
    parser.add_argument("--duration", type=float, default=36.0, help="Total promo length in seconds (default: 36)")
    parser.add_argument("--track", type=Path, default=None, help="Backing track audio path for --init")
    parser.add_argument("--boot-sound", type=Path, default=DEFAULT_BOOT_WAV, help="Boot sound path for --init")
    parser.add_argument("--sfx-sound", type=Path, default=DEFAULT_SFX_WAV, help="Notification/button SFX path for --init")
    parser.add_argument("--clips", nargs="+", default=None, help="Ordered scene video capture paths for --init")
    parser.add_argument("--titles", nargs="*", default=None, help="Optional headline per clip (use '' for none)")
    parser.add_argument("--button-label", type=str, default=None, help="Optional Remochi ( BUTTON ) label on last clip")

    args = parser.parse_args()

    if args.init is not None:
        if not args.version or not args.track or not args.clips:
            parser.error("--init requires --version, --track, and --clips")
        cfg_path = init_release_config(args)
    else:
        cfg_path = args.config

    cfg, resolved_cfg_path = load_config(cfg_path)
    cfg_dir = resolved_cfg_path.parent

    if args.validate:
        ok = validate_config(cfg, resolved_cfg_path)
        if not ok and not (args.stage or args.all):
            return 1

    do_stage = args.stage or args.all
    do_promo = args.promo or args.all
    do_boot = args.boot or args.all
    do_thumb = args.thumbnail or args.all

    if not any((args.validate, args.init is not None, do_stage, do_promo, do_boot, do_thumb, args.activate)):
        validate_config(cfg, resolved_cfg_path)
        return 0

    if do_stage or args.activate:
        stage_assets(cfg, resolved_cfg_path, force=args.force, activate=args.activate)

    if do_promo:
        promo_out = resolve_output_path(cfg["outputs"]["promoMp4"], cfg_dir, PROMO_DIR)
        export_sequence(cfg, cfg_dir, "promo", promo_out, args.keyframes_dir)

    if do_boot:
        boot_out = resolve_output_path(cfg["outputs"]["bootMp4"], cfg_dir, PROMO_DIR)
        export_sequence(cfg, cfg_dir, "boot", boot_out, None)

    if do_thumb:
        thumb_out = resolve_output_path(cfg["outputs"]["thumbnailPng"], cfg_dir, PROMO_DIR)
        build_thumbnail(cfg, cfg_dir, thumb_out)

    return 0


if __name__ == "__main__":
    sys.exit(main())
