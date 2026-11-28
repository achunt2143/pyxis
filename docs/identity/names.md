# Names register

Every name Pyxis uses, public or internal, what it is, and where it lives.
Source: `ROADMAP.md`, "Workstream: one brand". Written 2026-11-27 at the start
of alpha 6, from the code as it stands; the status column says what is still
to rename.

**The rule: internal names never appear in UI text.** Users see what a thing
does, such as Settings, Files, Recovery or the store. Copy follows
`pyxis-identity.md` section 11: name the app and the action, and say who is
asking.

## 1. Public names

| Name | What it is | Status |
|---|---|---|
| **Pyxis** | The operating system. | Name in use. Code, image and os-release still say GeckoOS until the alpha 6 rename. |
| **Vela** | The browser (`browser`). Its user agent keeps the `Firefox/` token for web compatibility. | Registry display name is Vela. Build still reports "Nightly" and "Mozilla Firefox 142.0a1". |
| **Terminal** | Shell access for the session user. (`terminal`) | Registry name. |
| **File Manager** | Files on the device. (`files`) | Registry name is "File Manager"; ROADMAP and CLAUDE.md say "Files". Pick one and use it everywhere. |
| **Notes** | (`notes`) | Registry name. |
| **Contacts** | (`contacts`) | Registry name. |
| **Tasks** | (`tasks`) | Registry name. |
| **Settings** | System settings. (`settings`) | Registry name. |
| **App Installer** | Installs `.ipk` packages. (`installer`) | Registry name. |
| **Recovery** | The recovery environment (alpha 7). | Not built. |
| **the store** | Online app store (alpha 11). | Name to choose. |

The app ids in parentheses are the current registry ids. Alpha 6 moves them to
the `org.pyxis.<app>` convention (section 3).

## 2. Internal names

One line each. These appear in code, logs, developer docs and tests, never in
UI text.

| Name | What it is | Where it lives | Status |
|---|---|---|---|
| **Evo** | Wayland compositor and window manager. Formerly Ouranos. | `evo/` (crate `geckoOS-evo`, library `evo`) | Real. |
| **Echo** | IPC message bus. Routing, service registration, the `org.*` bus names. | `echo/` (crate `geckoOS-echo`; binaries `echo-daemon`, `echo-cli`, `pyxis-appctl`) | Real. |
| **Nova** | App runtime host: manifests, install and uninstall, launch composition, the `.ipk` app registry. | `echo/src/services/nova.rs`, in-process in echo-daemon | Real. |
| **Bloom** | Desktop shell: wallpaper, launch bar, overlay, panels, lock screen. | `pyxis-experience/` (sibling repo; package `bloom`) | Real on device. Dev server uses a mock bus. |
| **Shift** | System orchestrator: process bookkeeping, boot ordering, power states. Formerly Cronus. | `shift/` (crate `geckoOS-shift`; `shift-daemon`) | Bookkeeping real. Process layer simulated (`fork_and_exec` spawns nothing). Becomes Pyxis's policy layer over systemd (D1). |
| **Vroom** | SDK and PDK packaging toolchain: the `pyxis`, `pyxis-sdk` and `pyxis-pdk` CLIs. | `vroom/` (crate `geckoOS-vroom`; `pyxis` crate already named) | Real. |
| **Rockhopper** | Hardware abstraction and the legacy compatibility layer. Formerly Persephone. | `rockhopper/` (crate `geckoOS-rockhopper`; `rockhopper-daemon`, `rockhopper-compat`) | Real. |
| **Puppis** | Gecko app lifecycle: launch, suspend and resume bookkeeping. Kept from the deleted `gaia`. | `puppis/` (crate `geckoOS-puppis`) | Real. Suspend and resume not yet wired behind AppHost. |
| **Synergy** | Native-to-web bridge: the `window.geckoOS` / `window.pyxis` API. Its vela side is the `PyxisBridgeParent` actor. | `gecko/bridge/` (native host and WebExtension); `gecko/patches/pyxis/` (vela actor) | Real. |
| **Lumen** | The motion language for windows: focus, shape, light. Its shader program is shared by the effects. | `evo/src/anim/` (`lumen.rs`, `droplet.rs`, `bloom.rs`, `evaporate.rs`, `recede.rs`, `glint.rs`) | Real. |
| **Daylight** | The default wallpaper and its time-of-day palette. | `pyxis-experience/packages/app-sdk/src/wallpaper/` | Real. **Known violation:** Settings shows "Daylight time" and a "Daylight" section (`packages/apps/settings/src/sections/Daylight.view.json`). Replace with what it does ("Time of day"). |
| **Duyo** | The UI framework the apps are built on (`@duyojs/duyo`). | External; own repo at `~/Development/duyo`. | In use by the eight apps. |
| **remochi** | The React component library behind Bloom's dialogs and the apps' controls. | External; own repo at `~/Development/remochi`. | Version 0.5.1 in use. |
| **mochi** | A type family and palette in remochi, which the identity doc names for the Mochi type and the spinner colours. Not a UI word. | remochi; `pyxis-identity.md` section 5 | In use in docs and remochi. |
| **Carina** | Suggested internal name for recovery: the keel, the one constellation name left in Argo Navis (with Pyxis, Vela and Puppis already taken). | Not yet built. | Proposed. Alpha 7. |

### Retired names

Do not reuse these for anything new.

| Retired name | Now | Notes |
|---|---|---|
| GeckoOS | Pyxis | Still in code, paths, crate names and the image until alpha 6. |
| Ouranos | Evo | |
| Persephone | Rockhopper | |
| Cronus | Shift | |
| Kratos | none | Vroom's earlier GPU and performance layer. Audited as simulated and deleted. |
| gaia | none | The legacy shell, deleted. Its one live piece moved into Puppis. |
| gonk | none | Orphaned Android HAL stub, deleted. |
| pyxis-hostd | Nova | Conceptual name for the app host, never built as a daemon. |
| Flow | none | A planned design-system name with no code behind it. Dropped. |
| `pyxis-evo` (repo) | none | Unmodified cosmic-comp fork. Archived to `../bk`. |
| palm, webOS leftovers | removed or renamed | Alpha 6 sweep. |

## 3. Technical identifiers

"Now" is what the tree says today. "Target" is what it becomes.

| Identifier | Now | Target | Compatibility |
|---|---|---|---|
| Bus prefix | `org.geckoOS.<svc>` | `org.pyxis.<svc>` (D4, settled) | Echo answers both names through beta 1 and logs each old-name caller once. |
| Shell bridge object | `window.geckoOS` | `window.pyxis` | `window.geckoOS` is an alias through beta 1. |
| First-party app ids | bare: `terminal`, `browser`, `files`, `bloom` | `org.pyxis.<app>` | Not decided. Settle it in the alpha 6 rename. |
| App id, third-party | none | reverse-DNS under a domain the project controls | Not yet specified. |
| Crates | `geckoOS-*` (evo, echo, shift, vroom, rockhopper, puppis, gecko integration) | `pyxis-*` | None needed. The `pyxis-*` crates already exist: `pyxis-appctl`, `pyxis-wlctx`, `pyxis-wlprobe`, `pyxis`, `pyxis-sdk`, `pyxis-pdk`. |
| Install paths | `/usr/share/geckoOS/…` | `/usr/share/pyxis/…` | A `/usr/share/geckoOS` symlink for one release. |
| Runtime socket link | `geckoOS` in each runtime dir | `pyxis` | Old link kept for one release. |
| Boot and service | `geckoOS-boot` script | systemd units `pyxis-*.service` (D1) | None. |
| Hostname | `geckoOS` | `pyxis` | None. |
| os-release | `NAME="GeckoOS"`, `VERSION="GeckoOS 0.1.0"`, `ID=geckoos` | `NAME="Pyxis"`, `ID=pyxis`, `ID_LIKE=debian`, real `VERSION_ID` and URLs | None. |
| Partition and boot labels | `GECKOOS-ESP`, `geckoOS-root`, `vmlinuz-geckoOS`, GRUB's "GeckoOS Linux" | `PYXIS-ESP`, `pyxis-sys-a`/`pyxis-sys-b`, `pyxis-data`, "Pyxis" | Replaced by alpha 7's layout. |
| Session user | `geckouser` (uid 1000) | The account the installer creates (alpha 7). Code asks for the session user, never a fixed name. | None. |
| Fallback app user | `pyxisapp` (uid 1001) | Used only when per-app uids are off. | None. |
| Per-app uids | 10000 and up, from `/var/lib/pyxis/uids.json` | Unchanged. | None. |

The motd and the other user-visible copy follow the same rule as section 1:
"Pyxis", and no internal names.

## 4. Adding a name

1. **Add it here first**, in the table it belongs to, before it appears in
   code, a path or a string.
2. **Decide public or internal.** Ask whether a user sees the name or has to
   type it: in a menu, a window title, a dialog, a store listing, the docs a
   user reads, or a support message. If yes, it is public: pick a plain name
   that says what the thing does and check it against section 1. If only
   developers, logs, tests or the repo see it, it is internal: give it one
   line here saying what it is and where it lives.
3. **Check it against the retired list.** A name that was retired is not
   reused.
4. **Check the brand lint.** `scripts/brand-lint.sh` fails on the old names
   outside its allow-list. Write a new name in the new form from the start.
