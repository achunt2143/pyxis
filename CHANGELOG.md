# Changelog

All notable changes to the Pyxis (codename GeckoOS) system repo: the Evo
compositor, the Echo bus and its in-process services (including Nova), the vela
Gecko patch series, the Vroom SDK, and the image, kernel and on-device test
tooling. Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

The shell, SDK and apps live in the sibling repo; see
[`../pyxis-experience/CHANGELOG.md`](../pyxis-experience/CHANGELOG.md).
Design rationale for most entries below is in `CLAUDE.md` and `docs/internal/`.

## [Unreleased]

## [0.8.0-alpha8] - 2026-12-29

Alpha 8 ("First impressions"). Release notes: `docs/releases/pyxis-alpha8.md`.

### Added (Alpha 8)

- **Now playing** (`org.pyxis.media`, `echo/src/services/media.rs`): an app says
  what it is playing (`media`, under its own id only); reading the active player
  and asking it to play, pause, skip or seek is the privileged `media.control`,
  and a command reaches only the player it names. Bloom shows it in quick settings
  and on the lock screen. Suite `alpha8-media`.
- **Media and volume keys** (`evo/src/shell/media_keys.rs`), over any app and
  while locked. `org.pyxis.audio` gains `stepVolume`, `toggleMute` and
  `toggleInputMute`, for the system only.
- An app with the `media` permission gets protected playback (DRM) in its
  profile; every other app still goes without.
- Jukie, the music app, goes into a private dev image from `target/jukie/image/`.
- **Boot**: a Plymouth theme that keeps the maker's logo with our shapes beneath,
  the boot animation in Evo in time with Flow, the same in reverse at shutdown,
  a hidden boot menu (hold Space) and a start-up budget (`alpha8-boot-time`).
- **Sound**: the Pyxis sound theme, loudness limits in CI, and window sounds
  played by Evo (`evo.GetWindowSoundState`).
- **Brand** (`brand/`): logo, icons, share card, still wallpapers, page template.
- vela: `window.pyxisStart`, the open tabs, bookmarks and history, for the start
  page alone (`browser/actors/PyxisStart*.sys.mjs`).
- Vela's window in Remochi's style: `browser/themes/shared/pyxis-window.css` (one `@import` in browser.css) and `browser/modules/PyxisWindow.sys.mjs` (one search box on the start page, early typing kept, DuckDuckGo first). Window and start page follow `pyxis.theme`, and the page's sky is the desktop's wallpaper (`browser/modules/PyxisLook.sys.mjs`, `PyxisSun.sys.mjs`). Suite `alpha8-vela-window`.
- Suites `alpha8-boot`, `alpha8-boot-time`, `alpha8-start-page`, `alpha8-titles`,
  `alpha8-visual-alert`, `alpha8-window-sounds`.

- **Real PCs**: the kernel gains what a laptop needs and a VM never asked for
  (MSI, x2APIC, IOMMU and interrupt remapping, Intel and AMD pin control, I2C
  touchpads and touchscreens, USB-C, laptop vendors' drivers, Wi-Fi, Bluetooth).
  Wi-Fi works, through NetworkManager.
- The install stick keeps the logs of what was run from it
  (`pyxis-logs/` on its second partition, `system/libexec/live-logs`), and its
  menu has "Try or install Pyxis (basic graphics)".

- **Changes are announced** (`echo/src/services/watch.rs`): `network.StatusChanged`,
  `power.BatteryChanged`, `time.ClockChanged`, and sound changed by another program.
  `IPCBus::queue_signal` keeps their order. Suite `alpha8-live-status`.
- **The power button** is Evo's (`evo/src/shell/power_key.rs`): short locks, darkens and
  sleeps, held opens the power options. `evo.GetScreenState`, `/usr/lib/pyxis/no-sleep`.
- **Updates announce themselves**: a daily check, one notification per version, and the
  version's notes and size in Settings. `scripts/pyxis-update-publish.py` writes them.
- **Resizing** shows its pointer, and works with a finger (28 px) and a pen
  (`alpha8-resize`, `alpha8-pen`).
- **ARM64** (`scripts/build-arm64.sh`, `make image-arm64-dev`) and the **Samsung Galaxy
  Book2** tablet (SM-W737V): its own start-up files, two system slots under GRUB,
  installing from the stick, updates from Settings (`mkosi/w737`, `scripts/build-w737.sh`,
  `scripts/w737-ota.sh`; `docs/internal/pyxis-galaxy-book2-plan.md`).
- **Kernel patches for that tablet** (`scripts/kernel-patches`): new drivers for its
  battery charger (ISL9238) and the power side of its USB-C ports (S2MM005), and
  fixes for its touch, screen, brightness, sound and volume buttons. None is sent
  to Linux yet.
- `scripts/usb-install.sh`: an installed Pyxis on a stick, and updates to it that keep
  its accounts and files.
- Suites `alpha8-app-keys`, `alpha8-app-storage`, `perf-services`, `perf-desktop`, and a
  long run (`scripts/serial-tests/soak`).

### Security (Alpha 8)

- **F12, Ctrl+Shift+I and Ctrl+Shift+J opened the developer tools on the lock screen**, with
  no password, and in every app. Ctrl+F4 there closed the desktop's window and left the
  screen black. `browser/modules/PyxisApp.sys.mjs` takes the browser's keys, menus and
  password offers out of every app window. Alpha 7 has the same code, so expect the
  same there.
- The built-in account, which has no password, could unlock a real user's desktop.
- Two accounts' sessions no longer start side by side (it also silenced the sound).

### Changed (Alpha 8)

- An update that changed only vela's scripts left apps on the compiled copies in
  their profiles. The image now names its scripts (`scripts/vela-id.sh`), and Nova
  clears the old copies when the name changes.
- The start-up sound begins with its picture: Evo measures how long the sound chip
  took, and asks that much earlier the next time (`evo/src/shell/sound_lead.rs`).
- Echo's, Evo's and Vela's logs of the start before are kept as
  `/var/log/<name>.last.log`; each start used to empty them.
- A slow call no longer holds up its connection's signals and other calls.
- Echo and Evo write their logs from a thread of their own, and handlers that flush to
  disk run beside the bus. New apps start from a ready-made profile.
- Evo blurs the title bars' glass away from the drawing thread.
- The image's own apps open on a read-only system (they didn't on a release image).
- `deviceInfo.getStorageInfo` answers for the storage files are on, not the 3 GB
  system copy.
- The Setup app's Restart button works: Echo refused the call the bridge let through.
- `scripts/regen-gecko-patches.sh` no longer copies an older checkout file over a newer
  one in the patch series.
- Apps can use `localStorage` and IndexedDB: Gecko refused both on `pyxis://`.
- Wi-Fi: a scan asked for while another runs is asked again, a join that fails
  says why and is forgotten, and the password is on no command line.
- Echo's log no longer holds the Wi-Fi password, or the installer's.
- Software drawing no longer shows half-drawn frames.
- Evo draws in software when the graphics chip has no driver; it used to stop,
  with the splash left on the screen for good.
- Recovery loads no laptop graphics drivers: it draws on the firmware's picture.
- Recovery: the night wallpaper, Lato, the logo's shapes.
- vela: a new profile's bookmarks are Pyxis's five, not Mozilla's.
- vela: Firefox Labs is off, so no window fetches Mozilla's experiments.
- Evo registers with Echo without waiting for it; Nova saves app uids once per
  scan; the shell's Gecko profile is in memory.
- A link opened while Vela runs opens in a tab; it used to show "Close Vela".
- systemd no longer pauses while disks are mounted: 2.6 s off every start.

### Fixed (Alpha 8)

- Settings said "Up to date" after a restart about an update it had already
  announced. Echo keeps what the last check found until that version runs.
- An app's card in the overview could stay blank: its picture was taken while it
  loaded, and Evo missed that it had painted since (vela paints into a
  subsurface). Every surface of the window counts now.

## [0.7.0-alpha7] - 2026-12-13

Alpha 7 ("Install, update, recover") makes Pyxis installable: a hybrid UEFI
install medium with a live session, A/B read-only system images updated by
`systemd-sysupdate` with health-checked rollback, LUKS2 data encryption, and
Pyxis Recovery. Release notes: `docs/releases/pyxis-alpha7.md`.

### Added (Alpha 7)

- **Image (`mkosi/`)**: A/B layout (ESP, two root slots `pyxis_<ver>`, `pyxis-data`),
  read-only root, `/etc` overlay and `/var` on the data partition, one UKI per
  slot, systemd-boot boot counting, `pyxis-health-check.service` (Echo, Evo and
  the shell's first paint within 120 s), and a restart on a counted boot that
  lands in emergency.
- **Updates**: `org.pyxis.update` (`echo/src/services/update.rs`) over
  `systemd-sysupdate`, capability `system:update` held for the root-access
  dialog, `UpdateAvailable`/`UpdateProgress`/`UpdateReady`/`UpdateRolledBack`,
  data migrations (`echo-daemon --migrate`, `pyxis-migrate.service`), the channel
  publisher `scripts/pyxis-update-publish.py` and `pyxis-update-keygen.sh`.
- **Install medium**: `make iso` / `scripts/build-iso.sh` (GPT hybrid, ISO9660 +
  ESP, "Try or install Pyxis" and "Pyxis Recovery"), live root from
  `/live/root.img` on CD or USB.
- **Setup service**: `org.pyxis.setup` (`echo/src/services/setup.rs`):
  `getMode`, `listDisks`, `listKeyboards`, `listLanguages`, `install`,
  `createAccount`, `SetupProgress`/`SetupFinished`, capability `system:setup`.
- **Encryption**: `data-luks` (LUKS2, aes-xts, argon2id, 512 MiB PBKDF cap), unlock
  in the initrd on the console and serial lines, cryptsetup in the image,
  initrd and recovery image.
- **Pyxis Recovery** (`carina/`, `mkosi/recovery/`): Slint on `linuxkms` with a
  numbered serial mirror; start another version, reset keeping files, file
  check, copy to USB, reinstall from USB, logs, command line, erase everything.
- **Harness**: `--cdrom`, `--usb`, `--disk blank:SIZE`, `--nvram`,
  `--update-server`, `--boot-answer`, `--boot-watch`; suites `alpha7-install`
  (service-driven and by clicks, plain and LUKS), `alpha7-update`,
  `alpha7-recovery`, `alpha7-luks`, `alpha7-live`, `alpha7-harness`,
  `alpha7-no-password-install`.

### Fixed (Alpha 7)

- A root action requested while the session user has no password is refused
  with `no-password` before any prompt; `privilege` announces a request a
  missing password removed and re-sends its state on a `Dismiss` that finds
  nothing, so a stale dialog closes.
- The installed system's account, `/etc` upper, home and session user go at the
  data partition's root (they were nested under `var/`); the keyboard layout
  goes in `/etc/default/keyboard`; the health check reads the session user's
  runtime dir.
- systemd 257 on trixie: `gpg` (not `gpgv`) for systemd-pull, xz root images,
  `--json=short` shapes, one-shot entry ids without the boot counter.
- `system`-scope file reads work across the A/B root's mounts (checked by mount
  id instead of `RESOLVE_NO_XDEV`).

### Changed (Alpha 7: writable state)

- ipk apps install to `/var/lib/pyxis/apps` (opkg `dest pyxis`; package paths are
  `<id>/...`), not `/usr/pyxis/applications`. Nova tells opkg and user apps
  apart per directory; AppHost ignores an ipk's own `manifest.json`; the
  installer refuses payloads outside `<package>/`. vroom stages the new layout,
  drops `system-bin`, and keeps native binaries and service units in the app
  root. Packages built for Alpha 6 must be rebuilt.
- The session user is resolved (`/var/lib/pyxis/session-user`, else
  `geckouser`) instead of being uid 1000: `Tier::Shell`, Nova, the terminal,
  sound, the filesystem `user` scope and accounts follow it. New
  `/usr/libexec/pyxis/session-user` helper and `pyxis-session-user` systemd
  generator for a non-default user.

## [0.1.0-alpha.6] - 2026-11-28

Alpha 6 ("One name, firm ground") moves Pyxis onto systemd as PID 1 on a
rootlessly built Debian 13 "trixie" image, completes the `org.pyxis` rename
with Beta 1 compatibility shims, establishes Apache-2.0 / MPL-2.0 licensing,
and rebases Vela onto Firefox ESR 153 (`153.8.0esr`).

### Licensing & Identity

#### Added
- `LICENSE` (`Apache-2.0`), `NOTICE`, and `THIRD_PARTY_NOTICES.md` across both repos; `gecko/patches/` retains `MPL-2.0` for Mozilla-derived code.
- `docs/identity/names.md` names register and blocking `scripts/brand-lint.sh` + CI/nightly workflows under `.github/workflows/`.
- Built-in app IDs migrated to `org.pyxis.<app>` and `"File Manager"` renamed to `"Files"`, with compatibility mapping in Nova (`alpha6-rename-compat`).

#### Changed
- Renamed crates (`pyxis-*`), bus services (`org.pyxis.*`), bridge global (`window.pyxis`), paths (`/usr/share/pyxis`, `$XDG_RUNTIME_DIR/pyxis/echo.sock`), `os-release`, hostname (`pyxis`), and `PYXIS-ESP`; Echo keeps `org.geckoOS.*` rewriting and logged `window.geckoOS` alias through Beta 1.

### Systemd, Shift & Rootless Image (`mkosi`)

#### Added
- `system/systemd/` and `system/tmpfiles.d/` replacing `geckoOS-boot` with systemd units (`pyxis-echo`, `pyxis-evo`, `pyxis-shell`, `pyxis-shift`, `pyxis-session.target`), PipeWire/WirePlumber user units, `logind` seat ownership on `tty1`, and delegated `pyxis.slice` / `pyxis-echo.service` cgroups (`KillMode=process`).
- Rootless Debian 13 "trixie" image build (`mkosi/`) and kernel `7.0.1-pyxis` (`CONFIG_DM_VERITY`, `OVERLAY_FS`, `SQUASHFS`); release builds omit `system-sounds/` unless `PYXIS_INCLUDE_SOUNDS=1` is set (`mkosi/mkosi.profiles/dev/`).
- `alpha6-hardening`, `alpha6-supervision`, and `alpha6-rename-compat` serial test suites.

#### Changed
- `shift/` wired as the policy/resource layer over systemd transient units (`org.pyxis.Shift`); deleted legacy `appmanager.rs`, GRUB recovery/debug entries, and stale roadmap flags.
- `echo/src/services/power.rs` uses `systemctl poweroff`/`reboot`; `echo/src/services/nova.rs` suppresses `--enable-release` telemetry infobar prompts in app profiles (`system/share/shell-user.js` for the shell).

#### Fixed
- `echo/src/services/accounts.rs` (`hash_is_set`) treats `systemd-sysusers`'s `"!*"` shadow field as unset so first-time password creation succeeds (`alpha5-lock`, `alpha5-root-dialog`).
- Echo prunes `ServiceRegistry` entries when registering client connections disconnect.
- `evo/src/shell/identity.rs` (`title_label`) ignores transient `about:blank` / `about:blank -` titles in window chrome and Card Overview.
- Updated `.github/workflows/ci.yml`, `scripts/git-hooks/pre-commit`, `scripts/rebuild-and-verify.sh`, and legacy `alpha4`/`kiosk-relaunch` suites for `target/gecko-src/esr153`, rootless `mkosi`, and `org.pyxis.*` IDs; extended `alpha6-supervision` with live `kill -9 evo` recovery.

### Vela (Firefox ESR 153)

#### Added
- Rootless Debian 13 `trixie` target sysroot build recipe (`gecko/BUILD_RUNBOOK.md`) and `gecko/mozconfig-vela-esr` building `Pyxis Vela 153.8.0esr` with zero `GLIBC_2.42+` symbol dependencies.

#### Changed
- Rebased all `gecko/patches/pyxis/` patches onto `153.8.0esr` (`baseline-esr153`), removed `BRIDGE-OLD-VELA` / `IDENTITY-STAND-IN` stand-ins across suites, and exempted `VK_F11` fullscreen keys from the `--pyxis-app` `#mainKeyset` disable loop in `browser-init.js`.

### Echo

#### Added
- `org.pyxis.terminal` `TerminalStatus` signal `{terminalId, cwd, job}`: `cwd` from `/proc/<shell>/cwd`, `job` is `{pid, command}` while the pty's foreground process group is not the shell's own (`command` is `/proc/<pgid>/cmdline` joined with spaces, at most 200 characters), else `null`. Sent once after `Open`, then only when `cwd` or `job` changes, checked after each read batch and on a 1 s tick from one thread shared by all sessions. Gated by the `terminal` capability in `signal_policy.rs` and the Gecko bridge's signal table.
- `Open` takes an optional `cwd`: the shell starts there if it is an absolute path to a directory the session user can enter (the `chdir` runs in the child after the privilege drop), else in the user's home as before.

#### Changed
- `TerminalClosed` is now `{terminalId, exitCode}`, sent after the shell is reaped. `exitCode` is the shell's exit code, `128 + signal` if a signal killed it, `null` if the status can't be read.

## [0.1.0-alpha.5] - 2026-11-16

Alpha 5 turns the simulated-to-real shell into a trust-separated desktop: apps
are untrusted Wayland and bus clients, the compositor has its own motion and
visual language, and the shell gains an overlay, a lock screen and live
settings.

### Evo

#### Added
- Wayland trust classes (`evo/src/trust.rs`): clients are Trusted (Evo's own socket) or App (via `wp_security_context_v1`, and XWayland), decided by how they connected, never by what they claim.
- Globals hidden from apps (`trust::trusted_only`): wlr-screencopy, data-control, virtual-keyboard, input-method, security-context, wlr-layer-shell.
- Shell overlay (`evo/src/shell/overlay.rs`): the trusted `bloom-overlay` window is stacked above apps, undecorated, unbound and left out of `ListWindows`.
- Overlay IPC: `evo.SetOverlayRegion` (input region), `evo.SetOverlayFocus`, `evo.GetOverlayState`, and the `OverlayFocusChanged` signal.
- Work area (`evo/src/shell/work_area.rs`, `evo.SetWorkArea`): maximize, placement, move/resize clamps and a shrink-to-fit of floating windows respect the shell's insets; reset when the overlay dies.
- Global shortcuts in Evo (`input_handler.rs`): Super (launcher), Super+Tab (overview), Super+Space (search), Super+D (show desktop), Super+Q (close focused app), emitted as `ShortcutTriggered`.
- Alt+Tab switcher (`evo/src/shell/switcher.rs`): Evo-owned MRU state machine, `SwitcherChanged` signal, `evo.GetSwitcherState`.
- Window thumbnails (`evo/src/shell/thumbnails.rs`): `evo.GetWindowThumbnails` renders windows offscreen, caches per commit counter, and the broker encodes JPEG q80.
- Real wlr-screencopy (`evo/src/enhancements/screencopy.rs`); it was an uncompiled stub before.
- Animation foundation (`evo/src/anim/`): render-time transforms with RAII counters, ghosts, snapshots, modes (`EVO_ANIMATIONS=full|reduced|off`, `EVO_ANIMATION_SCALE`), `SetAnimationSettings` and `GetAnimationState`.
- Lumen motion language: shared snapshot program (`anim/lumen.rs`), Bloom open (`anim/bloom.rs`), Droplet minimize and Rise restore (`anim/droplet.rs`, `anim/warp.rs`), Evaporate close (`anim/evaporate.rs`), Recede/Emerge for show desktop (`anim/recede.rs`), settle glint (`anim/glint.rs`).
- Minimize, restore and show desktop animations with retargeting; `evo.SetMinimizeTargets` (dock icon rects and accents) and the `MinimizeLanded` signal.
- Geometry transitions (`anim/geometry.rs`, `shell/geometry_anim.rs`): maximize, unmaximize, fullscreen, work-area refits animate on a spring from a snapshot.
- Depth (`anim/depth.rs`, `anim/shader.rs`): drop shadows, rounded bottom corners on client content, focus crossfade and grab lift; `GlesAccess` trait, `evo.SetDepth` / `GetDepthState`.
- Visual identity (`shell/identity.rs`, `shell/ssd.rs`): waterdrop frame (corners 16 4 16 16), window controls drawn as the remochi spinner shapes, `evo.SetAppIdentity` (app name, accent, icon in the title bar), `title_label` in `ListWindows`.
- Busy detection (`shell/busy.rs`): `xdg_wm_base.ping` on focus, click and every 5 s; busy windows show the spinner morph; `ListWindows` gains `busy`.
- Frosted title bar (`shell/frost.rs`, `FrostElement`): blurred, veiled wallpaper crop behind each bar, F0 flat fallback, `evo.SetFrost` / `GetFrostState`, `EVO_FROST`.
- Session lock (`shell/lock.rs`, `anim/veil.rs`, `anim/clear.rs`): fail-closed drawing and input, Veil and Clear transitions, Super+L, idle lock (`SetIdleLock`), `evo.Lock`, `GetLockState`; unlock only on a signal with a verified HMAC.
- `MaximizeWindow` / `UnmaximizeWindow` IPC, window resize band (`WindowElement::ssd_resize_band`), `echo-cli watch`.

#### Changed
- Server-side decoration is Evo's for all app windows; the decision is recorded and negotiated over `org_kde_kwin_server_decoration`, because GTK3 never binds xdg-decoration. Bloom is exempt.
- Window place, layout and focus each have one path (`shell/placement.rs`: `place_window`, `set_window_layout`, `focus_window`); nothing maps a managed window into the Space directly.
- Minimize sets `xdg_toplevel` `Suspended` as the background hint instead of SIGSTOP (Nova no longer suspends on minimize).
- `GetRenderingStatus` returns real fps and memory.
- Windows bind to Echo sessions by app id (`BindSurface`); the `is_shell`/`is_overlay` roles require a trusted client.

#### Fixed
- `toplevel_destroyed` was unimplemented, so closed windows were never removed.
- `CloseWindow` was a stub that never told the client; error replies said "Unknown error" and lost the cause.
- Resize (#11) never started because vela never sends `xdg_toplevel.resize`; the 8 px band outside the frame now starts the grab, and grabs work in frame size (they grew SSD windows by 32 px).
- Windows closed while restoring left their restore animation active forever.
- The Echo broker took the next frame as a request's reply and never re-registered `org.geckoOS.evo` after a reconnect; it now matches by `reply_to` and re-registers.
- A large frame split by a signal dropped half of itself and put the stream out of step (non-cancel-safe `select!` read); frames are now read in a task of their own.
- Frost updates hung the compositor thread when `with_renderer_surface_state` was called inside a surface-tree walk.
- After unlock, the front app now gets the keyboard back (the overlay-keyboard gate left no window focused).

#### Removed
- `CreateWindow`, which spawned programs as root.
- Super+Q and Ctrl+Alt+Backspace quitting the compositor, and Super+Enter running `weston-terminal` as root; debug toggles remain only under the `debug` feature.
- The genie minimize funnel (retired for Lumen; `anim/genie.rs` is now a shim).

### Echo

#### Added
- Notifications, sound and audio as real services (`org.geckoOS.notification`, `org.geckoOS.sound`, `org.geckoOS.audio` via PipeWire `wpctl`); system sounds in `system-sounds/`.
- Time service (`echo/src/services/time.rs`, jiff): `getClock`, `listTimezones`, `setTimezone`, `getLocation`, `TimezoneChanged`.
- Settings: schema validation for every `pyxis.*` key (`settings/schema.rs`), `SettingChanged {key, value, previous, exists}` signal, atomic writes under one lock; new keys `pyxis.wallpaper.motion`, `pyxis.wallpaper.pinnedTime`, `pyxis.location`, `pyxis.clock24h`, `pyxis.launchBar.position`, `pyxis.lock.after`, `pyxis.lock.onSleep`, `pyxis.lock.notifications`; `pyxis.theme` gains `auto`.
- Session and accounts services (`services/session.rs`, `services/accounts.rs`): `lock`/`unlock`/`getState`, `list`/`setPassword`/`setProfile`; passwords checked with libxcrypt `crypt_r`, rate limited, and `power.sleep` locks first.
- `LockChanged {locked, seq, mac}`: HMAC-SHA256 with a key in `/run/pyxis/session.key` (root 0600), so Evo can tell Echo's word from an `echo-cli emit` forgery.
- `pyxis-appctl` (`echo/src/bin/appctl.rs`) and the Installer service (`services/installer.rs`), see Nova.
- `pyxis-wlctx` launch helper (`echo/src/bin/wlctx.rs`) and `pyxis-wlprobe` test client (`echo/src/bin/wlprobe.rs`).

#### Changed
- Filesystem service confined (`filesystem/scope.rs`): every path resolves with `openat2(RESOLVE_BENEATH | NO_XDEV | NO_MAGICLINKS)` on a thread that dropped to the scope's user; scopes `app:<id>`, `user`, `system` (read-only), and another app's data via `filesystem:apps`.
- `deviceInfo.getStorageInfo` answers for `/` whatever path it is given.
- `echo-cli` skips signals and unrelated frames while waiting for its reply.
- `org.geckoOS.system.listServices` replaces the empty-by-design `Echo.ListServices` as the way to see what is on the bus; `echo-cli services`/`status` repointed.
- Per-connection frame reads moved to a task of their own (see Evo fix above).

#### Fixed
- AppHost's SIGCHLD reaper called `waitpid(-1)` and stole exit statuses from `wpctl`, `opkg` and `pw-play` (ECHILD); it now waits only on pids it launched.
- Two concurrent settings writes could lose one, and a crash mid-write could empty the file.

### Nova

#### Added
- Nova is the `.ipk` app registry (scans `/usr/pyxis/applications/*/appinfo.json`, writes derived manifests to `/var/lib/pyxis/nova/native/`) and refuses `Uninstall` for opkg-owned apps.
- Every launch goes through `pyxis-wlctx` as root, which creates the app's own Wayland socket carrying the app id, drops to the app user and sets `PR_SET_NO_NEW_PRIVS`; it fails closed.
- Per-app uids (wave 2, `nova.rs` `app_uid`, `/var/lib/pyxis/uids.json`, allocated from 10000, never reused), private gid, private `/tmp`, `/run/user/<uid>`; `pyxisapp` (1001) is the fallback (`PYXIS_PER_APP_UID=0`).
- `network` capability split into `network:read` and privileged `network:manage`.
- `PRIVILEGED_APP_IDS` can be held only by image (System-tier) apps; an `.ipk` named `terminal` gets nothing.
- Vela start page: Nova writes `pyxis.newtab.url` and the homepage into the browser app's profile only.

#### Changed
- App data dirs and Gecko profiles are owned by the app user (`chown_tree` takes over a prior image's dirs without following links); the shell's stay geckouser's.
- `user.js` is written by unlink-and-`create_new` so a planted symlink is not followed by root.
- Apps use `PULSE_SERVER=unix:/run/pyxis/pulse/native` (a second PipeWire Pulse address), not the 0700 default.

#### Fixed
- An app closed four times during start-up could never be launched again (Gecko counted each as a crash and went into safe mode); `user.js` and the shell profile now set `toolkit.startup.max_resumed_crashes` to -1.

### Security

- Bridge is deny-by-default (`PyxisBridgeParent` `BRIDGE_CAPABILITIES`): an unlisted service/method pair is refused; before, any app could call `terminal`, `process.spawn` as root, and drive evo, nova, installer and settings.
- Bridge signals are gated per capability (`BRIDGE_SIGNALS`); apps no longer hear other apps' notifications or the root shell's output.
- Apps run as a separate uid from the shell; `wayland-0` is `geckouser 0600` and hidden in the app's mount namespace, so an app cannot `ptrace` the shell or read its profile.
- Bus permission tiers (wave 1, `echo/src/security.rs`, `signal_policy.rs`): Root, Shell, User and App tiers from `SO_PEERCRED`; `org.geckoOS.process.*`, `Echo.EmitSignal` and unscoped filesystem calls are Root-only; only Root may emit or register `org.geckoOS.*`; per-connection signal filtering.
- Passwords (wave 1): no-password accounts refuse privileged access (`no-password`), auth rate limit persists in `/run/pyxis/auth-limits.json`, `privilege.Authenticate` requires a `requestId`, and `Message`'s `Debug` redacts `session.unlock` and `accounts.setPassword`.
- Terminal runs the user's shell as the session user with a cleared environment; `process.kill` takes only known signals or 1-64.
- Signed packages (wave 2, `echo/src/services/package_sig.rs`): detached `<pkg>.sig` verified against `/etc/pyxis/keys/<id>.pub`; unsigned allowed only with the dev-image marker; install from a root-owned private copy; Nova refuses non-regular tar members; sources limited to `/var/lib/pyxis/incoming`, `/media`, `/home`.
- Root-access dialog (wave 3, `echo/src/actions.rs`, `services/privilege.rs`): `package.install`/`remove`, `network.manage`, `accounts.manage` and system filesystem writes ask for the user's password through the shell; grants are per (app, action) and cleared on lock; held calls survive on the connection.
- Firewall: nftables default-drop inbound, applied by rcS.

### vela patches (`gecko/patches/pyxis/`)

#### Added
- `PyxisBridgeParent.sys.mjs`: capability table, signal table, filesystem scopes, shell-overlay and lock bridge entries (`SetWorkArea`, `SetOverlayFocus`, `GetOverlayState`, `GetWindowThumbnails`, `SetMinimizeTargets`, `SetAppIdentity`, `session.*`, `accounts.*`, `time.*`), 150 s timeout for held calls (`HELD_CALL_TIMEOUT_MS`).
- Shell overlay window (`--pyxis-overlay`): app id `bloom-overlay`, chrome that paints nothing, ARGB visual (`BrowserContentHandler`, `browser-init.js`).
- Vela branding (`browser/branding/unofficial`, `browser/locales`, `moz.configure`: `MOZ_APP_VENDOR=Pyxis`, `MOZ_APP_BASENAME=Vela`).
- `AboutNewTab.sys.mjs`: vela's new tab is the `pyxis.newtab.url` pref when set.

#### Changed
- App windows disable every `<key>` in `mainKeyset` so Ctrl+N/T/W/L/F/Q reach the app's page; before, Ctrl+N in Notes opened a full Firefox window inside the app. `editMenuKeys` and the external browser window are unchanged.
- `PYXIS-DIAG chrome-late:` is a permanent settled-chrome probe.

#### Fixed
- App windows lost kiosk chrome about 2 s after load because `SessionStore.restoreWindowFeatures()` rewrote chrome flags (guard added to `SessionStore.sys.mjs`).
- Lock screen: `setCompositorVisible` no longer throttles Bloom (`bloom`, `bloom-overlay` and `system` exempt), so the overlay is not blank after a session lock.

### Vroom

#### Added
- `pyxis keygen <id>` and `pyxis sign <ipk> --key <pem> [--key-id <id>]`, and a `signing` block in `pyxis.json` (`vroom/src/signing.rs`).
- `appinfo.json` / `pyxis.json` schema and spec updates for the `network:read`/`network:manage` split and signing.

### Image & kernel

#### Added
- Kernel: `CONFIG_USER_NS` and sound on; hardening (Yama, Landlock, lockdown integrity, hardened usercopy, fortify, slab and init-on-alloc, BPF unpriv off, dmesg restrict); netfilter/nftables; kexec off (`scripts/build-kernel.sh`).
- Rootfs (`scripts/create-rootfs.sh`): PipeWire, `/dev/shm`, system sounds, `pyxisapp` user, `/etc/sysctl.d/90-pyxis-hardening.conf`, nftables ruleset, `/tmp` `nosuid,nodev`, hostname from `/etc/hostname`.
- `PYXIS_DEV_IMAGE` (default 1) keeps root shells on tty1/ttyS0 and the unsigned-package marker; 0 gives getty logins.

#### Changed
- `make build-rootfs` builds gecko before the Pyxis web build; `PYXIS_NPM_CI` reuses existing `node_modules`.
- `rebuild-and-verify.sh` checks binaries, Bloom and app dists and Gecko patch freshness before the root steps.
- `stage_binaries` reports missing binaries with `[ERROR]`; the disk is pinned with `bootindex=0` so `make run` keeps booting.

### Tests / tooling

#### Added
- `scripts/serial-test.py`: `#!shot`, `#!pointer`, `#!type`/`#!key`, `#!listen`, `#!keydown`/`#!keyup`, `--push`, `--pull`, `--kernel`.
- New on-device suites (`scripts/serial-tests/`): alpha5-wayland-trust, app-uid, bridge-deny, bridge-signals, fs-confine, overlay, shell-layering, shortcuts, shortcuts-shell, thumbnails, windows, resize, animations, close-mid-restore, notifications, audio, wallpaper, settings-live, identity, identity-evo, frost, lock, root-dialog, echo-restart, launch-raise, startup-lockout, eyes, plus `tour-screenshots`; `kiosk-relaunch` now part of `rebuild-and-verify.sh`.
- Contract tests that read Rust source (settings schema, identity corner/spinner values).

#### Fixed
- `cargo test --workspace` has no expected failures (the resize test is fixed, not ignored).

## [0.1.0-alpha.4] - 2026-09-25

Released 2026-09-25 (tag `alpha4`). The shell reads Nova's registry instead of
a hardcoded app list, and a `.ipk` built with Vroom installs through opkg and
launches from the desktop. Also added `org.geckoOS.system`, window-action
argument validation, a 4 GB reference VM, the first headless serial test
harness, and fixes for the kiosk-on-relaunch bug and Shift signalling the
wrong processes. See `PROJECT_STATUS.md` ("Alpha 4 released") and
`git log alpha3..alpha4` for details; earlier releases are in git history.
