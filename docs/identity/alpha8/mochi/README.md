# Mochi in Pyxis

An Alpha 8 design study based on eight webOS concept images supplied by the project owner. The images are art direction. The staged Remochi components define the controls, typography and behaviour.

**Give the most space to the thing someone came to see.** In Contacts it is a person. In Notes it is a thought. In Tasks it is the next thing to do. Try reading the screen from across a room. If the biggest words are “Contact” or “Task”, the screen is telling you which app you opened twice.

## The Alpha 8 apps

[Compare the running app captures with the earlier layouts](../build/feel/index.html). The gallery uses local sample data at 940 × 660. The studies below retain the original mockups. Their **Current** tab shows the baseline from before this pass.

- [Notes](../build/feel/notes-light.png) places a Remochi WordDivider between pinned or current notes and the first older unpinned result. Filter down to one group and the line disappears. Leave the page open overnight and the list follows local midnight.
- [Contacts](../build/feel/contacts-light.png) opens existing people in reading mode. Edit reveals the form and selects the name. Done returns to reading. Changes continue to autosave. New goes straight to the form.
- [Tasks](../build/feel/tasks-light.png) keeps quick entry at the foot of the list. Start typing to expose quick dates and priorities. The open task has its own due date, list and priority controls.
- [Files](../build/feel/files-light.png) uses the same stepped panels.
- [Browser](../build/feel/index.html#browser) keeps the address, view selector and list on a single measure. [History](../build/feel/history-light.png) uses the same WordDivider as Notes when visits cross local midnight.
- [Settings](../build/feel/index.html#settings) keeps the section mark beside the name, uses a shared surface for related choices and lets the wallpaper previews carry the colour.

The [Pyxis layout guide](../../pyxis-identity.md#reading-across-app-panels) describes how to apply the same ideas elsewhere. To run these builds locally, follow the Alpha 8 staging instructions in the adjacent pyxis-experience README.

## A person, then a form

![Contacts study with a matte monogram and a name leading the open panel](contacts.png)

The contact concept puts the face and name on one line of sight. In Pyxis, let the same waterdrop mark grow from 38 pixels in the directory to 108 in the open panel. The name and job sit beside it. The nubbin points to its centre. When the person has no photo, the familiar colour and initials do the work.

Keep ordinary details selectable. Line up Copy beside the values it acts on. Edit exposes input fields in place, leaving the person at the top. This costs a deliberate extra press for changes to existing entries. New contact should go straight to the form. In a production version, preserve draft recovery, keyboard entry, available call and mail handlers, category filters and vCard actions. A short list of names is the best place to try this change first.

## A page for writing

![Notes study with a time beside each preview and an open page](notes.png)

The narrow inbox gives a long list rhythm with names, right-aligned times and a break between groups. Use a two-line preview and a quiet date break. The note title takes the light display face on the page, the date moves down in emphasis and the body stays upright. Use an oblique for a few words that help you scan. A whole paragraph needs a different pace.

Keep writing immediate, even for an untitled note. Let a new note accept typing in its body. Use the opening line as its list title. Keep the existing save and error feedback in a real editor. The sample only holds changes in memory.

## A list that stays put

![Tasks study with open lists, checkboxes and an inspector](tasks.png)

The mail concept lets three panels share a single baseline. At 940 pixels, try 252 pixels for each parent and leave the other 436 for the item. The first two columns show where you are. The last gives you room to act. The existing scallop and grabber explain how the panes overlap. A small change in matte tone between neighbours is enough.

Keep completion available in the list. One amber check and a struck title distinguish a finished item even in a crowded column. Put quick entry at the lower edge and the due date and priority beside the open task. For frequent entry with dates, compare this against Alpha 8’s faster preselection before removing any shortcut.

**Keep the grabber clear.** On a wide stack the following panel’s 54-pixel pointer target extends 44 pixels into the preceding footer. In this layout Add stops 52 pixels before the seam. Check the actual hit targets with both panels open, including the right cap. The narrow stack has a different target.

## How the other images translate

| Concept | Principle to carry into Pyxis | First place to try it |
| --- | --- | --- |
| Contacts · 1 | A strong identifying mark, a light name and a short line of context. | Open an existing contact, then edit it. |
| Mail · 2 | Folders, summary and detail share a reading line. Put numbers in a predictable column. | Tasks and the Files inspector. |
| Compose · 3 | A field takes a visible edge when needed. The little pointer identifies which field owns a suggestion. | A contact editor or address completion. Keep the field visible above the keyboard. |
| Preferences · 4 | Group a handful of related settings on one surface. Use a common edge for their values. | Settings. Limit the form width and make the whole row operate its control. |
| QuickOffice · 5 | The document gets the widest uninterrupted surface. Tools group above it. | Notes. Keep editing controls close to the text and secondary commands in reach. |
| Inbox · 6 | Time, weight and a single chronological break let the eye skip a group. | Notes previews. Keep older content readable in both themes. |
| Photos · 7 | Images provide the colour. Captions and metadata align with the image edges. | Files in grid view. Leave the existing matte app icons alone. |
| Calendar · 8 | Small repeated units establish rhythm. Use strong colour for the item that needs attention. | Today in Tasks. Pair every coloured state with a word or a mark. |

## Trying the study

The interactive version uses the staged Remochi library and Pyxis identity tokens. Current shows the original Alpha 8 captures. Study runs independent React examples with fictional data. The samples cover layout and selected interactions. They do not connect to Echo, write to an address book or replace the Duyo apps. Copy uses the clipboard when available. Reload resets the examples.

To rebuild from this directory with the adjacent Alpha 8 workspaces staged, run the following command and open the resulting file locally.

```sh
node build.mjs /tmp/pyxis-mochi.html
```

Try switching between Current and Study, toggling Dark, and opening Compact. Follow a selected row through the change in width. Check that a new note accepts typing, Add and the panel grabber have separate targets, and the left edge of each row stays still when the pointer passes over it.
