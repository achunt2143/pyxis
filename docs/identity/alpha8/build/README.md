# First impressions in running builds

15 December 2026 · [Open the comparison gallery](index.html) · [Original audit](../README.md) · [Vela motion measurements](vela-motion.md) · [Window and app motion checks](window-motion.md) · [Bloom shell comparison](bloom/index.html) · [Icons and commands](actions/README.md)

These are captures of the running apps using development data. The **Before** choices use the audit evidence. They include different window sizes and datasets. Use them to compare the decisions and interactions, not for pixel diffs.

## What changed

| Area | Try this | What to look for |
| --- | --- | --- |
| Notes | Create a note and type immediately. Give it an explicit title, then change the first line. | The first line names the row until a title is entered. The title wins thereafter. An untouched draft never saves. The list filters fold into the All Notes button. |
| Settings | Click Sound on the speaker itself. Change alert volume and turn on visual alerts. Reopen the page. | The whole row works. The alert level is separate from master volume. The startup and alert preferences persist. Visual alerts add a stationary edge to incoming toasts. |
| Setup | Compare live and first-boot Review, then shrink the window. | Live shows model, size, transport and the typed confirmation. Duplicate model names include disk IDs. First boot ends with Create account. Navigation remains visible in a short window. |
| App Installer | At 540 × 480 scroll the package list. | Next stays at the foot of the window. |
| Bloom and Files | Use Apps then Escape. Click the Documents glyph. | Focus returns to Apps. The glyph and row open the same folder. System update prompts distinguish preparing an update from changing channels. |
| Remochi | Hold New note in Full, Reduced and Off. | Each cap travels 4 px in Full. They stay upright and still in Reduced and Off. The press line follows the actual label width. Assistive names omit the punctuation. |
| Duyo Designer | Start at 1024 px, alternate Inspector and Files, switch to Run and return to Design. | A single side pane leaves room for the preview. Both panes can stay open on a wide screen. The selected kind uses dark ink on cyan. |
| Duyo Sampler | Open Preview settings and press a sample control. | The theme switch and last event remain available when the detailed sections close. |

## Reproduce the preview

Use sibling checkouts. Pyxis and Remochi target Alpha 8. Duyo remains independently versioned.

| Repository | Local branch | Base |
| --- | --- | --- |
| geckos | codex/alpha8-design-audit | 2752588 |
| pyxis-experience | codex/alpha8-design-build | 67e6700 |
| remochi | codex/alpha8-design-build | 442d1cf |
| duyo | codex/duyo-design-build | 4e6a8cd |

With the three JavaScript workspaces installed, run from their common parent. Run each dev server in a separate terminal.

```sh
(cd pyxis-experience && npm ci)
(cd pyxis-experience && npm run dev:all)
(cd duyo && npm run dev -w apps/sampler -- --host localhost --port 5190 --force)
(cd duyo && npm run dev -w apps/designer -- --host localhost --port 5191 --force)
```

Pyxis uses the published Remochi 0.7.0 and Duyo 1.4.0, so `npm ci` is enough. The Remochi and Duyo rows above are the branches those releases were built from (`release/0.7.0` and `release/1.4.0`), and the sibling checkouts are only needed for the Sampler and Designer. Restart any Vite process using stale dependencies with `--force`. Before release, verify the two final actions in Setup on a clean installation.

The gallery opens from disk. The app links require running development servers. Setup uses [live mode](http://localhost:5188/?setup=live) and [first boot](http://localhost:5188/?setup=first-boot). Production builds still require the corresponding Echo service changes.

## Verification and limits

- Built Bloom and the app workspaces, ran ESLint and the Pyxis Experience suite. 1,254 tests passed and six were skipped. Vite warned about large chunks.
- Ran 294 Echo service tests, 34 Remochi token checks and 580 Duyo tests. Checked Duyo workspace types and built the Sampler.
- Chromium checks included typing, saving and reloading three notes, the Sound icon and persisted visual-alert preference, Files navigation, Apps focus restoration, both review paths, responsive layouts, Designer pane switching and press transforms. Checked all 18 gallery states.
- The previews use browser fixtures. No real install, account creation, update, audio playback or reboot was performed. Device checks still need to cover Vela under Evo, PipeWire, boot audio and system notification delivery. The broader audit includes additional work on boot, recovery, Cards, other built-in apps and accessibility.
