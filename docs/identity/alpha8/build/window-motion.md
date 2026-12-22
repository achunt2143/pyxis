# Checking motion in a running Alpha 8 desktop

Use the [motion guidelines](../../pyxis-identity.md#7-motion-lumen) for timings and the [Vela measurements](vela-motion.md) for app-level profiling. A useful test keeps one point in view, such as a filename, the next task or the knob on a saved switch.

## Window motion

Boot the development image with `scripts/emulate.sh`. Test at normal speed first. A preview inside Bloom can show app transitions, but only Evo draws the window frame and its effects.

1. Launch Files from a fresh boot. Close it and repeat. Look for the first panel edges and controls while the frame is still coming into focus. A folder can still be loading. The title and a white rectangle alone are a missed reveal.
2. Maximize and restore. Follow the word **Files** as the columns move. One layer should carry the fast part. The blend should be brief and there should be no black frame. Reverse direction before the frame settles.
3. Minimize and restore. Watch the handoff between the departing window and its dock mark. Interrupt the minimize with a restore. The shape should reverse at its current position.
4. Close the window. Follow the edge away from the close button. A little texture belongs at that edge. Scattered holes across distant words compete for attention.
5. Repeat with Reduced and Off. Reduced uses short fades. Off should show the result immediately.

In Full mode, the bundled Duyo apps use the first document title after a paint opportunity to tell Evo that the initial view has mounted. The window identity still comes from the Wayland security context. While Bloom is waiting or drawing the entrance, Evo keeps frame callbacks flowing to the underlying surface. The usual one-second throttle for an occluded surface would otherwise exceed the 850 ms fallback. This fallback lets a slow or failed page appear. Native clients and the standalone Vela browser do not participate.

For an automated pass, run `scripts/serial-test.py --memory 6144 --script scripts/serial-tests/alpha5-animations.txt` against the built development image. Compare the started and completed counts in `GetAnimationState` after settling. A matched pair also counts an interrupted effect. Shader draw counts in `GetLumenState` do not measure display refresh. Use slower playback for inspecting shape and blending only. Slowing Evo leaves app loading at normal speed.

## App and shell motion

| Try | Watch |
| --- | --- |
| Open and close a long task at wide and narrow widths | The next task holds its vertical position. The title may wrap earlier to keep this space. |
| Visit Sound with a saved switch on | The section is already readable on entry. The switch first appears in the saved position. Change it deliberately to see it travel. |
| Open Add Bookmark in the Duyo Browser view, then cancel | The list makes room for the form and moves back continuously. Keyboard focus returns to the trigger. The image opens the standalone Vela browser, so exercise this view through the Browser package. |
| Open Cards with enough windows to overflow | Line wheel steps glide a short distance. Reverse before settling, then try a pixel scroll, pointer press and keyboard action. Each takes control immediately. |

For regression coverage, run `npm run check:panels` and `BROWSER=firefox npm run check:panels` in Remochi after building the library. The checks cover both widths, retained panels, keyboard focus, gesture cancellation and inspector motion in all three modes.
