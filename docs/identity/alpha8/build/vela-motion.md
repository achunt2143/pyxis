# Alpha 8 motion in Vela

15 December 2026 · [Preview gallery](index.html) · [Timing samples](vela-motion.csv) · [Try Files locally](http://localhost:5182/motion.html)

## What changed

Files and Tasks prepare a single empty inspector when idle. Selecting something still works immediately on a busy system. File reads start on selection. Closing releases the populated inspector after the return, unless the user has already reopened it. Hidden Files spinners stop animating.

The incoming Remochi panel travels from its own width offscreen using a transform. Its slot stays fixed so the text does not rewrap during travel. The previous column still changes width on a wide screen. In a narrow stack the previous body stays mounted and inert behind the sliver. This preserves scroll position and live sessions through a return gesture. Dividers share one CSS coordinate, and shadow handles measure after layout. The Tasks inspector now reserves room for its divider even in a short scrolling column.

The Vela profiler showed a background about:newtab page doing layout during the first Files transition. Pyxis app profiles and the shell skip this speculative page. The standalone web browser keeps its existing behavior. The original button caps and the 360 ms forward, 300 ms back and 260 ms section timings stay in place.

## Measurement

The first response improved most in Files and Tasks. Once Files was moving, the 95th percentile interval was almost unchanged. The tuned build still had occasional longer gaps, all at desktop width. Three came from a single open in run 4. The six launches do not establish a reduction in dropped frames.

| Measure | Before | Tuned |
| --- | ---: | ---: |
| Files open, median first callback across 30 actions | 23 ms | 14 ms |
| Files close, median first callback across 30 actions | 17 ms | 11.5 ms |
| Files, 95th percentile submission interval | 17.4 ms | 17.3 ms |
| Files, intervals above 25 ms | 4 / 1,084 | 8 / 1,067 |
| Files, longest interval | 39.4 ms | 40.0 ms |
| Tasks open, median first callback across 3 actions | 46 ms | 29 ms |
| Settings Sound, median first callback across 3 actions | 51 ms | 48 ms |

The first callback measures the delay from a scripted action to the next animation callback. Wayland gaps measure the time between consecutive Mesa EGL surface commits inside the nominal motion window, starting at the action. At 60 Hz a refresh takes 16.7 ms. We flag intervals above 25 ms. Submissions can arrive early or late relative to a refresh, and a callback can run before rendering finishes. Neither metric measures physical scanout. The gap count also excludes time before the first submission and after the last one.

Earlier short comparisons varied between runs. In one paired run, gaps over 25 ms fell from 26 to 15 in slightly longer sampling windows. In the first four launches below, that count rose from 2 to 7 with the nominal windows. Profiling also caught occasional stalls over 150 ms in both builds. Treat these as a reason to investigate the whole rendering path. Zero missed frames remains unverified.

## Test conditions

- Ran the local Vela 153.8.0esr binary on host Wayland, with Nova rendering preferences, fresh temporary profiles and production bundles served over loopback. Vela reported a Radeon R9 200 Series or similar. The app viewport was 755 px tall at 1×. All data came from local fixtures.
- Six fresh launches in tuned, before, before, tuned, before, tuned order. Each of the first four opened README.md and closed the inspector four times at 1,000 px and three times at 510 px. The last two extended this to nine and seven pairs. The final tuned launch includes the additional divider minimum size. Each run also added a task and opened Sound in Settings once at 1,000 px. The Tasks reference already used the new panel motion, before preparing its inspector at idle.
- Each Files page waited 2.5 seconds on desktop or 1.5 seconds at narrow width, then collected 480 ms of idle frames. Each action began inside an animation callback. The driver recorded 470 ms after opening, 415 ms after closing and waited another 90 ms between actions. Wayland client tracing recorded the EGL commits. In the CSV, times_ms lists submission times in milliseconds since each action. The 95th percentile uses nearest rank on the pooled consecutive differences within each row.
- Also exercised New note, New contact, Terminal profile, Browser bookmarks, Installer package review and Setup keyboard selection in Vela. The installer and setup checks stopped before making changes. Firefox and Chromium covered panel focus, gestures, resize and Full, Reduced and Off modes.
- A Pyxis image running Evo with real service calls is still needed for device presentation timing. Check a cold launch, fast reversals and opening a large directory while previews load.

## Shared controls in Vela

20 December 2026 · [Inspector timing samples](vela-controls.csv)

All nine Alpha 8 app bundles and Bloom ran in Vela 153.8.0 on host Wayland with Nova rendering preferences and local fixture data. The window widths below are measured content widths. These runs exercised the web UI. They do not establish presentation timing under Evo or include real Echo service latency.

| Inspector | Actions | Median first callback | 95th percentile interval | Intervals over 25 ms | Longest |
| --- | ---: | ---: | ---: | ---: | ---: |
| Files · 1128 px | 16 | 20.5 ms | 18.7 ms | 9 / 294 | 30.4 ms |
| Files · 500 px | 16 | 24 ms | 17.7 ms | 7 / 296 | 34.4 ms |
| Tasks · 1128 px | 16 | 18.5 ms | 17.5 ms | 4 / 299 | 50.5 ms |
| Tasks · 500 px | 16 | 18 ms | 17.2 ms | 6 / 303 | 30.2 ms |
| Combined | 64 | 19 ms | 17.6 ms | 26 / 1192 | 50.5 ms |

Two fresh profiles visited both widths in opposite order. Each visit opened and closed the README.md inspector in Files and the Call Mira task in Tasks four times each. A sample begins in a requestAnimationFrame callback. The first callback column measures time to the next callback. The interval columns measure consecutive Wayland Mesa EGL surface commits in the first 370 ms of opening and 310 ms of closing. These windows cover the 360 ms entrance and 300 ms return with 10 ms of tolerance. The CSV stores timestamps relative to the input action in milliseconds. A long interval is a pacing warning. Counting actual missed presentations requires compositor feedback.

The separate interaction checks covered the following flows.

- **Files** opened and closed through fast reversals. A cancelled pointer drag returned to the original slot, a released drag dismissed the inspector, and resizing preserved the open file. Arrow keys stepped between reveal positions. Full motion slid, Reduced faded and Off settled immediately.
- **Tasks, Contacts and Notes** opened details at wide and narrow widths. Editing a contact and creating a note moved focus to the writing field.
- **Settings and Browser** switched sections and views. **Terminal** opened its session menu and Profile. **App Installer and Setup** advanced and returned through wizard steps using mock data. Testing stopped before making system changes.
- **Bloom** opened the launcher, Quick Settings, the power confirmation and notifications. Cards responded to the wheel, Home and End, closing a card and switching to a remaining app. The Quick Settings heading stayed visible with Power expanded at 666, 556 and 416 px of viewport height.

The shell and section checks include startup work and periods where the scene was stationary. Their intervals are excluded from the inspector table. In the initial run, Sound took 39 ms at desktop width and 46 ms at narrow width to reach the next callback. A fresh launch remains worth checking on device.
