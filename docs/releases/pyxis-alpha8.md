# Pyxis alpha 8

Alpha 8 ("First impressions") is about how Pyxis looks, sounds and reads from the moment you press the power button. One animation runs from power-on to the desktop, every sound is Pyxis's own, and one logo and one voice reach every screen.

## Highlights

- **One start, from the maker's logo to your desktop.** The computer maker's logo stays on screen while the triangle, square and circle move beneath it. When the desktop is ready the logo makes way for the Pyxis animation, played in time with Flow, and the desktop opens out of its last picture. No text appears. Shutting down and restarting run it backwards.
- **Pyxis's own sounds.** The start-up sound, alerts, notifications and window sounds are original recordings, checked for loudness in CI. **Settings → Sound** has the alert volume, a switch for the start-up sound, a visual alert, and optional window sounds that Evo plays as each animation starts.
- **A logo.** The three shapes over the name, taken from the last picture of the animation. It is in Setup, Settings → About, Recovery, the install disc and the docs, with files and rules in `brand/`.
- **A faster start.** The reference VM went from power-on to the desktop in about 10 seconds against a budget of 12, and a suite now fails when the budget is passed.
- **Every sentence in one place.** All of the shell's and the apps' wording is in a catalogue (`words/en`), ready for translation, and a lint stops new text from skipping it.

## Apps

- **Vela opens on a page that knows your browser.** Open tabs, bookmarks and history sit beside the clock and the search box, built from Remochi's own controls. Pick an open tab to go to it, type an address that is already open and you land in that tab, and add, remove or clear without leaving the page. The list stays inside Vela: no app or website can ask for it, and a private window shows none of it. New profiles start with five bookmarks of ours in place of Mozilla's.
- **Vela's window looks like Pyxis.** Tabs overlap like our panels, the address bar and its suggestions match the start page, and the window and start page follow your Light, Dark or Auto setting. The start page shows your wallpaper, too. New profiles search with DuckDuckGo until you choose something else. Menus, downloads and Vela's settings pages still have Firefox's look.
- **Notes, Contacts and Tasks are one family.** Places, the list and the item you're on sit side by side as panes, and a narrow window shows one at a time. Today, Yesterday and Earlier are divided by a dotted line, and each app keeps its own colour.
- **Settings tells you how things stand.** Every section in the list says its state now ("Dark · Aurora", "Connected to Home"), and longer matters such as the time zone, your password, displays and app permissions open in a pane beside their section. If system access is open, the network is down or you have no password, Settings offers the way there.
- The **App Installer** is rebuilt on Remochi's time line, with what an app may do shown before you install it.
- **Title bars and cards say what is open**: "Notes · Groceries", "Files · Documents", "Settings · Sound".
- Deleting a note, contact or task names it first, and a save that fails offers **Retry**.
- The Terminal tells you when its shell didn't start, and Enter tries again.
- Remochi 0.7.0 and Duyo 1.4.0.

## Quieter underneath

- No Pyxis window asks Mozilla for experiments any more. Certificate revocations and blocklists still arrive.
- Evo no longer waits for Echo to start, and Nova saves its app accounts once instead of once per app: on a slow disk that wait was most of the start.
- **Recovery** has the live wallpaper's night behind it, Lato type and the logo's shapes.

## Good to know

- Hold **Space** as the computer starts for the boot menu: Pyxis versions, Pyxis Recovery and the firmware settings. It is systemd-boot's plain menu.
- With no maker's logo to show, the shapes appear in the middle of the screen.
- The image includes AMD's and Intel's graphics firmware, which is free to share but not open source. Without it many graphics chips show little or nothing.
- The start has been filmed in QEMU, not yet on a laptop: two very short black blinks seen there come from the VM changing display modes.
