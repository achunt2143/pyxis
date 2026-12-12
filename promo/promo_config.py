#!/usr/bin/env python3
"""Shared configuration loader, validation, palette defaults, and path resolvers."""

import copy
import json
import re
from pathlib import Path

PROMO_DIR = Path(__file__).resolve().parent
DEFAULT_CONFIG_PATH = PROMO_DIR / "promo.config.json"

DEFAULT_FLOW_CLICKS = [0.0, 0.09, 0.17, 0.24, 0.30, 0.35, 0.40, 0.44, 0.48, 0.52, 0.56, 0.60]

# Curated Pyxis Lumen ambient palettes rotated automatically for scaffolded or minimalist configs.
DEFAULT_PALETTES = [
    {
        "borderColor": "#eab308",
        "ambientStops": [
            {"pos": 0.0, "color": "#eab308", "alpha": 0.22},
            {"pos": 0.36, "color": "#0284c7", "alpha": 0.16},
            {"pos": 0.68, "color": "#0d1d33", "alpha": 0.10},
            {"pos": 0.98, "color": "#05060a", "alpha": 0.0},
        ],
    },
    {
        "borderColor": "#d97706",
        "ambientStops": [
            {"pos": 0.0, "color": "#d97706", "alpha": 0.24},
            {"pos": 0.36, "color": "#f0607a", "alpha": 0.16},
            {"pos": 0.68, "color": "#3a2448", "alpha": 0.10},
            {"pos": 0.98, "color": "#05060a", "alpha": 0.0},
        ],
    },
    {
        "borderColor": "#69cdff",
        "ambientStops": [
            {"pos": 0.0, "color": "#69cdff", "alpha": 0.22},
            {"pos": 0.38, "color": "#764ba2", "alpha": 0.16},
            {"pos": 0.70, "color": "#0c1322", "alpha": 0.12},
            {"pos": 0.98, "color": "#05060a", "alpha": 0.0},
        ],
    },
    {
        "borderColor": "#34d399",
        "ambientStops": [
            {"pos": 0.0, "color": "#34d399", "alpha": 0.22},
            {"pos": 0.38, "color": "#69cdff", "alpha": 0.12},
            {"pos": 0.70, "color": "#090b10", "alpha": 0.10},
            {"pos": 0.98, "color": "#05060a", "alpha": 0.0},
        ],
    },
]


def slugify_release_id(text: str) -> str:
    """Turn a version string like 'ALPHA 7' into a clean lowercase identifier 'alpha7'."""
    slug = re.sub(r"[^a-z0-9]+", "", text.lower())
    return slug or "release"


def hex_to_rgb(hex_str: str) -> tuple[int, int, int]:
    """Convert #RGB or #RRGGBB hex color into an (r, g, b) integer tuple."""
    s = hex_str.strip().lstrip("#")
    if len(s) == 3:
        s = "".join(ch * 2 for ch in s)
    if len(s) != 6:
        raise ValueError(f"Invalid hex color: {hex_str!r}")
    return int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16)


def hex_to_rgba(hex_str: str, alpha: float) -> tuple[int, int, int, int]:
    """Convert hex color and 0..1 float alpha into (r, g, b, a_0_255)."""
    r, g, b = hex_to_rgb(hex_str)
    a = max(0, min(255, int(round(float(alpha) * 255.0))))
    return r, g, b, a


def format_mmss(sec: float) -> str:
    """Format seconds cleanly as M:SS or M:SS.s for UI/HUD labels."""
    clamped = max(0.0, float(sec))
    mins = int(clamped // 60)
    rem = clamped - mins * 60
    if abs(rem - round(rem)) < 0.05:
        return f"{mins}:{int(round(rem)):02d}"
    return f"{mins}:{rem:04.1f}"


def resolve_path(raw: str | Path | None, base_dir: Path, fallback_dir: Path = PROMO_DIR) -> Path | None:
    """Resolve an explicit path relative to base_dir first, then fallback_dir."""
    if raw is None:
        return None
    p = Path(raw).expanduser()
    if p.is_absolute():
        return p
    cand = (base_dir / p).resolve()
    if cand.exists():
        return cand
    fb = (fallback_dir / p).resolve()
    if fb.exists():
        return fb
    return cand


def resolve_output_path(raw: str | Path, config_dir: Path, promo_dir: Path = PROMO_DIR) -> Path:
    """Resolve an output path; relative filenames anchor to promo_dir unless already rooted in config_dir."""
    p = Path(raw).expanduser()
    if p.is_absolute():
        return p
    if p.parent == Path("."):
        return (promo_dir / p).resolve()
    return (config_dir / p).resolve()


def resolve_media_path(entry: dict, base_dir: Path, prefer_source: bool = True) -> Path:
    """Resolve a media asset's source or staged webPath, raising a descriptive FileNotFoundError if missing."""
    src_raw = entry.get("source")
    web_raw = entry.get("webPath")

    candidates: list[Path] = []
    if prefer_source:
        if src_raw:
            candidates.append(resolve_path(src_raw, base_dir, PROMO_DIR))
        if web_raw:
            candidates.append(resolve_path(web_raw, PROMO_DIR, base_dir))
    else:
        if web_raw:
            candidates.append(resolve_path(web_raw, PROMO_DIR, base_dir))
        if src_raw:
            candidates.append(resolve_path(src_raw, base_dir, PROMO_DIR))

    seen: list[Path] = []
    for cand in candidates:
        if cand is not None and cand not in seen:
            seen.append(cand)
            if cand.exists():
                return cand

    tried = ", ".join(str(p) for p in seen) or "<none configured>"
    ident = entry.get("id") or entry.get("label") or "media"
    raise FileNotFoundError(f"Missing media file for {ident!r}; tried: {tried}")


def load_config(config_path: Path | str | None = None) -> tuple[dict, Path]:
    """Load, normalize with safe defaults, and validate a promo JSON manifest."""
    path = Path(config_path).expanduser().resolve() if config_path else DEFAULT_CONFIG_PATH.resolve()
    if not path.exists():
        raise FileNotFoundError(f"Promo config not found: {path}")

    with path.open("r", encoding="utf-8") as f:
        raw = json.load(f)

    cfg = copy.deepcopy(raw)
    cfg.setdefault("schemaVersion", 1)

    release = cfg.setdefault("release", {})
    name = str(release.get("name") or "PYXIS")
    version = str(release.get("version") or "ALPHA 6")
    release["name"] = name
    release["version"] = version
    release.setdefault("id", slugify_release_id(version))
    release.setdefault("stingTitle", f"{name} {version}".strip())
    release.setdefault("bootWordmark", name)
    release.setdefault("tagline", "A desktop that behaves like light.")

    timing = cfg.setdefault("timing", {})
    bpm = float(timing.get("bpm", 135))
    if bpm <= 0:
        raise ValueError(f"Invalid timing.bpm: {bpm}")
    timing["bpm"] = bpm
    timing.setdefault("durationSec", 36.0)
    timing.setdefault("stingAtSec", max(8.0, float(timing["durationSec"]) - 6.0))
    timing.setdefault("finaleLeadBeats", 2)
    timing.setdefault("trackFadeStartSec", max(float(timing["stingAtSec"]) + 0.5, float(timing["durationSec"]) - 2.5))
    timing.setdefault("bootOnlyDurationSec", 5.45)
    timing.setdefault("videoCrossfadeMs", 320)
    timing.setdefault("titleFlashBeats", 5.5)

    audio = cfg.setdefault("audio", {})
    boot = audio.setdefault("boot", {})
    boot.setdefault("webPath", "./audio/boot.mp3")
    boot.setdefault("fadeStartSec", 3.7)
    boot.setdefault("endSec", 4.0)
    boot.setdefault("flowClicks", list(DEFAULT_FLOW_CLICKS))
    boot.setdefault("bloomStartSec", 0.58)

    track = audio.setdefault("track", {})
    track.setdefault("webPath", "./audio/promo_track_135bpm.mp3")
    track.setdefault("startSec", float(boot["endSec"]))

    sfx_list = audio.setdefault("sfx", [])
    for item in sfx_list:
        if "id" not in item:
            raise ValueError("Each audio.sfx entry must define an 'id'")
        item.setdefault("webPath", f"./audio/{item['id']}.wav")

    scenes = cfg.get("scenes")
    if not isinstance(scenes, list) or len(scenes) == 0:
        raise ValueError("Config must contain at least one entry in 'scenes'")

    scenes_sorted = sorted(scenes, key=lambda s: float(s.get("startSec", 0.0)))
    seen_ids: set[str] = set()
    prev_start = -1.0
    for idx, scene in enumerate(scenes_sorted):
        sid = str(scene.get("id") or f"scene_{idx + 1}")
        if sid in seen_ids:
            raise ValueError(f"Duplicate scene id: {sid!r}")
        seen_ids.add(sid)
        scene["id"] = sid
        scene.setdefault("label", sid.upper())
        st = float(scene.get("startSec", 4.0 + idx * 5.0))
        if st <= prev_start:
            raise ValueError(f"Scene {sid!r} startSec ({st}) must be strictly after previous scene ({prev_start})")
        prev_start = st
        scene["startSec"] = st
        scene.setdefault("startOffsetSec", 0.0)
        scene["startOffsetSec"] = float(scene["startOffsetSec"])
        scene["loop"] = bool(scene.get("loop", False))
        scene.setdefault("webPath", f"./video/{idx + 1:02d}_{sid}.mp4")

        palette = DEFAULT_PALETTES[idx % len(DEFAULT_PALETTES)]
        if not scene.get("borderColor"):
            scene["borderColor"] = palette["borderColor"]
        if not scene.get("ambientStops"):
            scene["ambientStops"] = copy.deepcopy(palette["ambientStops"])

        overlay = scene.get("buttonOverlay")
        if overlay is not None:
            if not overlay.get("label"):
                raise ValueError(f"Scene {sid!r} buttonOverlay requires a non-empty 'label'")
            overlay.setdefault("activeAtSec", st + 2.0)

    cfg["scenes"] = scenes_sorted

    sting_at = float(timing["stingAtSec"])
    duration_sec = float(timing["durationSec"])
    if prev_start >= sting_at:
        raise ValueError(f"Last scene startSec ({prev_start}) must be < timing.stingAtSec ({sting_at})")
    if sting_at >= duration_sec:
        raise ValueError(f"timing.stingAtSec ({sting_at}) must be < timing.durationSec ({duration_sec})")

    outputs = cfg.setdefault("outputs", {})
    rel_id = slugify_release_id(release["id"])
    outputs.setdefault("promoMp4", f"pyxis_{rel_id}_promo.mp4")
    outputs.setdefault("bootMp4", "pyxis_boot_animation.mp4")
    outputs.setdefault("thumbnailPng", f"pyxis_{rel_id}_thumbnail.png")

    thumb = cfg.setdefault("thumbnail", {})
    if "frontCard" not in thumb:
        front_scene = scenes_sorted[min(1, len(scenes_sorted) - 1)]
        thumb["frontCard"] = {
            "sceneId": front_scene["id"],
            "frameIndex": 60,
            "borderColor": "#ffd6a5",
        }
    if "backCard" not in thumb and len(scenes_sorted) >= 2:
        back_scene = scenes_sorted[-1]
        thumb["backCard"] = {
            "sceneId": back_scene["id"],
            "frameIndex": 180,
            "borderColor": back_scene["borderColor"],
        }

    return cfg, path
