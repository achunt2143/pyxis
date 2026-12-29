# Pyxis sounds

The Alpha 8 theme uses Andrew’s original Pyxis recordings. The masters
remain outside this tree. `originals.sha256` identifies the 32 input files.
Flow (boot), Error, Horizon Alarm, Spark and Core Mnemonic are byte-for-byte
copies. Promo stays with the film. The other 26 source cues have new
renders, and Warning and Screen Capture are new combinations of sounds.
See the [identity guide](../docs/identity/pyxis-identity.md#9-sound) for the
musical vocabulary.

**Flow is the startup recording.** Keep it at its original rate and length.
The [promo timeline](../promo/promo.config.json) places twelve opening
clicks from 0 to 600 ms and starts the bloom at 580 ms. The standalone
animation lasts 5.45 seconds. Core Mnemonic is the pitch and texture
reference for system sounds, with no automatic playback of its own.

**Licence.** The sounds here are original work, licensed with the rest of this
repository under Apache-2.0 (`LICENSE`). None is sampled from another system.

## Building and listening

Both mkosi profiles and the legacy rootfs builder run `sounds/install.sh`.
They install the 33 stereo WAVs in `/usr/share/sounds/pyxis` and relative
aliases from `events` in its `stereo` directory. Normal OS builds require
only the renders in `pyxis/`. To reproduce them, use Python 3 with NumPy,
SciPy and SoundFile. From the repository root, run

```sh
out=$(mktemp -d)
python3 sounds/render.py /path/to/pyxis-sounds --out "$out"
diff -qr sounds/pyxis "$out"
```

On the device, play a cue by its stem through the SDK’s `playSystemSound`
or run

```sh
echo-cli call org.pyxis.sound play --interface org.pyxis.sound --args '{"name":"task"}'
```

## Loudness

`python3 sounds/loudness.py` prints each cue's loudest 400 ms (BS.1770) and
true peak. `scripts/tests/test_sound_loudness.py` holds them to these limits
in CI:

| Cues | Loudest 400 ms |
|---|---|
| Gestures (`click`, `swipe`, `window-*`, `screen-lock`, `screen-capture`) | -37 to -25 LUFS |
| Everything that calls for attention | -24 to -14 LUFS |

No true peak is over -1 dBTP. Core Mnemonic is louder; nothing plays it by
itself.

## When the desktop speaks

For someone who would not hear a cue, Settings → Sound → Visual alerts gives
notifications a coloured edge, and Evo flashes the screen for a critical one
(`evo/src/shell/flash.rs`).

- Evo asks for the boot sound ahead of the boot animation's first frame, so its
  clicks and chord land where the film has them: 45 ms ahead at first, then by
  what this computer took the last time (`evo/src/shell/sound_lead.rs`). The startup
  switch can suppress the phrase. Power-off waits for the short farewell.
- Notification delivery chooses Task, Email, IM Text or the general
  Notification. An app posting a notification should let Echo play it.
- Successful package installs, lock changes, USB device arrival and removal,
  charging changes and battery thresholds have their own feedback.
  Bloom compares successive battery readings, so opening the desktop with
  a device already attached or the battery already low stays quiet.
- Window gestures are opt-in under Settings → Sound. Evo plays them, in
  time with the motion it draws (`evo/src/shell/cues.rs`): Minimize as the
  window lands in its icon, Restore as it leaves, Maximize and Unmaximize as
  the frame starts to move, Close as the window starts to dissolve. Show
  desktop makes one sound for all its windows. Opening, tiling and
  fullscreen stay quiet.
- A cue reaches the speaker about 45 ms after Evo asks for it (reference VM,
  21 December 2026). A landing is known ahead, so it is sent 35 ms early and
  was heard within 13 ms of the ripple.
- Changing the volume ticks once (Click), at the new level, when the
  slider stops.
- The alert level controls short cues. Do Not Disturb suppresses ambient feedback and
  ordinary notifications. Critical notifications follow the notification
  service’s existing rules.
- The catalog also includes cues available to callers on demand. For
  example, installing the theme does not schedule an alarm, enable
  keystroke sounds or play a click on every button.
