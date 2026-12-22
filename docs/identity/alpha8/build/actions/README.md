# Icons and commands

19 December 2026 · [Alpha 8 design review](../README.md)

Read the verbs in Notes, then follow the Downloads symbol from the sidebar to the folder list in Files. The verbs tell you what you can do. The symbols help you recognise the same thing in another view.

![Notes uses Pin, Copy, Export and Delete between upright caps](notes.png)

![Files uses matching symbols in Favorites and Home](files.png)

## The family

Pyxis owns the 35 shared drawings in `@pyxis/app-sdk/glyphs`. Vela keeps its sailboat. All use a 24-unit grid. A second tint of the foreground colour picks out a fold, a stack or a selected surface. Keep the name visible alongside a symbol when people need to distinguish similar places.

![The 35 shared glyphs and the Vela sailboat](glyphs.png)

![Settings uses symbols to identify sections](settings.png)

## Compact layouts

In Browser, a bookmark title and its address keep the first line of the row when the commands need more room. In Bloom, the speaker shows volume state while Lock and Power are words. The same caps, label weight and press behaviour carry across both themes.

| Bookmarks at 320 px | Quick settings at 390 px |
| --- | --- |
| ![Bookmark actions wrap below each site](bookmarks.png) | ![Power commands in dark mode](../bloom/now-power.png) |

## Review checks

- Keep icons and emoji out of command labels. Check the resting position and press travel of both caps.
- Check that changing a state changes the label, including Pin and Unpin. Test Copy text and Copy path separately.
- Check the location as well as the folder name. A folder named Downloads inside a project keeps its ordinary folder symbol.
- Keep a spoken name for standalone controls such as mute, field clear and window close.

These examples use local development data. The examples were captured in Firefox and Chromium.

[Reproduce the preview](../README.md#reproduce-the-preview) after a clean install to use the Alpha 8 packages. Run `npm run check:buttons` in the rebuilt Remochi checkout to verify that all six variants render a label and hide both caps from assistive technology.
