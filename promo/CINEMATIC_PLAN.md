# Cinematic recordings for the promo kit

A plan for moving the promo's footage from "screen captures, dissolved on the
beat" to shots that look filmed. The Alpha 7 promo is the first cut made this
way. Its story is the release's theme: **install, update, recover**.

## Where the footage stands

- Alpha 5's clips are PNG stills from `target/serial-shots/`, cross-dissolved
  by `build_alpha5_clips.py`. No real motion.
- Alpha 6's clips (`target/captures/Clip_0*.mp4`) are 1280x800 at 60 fps,
  4–9 s each. `export_video.py` scales them *up* into a 1556x972 viewport, so
  every frame is softened by about 1.2x.
- The harness can only take stills: `#!shot` is one `grim` call over serial,
  and the VM's output is fixed at 1280x800 (`SCREEN_W/H` in `serial-test.py`).
- A software-GL VM drops frames under load. A live capture of a Lumen
  animation shows that jitter.

## The core trick: slow the system down, then speed the footage up

Evo already slows every animation: `EVO_ANIMATION_SCALE` goes up to 100, and
`SetAnimationSettings {scale}` changes it live. Capture at scale 10–30 at
whatever frame rate the VM manages. Then retime the footage by the same factor
and resample it to 60 fps. At scale 20, a 12 fps capture is 240 fps of
real-time motion, so every output frame is a clean, distinct frame. VM jitter
disappears, and motion blur can be made honestly by averaging the
sub-frames (4–8 per output frame).

This is offline rendering using the system's own animation clock, and Evo
needs no changes for it. It covers the main parts:

| Moves | Clock | Slowed by |
|---|---|---|
| Evo: Bloom, Droplet, Rise, Evaporate, Recede, geometry, glint, Veil and Clear | Evo's animation clock | `EVO_ANIMATION_SCALE` (works today) |
| Bloom/app CSS and Web Animations | Gecko | `document.getAnimations()` `playbackRate`, set by a "director mode" (new, below) |
| Bloom's framer-motion springs | framer's own frame loop | framer's global time scale, set by director mode (check it's there in our framer version) |
| Daylight's palette over the day | `pinnedTime` | step `pyxis.wallpaper.pinnedTime` once per captured frame: a deterministic 24-hour timelapse |
| Typing, cursor | the harness | slow down the script itself |

**Director mode** is one dev-image-only setting, `pyxis.dev.timeScale`. Evo
reads it as its animation scale, and Bloom and the SDK apply it to Gecko
animations and framer. That way a single knob slows the whole desktop, not
just the compositor. Keep it out of the release schema.

## Capture pipeline

1. **Resolution.** Add `--screen WxH` to `serial-test.py`, keeping 1280x800 as
   the default so the existing suites' coordinates still hold. Record at
   **1920x1200**: it downscales into the promo's 1556x972 viewport instead of
   scaling up, and it leaves room to punch in by about 1.25x. Skip HiDPI for
   now: Evo doesn't read the output scale yet (see `udev.rs`'s TODO).
2. **Recorder.** Add `#!record start NAME [--fps N]` / `#!record stop` to the
   harness. v1 runs a `grim -t jpeg -q 95` loop in the guest, writing to
   `/var/tmp/rec/NAME/` with a `date +%s%N` timestamp for each frame, then
   `--pull`s the folder. v2 uses `wf-recorder` (in Debian; add it to the dev
   profile's packages) if the VM can encode fast enough. Either way the
   timestamps are the source of truth for retiming.
3. **Smooth cursor.** QMP pointer moves jump. Add `#!pointer glide X Y MS`,
   an eased path sent as many small moves. In the shot scripts, hide the real
   cursor and composite a styled cursor in post, along the same path.
4. **Shots as scripts.** Each shot is a harness script in `promo/shots/`
   (`#!pointer`, `#!type`, `#!key`, `echo-cli` for state). Every take replays
   the same way, so you can shoot five and keep the best.
5. **Retime.** `promo/retime.py`: timestamped frames plus a scale factor in,
   a 60 fps 1920x1200 lossless clip out (GStreamer, since the host has no
   ffmpeg), with optional sub-frame motion blur.
6. **Plates for parallax (stretch goal).** A deterministic scene can be shot
   twice: once with windows, once of the wallpaper alone (`still` motion and a
   pinned time make both passes identical). Composite them with a slight
   depth offset for a real parallax push-in.

## Kit changes (`export_video.py`, `promo_config.py`, `timeline.js`)

- **`camera` per scene**: keyframes `{t, cx, cy, zoom, rot}`, eased, for slow
  push-ins and pans across the 1920x1200 source.
- **`retime`**: the scale a clip was shot at, so the kit can take raw
  captures directly.
- **`grade`**: lift/gamma/gain in OKLab, a gentle S-curve, film grain matched
  to Daylight's grain, and an optional 2.39:1 letterbox for the hero shots.
- **Transitions in Pyxis's own motion language** instead of plain
  crossfades: an Evaporate burn from a corner, a Droplet iris that closes to
  an accent orb and reopens on the next scene, and a Veil blur-through.
- **Outputs**: add `verticalMp4` (9:16, the camera tracks the subject) and
  `squareMp4` beside the 16:9 cut.
- **Depth of field**: blur from a mask outside the subject's rectangle (the
  window rect from `ListWindows`, saved alongside each take).

## Alpha 7 shot list (135 bpm; a 45 s cut plus a 15 s vertical)

| # | Beat | Shot | How |
|---|---|---|---|
| 1 | Cold open | Black, then the systemd-boot menu: *Pyxis 0.7.0*, *Pyxis 0.6.x*, *Pyxis Recovery*. A slow push-in on the menu | Before Evo starts there's no GL scanout, so QMP `screendump` or the VNC tool in `target/history-shots/tools` works here |
| 2 | "Pyxis installs itself" | The installer on the live ISO: language, then disk. Macro push-in on the typed confirmation of the disk's model | harness `--cdrom` + `--disk blank:` (lane a7-harness); director mode for the wizard's page transitions |
| 3 | | Progress bar, restart, the new account's first desktop blooming in | real time for the progress (speed-ramped 8x), slow-mo for the Bloom |
| 4 | "keeps itself current" | Settings → Updates: Check now, the progress line filling, "Restart to finish updating" | `--update-server` with the publisher's dev channel; the camera tracks the progress |
| 5 | | Restart into N+1. About reads the new version. Match-cut on the version number | two takes, cut on the digit |
| 6 | "and can be put right" | A deliberately broken N+2: the screen stays black, three tries, then N+1 comes back with *"Pyxis went back to 0.7.1 because…"* | the exit criterion `alpha7-update` *is* this shot. Shoot it from that suite |
| 7 | | Pyxis Recovery: the Slint menu, Pyxis's corners and colours, choosing "Boot the other slot" | linuxkms on virtio-gpu, so check whether `screendump` sees it; the serial mirror drives it |
| 8 | Breath | The Files makeover: panes sliding on the RepanelStack, then a narrow width with one pane at a time | director mode at 4x |
| 9 | Beauty | Lumen at 60 true fps: a window Evaporates, another Droplets into the launch bar and the icon ripples | scale 20, retimed, 6-sample motion blur |
| 10 | Day | A 24-hour Daylight timelapse behind a floating Notes window, ending on the lock screen's lens clock | `pinnedTime` stepped per frame |
| 11 | Sting | "PYXIS ALPHA 7 · Install. Update. Recover." | the kit's existing Sting |

The vertical cut uses shots 2, 6, 9 and 10, with the camera following the
subject.

## Rules for anything public

- **Sound comes only from `/home/andrew/geckos/pyxis-sounds/`.** Never from
  `system-sounds/`: those are webOS samples with unconfirmed licensing.
- **Footage is real.** Every frame comes from a booted image. Only the
  camera, grade, cursor and transitions are added in post. Shot 7 must be
  the real recovery UI, not a desktop preview of it.
- Keep each take's script, scale and image version next to the clip
  (`promo/shots/<shot>/take-N.json`), so a shot can be re-shot on the next
  image.

## Order of work

| Phase | What | Depends on |
|---|---|---|
| P0 | `--screen`, `#!record`, `#!pointer glide`, `retime.py`; re-shoot one Alpha 6 Lumen scene to prove it | nothing; can start now |
| P1 | Kit: `camera`, `retime`, `grade`, Pyxis transitions, vertical output | P0 |
| P2 | Director mode (`pyxis.dev.timeScale` across Evo, Bloom and the SDK) | P0 |
| P3 | Shoot shots 8–10 (they exist today), then 2–7 as the Alpha 7 lanes land | wave 1 and 2 of Alpha 7 |
| P4 | Edit, with the beat grid locked to the new track; promo, vertical cut and thumbnail | P1–P3 |

Open question for you: how were Alpha 6's `Clip_0*.mp4` recorded? If it was a
host screen recorder over `make run`, P0's retime path replaces it. If you'd
rather keep that workflow, slow-mo plus retime still applies on top of it.
