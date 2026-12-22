# Pyxis alpha 7

Alpha 7 ("Install, update, recover") is the release where Pyxis stops being a disk image you boot in a VM and becomes a system you can install. It boots from a USB stick or a disc, installs itself to a disk, encrypts it if you ask, updates itself from a signed channel with automatic rollback, and comes with a recovery environment for when something goes wrong.

## Highlights

- **An installer.** `make iso` builds one hybrid UEFI image that boots from a USB stick or a disc. It starts a live session ("Try Pyxis") and opens **Install Pyxis**, a wizard built on Remochi: language, keyboard, disk, optional encryption, account, time zone, a review that asks you to type the disk's model, then progress and restart.
- **A/B system images.** The system is read-only and lives in one of two slots, each with its own kernel image (UKI). Your data has its own partition. systemd-boot counts boot attempts, and a health check (Echo, Evo and the shell's first paint within two minutes) decides whether a new version is kept.
- **Updates with rollback.** `org.pyxis.update` downloads a signed update into the other slot and boots it with three tries. If it never comes up healthy, the computer goes back to the version that worked, and **Settings → Updates** says which version it went back to and why.
- **Pyxis Recovery.** A small recovery system of its own (under 64 MB) with a menu: start another version, reset Pyxis keeping your files, check and repair your files, copy them to a USB drive, reinstall from USB, read the logs, open a command line, erase everything. It is in the boot menu, and the computer starts it by itself after repeated failed boots.
- **Encrypted disks.** Choose a passphrase in the installer and the data partition is LUKS2 (AES-XTS, Argon2id). Pyxis asks for it at every start, and Recovery asks before it touches your files.

## Installing

- The install medium (`target/iso/pyxis-<version>.iso`) has two boot entries, "Try or install Pyxis" and "Pyxis Recovery", and carries the signed update channel, so an install needs no network.
- The installer never sees a device path: it picks a disk by an id the setup service gave it, the service refuses the medium it booted from, and nothing is written until the disk's model has been typed back.
- The account you make replaces the `geckouser` of earlier images. Everything that used to assume uid 1000 (bus permissions, Nova's app owner, the terminal, sound, file access, the lock screen) now looks up the session user.
- Your keyboard layout, time zone and language carry into the installed system. The layout is read from `/etc/default/keyboard`, because Debian replaces `vconsole.conf` with a link to it at every boot.
- Preinstalled images, and a computer after a reset, start in **first-boot setup**, the same app without the disk pages, which makes the account and sets its password.

## Updating

- Updates come from a static channel (`scripts/pyxis-update-publish.py`): a GPG-signed index and full root images. Deltas come in beta.
- **Settings → Updates** shows the version and channel, checks, downloads and restarts, keeps a history, and lets you pick dev, beta or stable. Downloading or changing the channel goes through the root-access dialog every time.
- Data migrations run on the first boot of a new version and only ever add or copy, so the older version can still read your data after a rollback.
- Installed packages now live in `/var/lib/pyxis/apps`, because the system is read-only. **Packages built for alpha 6 must be rebuilt** with this release's `pyxis-sdk`.

## Polish

- **Files** is redesigned on Remochi's time line: places and the folder as panes, commands in menus at the bottom, one pane at a time when the window is narrow.
- A scrub of every screen for text that explained the obvious, repeated its title or described internals. Settings lost about 45 such lines, the root-access prompt its paragraph about sudo, and empty states are short ("No notifications").
- With no password set, a root action such as installing a package is refused straight away with "Set a password in Settings → Users & Lock first." It used to open a password dialog that could not be closed.

## Under the hood

- Settled **D3** (A/B images updated by `systemd-sysupdate`) and **D5** (Slint on `linuxkms` for Recovery).
- New on-device suites, each run end to end in QEMU:
  - `alpha7-install`: from the ISO to a blank disk and the first start of the new account, by clicks through the installer and through the setup service, with and without encryption. Both installed disks were then started twice more: files written in the home, `/etc` and `/var` on one start were there on the next.
  - `alpha7-update`: A → B → a broken C that fails three times → back to B → Recovery starts C.
  - `alpha7-recovery`: three failed starts land in Recovery by themselves; reset keeping files, file check, copy to USB, start the reset version, erase everything, then first-boot setup on the erased disk.
  - `alpha7-luks`, `alpha7-live` (CD, USB and the Recovery entry), `alpha7-harness` and `alpha7-no-password-install`.
- The test harness gained `--cdrom`, `--usb`, blank `--disk`s, a kept `--nvram`, `--update-server`, and `--boot-answer` for questions asked before any shell.
- Fixes found by those suites include: systemd-pull verifies with `gpg`, not `gpgv`; systemd-pull doesn't decompress zstd, so the channel uses xz; systemd-boot's one-shot entry is named without its boot counter; and a counted boot that ends in the emergency shell restarts rather than waiting there.

## Known issues

- **This ISO is a development build.** It is the image every check above ran on, and the test harness needs its root console. So, unlike alpha 6's image: the console and the serial port open a root shell with no password, on the live medium and on every computer installed from it; packages install unsigned; and updates are checked against the development key. Use it in a VM or on a spare computer, not on one you share. A release build (login prompts, signed packages only) waits on the offline release key.
- **Not yet run on real hardware.** Reference laptop 1 (alpha 7's last exit criterion) still has to be installed and booted. Until then every check above is a VM's.
- **No release signing key yet.** Every channel and image here is signed with the development key, which only dev images trust. The release key is to be made offline and kept there; until it is, a release image has no Pyxis key to check updates against. TUF-style metadata, the written key ceremony and Secure Boot are alpha 12.
- **In QEMU, an EFI variable write can kill the screen.** On QEMU 10.2.1 with virgl, writing an EFI variable while something draws (the installer's boot-entry step does) makes QEMU drop the guest's GL contexts: the installer may freeze on its progress page or the screen go black, though the install finishes and the disk boots. Real hardware is not affected; this is a QEMU bug.
- On a serial console the LUKS passphrase is echoed as it is typed. The screen is not affected.
- The passphrase prompt at boot is plain text until alpha 8 draws it.
- Public images still leave out system sounds until Pyxis has its own (alpha 8).

## Trying it

Download `pyxis-0.7.0-alpha7.iso.xz` from the GitHub release, check it against `pyxis-0.7.0-alpha7.iso.xz.sha256`, and unpack it:

```bash
sha256sum -c pyxis-0.7.0-alpha7.iso.xz.sha256
xz -d pyxis-0.7.0-alpha7.iso.xz
```

Then boot `pyxis-0.7.0-alpha7.iso` in a VM with UEFI firmware, 4 GB of memory and a blank disk of at least 16 GiB (`scripts/serial-tests/alpha7-install/README.md` has a QEMU command line), or write it to a USB stick and boot a spare computer from it. Choose "Try or install Pyxis" and the installer opens by itself.

To build it yourself: `make image-dev && make iso` writes `target/iso/pyxis-<version>.iso`. `make run` still boots the dev image directly.

For a visual walkthrough of Alpha 7, open [`docs/history/alpha7/index.html`](../history/alpha7/index.html), and the [feature guide](../feature-guide/index.html) for everything Pyxis does.
