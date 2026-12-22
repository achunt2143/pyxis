# Evidence and reproduction

[Design audit](README.md) · [Design studies](studies.html)

## Coverage

This was an expert walkthrough with interactive checks, source tracing, historic research and an automated accessibility screen. It does not establish accessibility conformance or represent participant results. Findings describe these snapshots. The proposed studies are illustrative.

| Source | Snapshot and use |
|---|---|
| Pyxis | `geckos` release/alpha7 at `2752588` and `pyxis-experience` release/alpha7 at `67e6700`. No release/alpha8 branch was present locally or in the two origin listings. The audit is isolated on `codex/alpha8-design-audit`. |
| Remochi | Installed 0.6.0, [release source](https://github.com/achunt2143/remochi/tree/7061911639e9685b4b99e99c1d11b27b5a3f10ec), main `442d1cf`. Used the published CSS and components in the apps and Sampler. The two local Remochi checkouts were older. |
| Duyo | Pyxis's installed 1.2.0, local development branch `112829b`, and [upstream main](https://github.com/achunt2143/duyo/tree/4e6a8cd402810056aa0dcc0dad1662250dc10850) 1.3.0. Rendered Sampler and Designer from the development branch and a temporary main snapshot with existing local dependencies. Inspected pack and React renderer differences. The tool screenshots here are main. |
| Running previews | Headless Chromium 131 via Playwright 1.49.1 with fresh contexts, Vite development data. Shell at 1366 × 768 and 1280 × 800. All nine app entries at 920 × 630 and 540 × 480. Duyo at 1366 × 768 and 1024 × 480. Also exercised Apps, search, Cards, Quick settings, Settings Sound and dark Appearance, Files navigation, Notes creation, Installer review and Sampler. Setup in browser stops at “already installed”. |
| Existing image evidence | [VM setup](evidence/setup.png) from `target/serial-shots/click-8-review.png`, [VM update](evidence/update.png) from `target/promo-alpha7/p7-download.png`, [headless Carina](evidence/recovery.png) from `target/promo-alpha7/carina/01-menu.png`. Also inspected welcome, encryption, progress, recovery error, earlier `live-*`, `tour-*` and `identity-*` captures. Older captures illustrate composition only. Names, versions and state can differ. |
| Bounds | Browser checks use development mocks. No disk was written through Setup, package installed through the UI, or account changed. No new OS build, physical device, sound, eye tracking, assistive technology session, localization run or GPU timing test. No claim that browser-only issues reproduce in Vela. The audit covers the UI family and key flows, with representative component checks. The linked external concept canvases were not inspected. |

### Reproduce the main findings

Run `npm run dev:all` in pyxis-experience. Run `npm run sampler` and `npm run designer` in Duyo in separate terminals. Use default mock services and clean storage. Wait for fonts and entry motion to settle. A single development Terminal run logged a JavaScript error reading `dimensions` despite a visible prompt. Retest first paint and resize in Vela before assigning a cause.

| Test | Actions | Result and source |
|---|---|---|
| Settings · 5186 | From Appearance click the Sound icon. Then click its text. | The first action left Appearance open. The second opened Sound. `packages/apps/settings/src/parts/RailRow.ts` wraps `remochi.Item` with a keyboard button. Inspect together with [Duyo Item mapping](https://github.com/achunt2143/duyo/blob/4e6a8cd402810056aa0dcc0dad1662250dc10850/packages/remochi/src/entries.tsx#L570-L590) and [Remochi Item](https://github.com/achunt2143/remochi/blob/7061911639e9685b4b99e99c1d11b27b5a3f10ec/src/Item/MochiItem.jsx). |
| Files · 5182 | From Home click the Documents glyph, then the label. | The glyph left Home visible. The label opened Documents with three mock items. See `FilesPlace.view.json` and `FilesPlace.ts`. The shared pack makes the decorative icon a second target in both apps. |
| Notes · 5183 | Activate New note and wait 1.1 s. Inspect focus, type April, read the textarea. | Focus remained on New note. The body stayed empty. `NotesApp.ts::addNote` selects and scrolls the new item. `model.ts::newNote` writes the literal default title. No caret handoff there. |
| Bloom · 5173 | Focus Apps and press Enter, wait 1 s, Escape, wait 1.25 s. Repeat for Cards and Quick settings. | Apps entered Search applications and returned to BODY. The other two returned to their own buttons. Also seen via pointer opening. `src/components/AppDrawer.tsx` already attempts restoration. Trace whether the opener remains connected at cleanup, then check it after motion completes. |
| App Installer · 5187 | Load Choose at 540 × 480. Measure the Next button before and after wheeling the body. | The button's bottom was at y = 630, then about 445. At 768 × 560 with 150% root type it began at 652 and scrolled to 519. It is reachable by scrolling. The issue is discovering the action and keeping its position across steps. See `.inst-scroll-body` in `InstallerApp.view.json`. |
| Text scale | Emulate the SDK's 150% root font size and text-scale attribute at 768 × 560 in Notes, Settings, Tasks and Installer. | [Appearance](evidence/settings150.png) shortens Daylight to “Day…” while retaining “Active”. Some labels grow while fixed-pixel companions stay small. This check did not exercise preference persistence. |
| Installation | Inspect the review capture and trace `setup/src/SummaryPage.ts`, `SetupApp.ts`, `model.ts::confirmMatches` and [Wizard](https://github.com/achunt2143/remochi/blob/7061911639e9685b4b99e99c1d11b27b5a3f10ec/src/Wizard/MochiWizard.jsx). | Typed matching already exists. The final label is hardcoded and reused for the account-only path. No destructive step was executed. |

## Colour checks

Screened default views with axe-core 4.14.1 using wcag2a, wcag2aa, wcag21aa and wcag22aa tags. Several diagnostic nodes can describe the same bug. Recheck final colours with actual type and transparency in Gecko. A useful internal minimum for ordinary text is 4.5∶1. New values below are proposed pairs calculated from sRGB relative luminance, rounded to two decimals.

| Example | Measured ink / surface | Ratio | Proposed pair | Ratio |
|---|---|---:|---|---:|
| Files Home crumb | #357099 / #dee5ea | 4.19 | #285b7b / #dee5ea | 5.74 |
| Settings Active | #357099 / #cbe0eb | 3.91 | #285b7b / #cbe0eb if retained | 5.36 |
| Notes action text | #388e3c / #f5f5f5 | 3.77 | #286b36 / #f5f5f5 | 5.93 |
| Installer current step | #357099 / #ebebeb | 4.48 | #2b638a / #ebebeb | 5.41 |
| Installer success badge | #ffffff / #388e3c | 4.11 | #ffffff / #286b36 | 6.47 |
| Sampler secondary item | #a0a0a0 / #404040 | 3.96 | Existing panel ink #c0c0c0 / #404040 | 5.70 |
| Designer selection tag | #a0a0a0 / #69cdff | 1.46 | #172535 / #69cdff | 8.71 |

The Designer fix belongs in `apps/designer/src/canvas.tsx::Outline`. The tag uses the neutral button token over a fixed bright fill. In Remochi, try the existing panel text token on Item subtitles before adding a new grey. Keep cyan for the underline and amber for selected controls. Small coloured text needs its own readable ink.

### Semantics found on initial screens

- Settings returned 16 unnamed button nodes, 16 nested-interaction findings and five invalid checked-state combinations. Files returned eight unnamed icon buttons. Some counts describe the same underlying markup.
- Tasks returned an unnamed combobox, unnamed progressbar and a scroll region without a keyboard route. Sampler returned an unnamed checkbox, a scroll region and six low-contrast text nodes.
- Designer returned four unnamed comboboxes, a checkbox and a text input without labels, 35 options missing the required parent, a tablist structure finding, two scroll regions and the selection tag. Inspect `widgets/{tabs,rows,tree}.tsx` alongside Remochi List and ViewSelectButton. Repeated on both tested Duyo trees.
- No tagged violations appeared on the initial resting Bloom, Terminal, browser launcher, Contacts and already-installed Setup states. This says little about other states or usability.

## Rendering cost

Run from pyxis-experience with the installed 1.2.0 dependency.

```sh
VITE_NOTES_PERF=1 node_modules/.bin/vitest run packages/apps/notes/src/__tests__/rerenderCost --disableConsoleIntercept
```

Two tests passed. Each scenario averages 100 operations in jsdom. The binding counts are more useful than elapsed time on this host.

| Items | Components | Keypress bindings / wall ms | Pin bindings / wall ms | Leaf bindings / wall ms |
|---|---:|---:|---:|---:|
| 50 | 614 | 9 / 17.03 | 22 / 28.53 | 1 / 0.45 |
| 200 | 2,114 | 9 / 27.28 | 39 / 55.14 | 1 / 0.85 |

The old benchmark in `docs/internal/duyo-upstream-gaps.md` reported 2,095 bindings for the 200-item keypress. The current tree differs. Inspect [NodeView's scoped subscription](https://github.com/achunt2143/duyo/blob/4e6a8cd402810056aa0dcc0dad1662250dc10850/packages/react/src/RuntimeView.tsx#L167-L207). These results support testing a small shell slice. They are not overlay frame times.

## Source trail and plan corrections

- [Pyxis identity](../pyxis-identity.md), [names](../names.md), [roadmap](../../../ROADMAP.md) and the local-only plans under `docs/internal/` in the original checkout (`pyxis-visual-identity-plan.md`, `pyxis-identity-upstream.md` and `pyxis-glass-and-lock-plan.md`). Follow actual manifests and service behaviour where summaries lag. Files is the current name. Recovery exists. All nine manifests carry accents, `nova.rs` normalizes both manifest types, Vroom emits an accent and the app SDK maps only `--px-accent`. Verify end-to-end delivery before marking P2 done.
- In pyxis-experience, read `docs/{terminal,files}-makeover-plan.md` at `67e6700`. The four deferred plans are in separate local commits. Use `git show c05d5ea:docs/pim-makeover-plan.md`, `git show f977cee:docs/installer-makeover-plan.md`, `git show f72d64c:docs/settings-makeover-plan.md` and `git show 6df8950:docs/vela-makeover-plan.md`. Rebase their assumptions on Alpha 7 before implementation. Cross-check Vela's live signal and removal copy with the current service.
- [Remochi identity](https://github.com/achunt2143/remochi/blob/7061911639e9685b4b99e99c1d11b27b5a3f10ec/IDENTITY.md), [release notes](https://github.com/achunt2143/remochi/blob/7061911639e9685b4b99e99c1d11b27b5a3f10ec/RELEASE_NOTES.md), local `~/Documents/remochi-design-guidelines.md`, Duyo's [changelog](https://github.com/achunt2143/duyo/blob/4e6a8cd402810056aa0dcc0dad1662250dc10850/CHANGELOG.md), [view guide](https://github.com/achunt2143/duyo/blob/4e6a8cd402810056aa0dcc0dad1662250dc10850/docs/views.md) and packaged entries.
- Local Palm SDK under `/opt/PalmSDK/0.2/share/documentation/sdk/design/enyo/guidelines/designing-your-app/`. Consulted `design-principles.html`, `layouts-sliding-panes.html`, `providing-feedback.html` and `saving-data.html`. Compare the later [Mochi source](https://github.com/enyojs/mochi/tree/b0da306f202161a6a62359ceeed2027ec4eb9d32/css) with the original [design index](https://github.com/enyojs/mochi/wiki/Mochi-Designs). The index lists historic assets, whose availability varies. Recommendations in this audit are design judgments.

