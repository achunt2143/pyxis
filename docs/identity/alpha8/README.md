# Pyxis · Remochi · Duyo
## A UX design audit for Alpha 8

[Design decision · Keep Remochi’s button caps](#keep-the-signature-button-caps)

14 December 2026 · Design review and proposals · Pyxis and Remochi target **First impressions**. Duyo follows its own releases.

[Running build captures](build/index.html) · [Visual studies](studies.html) · [Mochi in Pyxis](mochi/README.md) · [Evidence and reproduction](evidence.md) · [Shell](#the-desktop) · [Apps](#the-apps) · [Remochi](#remochi) · [Duyo](#duyo) · [Release sequence](#what-to-build-first)

**Keep the sky. Give the work more room.** Pyxis already has a moment worth remembering. Wake the screen and the time is made of the sky behind it. Type, and that same sky stays with you. Open Terminal and a single curve tells you how the session sits over the list. The best parts of the desktop help you understand what happened with very little drawing.

That confidence drops when you open a typical app. In an empty Notes window you meet six zero counts, a seventh beside All Notes, a search box, a second title and an empty list. After you press New note, the editor appears but your first keystrokes can go nowhere. **Make the first typed word the payoff.** It should land on the page, become the list preview, then be waiting under the same title when you return from Cards. That is the level of finish I would aim for throughout Pyxis.

![New note in the current development build. The editor has appeared, with two titles and four bracketed icons above an empty page.](evidence/noteedit.png)

### What deserves to stay

- **The edge of the sky.** Keep Daylight, the bare status strip, the grounded launch bar, the left rail option and bottom dashboard. The quiet centre of the desktop is valuable space.
- **Three shapes doing several jobs.** The triangle, square and circle in the title bar become a busy signal in place. Preserve the outlines on inactive windows and a usable Close while busy. This is one of the strongest ideas in the system.
- **Two different curves.** The nearly square top right identifies a thing you can pick out, like a window, a person or an app. The large top-left sweep shows that a pane has a predecessor. Keep the two meanings separate.
- **Mochi's voice.** Light headings, humanist body type, signature upright button caps around bold oblique labels, amber for on and blue for contact. Keep the warmth in the letterforms and the response under your finger.
- **Continuity.** Just type, Cards, the selected row behind a detail pane, autosave, and the single job that finishes in a neighbouring Terminal session. These give Pyxis its character even with animation off.

### Where to start

| Priority | Observed experience | Decision and owner | Proof of completion |
|---|---|---|---|
| P0 | The last live install action says **Finish** while erasing a disk. A Settings update prompt says only that Settings wants to change settings. | Setup, Bloom, Echo and Remochi should name the operation at the decision. | A person reading just the prompt and action can name the effect and target. First boot never mentions erasure. |
| P0 | The glyphs in Settings and Files look clickable. Their labels work, the glyphs swallow the click. | Duyo's Remochi pack and Remochi Item should give an ordinary row one action. | Icon, label and whitespace agree. One named Tab stop per row, no nested buttons. |
| P0 | New note leaves focus on its button. Closing Apps with Escape left focus on the document in the desktop preview. | Notes and Bloom should move focus with the task. | Type straight away, switch away, return and continue. Escape restores the invoking control after exit finishes. |
| P1 | The empty apps offer filters before content. On a short App Installer window the next action starts below the fold. | Use the existing app plans with a stable bottom edge, one primary action and progressive disclosure. | A first item or package needs no search for the next step at 540 × 480. |
| P1 | The same state can have a border, a tint, a badge, a colour and an icon. Several small labels also lose contrast. | Remove redundant state marks first. Repair the remaining foreground and surface pairs in Remochi. | The selection, focus and next action are distinguishable in greyscale and at 150% text. |
| P1 · Duyo | The editor competes with its preview. The selected kind's name measured 1.46∶1 on the blue outline label. | Give the canvas priority, use dark ink on cyan, and separate document, mode and device controls. | A keyboard user can find the selected element, change it, run it, and return without losing position. |

P0 means address before cosmetic work on that flow. P1 belongs in the same design pass. These are proposed priorities. The [roadmap](../../../ROADMAP.md#alpha-8--first-impressions) remains the release contract.

## The Palm test

The local Palm SDK and the surviving Mochi sources answer different questions. The SDK explains *why* a user should be able to move away without worrying about work. The later visual experiments show *how* a few carefully measured elements could carry that experience. The original [TouchPad systems designer's account](https://www.samuelhoang.com/project-2011-hp-webos-touchpad) and [history of the unreleased designs](https://www.theverge.com/2014/1/2/5264580/the-lost-secrets-of-webos) place them in different periods. Correct the sentence in Remochi's identity history that puts Mochi on the shipping Pre and TouchPad.

| Evidence | What I would carry forward |
|---|---|
| Palm SDK, Enyo guidelines on design principles, sliding panes and saving data | One clearly visible common action. Keep the selected parent, draft, caret and scroll position when moving between panes and cards. Put an explicit route beside every gesture. |
| Palm SDK, guidance on feedback | Acknowledge a press on contact. For a longer operation, show progress where it began. Keep the rest of the interface usable where possible. |
| [Mochi panels](https://github.com/enyojs/mochi/blob/b0da306f202161a6a62359ceeed2027ec4eb9d32/css/Panels.less) and [headers](https://github.com/enyojs/mochi/blob/b0da306f202161a6a62359ceeed2027ec4eb9d32/css/Header.less) | The 45 px overlap, 1 px edge, 32 px inset and light uppercase headings belong together. A white card around every row interrupts that continuous sheet. |
| [Button](https://github.com/enyojs/mochi/blob/b0da306f202161a6a62359ceeed2027ec4eb9d32/css/Button.less) and [decorator](https://github.com/enyojs/mochi/blob/b0da306f202161a6a62359ceeed2027ec4eb9d32/css/ButtonDecorator.less) | Keep the upright caps and lively oblique verb. Their outward movement and the line beneath the label acknowledge the press. |
| [Mochi design index](https://github.com/enyojs/mochi/wiki/Mochi-Designs) | Make the difference between choosing a persistent value, changing the current view and issuing a command visible. A picker, a view selector and a menu have distinct jobs. |

A useful review question for every new screen is **what can I do here, where did I come from, and will my work still be here when I get back?** If the answers require reading several badges, opening a menu to discover the main action, or watching an animation, revise the screen.

## The desktop

### Power on, sign in and recover

1. **One handoff.** Resolve the roadmap's “four” boot shapes against the three actually drawn in `evo/src/shell/busy.rs`, Remochi's `Spinner/spinnerArt.js` and Recovery. Use those three. Centre the group on the eventual drop. Hold its exact last raster position through Plymouth → Evo. Reveal the sky once the desktop and overlay are ready. No second ident, delayed flourish or artificial hold for the sound. If boot takes longer, keep useful progress available.
2. **Encryption has its own job.** Show “Unlock the disk” above the field and make the explanation about access to the disk. For session sign-in use the person's name and “Unlock”. Keep keyboard layout, failure and retry information at a stable baseline. On failure keep focus in the field. During the handoff accept input only in the active prompt. Test fast boot, slow boot, a wrong entry, serial, and typing during the reveal.
3. **Lock is the visual reference.** Keep the lens numerals and the oblique weekday. Maintain counts-only privacy and match the prompt to whether a password exists. Give the lens a quiet solid fallback over low-contrast daylight, and test the first typed character, Caps Lock and interrupted sleep. Skip spatial travel under Reduced, cut under Off.
4. **Make Try and Install distinct.** The welcome capture shows the same product in the title bar, the heading and a centred download emblem. Use the actual Pyxis mark once. Let “Try Pyxis” and “Install Pyxis” explain the branches, including that trying leaves the disk alone. Keep the seven steps on wide screens. On small screens use the current name and “Step 5 of 7”. Preserve entered values on Back. Keep the target, capacity and distinguishing disk detail next to the last action. The recorded device model was “Unnamed disk”. A matching string alone cannot distinguish two such disks. Show an unambiguous device identifier for identical models, and revalidate the target when it changes. Keep typed confirmation.
5. **Recovery already feels related.** Keep its strong focus frame, keyboard digits and restrained dark ground. In the [menu](evidence/recovery.png), “Pyxis Recovery” appears twice. Let the smaller line communicate the installed version or remove it. Make “Keep my files” as legible as the action beside it. Separate erase from everyday repair with space and a plain consequence. Retain text and serial equivalents. No blur or animation dependency.

[Review before installation](evidence/setup.png) · [Update authorization](evidence/update.png)

### Desktop, Cards and notifications

| Moment | Keep | Tighten and verify |
|---|---|---|
| Find something | Just type at the upper left. Queries can become a note or task. | Put the selected result and its verb on one baseline. Separate “Open Notes” from “Create note” and the much more consequential terminal action. Keep the query when backing out of a failed action. Test no result, long composition, Escape and an app that disappears. |
| Browse apps | Lower-edge origin, focused search and keyboard grid. | Replace the insider category “PIM” with “Personal”. Give long names such as App Installer two lines before truncation. A selected tile needs one keyline and a clear label. Return focus after the exit animation. The duplicate Notes in the preview merits a same-name fixture with publisher or origin, never deduplication by label. |
| Switch tasks | Real window images, app accent strip and the visible continuation at the edge. | A card should identify the document or session when two windows share an app. Keep the active card fully visible. After closing one, focus its neighbour. Keep Close all visually secondary and test unsaved work, keyboard dismissal and an absent thumbnail. |
| Launch or minimize | 36 px strip, 64 px edge, 40 px drops, running lines, actual minimize destinations. | Keep the icon anchored during launch, receipt of the first frame and minimize. Give failed or minimized states a text equivalent on focus. On the left rail, keep the same order and a count-only dashboard. Test overflow and a missing target. |
| Respond to an alert | The dashboard's bottom anchor and count. | In existing captures a toast and a chip repeat the same title simultaneously. Reserve its destination, then let the chip take over as the toast retires. Announce once. Under Off swap instantly. A burst becomes a count by source, with full history in the centre. Do Not Disturb must still allow quiet review. |
| Change a setting | A single panel descending from status, with volume and brightness together. | Today four tiles, two levels and five power actions compete. Put connection, output and levels first. Move battery percentage preference to Settings, retain battery status. Keep Lock immediate. Put restart and shutdown behind a named Power menu with the existing confirmation. Keep quick theme and Do Not Disturb. Test focus return, keyboard-only access, and retarget the serial hit tests. |
| Open a window | Evo's 32 px controls, 14 px marks and sharp close corner. | Let the trusted app name own identity. Append a document or page name only when informative. A second “Files” or “Pyxis Vela” adds little. Keep content titles as the client's own text. App headings should name the place, such as Home, Sessions or Sound. Test unknown, identical, conflicting and very long titles. |

The dock, status bar and window frame already have a coherent hierarchy. Spend the visual budget on **the transition between a temporary notification and its remembered place**, and on **the return to a draft**. Avoid adding more ambient movement.

### Sound, materials and motion

Follow the [sonic plan](../../../ROADMAP.md#workstream-sonic-identity). Let the three-note phrase resolve as the desktop becomes usable. Keep window management silent. One incoming event gets one sound even when it has three visual representations. For an update that completes while the app is in front, the inline change can be enough. Test muted startup, separate alert volume, visual alerts, DND, night voicing and overlapping events. The sound recommendations concern interaction timing. Listening tests remain open.

Keep Daylight colour in system surfaces and the Evo seam. Opaque pages give content a reliable ground. A sliding pane, a dimming parent, a travelling selector and a new heading should never all animate independently for a single selection. Move the pane, retain the selected row, settle focus. Use existing Lumen and Remochi timings. In Reduced use a short fade without travel, and in Off keep origin, state and focus obvious in the still frame. Never require motion to discover a hidden pane.


## The apps

### Make the first note the reference interaction

[Before creation](evidence/notes.png) · [After creation](evidence/noteedit.png) · [Proposed states](studies.html#notes)

At 920 × 630 the blank app puts a whole filter system above “No notes”. In the VM archive there is a list of identical “Untitled note” rows. The data model currently creates that literal title and saves on creation. Clicking New note opens a page that reports “Saved” before you have written anything.

**First use.** Give the page a quiet Notes heading and one New note action where it will live on later visits. Hide empty category counts. If search or filtering produced the empty state, keep the query visible, say what was searched, and offer Clear search. Never show onboarding over a read failure.

**Capture.** Put the caret into the body the instant the editor mounts. Start with a local draft. Use the first nonblank line as the provisional list title until the person provides one. Preserve the original line. A deliberate title always wins. Avoid writing a new, untouched draft on exit. An existing note that was deliberately cleared is still an existing note. Keep the original search and scroll anchor available on Back.

**Save and return.** The saved state, saving state and error occupy the same space at the bottom of the active pane. Avoid announcing “Saved” on every key. A failed write keeps the draft and says “Not saved. Try again.” with Retry. Closing with a pending or failed write needs a real recovery path. Test a failed write followed by another edit, card dismissal, relaunch, and switching theme mid-composition. Do not assume an asynchronous unload flush succeeded.

**Signature detail.** When the first line changes, the selected row simply picks up the words already under the caret. On return from Cards the same row is selected, the caret is on the same line and the page is at the same scroll offset. No flourish is needed.

### App decisions against the existing concepts

| Surface and evidence | Direction for Alpha 8 | Acceptance scenario |
|---|---|---|
| [Contacts](evidence/contacts.png) | Follow the signed-off Places → list → person plan. One waterdrop avatar in the detail heading. Promote the person's name above department and category. Show Call and Email only with suitable data and a usable handler. Place import beside New on first use. | Import a mixture of valid and invalid entries, explain what was skipped, handle an identical name, edit a birthday, collapse the window and return to the same field. |
| [Tasks](evidence/taskssm.png) | The empty state already demands decisions about date, priority, sorting and search. Keep New task and a single Add verb. Enter adds to this list and leaves the field ready. Offer due date and priority as optional details. Move completed items and progress into a plain count such as “4 open · 2 done”. | Add three tasks without touching a pointer. Complete a filtered item, provide Undo for a reversible change, and keep keyboard position when the row moves. Name the sort control and any progress meter. |
| [Files](evidence/files.png) | Retain the excellent Go, View and New Folder edge. The tinted icon boxes, rounded rows, divider, Favorites heading and count all compete with filenames. Use bare glyphs, a single selected row and one baseline for name, size and disclosure. Collapse the redundant Home crumb at the root. Show device storage once it is known, with a distinct error if the lookup fails. | Click the Documents glyph and its label independently. Drill into a long path, preview an item, go Back and return to the selected row. A locked system location says why and offers the permitted next step. |
| [Terminal](evidence/terminal.png) · [short window](evidence/terminalsm.png) | Use Sessions as the reference for other rails. Keep the live terminal uninterrupted, its focus cursor and the job-completion peek. On narrow non-touch windows the modifier row takes a line from work. Offer a capped ( *Keys* ) disclosure with a keyboard path. Keep the individual capped keys readily available on touch. | Resize with a foreground job, switch sessions, return on completion without focus theft. Verify last-line visibility, bell alternatives, session naming and confirmation on closing a busy job. Retest the development error in the evidence log. |
| [Settings](evidence/settings.png) · [dark](evidence/dark.png) · [Sound](evidence/sound.png) | Rebase the eight-section proposal on **nine** sections. Keep Updates. Use a short live caption per section instead of icon tiles, framed choices and Active badges. Appearance should retain real wallpaper samples. For Sound put output, volume, alert level, startup sound and visual alerts in reading order. Keep input and output names human-readable, with technical IDs in details. | Change the sound output while a second app changes volume. Both levels remain labelled. With no output, explain the absence and leave visual alerts available. Test a failed preference write, theme change, Update rollback and a pending restart. |
| [Vela launcher](evidence/browser.png) | “Browser”, emoji pills, initial tiles and the Vela mark currently tell different stories. Follow the Vela plan with one address field, Places, and rows for frequent sites. Keep “Open in Vela” explicit. Only show a current tab, page failure or Close Tab when the live window signal supports it. Keep the browser a real separate Wayland client. | Try a malformed address, a failed launch and a second tab with the same title. Return focus to the address on failure. The fallback launcher must never imply it is rendering the page. |
| [App Installer](evidence/installer.png) · [short window](evidence/installersm.png) | Installed and Install are two views of the scan. The Notes sample displays two versions with no obvious update verb. Use one list, a selected package, then a review with publisher, installed → offered version, requested access and action. Hide architecture and path in Details. Keep the action edge visible while the body scrolls. | Show “Update Notes” when appropriate. Distinguish install failure from installed but unable to open. Retry opening without reinstalling. For supported removal warn about app data, retain Cancel and name the app. |
| [Install Pyxis and first boot](evidence/setup.png) | Keep system setup separate from installing an app. At Review use “Erase disk and install” in live mode and “Create account” on first boot. Preserve a meaningful Back action until the operation begins. Keep progress inline and report the step in words. | No destructive default on Enter. Test wrong disk text, matching text, two identical disks, going Back, long locale names, wrong passphrase and interrupted setup. Existing checks stay in force. |

Two copy decisions can be made now. `echo/src/services/accounts.rs::delete` removes account records and profile metadata and leaves the home directory. State “Maya will no longer be able to sign in. The home folder will stay on this computer.” In contrast, `echo/src/services/installer.rs::remove` attempts to forget app data and profiles for removed packages. State “Removing Weather also removes its data from this computer.” Never promise a backup.

### Make authority understandable

The [update capture](evidence/update.png) shows an installation at 0% behind a generic password prompt. A person should know whether they have authorized the update yet. Display “Waiting for approval” before acceptance, then show progress once work starts. Use trusted operation details from the service to say “Settings wants to install the Pyxis update” and include a version when known. If only a broad grant exists, describe its actual breadth. Never infer the action from the window behind the prompt. Keep authentication in the shell, keep Cancel obvious, and handle dismissal, expiry and retry without losing the original task.

## Remochi

### The design contract I recommend

| Role | Keep or adopt | Avoid |
|---|---|---|
| Window and floating identity | Pyxis outer frame 16 / 4 / 16 / 16. Square when maximized. Scale icons via the existing helper. Remochi defaults retain their own field and popup corners. | Forcing the drop onto ordinary list rows, buttons and every nested surface. |
| Hierarchy | A continuous base. The next sheet has the 45 px scallop and one 1 px seam. One peek is a clue to real content. | Repeated inset cards, edge plus shadow plus divider, empty peeks. |
| Alignment | Use 32 px from the visible pane edge for the heading, group labels, row content and foot. Try 20 px at compact widths. Keep the 54 px row as a minimum for primary lists and allow wrapping. | A header at 32, a search field at 16 and a list inset a second time. |
| Type | Keep 36 px light app heads at normal tracking, 12/16 bold uppercase group labels and a 16 px primary reading size. Reserve the shell's 0.14 em tracking for its own short display text. Use 14 px for secondary information where it carries a decision. Scale with text preferences. | Shrinking a critical word to 10–11 px to save a line, or using oblique for every heading and row. |
| State | Selection persists with position and weight or a check. Focus has a distinct visible outline. A press changes immediately and releases cleanly. Amber means on. Sky blue is contact. An app accent identifies the owner. | A selected keyboard row that looks identical to focus, or a red destructive action that looks primary in a resting toolbar. |
| Size changes | Use container width. Exercise 767/768/769 and 1279/1280/1281 around Remochi's class boundaries. Preserve the active item and accessible Back route. | A 20 px sliver as the only route out or an inert parent's contents in the Tab order. |

### Keep the signature button caps

**Decision, 15 December 2026.** Remochi's bracketed caps stay as the default in Pyxis. The upright ends frame an oblique verb in very little space. That lets ( *Cancel* ) and ( *Retry* ) read as actions even on a flat sheet with no button fill. Keep the caps on icon buttons and around grouped view selectors too.

- **At rest** keep the familiar 1.7 em upright caps around a bold oblique label. [The Alpha 8 examples](build/actions/README.md) use words alone, including on commands that open a menu. Leave room for both caps at the edge of a pane. When actions compete, simplify the surrounding toolbar.
- **On press** keep the existing 4 px outward movement on each side, the held scale and the accent line under the label. Reserve room so neighbours stay still and neither end clips. In Reduced and Off preserve the caps and use the line as immediate feedback without travel. Keep the keyboard focus ring outside both ends.
- **For long actions** let the row wrap between complete buttons before reducing the label. Check ( *Erase disk and install* ) at 150% text, on a narrow window and in translation. Use the actual inline label bounds for the press line so late font loading cannot misplace it.
- **For speech and translation** keep the caps in the component, outside the message catalogue and the accessible name. Give standalone status and field controls an explicit name. Test that the control reads “Retry” once.

Check `Button`, `ViewSelectButton`, `Dialog`, `Wizard`, Duyo's Remochi pack and Bloom's `ShellPill` against the same reference. Wizard still needs a localized final verb for each flow. Verify both themes, RTL, keyboard and touch. The design studies preserve the caps while changing layout and wording.

### Controls, materials and feedback

- **Item and List.** If the icon is decorative, it inherits the row action. When a genuine secondary action exists, give it an independently named sibling control with full keyboard activation. A navigation row uses current location semantics. A toggle owns its pressed state. A read-only fact must not imply clickability.
- **Input, DateInput, Dropdown, Checkbox, Radio, Toggle and Slider.** Give every field a durable visible label and associate errors and help with the real input. Show the current value when a slider is used by keyboard. Keep the whole label clickable. A wallpaper is one exclusive choice, so use one radio group and one checked state. Today five surfaces carry conflicting button and checked semantics.
- **Panels, menus and dialogs.** A nubbin points to its source. A menu closes back to its invoker. A modal owns focus and closes one layer per Escape. Retain the 0.6 layering fix. Test a dropdown in a dialog at the bottom of a short pane. A destructive decision should never depend on seeing behind the scrim.
- **Progress, badges, spinners and tables.** Show a fraction for known progress and one local busy mark for an unknown wait. With motion Off, pair the still shape with a verb. Reserve badge counts for changes worth finding. Give sort headers an announced direction, dates an unambiguous value, and numeric columns a stable edge.
- **Contrast and transparency.** Repair the foreground on the final composited surface. The [measured pairs](evidence.md#colour-checks) include usable alternatives. Coordinate the SDK's `data-high-contrast` and `data-reduce-transparency` with Remochi's `data-mochi-contrast` and `data-mochi-transparency`. Pyxis has its own overrides already. Test a portaled menu and a nested theme before retiring either set. The SDK currently suppresses CSS transitions under Reduced as well as Off. Agree on one fade policy for each owner.


## Duyo

Duyo is both a tool a designer works in and the route by which interaction decisions reach every app. Its roadmap can ship independently. These recommendations apply to the [current Designer](evidence/main-designer.png), [short Designer](evidence/main-designersm.png) and [Sampler](evidence/main-sampler.png).

### Designer should make the selected thing easy to find

1. **Give the canvas first claim on space.** At 1024 × 480 the selected example becomes a narrow slice between two equally emphatic sidebars. The device controls wrap and the example runs off the right edge. Distinguish the example's own overflow from the tool's allocation of space. When the centre cannot fit a useful preview, collapse the file browser to a named drawer, retain the inspector on demand and preserve splitter choices on return. Keep actual device size distinct from preview zoom. Offer a clear way to recover 100%.
2. **Put the active document first.** Keep file tabs beside their dirty indicators. Give editing modes a separate baseline and keep device controls together. A successful “Opened…” can recede once the tab is selected. Save errors stay by the affected file with a recovery action. Keep the project selector and Help reachable when the toolbar wraps. Design mode should make the selection clear. Run should remove editor-only outlines and preserve the selection when coming back.
3. **Use one selection anchor.** Give the active row, canvas label and inspector the same plain-language name. Darken the label ink, retain the cyan outline, and place the tag inside the canvas when the component touches the top edge. Keep the component identifier available to copy. A hover outline can remain dashed. Do not use the same decoration for drop location and selection.
4. **Give keyboard users an editing loop.** Files → component tree → selected canvas element → named property → preview → undo. Use a tree with expanded and selected state for hierarchical content, or ordinary lists with buttons for simple actions. Avoid orphaned options. For tabs, choose native focusable tab controls, named panels and a sibling close action or Delete shortcut. Test a dirty close, Cancel, then Save and switch file. Provide keyboard equivalents to drag, reorder and resizing. Restore the selected item when a drawer closes.
5. **Design for failures.** A failed parse should preserve the draft and provide line, field and an action to find the problem. Mark an older render “Last valid preview” when showing it. A failed save keeps the dirty mark. Test a missing kind, two same-named files, concurrent edits and a stale preview. These are proposed tests. I did not encounter these failures during this review.

### Sampler and component authors

The live state switches are valuable. At the smaller size, four selector groups, navigation, an events area and samples compete for the same few rows. Keep the active theme and the current example visible. Put less frequent environment choices together behind a “Preview settings” disclosure. Let the event log expand on demand and retain a quiet last-event line. Keep Onyx as its own pack, including its period-specific material. Judge the shared host by whether switching packs preserves the chosen example and dimensions.

Every core example should demonstrate resting, focused, held, disabled and error states, plus a long label and no data where meaningful. Start with the controls that failed in actual use. A checkbox reading “I agree” needs its visible label programmatically connected. State tokens should be testable against the exact parent surface. Make the same fixture openable in Designer with the same theme, width and controls.

### Framework work with visible consequences

- **Duyo pack first.** `packages/remochi/src/entries.tsx` supplies an `onIconClick` unconditionally. It stops propagation and emits `onIconTap`. Remochi sees a handler and renders a focusable button. Preserve intentional icon actions with an explicit opt-in that supports delegated events. For a normal Item pass no such handler. Add one regression fixture each for a decorative icon, a real secondary action and a disabled row.
- **Put names where focus goes.** Pyxis's `duyo/packs.tsx` compensates for Button, Toggle and Slider. Test both the direct React control and its adapted kind. Pass name, description, invalid state and references through to the actual combobox, checkbox, input and progressbar. Avoid duplicate wrapper semantics. Keep the compatibility shim until parity is verified.
- **Make release differences visible.** Local Duyo commit `112829b` supports Label's `as` and Header children. The corresponding binding in Pyxis's installed 1.2.0 and upstream 1.3.0 lacks these additions. Do not rely on a header action rendered only by a local branch. Add a packaged fixture that asserts both the baseline and accessibility tree.
- **Revisit the Bloom dependency.** The old redraw finding described 1.1.0. Current scoped subscriptions and the [fresh benchmark](evidence.md#rendering-cost) change the case for a small pilot. Test a clock tick, a notification burst, search typing and repeated window updates in the real overlay. Compare dropped frames, input latency, focus, input regions and idle CPU against today's shell. Keep the port optional and separately reversible.

## What to build first

| Order | Scope and dependency | Exit test |
|---|---|---|
| 1 · Decide and repair | Pyxis Alpha 8 D/F, Remochi for Alpha 8, independent Duyo pack fix. Preserve button caps and refine ordinary rows, final action verbs, field naming and colour pairs. Fix first-note and drawer focus. | P0 interactions pass with pointer, Enter, Space where applicable, Escape and a screen reader. No product copy promises the wrong operation. |
| 2 · Prove the design | Build Notes capture, Settings Sound and setup Review as three reference flows. Carry tokens through Duyo and direct React. Include catalogue messages, plurals, errors and long translations from the start. | Wide and compact stills, light and dark, 150% text, keyboard traces, Reduced and Off. Switch theme without a remount. Test a pending save, absent device and invalid confirmation. |
| 3 · Extend | Apply the patterns to Contacts, Tasks, Files, Terminal, Settings including Updates, App Installer and Vela's launcher. Add live Vela tab actions only with their service. Use the same capped actions in shell and setup. | Repeat the per-app scenarios above, including Back across breakpoints. Confirm both caps remain visible at rest and on press. No internal names in user copy. |
| 4 · Join the system | Alpha 8 A/B/C. Match boot, lock, desktop, dashboard, recovery and shutdown. Carry the mark into still artwork, installer, ISO, docs and site under the existing brand scope. | Film a real boot and a VM run, including failure and restart. Check the first usable frame, muted and audible variants, light/dark handoffs and time to interaction. The mark must still read at small size, in one colour and without animation. |
| Independent · Duyo | Ship pack semantics, Designer selection and narrow layout, then Sampler fixtures on Duyo's cadence. | Run the same example in Sampler, Designer and a packaged consumer. Confirm selection, field names, Tab order, rollback and preview size. |

**Review method.** For each change take matching before and after captures at the same dimensions, wallpaper and data. Start with a cold first use, then a populated return visit and a failure. Record time to first meaningful action, wrong activations, lost focus, lost data and successful recovery. Test with someone unfamiliar with Pyxis and someone who knows webOS. Ask them to write a thought, find it again, change the alert volume and explain which disk will be erased. Let their actions reveal where the design still needs explanation. No participant study was conducted for this audit.

