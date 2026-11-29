# Pyxis alpha 6

Alpha 6 ("One name, firm ground") puts Pyxis on the foundation required for installation, atomic updates, and real hardware. The system now boots with **systemd** as PID 1 on a rootlessly built **Debian 13 "trixie"** image, speaks one `org.pyxis` namespace from kernel to shell, runs **Vela** on **Firefox ESR 153**, and ships under clear open-source licensing.

## Highlights

- **Pyxis everywhere.** Crates, bus services (`org.pyxis.*`), built-in app IDs (`org.pyxis.<app>`, with File Manager now named **Files**), paths (`/usr/share/pyxis`, `pyxis/echo.sock`), bridge global (`window.pyxis`), hostname (`pyxis`), `/etc/os-release`, and the ESP label (`PYXIS-ESP`) all use one name.
- **Rootless Debian 13 "trixie" images.** Built without `sudo` by `mkosi`, booting kernel `7.0.1-pyxis` (`dm-verity`, `overlayfs`, `squashfs`). Release images omit unverified third-party sound samples by default.
- **systemd PID 1 and real supervision.** Replaces the old shell boot script with proper units, `logind` seat ownership on `tty1`, PipeWire/WirePlumber user units, delegated AppHost cgroups with `KillMode=process`, and **`org.pyxis.Shift`** wired over transient systemd units.
- **Vela on Firefox ESR 153 (`153.8.0esr`).** Rebased onto ESR 153 with local toolchains and a rootless Debian 13 sysroot, free of `"Nightly"` branding and telemetry nags, with `F11` fullscreen preserved and temporary bridge stand-ins retired.
- **Clear open-source licensing.** Both `geckos` and `pyxis-experience` ship under **Apache-2.0** (`LICENSE`, `NOTICE`, `THIRD_PARTY_NOTICES.md`), while Mozilla-derived Gecko patches remain **MPL-2.0**.

## One name, one licence

- Built-in apps use reverse-DNS IDs (`org.pyxis.bloom`, `org.pyxis.files`, `org.pyxis.notes`, `org.pyxis.contacts`, `org.pyxis.tasks`, `org.pyxis.settings`, `org.pyxis.terminal`, `org.pyxis.browser`, `org.pyxis.installer`), with compatibility mapping in Nova and the shell SDK.
- Legacy `org.geckoOS.*` bus calls and `window.geckoOS` still work through Beta 1 and log each caller once (`alpha6-rename-compat`).
- Every public and internal name is tracked in `docs/identity/names.md`, enforced by a blocking brand lint across both repositories in CI.
- Dead pre-Alpha 6 code is gone (`appmanager.rs`, `LeftLauncher.tsx`, legacy GRUB recovery/debug entries), and Echo prunes registered services when client connections drop.

## Firm ground: Debian 13, rootless builds, and systemd

- `mkosi/` builds Pyxis unprivileged on Debian 13 "trixie" in user namespaces (`make image` for release, `make image-dev` for KVM testing), removing root prompts from the normal build and verification loop.
- `system/systemd/` brings up `pyxis-echo.service`, `pyxis-evo.service` (with clean single-session `tty1` `logind` ownership), `pyxis-shell.service` (`PartOf=pyxis-evo.service`), `pyxis-shift.service`, and `pyxis-session.target`.
- Killing `pyxis-shift`, `echo-daemon`, `evo`, or `bloom` with `SIGKILL` recovers automatically via systemd (`Restart=always`). Setting `KillMode=process` on `pyxis-echo.service` lets running apps stay alive across `echo-daemon` restarts and re-bind cleanly.
- `Shift` (`org.pyxis.Shift`) replaces the old simulated bookkeeping layer with real transient systemd units and live `/proc` resource/process metrics.
- Release builds (`mkosi --directory mkosi build --force`) exclude `system-sounds/` (`PYXIS_INCLUDE_SOUNDS=1` opts in for private local builds) and omit passwordless autologin and unsigned-package markers, booting cleanly to `pyxis login:`.

## Vela on Firefox ESR 153

- All `gecko/patches/pyxis/` patches rebase cleanly onto Firefox `153.8.0esr`, compiled against a rootless `trixie` sysroot (`GLIBC <= 2.41`, `gecko/mozconfig-vela-esr`), with an ESR update runbook in `gecko/BUILD_RUNBOOK.md`.
- Suppressed the `--enable-release` telemetry infobar in Bloom and app profiles (`shell-user.js`, `nova.rs`) so overlay coordinates stay exact.
- Exempted `VK_F11` fullscreen keys from the `--pyxis-app` `#mainKeyset` key-disable loop in `browser-init.js`, keeping app-shortcut isolation while restoring `F11` fullscreen.

## Apps and polish

- **Terminal** ships rebuilt on Remochi with multi-session support, live foreground job and folder status (`TerminalStatus`), process exit code handling (`TerminalClosed`), the accessible Mochi ANSI palette, and explicit `filesystem:read` / `filesystem:write` capabilities.
- **Quick Settings** now queries `org.pyxis.system.getInfo` for the live OS name and version (`Pyxis 0.6.0-alpha6`), matching **Settings → About**.
- Fixed `useAppIdentity` icon SVG serialization (`renderToStaticMarkup`), restoring all eight waterdrop app icons in Evo's frosted title bars and Card Overview.
- Stripped transient `about:blank` / `about:blank -` prefixes in Evo's `title_label`, keeping window and card headers clean.
- Updated `accounts::hash_is_set` to recognize `systemd-sysusers`'s `"!*"` shadow field as unset so first-time password setup works out of the box.

## Under the hood

- Settled architectural direction for Alpha 7+: **D3** (A/B read-only system images with a separate data partition updated by `systemd-sysupdate`) and **D5** (Slint on `linuxkms` with Pyxis identity coded in for the recovery environment).
- **35 / 35** on-device QEMU serial suites (`scripts/serial-tests/*.txt`) passed on the Alpha 6 dev `mkosi` image, including `alpha6-hardening` (`nftables`, kernel sysctls, LSMs), `alpha6-supervision` (including live `kill -9 evo` recovery), `alpha6-rename-compat`, `alpha4-ipk-e2e`, `alpha4-exit-criteria`, `kiosk-relaunch`, `system-service`, and all 28 `alpha5-*` feature/animation/security suites.
- Interactive live device walkthrough visually inspected across 11 fresh screenshots, and clean release `mkosi` boot verified under QEMU to `pyxis login:`.
- `cargo test --workspace`, `cargo clippy --workspace --no-deps --all-targets`, `scripts/regen-gecko-patches.sh --check`, `scripts/brand-lint.sh`, Vitest, ESLint, and `npm run build:all` all passed.

## Known issues

- Pyxis still runs as a VM disk image without a USB installer, A/B partition switcher, or recovery environment yet; those arrive in Alpha 7.
- Public release images omit system sounds until Pyxis renders its own licensable sound palette from source in Alpha 8.
- Native `.ipk` apps still run as separate per-app users rather than inside full OS-level sandboxes.
- Physical laptop hardware enablement (Wi-Fi, Bluetooth, suspend, external displays) begins in Alpha 9.
- Window title bars frost the wallpaper layer behind them rather than windows stacked underneath.

## Trying it

Pyxis boots as a raw disk image in QEMU (`bash scripts/emulate.sh` with 4 GB of memory recommended). For the visual walkthrough of Alpha 6, open [`docs/history/alpha6/index.html`](../history/alpha6/index.html).
