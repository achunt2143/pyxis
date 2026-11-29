# Pyxis alpha 6 — "One name, firm ground"

Alpha 6 puts Pyxis on the foundation required for installation, atomic updates, and hardware bring-up. The system now boots with systemd as PID 1 on a rootlessly built Debian 13 "trixie" image, speaks one consistent `org.pyxis` namespace everywhere, runs Vela on Firefox ESR 153, and ships under clear open-source licensing.

## Highlights

- **Pyxis everywhere.** Every crate (`pyxis-*`), Echo service (`org.pyxis.*`), built-in app ID (`org.pyxis.<app>`, with `"Files"`), runtime path (`/usr/share/pyxis`, `pyxis/echo.sock`), bridge global (`window.pyxis`), hostname (`pyxis`), and `/etc/os-release` now uses the `pyxis` namespace. Existing `org.geckoOS.*` bus callers and `window.geckoOS` remain supported via logged compatibility shims through Beta 1.
- **Rootless Debian 13 "trixie" builds.** `mkosi/` builds Pyxis images without `sudo`, shipping kernel `7.0.1-pyxis` with `dm-verity`, `overlayfs`, and `squashfs` enabled. Default release builds omit unverified external sound samples (`PYXIS_INCLUDE_SOUNDS=1` opts them in locally).
- **systemd PID 1 and real supervision.** `system/` replaces the bespoke `geckoOS-boot` shell script with systemd units (`pyxis-echo`, `pyxis-evo`, `pyxis-shell`, `pyxis-shift`), `logind` seat ownership on `tty1`, `tmpfiles.d`, PipeWire/WirePlumber user units, delegated AppHost cgroups with `KillMode=process`, and `org.pyxis.Shift` wired over systemd transient units. Killing any daemon recovers automatically without breaking running apps.
- **Vela on Firefox ESR 153 (`153.8.0esr`).** The Gecko patch series is rebased onto ESR 153 and built with local toolchains against a rootless `trixie` sysroot (`GLIBC <= 2.41`), with `--enable-release` telemetry prompts suppressed and `F11` fullscreen preserved in app windows. All temporary pre-ESR suite stand-ins are removed.
- **Clear licensing.** Both `geckos` and `pyxis-experience` ship under `Apache-2.0` (`LICENSE`, `NOTICE`, `THIRD_PARTY_NOTICES.md`), while Mozilla-derived patches under `gecko/patches/` remain `MPL-2.0`.

## Settled direction

Architectural decisions **D1–D5**, **D9**, and project licensing are recorded in [`ROADMAP.md`](../../ROADMAP.md):
- **D1:** systemd as PID 1 with `Shift` as the policy layer over it.
- **D2:** Debian 13 "trixie" built without root via `mkosi`.
- **D3:** A/B read-only system images with a separate data partition and `systemd-sysupdate` (Alpha 7).
- **D4:** `org.pyxis` everywhere (`org.pyxis.<svc>`, `org.pyxis.<app>`).
- **D5:** Slint on `linuxkms` with Pyxis identity coded in for the Alpha 7 recovery UI.
- **D9:** Vela tracks Firefox ESR (`153.8.0esr`).

## Verification

- **35 / 35** on-device QEMU serial suites (`scripts/serial-tests/*.txt`) passed on the Alpha 6 `mkosi` dev image, including `alpha6-hardening` (`nftables`, sysctls, LSMs), `alpha6-supervision` (systemd PID 1, `org.pyxis.Shift`, clean `tty1` `logind` session, automatic crash recovery for `pyxis-shift`, `pyxis-echo`, `pyxis-evo`, and `pyxis-shell`), `alpha6-rename-compat`, `alpha4-ipk-e2e`, `alpha4-exit-criteria`, `kiosk-relaunch`, `system-service`, and all 28 `alpha5-*` feature/animation/security suites.
- Interactive live device walkthrough visually inspected across 11 live screenshots (desktop, live OS version in Quick Settings, 8-app drawer, Settings → About, Files, Notes, interactive Terminal `uname -a`, Vela ESR 153 start page, Card Overview with waterdrop titlebar icons and clean headers, lock screen, and live post-`kill -9 evo` graphical recovery).
- Clean release `mkosi --directory mkosi build --force` verified with `system-sounds/` and dev autologin/unsigned markers excluded, booting under QEMU to `pyxis login:`.
- `cargo test --workspace`, `cargo clippy --workspace --no-deps --all-targets`, `scripts/regen-gecko-patches.sh --check`, `scripts/brand-lint.sh`, Vitest, ESLint, and `npm run build:all` all passed after final edits.
