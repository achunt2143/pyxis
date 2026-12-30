# Pyxis alpha 8

Alpha 8 ("First impressions") is about how Pyxis looks, sounds and reads from the moment you press the power button. One animation runs from power-on to the desktop, every sound is Pyxis's own, and one logo and one voice reach every screen.

## Highlights

- **One start, from the maker's logo to your desktop.** The computer maker's logo stays on screen while the triangle, square and circle move beneath it. When the desktop is ready the logo makes way for the Pyxis animation, played in time with Flow, and the desktop opens out of its last picture. No text appears. Shutting down and restarting run it backwards.
- **Pyxis's own sounds.** The start-up sound, alerts, notifications and window sounds are original recordings, checked for loudness in CI. **Settings → Sound** has the alert volume, a switch for the start-up sound, a visual alert, and optional window sounds that Evo plays as each animation starts.
- **A logo.** The three shapes over the name, taken from the last picture of the animation. It is in Setup, Settings → About, Recovery, the install disc and the docs, with files and rules in `brand/`.
- **A faster start.** The reference VM went from power-on to the desktop in about 10 seconds against a budget of 12, and a suite now fails when the budget is passed.
- **Real computers.** Pyxis now has the drivers a laptop needs: Wi-Fi, touchpad, touchscreen, graphics and sound. With no driver for the graphics chip it draws in software, where it used to stop on the splash.
- **Every sentence in one place.** All of the shell's and the apps' wording is in a catalogue (`words/en`), ready for translation, and a lint stops new text from skipping it.

## Apps

- **Vela opens on a page that knows your browser.** Open tabs, bookmarks and history sit beside the clock and the search box, built from Remochi's own controls. Pick an open tab to go to it, type an address that is already open and you land in that tab, and add, remove or clear without leaving the page. The list stays inside Vela: no app or website can ask for it, and a private window shows none of it. New profiles start with five bookmarks of ours in place of Mozilla's.
- **Vela's window looks like Pyxis.** Tabs overlap like our panels, the address bar and its suggestions match the start page, and the window and start page follow your Light, Dark or Auto setting. The start page shows your wallpaper, too. New profiles search with DuckDuckGo until you choose something else. Menus, downloads and Vela's settings pages still have Firefox's look.
- **Notes, Contacts and Tasks are one family.** Places, the list and the item you're on sit side by side as panes, and a narrow window shows one at a time. Today, Yesterday and Earlier are divided by a dotted line, and each app keeps its own colour.
- **Settings tells you how things stand.** Every section in the list says its state now ("Dark · Aurora", "Connected to Home"), and longer matters such as the time zone, your password, displays and app permissions open in a pane beside their section. If system access is open, the network is down or you have no password, Settings offers the way there.
- **Search finds your things again.** Just type on the desktop, and notes, contacts and tasks come up beside your apps. Alpha 6 and 7 had lost them.
- The **App Installer** is rebuilt on Remochi's time line, with what an app may do shown before you install it.
- **Title bars and cards say what is open**: "Notes · Groceries", "Files · Documents", "Settings · Sound".
- Deleting a note, contact or task names it first, and a save that fails offers **Retry**.
- The Terminal tells you when its shell didn't start, and Enter tries again.
- Remochi 0.7.0 and Duyo 1.4.0.

## The desktop

- **It tells you at once.** Wi-Fi, a cable, the battery and the charger show as they change. The desktop used to look every 30 seconds.
- **The power button locks.** A short press locks and darkens the screen, and puts a computer that can sleep to sleep. Hold it for the power options. It used to turn the computer off.
- **Volume, mute and media keys** work over any app and on the lock screen, and what is playing shows in quick settings and there too.
- **Windows are easier to grab.** The pointer shows where a window can be resized, a finger can do it from a wider edge, and a pen works on the frame like a mouse.
- **Updates say more.** Pyxis looks for a new version once a day and sends a notification. **Settings → Updates** says what is new and how far the download is.
- **Cards show their windows.** A card could stay blank when its app had only just opened.
- **Apps are apps, not browser windows.** Vela's own keys (find, caret browsing, developer tools, close tab) and its page menu are gone from the apps, the desktop and the lock screen. Password fields no longer offer to make up and save a password. The browser keeps its tools.

## Safer

- The lock screen no longer opens the developer tools with F12, and Ctrl+F4 can't leave it black.
- If the desktop restarts while the screen is locked, the lock page is the first thing it draws.
- Once you have an account, the built-in one can't unlock your desktop.
- Your Wi-Fi password is on no command line and in no log.

## Quieter underneath

- No Pyxis window asks Mozilla for experiments any more. Certificate revocations and blocklists still arrive.
- Evo no longer waits for Echo to start, and Nova saves its app accounts once instead of once per app: on a slow disk that wait was most of the start.
- Nothing on screen waits for a slow disk, and a new app starts from a ready-made profile.
- After a hang, the logs of the start before are still there.
- Apps pick up their new scripts after an update. Those used before the update could keep the old ones.
- **Recovery** has the live wallpaper's night behind it, Lato type and the logo's shapes.

## Good to know

- Hold **Space** as the computer starts for the boot menu: Pyxis versions, Pyxis Recovery and the firmware settings. It is systemd-boot's plain menu.
- With no maker's logo to show, the shapes appear in the middle of the screen.
- The image includes AMD's and Intel's graphics firmware, which is free to share but not open source. Without it many graphics chips show little or nothing.
- Pyxis learns how long your computer takes to start a sound. The first start can sound a little late, and the next ones begin with the picture.
- Pyxis also runs on one ARM tablet, the Samsung Galaxy Book2 (SM-W737V), where it has been installed, updated from Settings and used through the day. That version is not for download, because it holds Samsung's firmware.
- A keyboard's airplane mode key switches Wi-Fi off without saying so, and it stays off after a restart. Press the key again to get it back.
- Still to come: pairing Bluetooth devices, sleep on every computer, a volume and brightness indicator (alpha 9), and notifications you can act on (alpha 10).

## Known issues

- **This ISO is a development build**, like alpha 7's. The console and the serial port open a root shell with no password, on the live medium and on every computer installed from it. Packages install unsigned, and updates are checked against the development key. Use it in a VM or on a spare computer, not on one you share. A release build waits on the offline release key.
- **There is no public update server yet.** A computer that runs alpha 7 is not offered alpha 8. Install it from the ISO.
- **Few computers have been tried**: one Intel laptop, started from a USB stick, and the tablet. The installer has written to a disk only in a VM and on the tablet.
- On the tablet an app takes about three seconds to open, and its window is white until it has drawn.
- **In QEMU, the installer's last step can freeze the screen or turn it black.** The install finishes all the same, and the disk starts. It is QEMU's bug (10.2.1 with virgl), and real computers don't have it.
- On a serial console the disk passphrase is shown as it is typed. The screen is not affected.

## Trying it

Download `pyxis-0.8.0-alpha8.iso.xz` from the GitHub release, check it against `pyxis-0.8.0-alpha8.iso.xz.sha256`, and unpack it:

```bash
sha256sum -c pyxis-0.8.0-alpha8.iso.xz.sha256
xz -d pyxis-0.8.0-alpha8.iso.xz
```

To try it in a VM with QEMU (the firmware's path is Debian's and Ubuntu's):

```bash
qemu-img create -f qcow2 pyxis.qcow2 32G
cp /usr/share/OVMF/OVMF_VARS_4M.fd pyxis-vars.fd
qemu-system-x86_64 -machine q35 -accel kvm -cpu host -smp 4 -m 4096 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=pyxis-vars.fd \
  -device virtio-vga-gl -display gtk,gl=on \
  -device virtio-tablet-pci -device virtio-keyboard-pci \
  -audio driver=pipewire,model=hda \
  -drive file=pyxis.qcow2,if=virtio -cdrom pyxis-0.8.0-alpha8.iso
```

To try it on a spare computer, write it to a USB stick, which erases the stick, and start the computer from it with Secure Boot off.

Choose "Try or install Pyxis" and the installer opens by itself. Pyxis needs a disk of at least 16 GiB.

To build it yourself: `make image-dev && make iso` writes `target/iso/pyxis-<version>.iso`.

For pictures, open the [alpha 8 tour](../history/alpha8/index.html), and the [feature guide](../feature-guide/index.html) for everything Pyxis does.
