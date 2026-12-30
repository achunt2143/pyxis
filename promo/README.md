# Pyxis Promo Kit

Config-driven promo generator for **Pyxis** releases. One JSON manifest drives the full-screen interactive web player, 1080p60 full promo MP4, 1080p60 standalone boot animation MP4, and 1920×1080 promotional thumbnail.

## Reusing This Kit for a New Release

You can spin up a new version (e.g., **Pyxis Alpha 7**, **Beta 1**, **1.0**) in two ways:

1. **Ask Antigravity directly:**  
   > *"Create a Pyxis Alpha 7 promo using these clips [...] and this track [...]"*  
   The agent can run `build_promo.py --init ...` + `--stage --all` using this exact kit.

2. **One-command CLI workflow:**

   ```bash
   cd /home/andrew/geckos/geckos/promo

   # 1. Scaffold releases/alpha7.json from raw clips and audio track
   python3 build_promo.py --init releases/alpha7.json \
     --version "ALPHA 7" \
     --bpm 135 \
     --track /path/to/new_track.wav \
     --clips /path/to/clip1.mp4 /path/to/clip2.mp4 /path/to/clip3.mp4 /path/to/clip4.mp4 \
     --titles "A DESKTOP..." "...THAT BEHAVES LIKE LIGHT." "REAL TIME. REAL DAY." "" \
     --button-label "SYSTEMD"

   # 2. (Optional) Fine-tune startSec, startOffsetSec, colors, or thumbnail frames in releases/alpha7.json

   # 3. Stage web assets + export promo MP4 + boot MP4 + thumbnail PNG
   python3 build_promo.py --config releases/alpha7.json --stage --activate --all
   ```

---

## CLI Reference (`build_promo.py`)

| Flag | Description |
| :--- | :--- |
| `--config <path>` | Manifest to read (default: `promo.config.json`). |
| `--validate` | Validate config integrity, check all media paths, and print the beat/cue timeline. |
| `--stage` | Losslessly remux MP4 captures (`faststart=true`, or transcode non-H.264), encode 320 kbps CBR MP3s, copy WAV SFX, and verify Lato `.woff` fonts. |
| `--force` | Re-encode/remux staged assets even when destination files are newer than sources. |
| `--activate` | Copy `--config` to `promo.config.json` so `http://127.0.0.1:8080/` plays that release by default. |
| `--promo` | Render the full `1920×1080 @ 60fps` MP4 to `outputs.promoMp4`. |
| `--boot` | Render the standalone `1920×1080 @ 60fps` boot animation MP4 to `outputs.bootMp4`. |
| `--thumbnail` | Render the `1920×1080` PNG thumbnail to `outputs.thumbnailPng`. |
| `--all` | Run `--stage`, `--promo`, `--boot`, and `--thumbnail` together. |
| `--init <out.json>` | Generate a new release manifest (`--version`, `--track`, `--clips`, optional `--bpm`, `--titles`, `--button-label`, `--duration`). |

You can also invoke `export_video.py --config <path> --mode promo|boot` or `make_thumbnail.py --config <path>` directly.

---

## Config Schema (`promo.config.json`)

- **`release`**: `{ id, name, version, stingTitle, bootWordmark, tagline }`  
  Drives the opening card eyebrow, standalone boot wordmark, white Sting title, and thumbnail typography.
- **`timing`**: `{ bpm, durationSec, stingAtSec, finaleLeadBeats, trackFadeStartSec, bootOnlyDurationSec, videoCrossfadeMs, titleFlashBeats }`  
  Controls the BPM beat grid (`60 / bpm`), total promo length, Sting entry time, pre-Sting surge lead, and track fade-out.
- **`audio`**:
  - `boot`: `{ source, webPath, fadeStartSec, endSec, flowClicks, bloomStartSec }` — optical choreography locks to `flowClicks` and `bloomStartSec`.
  - `track`: `{ source, webPath, startSec }` — backing music entry.
  - `sfx`: `[{ id, source, webPath }]` — reusable sound effects referenced by `buttonOverlay.sfxId`.
- **`scenes`**: Ordered array of 1 to N video scenes:
  - `id`, `label`, `startSec`, `source`, `webPath`, `startOffsetSec`, `loop`
  - `title`: Large Lato Light uppercase headline (`null` to omit)
  - `borderColor` & `ambientStops`: Per-scene Lumen glow & waterdrop rim tint (auto-assigned from Remochi/Lumen palettes if omitted)
  - `buttonOverlay` *(optional)*: `{ label, activeAtSec, sfxId }` renders the Remochi `( BUTTON )` overlay and triggers `#69cdff` underline + SFX at `activeAtSec`.
- **`thumbnail`**: `{ backCard, frontCard, title?, subtitle?, tagline? }`  
  Each card uses `sceneId` (or direct `source`), `frameIndex` (or `timestampSec`), and `borderColor`.
- **`outputs`**: `{ promoMp4, bootMp4, thumbnailPng }`.

---

## Live Browser Preview

```bash
cd /home/andrew/geckos/geckos/promo
python3 -m http.server 8080
```

- Default release (`promo.config.json`): `http://127.0.0.1:8080/`
- Preview any other config without activating it: `http://127.0.0.1:8080/?config=releases/alpha7.json`
- Controls: `F` Fullscreen · `S` Playback Speed (`1.0×` / `0.5×` / `0.25×`) · `R` Reset · `D` Beat HUD

## From Alpha 8 On: Filmed, Not Captured (`film/`)

`film/` films the real desktop in a virtual machine at 2880x1620, slowed down, and cuts
it on the music's beats. `ALPHA8_PLAN.md` says how and why.

```bash
python3 -B promo/film/stage.py &                 # the set; ready when it says "listening"
bash promo/film/dress.sh                         # Ada moves in
python3 -B promo/film/cue.py 'slow 5' 'rec drawer' 'move 36 778' 'click' 'wait 4' 'cut' 'slow 1'
python3 -B promo/film/cut.py promo/releases/alpha8.json --draft   # or --still SECONDS OUT.png
python3 -B promo/film/cue.py quit
```

Takes go to `target/film/takes/` (not in git, about 2.6 GB). Real devices are filmed with
`film/device.sh`, which puts the owner's things aside first and back afterwards;
`film/clip.py CLIP NAME --from S --to S` makes a stretch of the camera's clip a take. `film/thumb.py` draws the thumbnail.
