# The alpha 8 promo

Plan of 2026-12-29. Nothing is filmed yet: that starts when Andrew says so.

**The idea:** alpha 8 is the release where Pyxis looks, sounds and starts like
itself. So the promo shows it moving, with its own sounds on the beat, and ends on
a real tablet that updated itself.

## What gets better than alpha 7

| Alpha 7 | Alpha 8 |
|---|---|
| Slow zooms over still screenshots | Real motion, 60 distinct frames a second |
| The desktop in a frame, 1280x800 scaled up | Filmed at 1920x1200, fills the picture, with room for the camera to move |
| A dark smudge behind each title | Titles in clear space, or on their own beat |
| Mostly white setup pages | Colour: the wallpaper through a whole day, the apps, the dark look |
| The first 32 seconds of the track, its quiet part | The build, the drop and the full part |
| One sound effect | Pyxis's own sounds, made by what is on screen |
| 36 seconds, four scenes | 55 seconds, twelve scenes, plus a 20 second upright cut for phones |

## The cut

One bar is 1.78 s (135 bpm). 31 bars, 55.1 s. "Track" is the bar of
`pyxis_promo.wav` that plays: loudness was measured per bar, and bar 44 is the drop
(quiet), 45 to 61 the full part, 62 and 63 the tail.

| Time | Bars | Track | Picture | Title | Sound of its own |
|---|---|---|---|---|---|
| 0:00 | 3 | none | Black. Three shapes, the start-up film, and its ring opens on the living desktop | | Flow |
| 0:05 | 2 | 8-9 | The wallpaper goes from dawn to night in two bars, the launch bar changing with it | FIRST IMPRESSIONS. | |
| 0:09 | 2 | 10-11 | Files opens out of a blur, then drops into its icon, which ripples. Close: a window burns away | | Restore, Minimize, Close |
| 0:12 | 2 | 12-13 | Vela: the start page, a new tab, and it turns dark together with the desktop | A BROWSER THAT BELONGS. | |
| 0:16 | 2 | 14-15 | Notes, Contacts, Tasks: a page slides in, and the title bar says what is open | | Task |
| 0:20 | 1 | 44 | The music drops. Every window blurs away, the lock screen's clock stands alone | | Screen lock |
| 0:21 | 7 | 45-51 | Unlock on the downbeat, then one thing a bar: now playing, volume keys, just type, quick settings, a notification, show desktop and back | | Screen unlock, Click, Notification |
| 0:34 | 4 | 52-55 | "Pyxis is ready to download", Settings fills its line, the ring closes, the film, the ring opens: the new version | IT UPDATES ITSELF. | Shutdown, Flow (short) |
| 0:41 | 4 | 56-59 | The real tablet: it starts, the pen moves and resizes a window, a press of the power button locks it | ON A REAL TABLET. | |
| 0:48 | 2 | 60-61 | The camera pulls back until every scene is a card in the overview | | |
| 0:52 | 2 | 62-63 | White. The three shapes land, PYXIS ALPHA 8, the closing line | | the track's own tail |

The upright cut (1080x1920, 20 s): start-up film, windows, update, tablet, end.

The thumbnail: the dark desktop with Files and Now playing, the three shapes large.
Two versions to choose from.

## How it is filmed

- **In the virtual machine, slowed down.** Evo can run every animation 10 to 30 times
  slower, the start-up film included. Filmed slowly and sped up afterwards, every
  frame is a clean one, whatever speed the machine manages.
- **From outside.** `scripts/boot-film.py` already keeps every change of the screen
  with its time, start-up included. It needs a larger screen (1920x1200) and a pointer
  that glides.
- **What can't be slowed:** the overview's cards and the quick settings panel belong
  to the shell, not Evo. They get short shots, or a slow-motion switch in the shell
  that no release has.
- **The wallpaper's day** is stepped frame by frame with `pyxis.wallpaper.pinnedTime`.
- **Everything shown is the real Pyxis.** Only the camera, the cut, the titles and
  the colour are added. The volume and brightness indicator is not in alpha 8, so it
  is not shown.
- **The mix** ducks the track a little under Pyxis's own sounds.

Order of work: a 10 second test (start-up film, ring, one window) to judge the look
first. Then the other shots, a rough cut to look at, the finished cut, the upright one
and the thumbnail. New settings go in `releases/alpha8.json`. Alpha 5 to 7 must still
export as before, and so must the start-up film (`render_flow_layer`): Evo's code is
a copy of it.

## Not in the picture

- Sounds from `system-sounds/`, and songs or covers that aren't ours. Now playing
  shows the promo's own track, with a cover drawn for it. Jukie stays out.
- Samsung's or Verizon's marks: the tablet is filmed from the first shape on, and its
  back stays out.
- Real accounts, network names, addresses, or websites of others. The person in it is
  Ada, as in the tests.

## From Andrew

1. **"We are good"**, after using 0.8.0-alpha8.7 for a while.
2. **Three clips of the tablet with a phone.** Phone sideways and still (leaned on
   something), 4K at 60 if it has it, a dark room, no lamp in the glass:
   1. Restart it and film until the desktop has been there for 5 seconds.
   2. With the pen: move a window, make it bigger, close it. Slowly, twice.
   3. Press the power button to lock it, wait 3 seconds, unlock it. Use an account
      with nothing private on the desktop, and keep the password out of the picture.

   Without them the tablet scene goes, and the cut is 48 seconds.
3. **The closing line.** Proposed: **"It looks like itself now."** Others: "Starts like
   it means it." or "Look. Listen. It's Pyxis."
