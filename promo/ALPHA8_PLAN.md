# The alpha 8 promo

Plan of 2026-12-29. Andrew gave the go the same afternoon. Everything but the
real-device shots is made first; those are filmed together at night.

**The idea:** alpha 8 is the release where Pyxis looks, sounds and starts like
itself. So the promo shows it moving, with its own sounds on the beat, and ends on
real hardware. Which device it is doesn't matter and isn't said.

## What gets better than alpha 7

| Alpha 7 | Alpha 8 |
|---|---|
| Slow zooms over still screenshots | Real motion, 60 distinct frames a second |
| The desktop in a frame, 1280x800 scaled up | Filmed at 2880x1620, fills the picture, with room for the camera to move |
| A dark smudge behind each title | Titles in clear space, or on their own beat |
| Mostly white setup pages | Colour: the wallpaper through a whole day, the apps, the dark look |
| The first 32 seconds of the track, its quiet part | The build, the drop and the full part |
| One sound effect | Pyxis's own sounds, made by what is on screen |
| 36 seconds, four scenes | 57 seconds, thirteen scenes, plus a 20 second upright cut for phones |

## The cut

The track is 122 bpm (fitted to its own kicks; earlier promos were cut to 135, which it
isn't), so a bar is 1.967 s. Its downbeats are at 1.508 s + n bars. Bar 39 is the breath
before the drop and bar 40 the drop, at 80.196 s. From the third bar on the film plays
**one unbroken stretch** of it, bars 31 to 57: no edit to hear anywhere. 29 bars, 57.0 s.

| Time | Bars | Track | Picture | Title | Sound of its own |
|---|---|---|---|---|---|
| 0:00 | 2 | none | Black. Three shapes, the start-up film, and its ring opens on the sunset | | Flow |
| 0:04 | 3 | 30, swelling in; from 31 at 0:05.9 | A whole day passes: night first, and the music comes in with the sunrise | FIRST IMPRESSIONS. | |
| 0:10 | 2 | 33-34 | Files opens out of a blur, drops into its icon, comes back, and burns away | | Minimize, Restore, Close |
| 0:14 | 2 | 35-36 | Vela: the start page, a new tab, and it turns dark | A BROWSER THAT BELONGS. | |
| 0:18 | 2 | 37-38 | Close: a line typed in Notes, a face in Contacts, a task ticked off | | Task |
| 0:22 | 1 | 39 | The music breathes in. Every window blurs away, the clock stands alone | | Screen lock |
| 0:24 | 6 | 40-45 | **The drop.** Unlock on it, then one thing a bar, each at another time of day: now playing (evening), just type (noon), the apps (dawn), a message (night), show desktop and back (evening) | | Screen unlock, Message |
| 0:35 | 3 | 46-48 | "Pyxis is ready to download", Settings fills its line, the ring closes, the ring opens: the new version | IT UPDATES ITSELF. | Notification, Shutdown |
| 0:41 | 3 | 49-51 | A real device in a dark room: it starts, and on the second bar its ring opens and lights the keyboard; then a day passes behind an open app | ON A REAL DEVICE. | |
| 0:47 | 2 | 52-53 | Everything open flies into the cards, one is picked, then all of it gives way to the sky | | |
| 0:51 | 3 | 54-57 | White. The three shapes land, PYXIS ALPHA 8, the closing line | | the track's own tail |

The upright cut (`releases/alpha8-upright.json`, 1080x1920, 20 s): the start-up film, the
day on the drop, now playing, just type, the apps, a message, the real device, end.

The thumbnail (`film/thumb.py`): the start-up's ring opening from black onto the sky, with
the three shapes in it. Andrew chose the one at dawn:
`pyxis_alpha8_thumbnail.png`.

## How it is filmed

Everything is in `promo/film/`:

- `stage.py` starts a virtual machine with today's programs, 2880x1620 at scale 2, films
  its screen from outside and takes cues; `dress.sh` moves Ada in.
- **Slowed down, sped up again.** Evo runs its animations up to 10 times slower and
  `slow.js` does the same to the shell's and the apps' pages, so every frame of the film
  is a clean one, whatever the machine manages. Only the filmed copies carry it.
- **The day is real:** the machine's clock is set forward minute by minute, and clock,
  wallpaper and launch bar follow by themselves.
- **The update** runs Pyxis's own screens over a stand-in for the download server. The
  versions are the ones the first real update over the network had.
- `cut.py` puts it together from `releases/alpha8.json`, everything in bars and beats.
- **Everything shown is the real Pyxis.** Only the camera, the cut, the titles and
  the colour are added. The volume and brightness indicator is not in alpha 8, so it
  is not shown.
- **The encoder's cap:** `x264enc` stops at 2 Mbit/s unless told otherwise, which turned
  the skies to blocks (alpha 5 to 7 were made under it). `cut.py` lifts it.
- **The mix** ducks the track a little under Pyxis's own sounds.

Alpha 5 to 7 still export as before, and so does the start-up film
(`render_flow_layer`): Evo's code is a copy of it.

## Not in the picture

- Sounds from `system-sounds/`, and songs or covers that aren't ours. Now playing
  shows a made-up song with a cover drawn for it. Jukie stays out.
- The device's maker, model or marks: it is filmed from the first shape on, close,
  and its back and its keyboard's logo stay out. No word about what it is.
- Real accounts, network names, addresses, or websites of others. The person in it is
  Ada, as in the tests.

## The night shoot

Andrew holds the camera and watches the viewfinder. Claude runs the device over the
network, so nobody's hands are in the picture and a take can be done again exactly.

- **Camera:** on a stand, sideways, 4K at 60 if it has it. Dark room, no lamp in the
  glass, the screen filling the frame with a little of its edge showing. Focus and
  exposure locked on the lit desktop. If dark bands roll through the picture, the
  shutter goes to 1/60 or 1/120.
- **Each take:** Andrew says "rolling", Claude starts it, five seconds of stillness,
  the take, three seconds of stillness, "cut".
  1. The start: a restart, from black to the desktop.
  2. The show, about 25 s: apps open out of the blur, one drops into its icon and comes
     back, the wallpaper goes from dawn to dusk, the cards, show desktop. No hands.
  3. The lock: the windows blur away and the clock stays.
- Before the first take Andrew closes his windows. His settings, notes, contacts and
  tasks are put aside on the device (renamed, not touched) and Ada's shown instead;
  `restore` puts them back. `promo/film/device.sh ADDRESS prepare|play|lock|restart|restore`.

**Done on 2026-12-29, 22:06 to 22:09**, in one recording of four minutes. Used are the
start (from the first ring on, so the maker's name is never seen) and the day. The phone
filmed in HDR and dropped to 30 pictures a second in the dark; `film/clip.py` brings its
colours to ordinary ones. The right of the picture falls into black (`dark` in the
config), where the title stands and a box in the room was. The day runs at 1.65 times
its speed, and the second after the ring opens, when the camera was blinded, at 1.5.

Seen on the device and left out: apps took about three seconds to appear and showed white
before they painted, so Contacts was photographed white for its card.

## The closing line

**"Go on. Start something."** Andrew chose it on 2026-12-29. A nudge from a friend: the
wink is in the first half, the meaning in the second. Both cuts already end on it.
