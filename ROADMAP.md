# Pyxis roadmap: alpha 6 to 1.0

Written 2026-11-17, after alpha 5. This replaces
[`ALPHA_ROADMAP.md`](ALPHA_ROADMAP.md) as the plan. That file stays as the
record of alphas 3 to 5. Current state is still tracked in
[`PROJECT_STATUS.md`](PROJECT_STATUS.md), and the architecture in
[`CLAUDE.md`](CLAUDE.md).

Contents: [Where we are](#where-alpha-5-leaves-us) ·
[Beta and 1.0](#what-beta-and-10-mean) ·
[Decisions](#decisions-to-make-first) ·
[At a glance](#releases-at-a-glance) ·
[Alpha 6](#alpha-6--one-name-firm-ground) ·
[Alpha 7](#alpha-7--install-update-recover) ·
[Alpha 8](#alpha-8--first-impressions) ·
[Alpha 9](#alpha-9--real-hardware) ·
[Alpha 10](#alpha-10--everyday-desktop) ·
[Alpha 11](#alpha-11--open-ecosystem) ·
[Alpha 12](#alpha-12--trust) ·
[Alpha 13](#alpha-13--everyone) ·
[Beta 1](#beta-1--connected) ·
[Beta 2](#beta-2--living) ·
[Beta 3](#beta-3--continuity) ·
[Beta 4](#beta-4--refinement) ·
[Beta 5](#beta-5--breadth) ·
[RC](#rc--release-engineering) ·
[Release names](#release-names-full-releases) ·
Workstreams: [install, update, recover](#workstream-install-update-recover),
[boot](#workstream-power-on-to-desktop),
[sound](#workstream-sonic-identity),
[brand](#workstream-one-brand) ·
[Ubuntu parity checklist](#ubuntu-parity-checklist) ·
[Before any image leaves this machine](#before-any-image-leaves-this-machine)

---

## Where alpha 5 leaves us

Inside a VM, Pyxis is a convincing desktop. The compositor, the bus, the
permission model, the app pipeline and the visual identity are real, and
they're verified on device. It is not yet an operating system that someone
can own:

- **It exists only as a 6 GB raw disk image for QEMU.** It is built by sudo
  scripts from Debian **sid**. There is no installer and no update mechanism.
  Recovery doesn't work either: GRUB's "Recovery Mode" entry boots
  `/boot/initramfs.img`, which the image doesn't have.
- **It has never booted on real hardware.** The Wi-Fi code calls `nmcli`, but
  NetworkManager isn't in the image. There is no firmware, Bluetooth,
  printing, removable-media handling, or multi-monitor shell.
- **Boot is a 5 s GRUB menu**, then a kernel log at `loglevel=7` on screen,
  and then the desktop pops in.
- **The sounds are four webOS samples of unknown licence.** They are
  untracked in git, but `create-rootfs.sh` copies them into every image built
  while `system-sounds/` exists on disk.
- **The name is half changed.** This repo has about 1,650
  `geckoOS`/`GeckoOS` references, and pyxis-experience about 260. Crates are
  named `geckoOS-*`, every bus name is `org.geckoOS.*`, and `/etc/os-release`
  says `GeckoOS 0.1.0`. The hostname is `geckoOS` and the ESP is labelled
  `GECKOOS-ESP`.
- **vela is a mozilla-central nightly snapshot**: `gecko/GECKO_PIN` pins one
  commit (`Firefox 142.0a1`, July) and nothing has moved it since. It gets no
  security fixes, and every pixel of the shell and every app goes through
  it, so a Gecko CVE is a Pyxis CVE. **This is the largest hidden risk on the
  board.**
- **Neither repo has a LICENSE file**, and no crate declares a licence.

## What "beta" and "1.0" mean

**Beta 1 (core OS complete):** a person who has never seen Pyxis can install it
on a supported laptop from a USB stick and use it as their daily desktop for
a week. In that week they receive an update and recover from a failed one,
all without opening a terminal.

**Release freezes**

| At the end of | What freezes | Work that follows |
|---|---|---|
| Alpha 13 | Core architecture and foundational APIs | Betas 1–3 build on versioned contracts. Existing callers keep working. |
| Beta 3 | User-facing features | Beta 4 starts feature complete. Fixes, audits, performance and documentation continue through Beta 5. |
| Beta 5 | Release candidate code | Only release blockers can change the candidate. Rebuild and repeat affected checks after each fix. |

**1.0 (Ubuntu level)** requires the core OS, all five beta gates and the
following six outcomes.

1. **Hardware.** There's a published hardware list, and on everything in it
   Wi-Fi, Bluetooth, sound, suspend, external displays, printing and the
   webcam all work.
2. **Updates.** They are signed and atomic, and they roll back by themselves.
   Gecko security releases reach users within a published number of days.
3. **Security.** The disk is encrypted and the boot chain is verified. Native
   apps are confined, not just given separate uids.
4. **Reach.** Someone can use Pyxis with only a screen reader and a keyboard,
   and in a language other than English.
5. **Apps.** Everyday tasks need nothing extra installed: browsing,
   documents, PDFs, photos, music, video, screenshots and printing. Anything
   else installs from a store, existing Linux apps included.
6. **Brand.** From power-on to shutdown it looks, sounds and reads as one
   product, and its code uses the same name.

---

## Decisions to make first

These are your calls. Each one blocks a release, and the recommended option
is listed first.

**Settled 2026-11-27 / 2026-11-28** (the recommended option in each case,
except D4's prefix and the repository licence, which are the user's):

- **D1:** systemd as PID 1, with Shift as Pyxis's policy layer over it.
- **D2:** Debian 13 "trixie", built without root by mkosi.
- **D3:** A/B read-only system images with a separate data partition, updated by `systemd-sysupdate`.
- **D4:** Pyxis everywhere, with **`org.pyxis`** as the reverse-DNS prefix
  (bus names `org.pyxis.<svc>`, app ids `org.pyxis.<app>`, key ids). First-party
  built-in app ids migrate to `org.pyxis.<app>` in Alpha 6.
- **D5:** Slint on its `linuxkms` backend, with the Pyxis identity coded in.
- **D9:** vela moves to the current ESR and follows its security releases.
- **Licence:** **Apache-2.0** across `geckos` and `pyxis-experience` (`LICENSE` and
  `NOTICE` in both repos); Mozilla-derived Gecko patches under `gecko/patches/`
  remain **MPL-2.0**.

| # | Decision | Options (recommended first) | Why it matters | Blocks |
|---|---|---|---|---|
| D1 | Init and service manager | **systemd as PID 1, with Shift as Pyxis's policy layer over it** · dinit or s6 plus elogind · keep BusyBox init and write what's missing · make Shift PID 1 | Most of what an Ubuntu-level desktop needs assumes systemd or logind: NetworkManager, BlueZ, udisks2, fwupd, Flatpak and its portals, power-profiles-daemon, logind seats (several users), systemd-boot's boot counting, systemd-sysupdate, -repart and -cryptenroll (TPM2), journald. BusyBox init plus a boot script was right for the MVP. Reaching parity on it means rewriting each of those integrations. Alpha 5's unexplained "shell doesn't come back" bug is the kind of problem a supervisor removes by design. | Alpha 6 |
| D2 | Base distro and image builder | **Debian 13 "trixie" (stable), built without root by mkosi** · trixie with the current scripts on `mmdebstrap --mode=unshare` · stay on sid | sid has no security support and breaks without notice, and an updater that ships sid snapshots ships that breakage. Building as root blocks CI. mkosi builds Debian images, UKIs, dm-verity and A/B layouts unprivileged, and would replace most of `create-rootfs.sh` (2,200 lines) and `package.sh`. If D1 isn't systemd, take the mmdebstrap route. | Alpha 6 |
| D3 | System layout and update technology | **A/B read-only system images with a separate data partition, updated by systemd-sysupdate** (or RAUC if D1 isn't systemd) · OSTree, as Endless OS does on Debian · an apt-managed mutable root, as Ubuntu does · btrfs snapshots | Pyxis already treats the OS as one image and apps as packages (opkg). A/B images give atomic updates and a rollback that needs no package solver, and dm-verity and Secure Boot build on them. apt in place would make Pyxis a Debian derivative, with Debian's upgrade failures. | Alpha 7 |
| D4 | Name and namespace | **Pyxis everywhere, GeckoOS retired, and a domain the project controls as the reverse-DNS prefix** for bus names, app ids, the update server and key ids | The rename touches every bus name, crate, path and SDK call. It gets more expensive with every line written, and it has to land before third-party apps code against `window.geckoOS`. App ids such as `com.pyxis.hello` assume a domain the project doesn't hold. | Alpha 6 |
| D5 | Recovery environment UI | **Slint on its linuxkms backend** (Rust, draws straight to KMS with no Wayland, small) · a text UI (dialog/whiptail) · Evo plus a small native client · vela (too big: recovery has to work when the main system doesn't) | Decides how big recovery is and how much it can look like Pyxis. | Alpha 7 |
| D6 | Boot splash | **Plymouth from the initramfs until Evo starts, then Evo for the reveal** · a custom Rust DRM splash plus Evo · Evo alone (starts too late to cover the kernel) | Plymouth already does the hard parts: the flicker-free handover from the firmware logo, the disk-encryption passphrase prompt, shutdown screens, and a fallback that's safe on serial. Evo then owns the part that should feel like Pyxis. | Alpha 8 (alpha 7's passphrase prompt uses Plymouth's text mode) |
| D7 | Who makes the sounds | **Synthesised from source kept in the repo** (a script or patch that renders them), directed by you or a sound designer · commissioned recordings · a licensed library | The sounds have to be ours to licence. Rendering from source makes the variants (the Daylight idea under [Sonic identity](#workstream-sonic-identity)) and loudness fixes cheap. | Alpha 8 |
| D8 | Existing Linux apps | **Flatpak, with a Pyxis portal backend that maps portal access onto Pyxis's permission prompts** · native .ipk only · a Distrobox-style container | Flathub is the largest ecosystem a new desktop can reach. Its sandbox also fits Pyxis's model better than unconfined native packages do. | Alpha 11 |
| D9 | Gecko branch | **Move vela to the current ESR and follow its security releases** · track the release channel every four weeks · stay on the snapshot (unshippable) | ESR 140 was abandoned in July only because Mozilla's prebuilt toolchains aren't indexed for release branches (`GECKO_PIN`). Debian builds firefox-esr with system clang and Rust, so the fix is local toolchains with bootstrap turned off, re-checked on the newer ESR. | Alpha 6 (lane), beta |
| D10 | Users at 1.0 | **Several accounts with a login screen, one session at a time** · a single user only · full fast user switching | Echo's tiers assume the shell is uid 1000 (`echo/src/security.rs`). Concurrent sessions would change Echo's model. One session at a time mostly doesn't. | Alpha 12 |

---

## Releases at a glance

| Release | Theme | Headline outcome | Biggest risk |
|---|---|---|---|
| **Alpha 6** | One name, firm ground | Pyxis everywhere in code and image. Debian stable, built in CI without root. Real service supervision. vela on ESR. | Rebasing the Gecko patch series onto ESR |
| **Alpha 7** | Install, update, recover | Install from USB. A/B updates that roll back by themselves. A recovery environment. | Data loss in the installer or in a rollback |
| **Alpha 8** | First impressions | One animation from power-on to desktop. Pyxis's own sounds. Brand assets. Every string in a catalogue. | Flicker-free handover on real GPUs |
| **Alpha 9** | Real hardware | Wi-Fi, Bluetooth, suspend, battery, displays, printing, webcam and device identity | Driver breadth |
| **Alpha 10** | Everyday desktop | Core apps, trusted dialogs, transfers, notification actions, workspaces and backups | File access for confined apps |
| **Alpha 11** | Open ecosystem | Store, app updates, Flatpak, developer mode and integration contracts | Portal coverage |
| **Alpha 12** | Trust | TPM-backed encryption, Secure Boot, verified root, confinement, private records, permissions and accounts | Key management |
| **Alpha 13** | Everyone | Accessibility, languages, input methods and stable core APIs | Keyboard and locale coverage |
| **Beta 1** | Connected | Core OS complete. Calendar dots, Today, Focus, jobs, Shelf and live references | Permission boundaries |
| **Beta 2** | Living | Daylight weather, environmental cues, battery targets and Places | Power use and hardware variance |
| **Beta 3** | Continuity | Activities, recovery, routines, offline work, relationships and storage | Restoring interrupted work |
| **Beta 4** | Refinement | Feature freeze, audits, polish, performance and documentation | Regressions |
| **Beta 5** | Breadth | Hardware coverage, upgrades, field testing and candidate code freeze | Configuration coverage |
| **RC** | Release engineering | Signing, mirrors, support policy | — |
| **1.0** | — | [The definition above](#what-beta-and-10-mean) | — |

**Why this order.**

- The rename and the base go first: everything after them adds names, and
  everything depends on the init system and the distro.
- Install, update and recover come next. Until Pyxis can install and update
  itself, nothing can be tested on real hardware or by anyone else.
- First impressions follow while the boot chain is fresh, since the splash
  sits on the bootloader and initramfs that alpha 7 builds.
- Hardware comes before apps, because the store and the file dialogs need
  Wi-Fi and storage.
- Trust is late only in what it *switches on*. Alpha 7 lays out the disk for
  encryption (and offers a passphrase), and picks a bootloader that's ready
  for Secure Boot. Alpha 12 then enables things rather than redesigning them.
- Accessibility and languages get an alpha of their own so they don't get
  dropped. Two rules from alpha 8 on keep the retrofit small: every string
  goes in a catalogue, and every new shell surface can be reached by
  keyboard.

**Connected desktop.** The detailed work packages in
`docs/internal/pyxis-connected-desktop-plan.md` span releases. The alphas
establish the services, permission boundaries and accessible controls. The
first three betas connect them in everyday use. Each new surface ships with
keyboard access, translated strings, reduced motion and denial tests.
Outside testing begins in Beta 1 so feedback can still shape Betas 2 and 3.

Each alpha starts with a plan doc split into lanes, as
`docs/internal/pyxis-hardening-plan.md` was. It ends only when its exit
criteria pass on a real boot.

---

## Alpha 6 — "One name, firm ground"

**Theme:** give the system a base a real OS can stand on, and rename it once,
before the installer, updater and recovery code add hundreds of new names.

**Why first:** every later alpha depends on D1, D2 and D4. The rename costs
more with each line of code. Root-only builds on sid block CI and block
stable updates.

### Scope

**A. Decisions.** Settled and recorded in this file, `CLAUDE.md`, and
`docs/internal/pyxis-alpha6-plan.md`: D1 (systemd PID 1 + Shift policy),
D2 (Debian 13 "trixie", rootless `mkosi`), D3 (A/B read-only images +
`systemd-sysupdate` for Alpha 7), D4 (`org.pyxis` everywhere, including
`org.pyxis.<app>` built-in IDs), D5 (Slint on `linuxkms` with Pyxis identity
for Alpha 7), D9 (Vela on ESR 153), and `Apache-2.0` across `geckos` /
`pyxis-experience` (with Mozilla-derived `gecko/patches/` under `MPL-2.0`).

**B. Base and build**

- [x] Rebase the rootfs on Debian 13 "trixie" via rootless `mkosi` (`mkosi/`),
      with kernel `7.0.1-pyxis` (`CONFIG_DM_VERITY`, `OVERLAY_FS`, `SQUASHFS`).
- [x] Build without root using `mkosi --directory mkosi build` (and
      `--profile=dev` for test images); root steps removed from
      `scripts/rebuild-and-verify.sh`. Release builds exclude `system-sounds/`
      unless `PYXIS_INCLUDE_SOUNDS=1` is set.
- [x] CI workflows in both repos (`.github/workflows/`): `cargo test --workspace`,
      clippy, Vitest, ESLint, `scripts/regen-gecko-patches.sh --check`, and
      blocking `scripts/brand-lint.sh`; nightly image + KVM workflow added.
- [x] One version for the OS (`VERSION_ID` in `os-release`), with build id and
      channel, shown in Settings → About.

**C. Service supervision (D1)**

- [x] Everything `geckoOS-boot` did is now systemd units and `tmpfiles.d`
      (`system/`): `pyxis-echo.service`, `pyxis-evo.service`, `pyxis-shell.service`,
      `pyxis-shift.service`, `pyxis-session.target`, PipeWire/WirePlumber user
      services, `/run/pyxis` tmpfiles, and `logind` on `tty1` for Evo's seat.
      `Restart=always` supervises every daemon cleanly (`alpha6-supervision`).
- [x] AppHost cgroups moved under `pyxis.slice` / delegated `pyxis-echo.service`
      with `Delegate=cpu io memory pids`, `DelegateSubgroup=daemon`, and
      `KillMode=process` so running apps survive `echo-daemon` restarts.
- [x] Shift: deleted the simulated process layer; wired `org.pyxis.Shift`
      `LaunchProcess` / `TerminateProcess` over systemd transient units and Echo IPC.

**D. One name** (details in [One brand](#workstream-one-brand))

- [x] Renamed to `org.pyxis`: `pyxis-*` crates, `org.pyxis.<svc>` bus names,
      `org.pyxis.<app>` built-in app IDs (`org.pyxis.files` / `"Files"`),
      `window.pyxis`, `/usr/share/pyxis`, hostname `pyxis`, `os-release`, and
      `PYXIS-ESP`.
- [x] Compatibility kept through beta 1 for `org.geckoOS.*` bus names
      (`echo/src/legacy_names.rs`) and `window.geckoOS` (`PYXIS-LEGACY` warning),
      verified by `alpha6-rename-compat.txt`.
- [x] Contract tests updated (`identityContract`, `settingsContract`,
      `novaContract`, etc.).
- [x] Blocking brand lint in CI (`scripts/brand-lint.sh` + `scripts/brand-lint.allow`).
- [x] Names register at `docs/identity/names.md`.
- [x] `LICENSE`, `NOTICE`, and `THIRD_PARTY_NOTICES.md` added across both repos
      (`Apache-2.0`; Mozilla-derived `gecko/patches/` remain `MPL-2.0`).

**E. vela on ESR (D9)**

- [x] Rebased `gecko/patches/pyxis` onto Firefox ESR 153 (`153.8.0esr`, zero
      `GLIBC_2.42+` symbols via rootless trixie sysroot), built locally via
      `gecko/mozconfig-vela-esr`.
- [x] Shipped branded Vela ESR build (`153.8.0esr`), suppressed `--enable-release`
      telemetry infobar in shell/app profiles, and exempted `VK_F11` fullscreen
      keys in `browser-init.js`.
- [x] Removed `BRIDGE-OLD-VELA` and `IDENTITY-STAND-IN` stand-ins across suites.
- [x] Documented ESR update process in `gecko/BUILD_RUNBOOK.md` and `gecko/GECKO_PIN`.

**F. Carried over from alpha 5**

- [x] Verified firewall (`nftables`), kernel hardening sysctls, LSMs, lockdown
      (`alpha6-hardening`), `alpha5-app-uid`, and `alpha5-wayland-trust`.
- [x] Shell respawn verified under systemd supervision (`alpha6-supervision`, `alpha5-lock`).
- [x] Dead code removed (`LeftLauncher.tsx` + `pinned-item-overrides.css`,
      `appmanager.rs`, legacy GRUB recovery/debug entries).
- [x] Echo `ServiceRegistry` prunes services when registering connections drop.
- [x] Replaced `ALPHA_ROADMAP.md`'s stale checklist via this roadmap and
      `docs/internal/pyxis-alpha6-plan.md`.

### Exit criteria

- [x] Clean rootless `mkosi` build from Debian 13 `trixie` passes without root
      (`system-sounds/` excluded by default) and dev image passes all 32 suites in
      `scripts/serial-tests/` under KVM.
- [x] Killing `pyxis-shift.service`, `echo-daemon` (`alpha5-echo-restart`), and
      `bloom` (`alpha5-lock`) recovers automatically with zero lost sessions.
- [x] `scripts/brand-lint.sh` is clean across both repos; `os-release` and
      About report Pyxis; legacy `org.geckoOS.*` / `window.geckoOS` aliases are
      verified (`alpha6-rename-compat`).
- [x] Vela reports `153.8.0esr`, no Nightly stand-in remains, and all bridge/identity
      suites pass directly against the shipped binary.
- [x] Firewall (`nftables`) and hardening sysctls verified on device (`alpha6-hardening`).

---

## Alpha 7 — "Install, update, recover"

**Theme:** Pyxis installs itself, keeps itself current, and can be put right
when it breaks. Design in [Install, update,
recover](#workstream-install-update-recover).

**Why now:** until it installs, nobody else can try it and it can't be tested
on real hardware. Until it updates, every fix means a reinstall.

### Scope

**A. Design.** Write `docs/internal/pyxis-install-update-recovery-plan.md`:
D3 and D5, the partition layout, the map of writable state, key handling,
and boot counting.

**B. Layout and image**

- [x] Partition layout, with a read-only system image and a UKI per slot.
- [x] Bootloader: systemd-boot (boot counting, UKIs, ready for Secure Boot).
      If D1 isn't systemd, GRUB with its env-block boot-once instead.
- [x] Move everything that writes to the root:
      - opkg's destination and Nova's scan root, from
        `/usr/pyxis/applications` to `/var/lib/pyxis/apps`, updating
        vroom's spec §10 and the installer to match;
      - `/etc` writes, such as `accounts.rs`'s `chpasswd` and `time.rs`'s
        `/etc/localtime`;
      - the unsigned-packages marker, which becomes developer mode in
        alpha 11.
- [ ] Build these per version, signed with an offline key: the VM disk
      image, the install ISO, the update payload and the recovery image.

**C. Updates**

- [x] An update service in Echo, root-only:
      - check, download and verify, then write the inactive slot and set it
        to boot with three tries;
      - `UpdateAvailable` and `UpdateReady` signals;
      - a privileged `system:update` capability, prompted through wave 3's
        root-access dialog.
- [x] A health check marks a boot good: Echo, Evo and the shell's first paint
      must all be up within a time limit. Otherwise the bootloader falls
      back, and Pyxis tells the user it went back, and why.
- [x] Settings → Updates: the current version, check now, download and
      restart, history and channel.
- [x] Update server: a static HTTPS layout of channels, a signed index and
      payloads. Full images now, deltas in Beta 3.
- [x] Data migrations: versioned steps that run on the first boot of a new
      version, written so that the older version can still read the data. A
      rollback must not strand data.

**D. Installer**

- [x] A hybrid install ISO (USB and optical). It boots a live session from
      the same system image, with its data held in RAM.
- [x] An installer app on Duyo, a wizard like the App Installer. Its pages:
      language, keyboard, disk (erase only), optional encryption passphrase
      (LUKS2), account, timezone, a summary, progress, restart. The summary
      names the disk's model and size and asks for a typed confirmation.
- [x] Backend: a root-only setup service. The page picks a disk by the id
      that `ListDisks` gave it, never by a path, and the service refuses the
      medium it booted from.
- [x] The first real user replaces `geckouser`. Code looks up "the session
      user" instead of naming uid 1000 (`nova.rs`'s constants,
      `security.rs`'s tiers, the rootfs).
- [x] First-boot setup for preinstalled images and after a reset. It reuses
      the installer's account and timezone pages and sets a password, which
      closes the hardening plan's "first-boot password" item.
- [x] Passphrase unlock at boot, in Plymouth's text mode until alpha 8 draws
      it.

**E. Recovery v1.** The [features listed below](#recovery), reached from the
boot menu, from a held key, and automatically after repeated failed boots.

**F. The first real machine**

- [ ] Kernel config and linux-firmware for reference laptop 1. It boots,
      draws, takes keyboard and touchpad input, and installs to its NVMe.
- [x] Harness: `serial-test.py` gains `--cdrom`, a blank `--disk`, and an
      HTTP server on the host for update payloads.

**G. Files on Remochi's time line.** The Terminal's redesign carried to
Files (`pyxis-experience/docs/files-makeover-plan.md`): places and the
folder as panes on a `RepanelStack`, actions in menus at the bottom instead
of a toolbar, and one pane at a time when narrow. It's the only app redesign
in this alpha; the rest wait for alpha 8 (D).

### Exit criteria

- `alpha7-install`: from the ISO, by clicks alone, Pyxis installs to a blank
  disk and restarts into the new account.
- `alpha7-update`: version N updates to N+1 from the host's server with files
  and settings intact. A deliberately broken N+2 falls back to N+1 by itself,
  and says so.
- `alpha7-recovery`: rollback, reset keeping files, erase everything, file
  system check and copy to USB, each done in recovery. Recovery is reached
  from the boot menu and after three failed boots.
- An encrypted install unlocks with its passphrase.
- Installed and booted on reference laptop 1.

---

## Alpha 8 — "First impressions"

**Theme:** one continuous picture and sound from power-on to the desktop and
back, and a single brand across every surface. Designs in [Power-on to
desktop](#workstream-power-on-to-desktop), [Sonic
identity](#workstream-sonic-identity) and [One brand](#workstream-one-brand).

**Why now:** alpha 7 built the bootloader, initramfs and recovery this draws
on. The webOS samples block any public image until they're replaced.

### Scope

**A. Boot (D6)**

- [x] A hidden bootloader. Holding Space opens its menu, which lists Pyxis's
      versions and Recovery by name. systemd-boot has no theme and does not
      open on Esc, so the menu is plain; our own look needs our own build of
      it, which belongs with Secure Boot signing (alpha 12).
- [x] A quiet kernel.
- [x] A Plymouth theme, with the passphrase prompt in the same look.
- [x] The computer maker's logo stays on screen with our shapes moving
      beneath it, until the boot animation starts.
- [x] Evo picks up from the splash's last frame and, once the shell has
      painted, plays the boot animation (`promo/`) in time with Flow and
      opens the desktop out of it.
- [x] Shutdown and restart animations.
- [x] Time to desktop measured, with a budget set from the first
      measurement.

**B. Sound (D7)**

- [x] The tier 1 files and desktop aliases ship in the
      [Pyxis sound theme](sounds/README.md).
- [x] Settings → Sound gains alert volume, a start-up sound switch and visual
      alerts.
- [x] The first shell paint triggers the original Flow recording.
- [x] Both image builders use only Pyxis renders. The sound rules live in
      [the identity guide](docs/identity/pyxis-identity.md#9-sound).
- [ ] Verify Flow timing against the reveal on reference hardware. On the Galaxy
      Book2 tablet the sound was about 0.16 s behind the picture (2026-12-29, one
      start of `0.8.0-alpha8.6`); see G for the fix.

**C. Brand assets and guidelines**

- [x] The logo, as a symbol and a wordmark, drawn from the boot animation's
      last picture ([`brand/`](brand/README.md)).
- [x] The boot logo, as a vector plus raster sizes.
- [x] Recovery art (the bootloader takes none, see A).
- [x] Still wallpapers for places with no WebGL
      ([`brand/wallpapers`](brand/README.md)). Recovery uses the night one; the
      login screen (alpha 12) takes its fallback from the same set.
- [x] Installer art, and the ISO's volume label and icon.
- [x] A template for the docs and the site
      ([`brand/templates/page.html`](brand/templates/page.html)).
- [x] Usage rules in [the identity guide](docs/identity/pyxis-identity.md#14-the-logo).

**D. The identity reaches the apps** (`docs/internal/pyxis-identity-upstream.md`)

- [x] An accent per app in manifests, `appinfo.json` and Nova (P2).
- [x] Apps' waterdrop icons from `waterdrop(size)` (P4).
- [x] What the title bar says (P6): the app's name, then what is open in it.
- [x] Keep Remochi's [signature button caps](docs/identity/pyxis-identity.md#6-controls).
      Verified spacing, press feedback and accessible names across the shell,
      setup and apps, including long translated actions.
- [x] The rest of the bundled apps redesigned on Remochi's time line, as the
      Terminal (alpha 6) and Files (alpha 7) were. Each has a concept canvas
      and a plan in `pyxis-experience/docs/`:
      - Notes, Contacts and Tasks, as one family (`pim-makeover-plan.md`), done;
      - the App Installer (`installer-makeover-plan.md`), done;
      - Settings, whose Sound section takes in B's new controls
        (`settings-makeover-plan.md`), done;
      - Vela (`vela-makeover-plan.md`), done: the plan's open tabs,
        bookmarks, history and search are the browser window's own start page
        (decided 2026-12-22), built from Remochi's components. Vela gives them
        to that page alone, so they never cross the bus. The window around it
        (tabs that overlap like RePanels, toolbar, address bar, suggestions)
        wears Remochi's style from one sheet of ours.

**E. Bloom on Duyo**, if Duyo's whole-tree re-render is fixed. If it isn't,
keep it as a tracked dependency and don't block the alpha on it.

**F. Words**

- [x] Review every UI string against identity §11 (Voice) and move it into a
      message catalogue (Duyo, Bloom and the SDK), with a lint against
      literal strings. Alpha 13 translates what this makes extractable.
- [x] From here on, every new shell surface can be reached by keyboard.

**G. Before it ships** (2026-12-29)

- [x] A desktop that restarts on a locked screen shows nothing of its own first.
- [x] The logs of the start before are kept (`/var/log/*.last.log`).
- [x] The start-up sound is asked for as early as this computer needs. Each start
      measures it for the next (`evo/src/shell/sound_lead.rs`).
- [ ] That sound heard in time on the Galaxy Book2 tablet, from the second start
      of `0.8.0-alpha8.7` on.
- [ ] The promo (`promo/ALPHA8_PLAN.md`).
- [ ] Pushed and tagged.

No new PC image for alpha 8 (decided 2026-12-29): the tablet is the machine it is
judged on. The last PC build is of 2026-12-26 and opens the developer tools on its
lock screen, so don't hand that one out. Not done, for the same reason: the start
filmed on reference laptop 1. `system-sounds/` is unused, not in git, and its
owner's to delete.

### Exit criteria

- On reference laptop 1 and in the VM, power-on to desktop shows no text and
  no black frame between the firmware logo and the desktop (filmed on the
  laptop). Time to desktop is within budget.
- Every sound in the image is ours, licensed in the tree and loudness-checked
  in CI. `system-sounds/` is gone.
- Alert volume, the start-up sound switch and visual alerts each work.
- The string lint passes in both repos. Remochi renders the bracketed caps
  around translated button labels. Both caps stay visible at rest and on
  press, and assistive technology announces the action once.

---

## Alpha 9 — "Real hardware"

**Theme:** Pyxis on the machines people own.

**Reference set:** pick three or four machines at the start and keep them for
the rest of the plan. For example: an Intel laptop, an AMD laptop, a desktop
with a discrete AMD GPU, plus the VM. Framework 13 boards are an easy start,
with good upstream support and LVFS firmware. Keep a hardware list (HCL) and a
test matrix.

### Scope

**A. Kernel and firmware**

- [ ] Drivers for the set: i915/xe, amdgpu, NVMe, xHCI, i2c-hid touchpads,
      iwlwifi/mt76/rtw89, btusb, snd-hda-intel and SOF.
- [ ] linux-firmware, with modules loaded by udev.

**B. Network**

- [ ] NetworkManager in the image.
- [ ] `network.rs` moves from `nmcli` argv to NetworkManager's D-Bus API, so
      the Wi-Fi password is no longer on argv.
- [ ] Hidden networks, WPA3, WireGuard and OpenVPN.
- [ ] Captive portal detection that opens Vela.
- [ ] Wi-Fi in the installer and in first-boot setup.

**C. Bluetooth**

- [ ] BlueZ, with pairing in Settings and quick settings.
- [ ] Audio through PipeWire's BlueZ plugin, plus mice and keyboards.

**D. Power**

- [ ] Suspend and resume (s2idle), locking on sleep as now, and the lid.
- [ ] Battery and charging, from sysfs or UPower.
- [ ] A brightness slider and the brightness keys.
- [ ] A small on-screen indicator while the volume or brightness changes by its
      keys (asked for on the Galaxy Book2 tablet, 2026-12-28).
- [ ] Airplane mode, with the same indicator. The kernel acts on a keyboard's
      airplane mode key by itself, says nothing, and systemd keeps it over a
      restart: on the tablet it looked like broken Wi-Fi, and the switch in
      Settings failed with "RF-kill" (2026-12-29). The first half is written, on
      the branch `alpha9/airplane-mode` in both repositories: a notification, and
      a "Turn on" button in Settings that lifts the block. Left: the indicator,
      and Bluetooth, which the key switches off too.
- [ ] Power profiles.
- [ ] Idle dimming and screen off (Evo DPMS).
- [ ] A low-battery warning with its sound.

**E. Displays**

- [ ] Several monitors. Designing it is the first step: one overlay per
      output, or one spanning them all, with the work area and minimize
      targets per output.
- [ ] Fractional scaling (`wp-fractional-scale-v1`).
- [ ] Display settings: arrangement, resolution, scale and refresh rate.
- [ ] Hotplug.
- [ ] Night light, driven by Daylight's sun position (an Evo colour
      temperature).

**F. Input:** keyboard layouts and a switcher, touchpad settings (tap,
natural scroll, speed), the mouse, media and brightness keys, and basic touch.

**G. Storage**

- [ ] Removable media mount on insert (udisks2).
- [ ] Files shows devices and ejects them.
- [ ] exFAT and NTFS.
- [ ] A warning when the disk is full.

**H. Printing:** CUPS with driverless IPP, Vela's print dialog, and printers
in Settings.

**I. Camera and microphone**

- [ ] The camera through PipeWire.
- [ ] Input device and level in Settings → Sound, and per-app volume.
- [ ] Indicators in the status strip while the microphone, camera or screen
      capture is in use.

**J. Installer:** install into free space or onto a second disk, keeping other
systems' EFI entries. No resizing.

**K. Firmware updates:** fwupd, shown in Settings → Updates.

**L. Holding up** (from alpha 8's long run; findings, causes and order of work
in `docs/internal/pyxis-robustness-plan.md`)

- [ ] Saving to a full disk, or losing power part-way, never costs the old
      file.
- [ ] The screen stays locked if Evo restarts while it is locked.
- [ ] Low memory: compressed swap, a control group per app, and background
      apps closed (with a notice) before the desktop freezes.
- [ ] Closing Terminal ends the shells it opened.
- [ ] Files reports the disk your files are on, and a full disk is named as
      the reason when an app can't open.
- [ ] The desktop's memory and each app's disk use measured and cut.
- [ ] The long run (`scripts/serial-tests/soak/`) checks itself and runs
      nightly.

**M. Device identity and location privacy**

- [ ] Identify devices across reconnects and expose supported controls.
      Identify displays, keep windows reachable after hotplug and confirm
      drive flush before safe removal.
- [ ] Name the audio destination in the volume indicator. Use the existing
      Jukie and `org.pyxis.media` integration for optional headphone-loss
      pause. Recheck the active player at dispatch.
- [ ] Give apps the resolved Auto theme. Move the manual location out of
      public settings and cover single and bulk reads, old and new values
      in signals, `time.getLocation`, migration and direct Echo callers.
      Keep the time-zone fallback working.

### Exit criteria (on every reference machine)

- WPA2 and WPA3 Wi-Fi connect and stay connected across suspend.
- Bluetooth headphones play.
- 20 suspend/resume cycles pass, and closing the lid suspends.
- The battery reading matches the hardware.
- The brightness keys work.
- Two monitors run at different scales.
- A USB stick shows up in Files and ejects.
- A page prints to an IPP printer (`ippeveprinter` stands in for one in the
  VM suite).
- A WebRTC page uses the webcam, with the indicator lit.
- fwupd lists the devices.
- An overnight soak on a laptop ends with no process, handle or memory leak.
- Filling memory closes background apps, never the shell, and says so.
- Unplug headphones during a Jukie session and during a player switch.
  Only the intended player pauses.
- An ordinary app follows Auto theme without learning the manual location.

---

## Alpha 10 — "Everyday desktop"

**Theme:** the apps and desktop habits people expect without installing
anything.

### Scope

**A. File access for confined apps.** This needs a design first.

- [ ] A trusted open/save dialog, drawn by the shell, that grants an app a
      single file or folder, in the style of the xdg document portal. With
      it, an app that holds only its own data directory can still open the
      user's PDF.
- [ ] vela's `<input type=file>` and its downloads go through the dialog.

**B. Default apps and Open With**

- [ ] Apps declare MIME types and URL schemes in their manifests, which
      revives Firefox OS's Web Activities, and Nova resolves them.
- [ ] Files and Vela use them, and Settings gains a Default apps page.

**C. Apps to match Ubuntu's default set**

- [ ] Text Editor.
- [ ] Photos (a viewer).
- [ ] Documents (PDF, through pdf.js).
- [ ] A media player for video and music, with codecs from system FFmpeg
      through Gecko.
- [ ] Calculator and Calendar.
- [ ] Clock: alarms, timers and world clocks.
- [ ] Screenshots and screen recording.
- [ ] System Monitor.
- [ ] Archive extraction in Files.
- [ ] Help.
- [ ] The rest of Vela in Remochi's style (alpha 8 did the main window): menus
      and pop-ups, downloads, permission prompts, then the full pages
      (settings, add-ons, errors, private window).

**D. Window management**

- [ ] Workspaces: `evo.SwitchWorkspace` and `CreateWorkspace` currently
      answer "not implemented".
- [ ] Edge snapping, to halves and quarters.
- [ ] Keyboard window moves.
- [ ] Always on top.

**E. Clipboard and drag and drop**

- [ ] Check copy/paste and drag and drop between apps, and between Files and
      apps.
- [ ] Clipboard history in the shell, off by default.

**F. Backups:** scheduled, encrypted backups of the home folder to an
external drive, and restoring from them.

**G. Search:** desktop search finds files by name and opens Settings pages.

**H. Notifications you can act on** (asked for on the Galaxy Book2 tablet,
2026-12-28: "An update is available" could only be dismissed)

- [ ] Clicking a notification, as a toast or in the notification centre, opens
      its app at the right place: the update one opens Settings at Updates. An
      app that isn't running is started.
- [ ] Buttons on a notification, such as Download and Later. The app that sent
      it hears which was pressed, and no other app does.
- [ ] From the lock screen, the same after unlocking.

**I. Foundations for connected apps**

- [ ] Calendar handles local calendars, recurring events, exceptions,
      all-day spans and time zones. Before saving real events, verify
      service-owned protected storage, key enrolment, passwordless sessions,
      lock, recovery and backup restore. Use fixtures until those pass.
      Alpha 12 extends this boundary across apps and accounts.
- [ ] Bloom owns date selection and returns only the date or cancellation.
      Clock schedules alarms and timers across sleep and clock changes.
- [ ] Files shows copy progress, handles interruption and reports failures.
      Notification actions reach only the originating app instance.

### Exit criteria

- A PDF opens in Documents from Files, and through a confined app's Open
  dialog.
- An MP4 and an MP3 play.
- A default app can be set, and Open With uses it.
- Clicking the update notification in the notification centre opens Settings at
  Updates.
- A photo dragged from Files lands in Notes.
- Two windows snap side by side, and one moves to workspace 2.
- After backing up to a USB drive, a deleted file can be restored.
- Pick a date using only the keyboard, sleep through a timer and see one
  alert. Interrupt a copy and verify that the original file survives.

---

## Alpha 11 — "Open ecosystem"

**Theme:** apps from outside the image: a store, updates, Flatpak, and the
tools developers need.

### Scope

**A. App repository**

- [ ] A signed remote index (packages plus signatures, using vroom's
      signing), served as opkg feeds.
- [ ] The Installer becomes the store: browse, search, categories,
      screenshots, install, update and remove.
- [ ] Automatic app updates in the background.

**B. Publishing**

- [ ] `pyxis publish` in vroom.
- [ ] Repository tooling and review guidelines.
- [ ] A developer docs site.

**C. Flatpak (D8)**

- [ ] flatpak and bubblewrap in the image.
- [ ] `xdg-desktop-portal` with a Pyxis backend, each portal mapped onto
      Pyxis:

      | Portal | Implemented with |
      |---|---|
      | FileChooser | alpha 10's dialog |
      | OpenURI | Default apps |
      | Notification | the notification service |
      | Screenshot, ScreenCast | Evo, with consent |
      | Settings | theme and accent |
      | Inhibit, Background | Scoped inhibitors and the jobs coordinator |

- [ ] Portal grants go through Pyxis's permission prompts.
- [ ] Flathub, opt-in (your call).
- [ ] Flatpak apps get Pyxis frames, accents and launcher entries.
- [ ] XWayland polish: override-redirect ordering (the TODO in
      `evo/src/shell/x11.rs`).

**D. Mail and office:** Thunderbird and LibreOffice available in one click.
Whether they ship in the image is a size call.

**E. Developer mode at runtime**, replacing the build-time `PYXIS_DEV_IMAGE`

- [ ] A Settings switch that asks for a password and a restart.
- [ ] It allows unsigned packages and a root shell.
- [ ] It enables remote devtools for vela apps (Gecko's remote protocol,
      local network only).

**F. App lifecycle**

- [ ] Wire Puppis's suspend and resume behind AppHost (the old roadmap's
      item 3).
- [ ] Under memory pressure, suspend background apps and save their state
      before alpha 9's handling has to close them.

**G. Integration contracts**

- [ ] Publish versioned SDK and Vroom contracts for typed objects, scoped
      file references, trusted date requests, jobs, inhibitors and app
      checkpoints. Map them to Nova, Echo, Vela and the relevant portals.
- [ ] Provide sample producers and consumers. Test expiry, cancellation,
      unsupported versions, interrupted jobs and restoration after restart.

### Exit criteria

- An app installs from the remote repository and updates by itself.
- A Flatpak (LibreOffice) installs, opens a file through the Pyxis dialog,
  and draws in a Pyxis frame.
- A window can be screen-shared in a WebRTC call after consent.
- Developer mode switches on and off.
- Filling memory suspends background apps before any is closed.
- A sample app hands a typed file to another app, reports a job and
  restores a checkpoint. An expired handle fails on both native and web paths.

---

## Alpha 12 — "Trust"

**Theme:** finish the security model, and let more than one person use the
machine.

### Scope

**A. Encryption**

- [ ] TPM2-bound unlock, with an optional PIN.
- [ ] A recovery key shown at install, which recovery can unlock with.

**B. Verified boot**

- [ ] Signed UKIs.
- [ ] Secure Boot through shim with MOK enrolment, or with keys the user
      owns.
- [ ] The dm-verity root hash inside the signed UKI.
- [ ] Measured boot.

**C. Confinement for native apps:** `pyxis-wlctx` applies Landlock and
seccomp derived from the app's capabilities. Landlock has been in the kernel
since hardening wave 1.

**D. Runtime permissions**

- [ ] Prompts on first use of the camera, microphone, location, screen
      capture and notifications.
- [ ] The per-app view and revoke, checked end to end.
- [ ] The indicators from alpha 9.

**E. Update security**

- [ ] TUF-style metadata for OS updates and the app repository: expiry,
      plus protection against rollback and freeze attacks.
- [ ] An offline root key, with the key ceremony written down.

**F. Engine and base security policy**

- [ ] Gecko ESR dot releases ship within a published number of days.
- [ ] Debian security updates arrive by rebuild.
- [ ] CVE tracking, and an SBOM per image.

**G. Accounts (D10)**

- [ ] A login screen in the lock screen's look.
- [ ] Several accounts, and log out.
- [ ] Echo's Shell tier follows the seat's session user instead of uid 1000.
- [ ] Separation of each user's data, checked.

**H. Process:** a `SECURITY.md`, a disclosure address and a threat model doc.

**I. Personal data and grants**

- [ ] Extend Calendar's store to private records and checkpoints for each
      account. Test migration, key recovery, deletion and rollback.
- [ ] Bind grants to user, installation, purpose and lifetime. Separate
      calendar marks, overlap, availability, next boundary, intervals,
      details and writes. Separate weather, daylight, city and precise
      location. Recheck calls and signals and clear cached views on revoke,
      lock, uninstall and account change.

### Exit criteria

- A pulled disk reads as noise.
- A modified system partition doesn't boot under Secure Boot, or verity flags
  it.
- A native app's raw `open()` outside its data directory fails (a suite).
- The camera prompts on first use and can be revoked in Settings.
- Two accounts can't read each other's files.
- A rehearsed ESR security release reaches the update channel within the
  policy.
- Revoke a private read on an open connection and switch accounts. The
  first account's records and change signals stay private.

---

## Alpha 13 — "Everyone"

**Theme:** usable without sight, without a mouse, and in your own language.

### Scope

**A. Accessibility**

- [ ] The Orca screen reader works across the installer, Bloom and the apps.
      Gecko exposes AT-SPI; the overlay's keyboard policy has to let Orca
      through. A shortcut turns it on from the installer's first screen.
- [ ] Keyboard only: every shell surface and app can be reached, with a
      visible focus.
- [ ] A magnifier and colour filters (Evo shaders).
- [ ] A high-contrast theme, built from the identity tokens.
- [ ] Sticky, slow and bounce keys, and mouse keys.
- [ ] An on-screen keyboard (a trusted input-method client).
- [ ] Large text, reduced motion and visual alerts exist already.

**B. Languages**

- [ ] Translate alpha 8's catalogues on a translation platform such as
      Weblate. Start with about six languages, one RTL and one CJK.
- [ ] Locales, with formats from Echo's time service.
- [ ] RTL layouts in Bloom, Duyo and remochi.
- [ ] Noto fonts, CJK and colour emoji included.
- [ ] Input methods: IBus or fcitx5 as trusted clients (Gecko speaks
      text-input-v3).
- [ ] The installer's language choice applies live.

**C. Shared controls and core API freeze**

- [ ] Localise date and time inputs, recurrence previews, first day of
      week, units and plural forms. Test trusted controls with Orca, touch,
      keyboard and large text. Establish alternatives to drag and colour.
- [ ] Pin the core Echo, bridge, SDK and portal contracts with compatibility
      tests. Record extension points for the three feature betas.

### Exit criteria

- Install, set up, install an app and change a setting using only Orca and a
  keyboard: as a suite, and by a person who uses a screen reader.
- Screenshots of the whole UI in Arabic and Japanese show no clipping.
- Japanese can be typed into Notes.
- In an RTL locale, choose a date and preview a recurring alarm across a
  clock change. Verify reading order and next firing with Orca.
- Alpha 11 sample apps still pass the frozen core contract suite.

---

## Beta 1 — "Connected"

**Core OS complete.** A person can install Pyxis, use it daily and recover
from a failed update. This beta connects the apps and services built in
the alphas.

### Scope

**A. Calendar, Today and attention**

- [ ] Pick contributing calendars. Show one identical dot per occupied day
      in Bloom's clock grid and trusted date picker, starting in Tasks.
      Refresh on edits and zone changes. Keep marks inside the picker.
- [ ] Add named timers, repeat, countdown, time-zone hints, midnight
      rollover and visual or sound cues across Clock and Quick Settings.
- [ ] Open Today from the clock. Combine appointments, free gaps, timers,
      daylight, accessory charge, jobs and backups. Let users pick sources.
      Show tomorrow in the evening. Weather joins in Beta 2.
- [ ] Publish coarse availability with manual expiry and “when free”
      reminders. Let people see why a status is active.
- [ ] Add Focus until a timer or event boundary, meeting quiet hours,
      overlap hints in trusted time controls and local/remote event times.
      Follow schedule edits. Keep busy status separate from day marks.
- [ ] Group away and reconnect bursts, expire resolved notices, defer
      banners briefly during typing or dragging and respect calls,
      fullscreen, reading, dialogs and Focus. Keep urgent exceptions.
      Show a digest on return and only approved details while locked.
- [ ] Tag public outputs during sharing. Keep prompts, clipboard previews
      and banners private. Restore prior Focus choices when sharing ends.

**B. Files, jobs and handoffs**

- [ ] Give one copy a stable job ID across Files, dock, notification and
      Bloom's jobs panel. Add downloads, exports, installs and backups.
      Support pause, retry, cancellation, verified resume, eject when
      finished and Show in Files. Offer Open App and Show Package.
- [ ] Remember picker folders per app and purpose. Suggest the selected
      attachment inside the trusted picker. Restore scroll, selection and
      focus on Back. Keep renamed items visible, select the stem on
      duplicate and show paste counts. Add Trash and shared undo for
      reversible file actions, removed pins and dismissed notices.
- [ ] Drag through the dock and spring-open folders. Give screenshots an
      app/time filename option and a preview with copy, annotate and reveal.
      Keep sensitive items out of clipboard history.
- [ ] Add a temporary Shelf for mixed drops. Resolve typed objects through
      Vroom declarations and Nova handlers. Start with files, pictures,
      text, links and colours. Preview partial drops and expire grants.
- [ ] Recognise dates, timestamps, contacts, addresses, paths, maps, units,
      images, lists and JSON locally when the clipboard panel opens.
      Offer explicit actions and honour sensitive formats.
- [ ] Add contact, place and event drops. Offer a live appointment in Notes
      alongside ordinary paste. Invalidate linked countdowns, folders and
      document references on change or revocation.

**C. Devices and navigation**

- [ ] Use stable device identities for names, charge, last connection,
      preferred output, microphone, volume, printer defaults and drive
      preferences. Show current users of a device where known. Provide
      Forget. Carry the same names into Files, Sound and display pickers.
- [ ] Show drive activity through final flush, identify eject blockers and
      confirm safe removal. Offer the last folder on reconnect.
- [ ] Return to recent launcher searches, highlight matching Settings
      controls, preview appearance changes reversibly and surface shortcut
      hints for repeated actions. Clear transient personal state on lock.
- [ ] Restore output volume, mark the active player in the dock, focus it
      from Now Playing and show mic mute during capture. Keep menus anchored,
      indicate keyboard layout and highlight an existing window on focus.

### Field testing starts

- **Outside testers:** a programme with sign-up, a feedback channel and a
  triage rota.
- **Problem reports:** crashes collected locally (vela minidumps, Evo's crash
  report, Echo panics), with an opt-in upload, a privacy policy, and no
  telemetry by default.
- **Performance budgets in CI:** time to desktop, memory and CPU at an idle
  desktop, app launch time, and Lumen's frame rate on the reference
  hardware.
- **Docs:** help and a user guide, an install guide, the hardware list,
  developer docs with the SDK reference, and release notes.
- **Upgrades:** the path from beta 1 to each later release is tested in CI.

### Exit criteria

- Five outside testers meet the [core OS definition](#what-beta-and-10-mean)
  on their own hardware.
- Move a recurring event while Tasks is picking a date. Both grids refresh
  and Tasks receives only its selection. Revoke Notes' live reference and
  verify that the appointment disappears.
- Drop a mixed Shelf selection with one revoked file. Only authorised
  items arrive. Resume a copy once and reveal its result from the dock.
- Check a shared screen during a notification burst. Private prompts stay
  off the capture and the returning user sees one digest.

---

## Beta 2 — "Living"

### Scope

**A. Daylight and weather**

- [ ] Render local rain, clearing skies, snow, wind, clouds and fog using
      Daylight's clock and existing renderers. Preview a fixed atmosphere
      or time. Test the still treatment, battery saver and hidden wallpaper
      before adding a network provider.
- [ ] Fetch one opt-in forecast per selected place after alpha 9's location
      work. Show age offline. Add seasonal light, moon phase, golden hour,
      subtle accumulation and clearing, a Quick Settings glyph and an
      hourly forecast preview. Calendar gets daylight hours, selected-day
      weather, departure rain cues and rain-ending reminders.
- [ ] Bring forecasts into Today. Add optional ambient cues through the
      system sound settings with visual equivalents. Honour silent mode,
      reduced motion and battery saver.

**B. Places and energy**

- [ ] Estimate battery runtime from measured load. Offer a target end time,
      meeting warnings, a charging exception before travel and an update
      gap. Show uncertainty and honour manual limits.
- [ ] Offer Home, Work and Traveling profiles for known devices, networks,
      sound, displays, wallpaper, power, VPN, shares and offline folders.
      Suggest remembered choices only with consent. Make battery targets
      adapt to load within the user's brightness and performance limits.
- [ ] Add a charge-limit cue, timed night-light pause, dim-only wake on
      first input and display layout recall. Keep lock input separate.
      Extend reminders to arrival and solar events.

### Exit criteria

- Show rain clearing at dusk and scrub tomorrow's forecast without
  changing the desktop. Covered and still scenes stop drawing frames.
  Disconnect the network and Today shows the forecast age.
- Move between a dock and battery power. A manual volume or brightness
  choice survives the transition. Unsupported charging controls stay hidden.

---

## Beta 3 — "Continuity"

### Scope

**A. Activities and recovery**

- [ ] Directional focus, snap previews, workspace accents,
      temporary workspaces and private-aware dock previews.
- [ ] Group snapped windows for resize, move and restore. Offer a reference
      beside its source. Save a named Activity with relative layout, folder
      and app checkpoints. Start with Files, Notes and Terminal directories,
      then documents, PDF pages and Vela tabs. Exclude private windows.
- [ ] Hold a place, reopen a closed window, preview restart, recover after a
      crash and resume safe drafts after unlock. Show skipped items and
      retry independently. Never replay terminal commands.
- [ ] Pin Shelf collections to Activities, link meetings to Resume project
      and add destination clocks and forecasts to travel Activities.

**B. Routines, people and history**

- [ ] Add reminders on app launch and job completion. Preview the trigger
      time or condition and show which permissions a rule needs.
- [ ] Build a trigger, condition and action editor with dry run, history,
      pause and permission review. Start with movie night using existing
      media state, camera import and backup, bedtime and development
      Activities. Prevent loops and duplicate actions. Restore only settings
      the routine still owns. Confirm privileged and destructive steps.
- [ ] Migrate Contacts with rollback and update Bloom search. Add optional
      birthdays, local times, preferred channels, shared dates and files.
      Use a scoped contact match for conversation reminders and recent
      interactions when a participating app supplies them.
- [ ] Offer local file history, source links, original/derivative stacks and
      related files with retention, exclusions, export and clear controls.
- [ ] Add live message status where a provider supports it. Respect
      exclusions and expiry across linked views.

**C. Offline work, storage and remaining device support**

- [ ] Extend jobs to sync, rendering and updates. Add priorities, metered
      limits, a hotspot budget for measured jobs, offline pins, cached
      folders, an outbox and staggered reconnect. Recheck grants on retry.
- [ ] Allow work to wait for power or app exit. Release sleep inhibitors on
      exit. Support overnight completion then sleep, or a cancellable
      shutdown after selected jobs finish and unsaved work is checked.
- [ ] Apps declare essential data, cache, temporary and offline files.
      Reserve space for concurrent jobs. Preview cleanup of packages,
      caches, duplicates, expired media and thumbnails. Respect offline pins.
- [ ] Complete scanning (sane-airscan), MTP phones, delta updates and the
      remaining [recovery v2](#recovery) features before the freeze.

### Exit criteria

- Resume an Activity after removing a display. Every restored window is
  reachable, private content is absent and retry opens no duplicates.
- Disconnect a TV mid-routine after changing volume. The manual choice
  survives. Replay a camera import trigger without duplicating a backup.
- Reconnect a metered job twice. Observe one transfer. Restore Contacts
  after interrupted migration and verify that cleanup respects offline pins.
- Exercise scanning, phone transfer, update rollback and recovery on a
  real boot. Close feature intake and freeze user-facing features.

---

## Beta 4 — "Refinement"

**Feature complete.** The hard feature freeze applies from this point.

- [ ] Triage field feedback and fix crashes, leaks, battery regressions,
      inconsistent controls and motion. Compare startup, idle, launch,
      weather and compositor measurements with the Beta 1 baselines.
- [ ] Audit grants, lock, account changes, public displays, private
      checkpoints and history deletion across the three feature betas.
- [ ] Review every new surface for keyboard, Orca, touch, large text,
      reduced motion, visual alerts, RTL and translation coverage.
- [ ] Update onboarding, user help, recovery instructions, release notes
      and SDK examples against the frozen product.

### Exit criteria

- With Orca and a keyboard, choose a marked date, transfer via Shelf,
  resume an Activity and edit a routine. The picker announces no details.
- Pass the privacy and performance suites on the reference set. Reproduce
  the onboarding and recovery instructions on a clean installation.

---

## Beta 5 — "Breadth"

- [ ] Expand the hardware list from field reports. Test GPU, display,
      peripheral, scanner and phone combinations, languages and real
      workloads beyond the reference set.
- [ ] Run long sessions, suspend cycles, low-storage recovery and upgrades
      from every earlier beta. Triage fleet-wide regressions and verify fixes.

### Exit criteria

- Publish the tested hardware matrix and known issues. Pass clean install,
  upgrade, rollback and recovery across the supported configurations.
- Resolve release blockers, freeze candidate code and record the exact
  build handed to the RC signing and verification process.

---

## RC — "Release engineering"

- No open release blockers.
- A signing ceremony.
- Mirrors or a CDN.
- A support policy saying how long a release gets fixes.
- A website, a press kit and the 1.0 notes.
- **Exit:** the 1.0 definition holds.

## Release names (full releases)

Alphas, betas and the RC keep their numbers. Once the betas are behind us,
every full release also gets a name, taken in this order (set 2026-12-20).
**1.0 is the first full release and takes the first name.** Dates aren't
set: they follow from when each release's exit criteria hold.

| # | Name | # | Name |
|---|---|---|---|
| 1 (1.0) | Holly | 9 | Stella |
| 2 | Hope | 10 | Willow |
| 3 | Ally | 11 | Maisie |
| 4 | Sadie | 12 | Mr. Man |
| 5 | Kitty Kitty | 13 | Honey |
| 6 | Harlow | 14 | Tucker |
| 7 | Ash | 15 | Kash |
| 8 | Bulleit | | |

Fifteen names.

## After 1.0 (not planned here)

- Fast user switching, online accounts and remote desktop.
- Installing alongside Windows with resizing.
- File content indexing.
- Frost of the windows under a title bar (F2).
- Nova as a standalone crate.
- Phone and tablet form factors (webOS's gestures and cards).

---

## Workstream: install, update, recover

### Disk layout

```
GPT
1  ESP       1 GiB   FAT32                     PYXIS-ESP     bootloader, one UKI per slot, recovery
2  system-a  ~2x     read-only image           pyxis-sys-a   (erofs or ext4; dm-verity in alpha 12)
3  system-b  ~2x     read-only image           pyxis-sys-b
4  data      rest    ext4, in LUKS2 if chosen  pyxis-data    /var, /home, /etc's writable layer
```

Size the slots at about twice the measured system image, which is mostly
vela. Today the whole disk image is 6 GB, so measure before fixing the
numbers. A 1 GiB ESP leaves room for two UKIs and the recovery image.

### What has to move off the root

| Writes today to | Moves to |
|---|---|
| `/usr/pyxis/applications` (opkg with `dest root /`, Nova's scan root) | `/var/lib/pyxis/apps`. Nova, `opkg.conf`, the installer and vroom's spec §10 all change together. |
| `/etc/shadow` and `/etc/passwd` (`accounts.rs`, `chpasswd`), `/etc/localtime` (`time.rs`) | A writable `/etc` on data, as an overlay over the image's. After each update, list any files that shadow a newer copy in the image. |
| `/etc/pyxis/allow-unsigned-packages` | Developer mode (alpha 11). The signing keys in `/etc/pyxis/keys` stay in the image. |
| `/var/lib/pyxis/*`, profiles, data, `uids.json` | Already under `/var`, which is on data. |

### Updates

1. The update service fetches signed metadata for its channel (dev, beta or
   stable) from a static HTTPS server, daily and on demand.
2. It downloads the new system image and UKI in the background, and holds
   off on metered networks.
3. It verifies the signature and the hash, writes the inactive slot, then
   reads the slot back to verify it.
4. It sets the new slot to boot next, with three tries, and tells the user:
   "Restart to finish updating".
5. On the next boot, the health check (Echo, Evo and the shell's first paint
   within a time limit) marks the slot good. If the tries run out, the
   bootloader boots the old slot, and Pyxis says what happened.
6. Data migrations run on the first good boot of a new version. They must
   leave data that the previous version can still read.

Apps update separately, from the repository (alpha 11).

### Installer and first-boot setup

The ISO boots a live session from the same system image. The installer
writes slot A from that image, creates the data partition (encrypted if the
user chose a passphrase), installs the bootloader and recovery, and adds an
EFI boot entry. Destructive steps run only in the root-only setup service.
The page never passes a path to it: it picks a disk by the id `ListDisks`
returned, and the service refuses the boot medium.

First-boot setup reuses the installer's pages for the account, the password,
the timezone and, from alpha 9, the network.

### Recovery

Recovery is the small system that boots when the main one won't. Its
internal name could be **Carina** (see [names](#names-register)). Users see
"Pyxis Recovery". It lives on the ESP as its own UKI, under 64 MB, with no
Gecko.

**Ways in:** the boot menu, a key held at power-on, automatically after both
slots fail, and a "Repair" option on the install media.

| Feature | v1 (alpha 7) | v2 (by Beta 3) |
|---|---|---|
| Boot the other slot (roll back) | ✓ | |
| Reset, keeping files / erase everything | ✓ | |
| Check and repair file systems | ✓ | |
| Copy files to a USB drive | ✓ | |
| Reinstall the system from USB media | ✓ | |
| View boot logs | ✓ | |
| Root shell (with the user's password, or in developer mode) | ✓ | |
| Reinstall over the network | | ✓ |
| Unlock with the recovery key, reset a password | | ✓ (with alpha 12) |
| Memory test, hardware checks, export a support bundle | | ✓ |
| Restore from a backup (alpha 10) | | ✓ |

Anything that touches user data asks for the user's password, or the
recovery key once there is one. "Erase everything" works without either, as
it does on a phone, behind a typed confirmation. The UI is Slint (D5), with a
text mirror on serial for the harness.

---

## Workstream: power-on to desktop

### The timeline

| Phase | Today | Target | Drawn by |
|---|---|---|---|
| Firmware | OVMF's logo | The vendor's logo stays up (BGRT) | Firmware |
| Bootloader | GRUB menu, 5 s | Hidden, 0 s. Esc shows a branded menu: Pyxis, Previous version, Recovery, Firmware settings. | systemd-boot or GRUB |
| Kernel | Log at `loglevel=7` on tty0 | Quiet and cursorless, with no mode change from the firmware's | — |
| initramfs to services | BusyBox text | The splash: the Pyxis mark under the vendor logo, plus the passphrase prompt when encrypted | Plymouth |
| Evo takes over | A blank or text screen | Evo's first frame is the splash's last frame (same asset), held until the shell paints | Evo |
| Shell's first paint | Bloom pops in | The reveal (below), with the start-up sound | Evo and Bloom |
| Shutdown and restart | Text | The reveal in reverse, then Plymouth's shutdown screen | Evo, then Plymouth |

### The animation

Built from pieces the identity already has:

- **While the system starts:** under the firmware logo, the four remochi
  spinner shapes morph slowly. These are the window controls' busy morph
  (`evo/src/shell/busy.rs`), so "busy" looks the same at boot and in a
  title bar.
- **When the shell has painted:** the shapes gather into a waterdrop (16 4 16
  16). The drop opens into the Daylight wallpaper, at the sky's palette for
  this moment, through Lumen's Bloom effect: blur pulled to focus, accent
  light fading, corners widening to the screen. Then the status strip and
  the launch bar rise.
- **Shutdown runs it backwards:** windows Recede, the wallpaper gathers into
  the drop, and the drop fades out.

Evo already knows both moments it needs: when the desktop window commits its
first buffer, and when `bloom-overlay` maps. It holds the splash's frame
until both happen, with a timeout so a broken shell can't hold the boot.
`plymouth quit --retain-splash` leaves the last frame on screen for the
handover. In `reduced` motion the reveal is a crossfade; in `off` it cuts.

**Measure first.** Record time to desktop (systemd-analyze, or a bootchart)
on the VM and reference laptop 1, then set the budget. 10 s from bootloader
to desktop on the laptop is a reasonable first target. CI watches it from
beta 1.

---

## Workstream: sonic identity

The following is the original brief. The [Alpha 8 sound inventory](sounds/README.md)
documents the shipping cues and triggers. Flow and Error keep their
original tuning and voicing throughout the day. Window motion is silent by
default, with optional feedback in Settings → Sound.

The visual identity gives sound its material. Title bars are frosted glass,
the corner is a waterdrop, motion is light through a lens, and colour follows
the sun. So the sound is **glass and water**: struck glass and soft mallets,
with a small droplet transient at the front and short tails.

### Rules

1. **Length.** Short: under 1.2 s, except start-up at about 3 s. The attack
   is soft, the sound is tonal, and there are no clicks or buzzes.
2. **Pitch.** One pitch set (pentatonic), so any two sounds that overlap stay
   consonant.
3. **Direction carries meaning.** Rising means arrival or success, falling
   means a problem. Sounds are told apart by shape, never by loudness
   (identity §9).
4. **A three-note motif.** The start-up sound states it in full; the others
   quote part of it.
5. **Daylight voicing.** Start-up and unlock are voiced by the sun's
   elevation, through the same `sun.ts` the wallpaper uses: brighter by day,
   warmer at golden hour, lower and softer at night. That means three to
   five rendered variants, picked at play time. No other desktop does this,
   and it ties sound to the wallpaper.
6. **Timed with motion.** The start-up sound peaks as the reveal blooms. The
   notification sound starts with the toast's rise. Minimize, close and
   window motion stay silent.

### What makes a sound

The file names are freedesktop sound-naming names, so GTK, libcanberra and
Flatpak apps find them too.

| Event | Name | Shape | Tier |
|---|---|---|---|
| Start-up | `system-bootup` | The full motif, with Daylight voicing | 1 |
| Shut down or restart | `system-shutdown` | The motif falling | 1 |
| Unlock / log in | `desktop-login` | Two rising notes, with Daylight voicing | 1 |
| Notification | `message-new-instant` | A single rising drop | 1 |
| Error | `dialog-error` | Two falling notes | 1 |
| Warning | `dialog-warning` | One falling note, softer | 1 |
| Done (an install or download finished) | `complete` | A rising pair | 1 |
| Volume changed | `audio-volume-change` | A tick at the new level | 1 |
| Screenshot | `screen-capture` | A glass shutter | 1 |
| Device plugged / removed | `device-added` / `device-removed` | Rising / falling | 1 |
| Power plugged / low battery | `power-plug` / `battery-low` | Rising / a falling repeat | 1 |
| Alarm, timer | `alarm-clock-elapsed` | The motif, repeated | 2 |
| Question | `dialog-question` | Rising, left open | 2 |
| Network up / lost | `network-connectivity-established` / `-lost` | Rising / falling | 2 |
| Trash emptied | `trash-empty` | A glassy sweep | 2 |

Tier 1 ships in alpha 8, tier 2 by beta 1. The sonic logo (the motif alone)
is also for videos and the site.

### Delivery

- **Source in the repo.** The sounds are rendered from `sounds/src/` (D7) by
  a build step into a freedesktop theme at `/usr/share/sounds/pyxis/`
  (`index.theme`, `stereo/*.oga`).
- **One loudness target** (integrated LUFS plus a true-peak ceiling), checked
  in CI, so no sound is louder than another.
- **The sound service plays the theme.** `org.geckoOS.sound` (renamed in
  alpha 6) resolves names through the theme, falling back to the nearest
  name.
- **Volume and switches.** Event sounds play on PipeWire's event role, with
  their own Alert volume in Settings → Sound. That page also has a start-up
  sound switch and "flash the screen for alerts" (an Evo flash) for deaf and
  hard-of-hearing users. Do Not Disturb silences everything but alarms.
- **Apps** may name their own notification sound in their manifest.

---

## Workstream: one brand

### The rename (alpha 6)

| Today | Becomes | Compatibility |
|---|---|---|
| Crates `geckoOS-evo`, `-echo`, `-shift` and the rest | `pyxis-evo` and so on (the archived cosmic-comp fork's name is free since it moved to `../bk`) | None needed |
| Bus names `org.geckoOS.<svc>` | `<D4 prefix>.<svc>` in Echo, the bridge tables, the SDK, the suites and the contract tests | Echo answers both through beta 1 and logs old-name callers once |
| `window.geckoOS` | `window.pyxis` | An alias through beta 1 |
| `geckoOS-boot` | systemd units (D1) | — |
| `/usr/share/geckoOS/…`, the `geckoOS` socket link in each runtime dir | `/usr/share/pyxis/…`, `pyxis` | A symlink for one release |
| `geckouser` | The account the installer creates (alpha 7). Code asks for the session user. | — |
| Hostname `geckoOS`; os-release `GeckoOS 0.1.0`, `ID=geckoos`; the motd ("Built with Gecko rendering engine and Pyxis") | `pyxis`; `NAME="Pyxis"`, `ID=pyxis`, `ID_LIKE=debian`, the real `VERSION_ID` and URLs | — |
| `GECKOOS-ESP`, `geckoOS-root`, `vmlinuz-geckoOS`, GRUB's "GeckoOS Linux (UEFI/GPT)" | `PYXIS-ESP`, `pyxis-sys-a/b`, `pyxis-data`, "Pyxis" | Replaced by alpha 7's layout anyway |
| vela's "Nightly", `Mozilla Firefox 142.0a1` | "Vela" (the patches are written, the build is due) | The user agent keeps its `Firefox/` token for web compatibility, as every Gecko browser does |
| `gaia`, `palm` and webOS leftovers in code | Removed or renamed | — |
| "Flow" (a design-system name with no code behind it) | Dropped from the docs | — |

### Names register

`docs/identity/names.md` lists every name, whether it's public or internal,
and what it is. **The rule: internal names never appear in UI text.** Users
see what a thing does, such as Settings, Files, Recovery or the store.

- **Public names:** Pyxis, Vela (the browser), the app names, and the
  store's name (to choose).
- **Internal names:** Evo, Echo, Nova, Bloom, Shift, Vroom, Rockhopper,
  Puppis, Synergy, Lumen, Daylight, Duyo and remochi.
- **A suggestion for recovery's internal name:** Pyxis, Vela and Puppis are
  all parts of the old constellation Argo Navis, and the one left is
  **Carina**, the keel: what the ship rests on.

### Assets and guidelines (alpha 8)

- The logo, as a symbol and a wordmark, with clear space and minimum sizes.
- The boot logo, as a vector plus raster sizes for the splash, and BMP for
  the bootloader.
- Still wallpapers for places with no WebGL.
- Installer and recovery art.
- The ISO's volume label and icon.
- A favicon and a social card.
- Docs and slide templates.
- The rules for all of these go into `docs/identity/pyxis-identity.md`,
  alongside the existing voice section, which every string is checked
  against in alpha 8.

### Keeping it consistent

- **The brand lint in CI (alpha 6):** old names outside the allow-list fail
  the build.
- **The string lint (alpha 8):** UI text lives in catalogues, never literal.
- **The identity contract tests:** `identityContract.test.ts` and its
  siblings keep the corner, spinner, accent and type values the same across
  Evo, the SDK and Bloom. Add sound names and brand assets to them as they
  land.

---

## Ubuntu parity checklist

✅ have it · 🟡 partial or not real · ❌ missing

| Area | Feature | Today | Lands |
|---|---|---|---|
| Install | USB installer, erase disk | ❌ | A7 |
| Install | Install into free space or onto a second disk | ❌ | A9 |
| Install | Disk encryption with a passphrase | ❌ | A7 |
| Install | Disk encryption with TPM2 and a recovery key | ❌ | A12 |
| Install | First-boot setup (account, password) | ❌ `geckouser`, no password | A7 |
| Update | Atomic OS updates with rollback | ❌ | A7 |
| Update | App updates | ❌ local .ipk only | A11 |
| Update | Firmware updates (fwupd) | ❌ | A9 |
| Recovery | Recovery environment | ❌ the GRUB entry is broken | A7 |
| Boot | Splash, quiet boot | ❌ | A8 |
| Boot | Secure Boot, verified root | ❌ | A12 |
| Desktop | Shell, launcher, search, notifications, quick settings, lock screen | ✅ | — |
| Desktop | Login screen, several accounts | ❌ | A12 |
| Desktop | Workspaces | ❌ "not implemented" | A10 |
| Desktop | Edge snapping | ❌ | A10 |
| Desktop | Multiple monitors | 🟡 Evo has outputs; the overlay covers one | A9 |
| Desktop | Fractional scaling | 🟡 | A9 |
| Desktop | Night light | ❌ | A9 |
| Desktop | Screenshot and recording tool | 🟡 screencopy for trusted clients only | A10 |
| Network | Wired | ✅ udhcpc | (NetworkManager in A9) |
| Network | Wi-Fi | 🟡 UI and `nmcli` calls; no NetworkManager in the image | A9 |
| Network | VPN, captive portals | ❌ | A9 |
| Network | Firewall | 🟡 built, not checked on a device | A6 |
| Hardware | Bluetooth | ❌ | A9 |
| Hardware | Suspend, lid, battery, brightness | 🟡 `power.sleep` only | A9 |
| Hardware | Printing / scanning | ❌ | A9 / B3 |
| Hardware | Removable media | ❌ | A9 |
| Hardware | Webcam and microphone, with indicators | ❌ | A9 |
| Hardware | Keyboard layouts, touchpad settings | ❌ | A9 |
| Sound | Output volume and device | ✅ | — |
| Sound | Input, per-app volume, Bluetooth audio | ❌ | A9 |
| Sound | A designed sound set | ❌ placeholders | A8 |
| Apps | Browser | 🟡 Vela, on an unsupported engine snapshot | A6 |
| Apps | Files, Terminal, Settings, Notes, Contacts, Tasks, Installer | ✅ | — |
| Apps | Text editor, photos, PDF, media player, calculator, calendar, clock, system monitor, help | ❌ | A10 |
| Apps | Mail, office suite | ❌ | A11 |
| Apps | Store | 🟡 local installer | A11 |
| Apps | Existing Linux apps (Flatpak) | ❌ XWayland only | A11 |
| Apps | Open/save dialogs for confined apps, default apps | ❌ | A10 |
| Apps | Backups | ❌ | A10 |
| Security | Per-app capabilities, deny by default, signed packages | ✅ | — |
| Security | Runtime prompts (camera, microphone, location, screen) | ❌ | A12 |
| Security | Native app confinement | 🟡 separate uids only | A12 |
| Security | Engine security updates | ❌ | A6, policy A12 |
| A11y | Reduced motion, text size, pointer size | ✅ | — |
| A11y | Screen reader, magnifier, high contrast, keyboard only, on-screen keyboard | ❌ | A13 |
| Languages | Translations, RTL, input methods, CJK fonts | ❌ en_US only | A13 |
| System | Service supervision | 🟡 a boot script; the shell doesn't respawn | A6 |
| System | Logs and problem reports | 🟡 files in `/var/log`, `evo-crash.log` | B1 |
| System | Help and user docs | 🟡 the feature guide | B1 |

---

## Before any image leaves this machine

These block **any** public image, whichever release it is:

1. **Only Pyxis sounds in the image.** Verify the rendered theme and its
   provenance. Both image builders ignore the old `system-sounds/` folder.
2. **Licences:** LICENSE files, licence fields and third-party notices,
   covering Gecko (MPL), the Debian packages, the fonts (check the Mochi
   fonts' licence), remochi and Duyo.
3. **`PYXIS_DEV_IMAGE=0`:** no passwordless root shells on tty1 or ttyS0, and
   no unsigned-packages marker.
4. **os-release URLs** (`github.com/gecko-os/geckoos` today) that point at the
   project's real home.
5. **No "Firefox" or "Nightly" branding** beyond the user agent's token
   (Mozilla's trademark policy).
6. **An account with a password**, which needs first-boot setup.
7. **vela on a supported engine branch.**

## How we ship

These carry over from `ALPHA_ROADMAP.md`, and still hold:

- **Plan first.** Each alpha starts with a plan doc split into lanes.
- **Done means seen.** A fix that hasn't been seen working on a real boot
  isn't done, and every exit criterion names the observation that proves
  it.
- **Keep the status board current.** When something is fixed, its doc entry
  goes in the same commit.

The release checklist gains the brand lint, the licence check, and the list
above for any image that's published.
