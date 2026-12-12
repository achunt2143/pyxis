# Install, update, recover (Alpha 7)

Scope item A of `ROADMAP.md` ("Alpha 7"). This file is the **contract** the
Alpha 7 lanes build against in parallel. Each lane runs in its own worktree
off `release/alpha6`. Change a contract here first, then in code, and say
so in your hand-over: other lanes are coding against the same text.

Settled: **D3** A/B read-only system images with a separate data partition,
updated by `systemd-sysupdate`. **D5** recovery UI is Slint on `linuxkms`.
D1 is systemd, so the bootloader is systemd-boot with boot counting.

## 1. Disk layout

```
GPT
1  ESP       1 GiB   vfat   PARTLABEL PYXIS-ESP     systemd-boot, /EFI/Linux/pyxis_<ver>+N-M.efi per slot, recovery UKI
2  root A    S=3 GiB ext4   PARTLABEL pyxis_<ver>   read-only system image (erofs and dm-verity: alpha 12)
3  root B    S=3 GiB (none) PARTLABEL _empty        written by sysupdate, then labelled pyxis_<ver>
4  data      rest    ext4   PARTLABEL pyxis-data    LUKS2 when the user chose a passphrase
```

- `S` = 2x the measured root image, rounded up to a GiB. **Measured
  (lane `image-ab`, 2026-12-05, dev image): 1.28 GiB of ext4 in use, so
  S = 3 GiB** (`mkosi/mkosi.repart/10-root-a.conf`, `20-root-b.conf`). The
  built dev disk image gives `pyxis-data` 4 GiB (`30-data.conf`); the installer
  makes it the rest of the disk. Root B has no filesystem until sysupdate
  writes it. A slot cannot grow after install, so re-measure before a release
  whose image has grown past ~1.5 GiB.
- The root's slot is chosen by the UKI: each UKI's command line names
  `root=PARTLABEL=pyxis_<ver> ro`. The version is the repo's `VERSION`
  (`mkosi.version`); a UKI and its root always share it. In mkosi v25.3 the
  command line says `root=PARTLABEL=pyxis_%v` (`%v` = `ImageVersion=`, read from
  `mkosi.version`), the UKI file is `UnifiedKernelImageFormat=pyxis_%v+&c`
  (`&c` = the tries in `/etc/kernel/tries`, 3: `pyxis_0.6.0-alpha6+3.efi`) and
  the partition label is `pyxis_%A` (systemd-repart's `%A` = `IMAGE_VERSION=`
  of the image's `/etc/os-release`, which `mkosi.sync` writes from `VERSION`).
  No generating script was needed. A `-` in the version is fine for sysupdate's
  patterns (checked with systemd 257's `systemd-sysupdate`).
- `pyxis-data` is mounted at `/var` **in the initrd** by
  `pyxis-state.service` (`mkosi/mkosi.images/initrd/`, a subimage that is
  mkosi's default initrd plus this unit; a script rather than a mount unit so
  one place does /var, the `pyxis.live=1` tmpfs variant and the /etc overlay,
  and creates the overlay's directories). `/home` is a symlink to `/var/home`
  (made by `mkosi.postinst.chroot`). The `geckouser` and `pyxisapp` homes are
  `/var/home/<user>`, made by tmpfiles. The image's own `/var` is copied into
  the data partition at build time (`CopyFiles=/var:/`).
- **Writable `/etc`**: an overlayfs over the image's `/etc`, upper
  `/var/lib/pyxis/etc/upper`, work `/var/lib/pyxis/etc/work`, mounted in the
  initrd before switch-root (same unit; lower dir is `/sysroot/etc`). After each update the update service lists
  upper files that shadow a file the new image changed (`etcShadowed` in
  `getState`).
- Live/ISO boot: the same root image, with `/var` on tmpfs
  (`pyxis.live=1` on the command line).

## 2. Map of writable state

| Today | Alpha 7 |
|---|---|
| `/usr/pyxis/applications` (opkg `dest root /`, Nova's scan root) | **`/var/lib/pyxis/apps`** (opkg dest `pyxis /var/lib/pyxis/apps`, Nova scan root, installer, vroom spec §10 and `stage.rs`). Built-in image apps stay in `/usr/share/pyxis/apps`. |
| `/etc/shadow`, `/etc/passwd` (`accounts.rs` via `chpasswd`), `/etc/localtime` (`time.rs`) | Unchanged code paths; they land in the `/etc` overlay. `time.rs`'s atomic relink must work on overlayfs (test it). |
| `/etc/pyxis/allow-unsigned-packages` | Stays a file in the image for dev images only (`mkosi --profile=dev`); becomes developer mode in alpha 11. Keys stay in `/etc/pyxis/keys` in the image. |
| `/var/lib/pyxis/*`, profiles, data, `uids.json` | Already on data. |

## 3. The session user

`geckouser`/1000 stops being a constant.

- `echo/src/session_user.rs`: `session_user() -> SessionUser { name, uid,
  gid, home }`, resolved from `/var/lib/pyxis/session-user` (one line: the
  user name, written by the installer and first-boot setup), else
  `geckouser`. Cached; `reload()` for tests and after setup.
- `security.rs`: `Tier::Shell` = the session user's uid (still never
  root, never `daemon_uid`). Tests cover a non-1000 session user.
- `nova.rs`: `APP_UID`/`APP_GID` (1001, fallback app user) stay; anything
  that meant "the shell's uid/home" goes through `session_user()`.
- Units: `user-runtime-dir@1000.service.d` and anything naming 1000 or
  `geckouser` in `system/` take the user from the same file
  (`/usr/libexec/pyxis/session-user`, a shell helper printing the name).
- The image (dev and live) keeps `geckouser` as the default session user.

## 4. Updates

Built-image facts the update service needs (lane `image-ab`): the binary is
`/usr/lib/systemd/systemd-sysupdate` (not on `PATH`); `systemd-sysupdate.timer`
and `systemd-sysupdate-reboot.timer` are masked in the image, so only Echo
drives updates and reboots; the ESP is mounted at `/boot` on a running system.

### 4.1 Server layout (static HTTPS, `systemd-sysupdate` compatible)

```
<base>/<channel>/SHA256SUMS            sha256sum format, every file below
<base>/<channel>/SHA256SUMS.gpg        detached, binary gpg signature of SHA256SUMS
<base>/<channel>/pyxis_<ver>.root.raw.xz   the root partition image
<base>/<channel>/pyxis_<ver>.efi            the UKI
<base>/<channel>/pyxis_<ver>.json           {"version","date","notes","minFrom"?}
```

Channels: `dev`, `beta`, `stable`. Default base in the image:
`https://updates.pyxis.invalid` (no real server yet), overridden by
`/etc/pyxis/update.conf` (`base=`, `channel=`), which the harness points at
`http://10.0.2.2:<port>`.

**Keys.** sysupdate verifies `SHA256SUMS.gpg` against
`/usr/lib/systemd/import-pubring.gpg` in the image. Release key: the user's,
offline. Dev key: `scripts/pyxis-update-keygen.sh` makes one under
`target/keys/update/` (gitignored) and exports its public ring to
`system/update/import-pubring.dev.gpg`, which only the dev profile ships.

**Publisher**: `scripts/pyxis-update-publish.py --base DIR --channel C
--version V --root-image PATH --uki PATH [--notes TEXT] --gpg-homedir DIR
--key ID` copies/compresses into the layout, writes the JSON, regenerates
SHA256SUMS over every file in the channel and signs it. `--serve PORT`
serves `--base` over HTTP for the harness.

### 4.2 sysupdate transfers (in the image)

`/usr/lib/sysupdate.d/50-root.transfer` (partition, source
`pyxis_@v.root.raw.xz`, target `PartitionType=root`, `MatchPattern=pyxis_@v`,
`InstancesMax=2`) and `60-uki.transfer` (regular file into
`/EFI/Linux/pyxis_@v+@l-@d.efi`, `TriesLeft=3`, `TriesDone=0`). Source URL
from `update.conf` via a drop-in: `/usr/libexec/pyxis/pyxis-update-config`
(run at boot by `pyxis-update-config.service`; run it again after changing
`update.conf`) writes `/run/sysupdate.d/{50-root,60-uki}.transfer.d/50-pyxis-source.conf`
(`[Source] Path=<base>/<channel>`). **On trixie `systemd-sysupdate` is in the
`systemd-container` package and its binary is
`/usr/lib/systemd/systemd-sysupdate` (not on `PATH`); it needs `gpg`, not just `gpgv` (systemd-pull runs `gpg --verify`)**, both
now in the package list. `/etc/pyxis/update.conf` is shipped by `mkosi.sync`
(`base=` from `PYXIS_UPDATE_BASE`, default `https://updates.pyxis.invalid`;
`channel=` from `PYXIS_CHANNEL`, default `dev`). The release keyring is
`/usr/lib/systemd/import-pubring.gpg` (Debian's own is there until a release
key replaces it); the dev profile gets `system/update/import-pubring.dev.gpg`
when the `publish` lane's keygen has made it. Boot counting: the ESP is
`/boot` on a running system (gpt-auto), so the UKI's `PathRelativeTo=boot`.

### 4.3 Health check and rollback

- (Built: `system/libexec/pyxis-health-check`, `system/systemd/system/pyxis-health-check.service`.)
- `pyxis-health-check.service`: `Before=boot-complete.target`,
  `RequiredBy=boot-complete.target`, so `systemd-bless-boot` marks the entry
  good only if it passes. It waits up to **120 s** for all three: Echo
  answers `system.ping`; `org.pyxis.evo` is reachable
  (`system.listServices`); `/run/pyxis/shell-first-paint` exists (Evo
  writes it when a *trusted* `bloom` toplevel first commits a buffer).
- On failure it writes `/var/lib/pyxis/update/health/<ver>.json`
  `{version, at, failed: ["echo"|"evo"|"shell"], detail}` (`at` = epoch
  milliseconds, `version` = `VERSION_ID`) and exits non-zero. If the booted
  entry has a boot counter (`LoaderBootCountPath` EFI variable) it also runs
  `systemctl --no-block reboot`, so the tries count down without a person;
  at 0, systemd-boot boots the older entry. On a success it deletes that
  version's health file. Dev images only: `pyxis.health=fail` on the kernel
  command line, or the file `/etc/pyxis/health-fail`, forces a failure (for the
  rollback tests). The unit runs only on a boot with a boot counter (it is
  pulled in by `systemd-bless-boot`), and starts ~30 s into a boot, after the
  session target.
- The update service, at start, compares the booted version with the newest
  entry in `/EFI/Linux`; if a newer entry has `+0-N` (bad), that is a
  rollback: it reads that version's health file and reports `rolledBack`.

### 4.4 Echo: `org.pyxis.update` (in-process, `echo/src/services/update.rs`)

Drives `systemd-sysupdate` (`check-new`, `update`, `list`, `--json=short`);
never writes partitions itself.

| Method | Body → reply | Who |
|---|---|---|
| `getState` | `{}` → `{current:{version,channel,slot}, available:{version,sizeBytes,notes}\|null, state:"idle"\|"checking"\|"downloading"\|"ready"\|"error", progress:0..1, error:string\|null, lastCheck:ms\|null, rolledBack:{from,to,reason,at}\|null, etcShadowed:[path]}` | `system:update` |
| `check` | `{}` → `{available}` | `system:update` |
| `download` | `{}` → `{ok}` once the slot is written and set to boot with 3 tries (held for the root-access dialog: action `system.update`, ask every time) | `system:update` |
| `getHistory` | `{}` → `{entries:[{version,at,result:"installed"\|"rolled-back"\|"failed",detail?}]}` | `system:update` |
| `setChannel` | `{channel}` → `{ok}` (action `system.update`) | `system:update` |

Signals (interface `org.pyxis.update`): `UpdateAvailable {version}`,
`UpdateProgress {phase:"download"\|"write"\|"verify", progress}`,
`UpdateReady {version}`, `UpdateRolledBack {from,to,reason}`. Restart goes
through the existing `power.restart`.

- Capability `system:update`: privileged, trusted id `settings` only. Add
  it to `BRIDGE_CAPABILITIES`, `BRIDGE_SIGNALS`, `access_rule`,
  `signal_rule`, `nova.rs`'s vocabulary and vroom's (config.rs + both
  schemas) together; the drift tests must stay green.
- Checks daily and on `check`; holds off on metered NetworkManager links.
- History: `/var/lib/pyxis/update/history.json`.

### 4.5 Data migrations

Ordered steps compiled into echo (`echo/src/migrations/`, `id` =
`NNNN-name`), run by `echo-daemon --migrate` from
`pyxis-migrate.service` (`Before=pyxis-echo.service`), recorded in
`/var/lib/pyxis/migrations.json` `{applied:[id]}`. A step may only add or
copy; it never rewrites data in a way the previous version can't read
(that version ignores what it doesn't know). Unit-tested on a temp root.

## 5. Installer and first boot (wave 2)

Written 2026-12-12, after wave 1 merged into `release/alpha7`. Wave 2 lanes
branch from `release/alpha7` (not alpha6). Reference laptop 1 (roadmap F) is
not a lane: it needs the hardware.

### 5.1 The install medium (lane `iso`)

One hybrid image, `target/iso/pyxis-<ver>.iso`, built rootless by
`scripts/build-iso.sh` (`make iso`) from `target/mkosi/` and
`target/mkosi-recovery/`. It must boot in QEMU as optical media (`-cdrom`,
the harness's `--cdrom`) **and** as a USB disk (`usb-storage`), UEFI only.

- **ISO9660 volume label `PYXIS_<VER>`** (version upper-cased, `.`/`-` →
  `_`, cut to 32). The setup service finds the medium by this label prefix.
- **Channel directory `/pyxis/`** on it, exactly the update server's layout
  (§4.1, `pyxis-update-publish.py`): `pyxis_<ver>.root.raw.xz`,
  `pyxis_<ver>.efi`, `pyxis_<ver>.json`, `SHA256SUMS`, `SHA256SUMS.gpg`. The
  installer writes slot A from these, after checking the signature, and
  Carina's "Reinstall from a USB drive" already reads the same layout
  (`carina/src/real/media.rs`), so one medium serves both.
- **Recovery** `pyxis-recovery.efi` is on the medium's ESP too (the ROADMAP's
  "Repair option on the install media"); the installer copies it from there.
- **Boot menu** (systemd-boot on the medium's ESP): "Try or install Pyxis"
  (default, the live session) and "Pyxis Recovery". A short timeout (3 s).
- **Live session**: the same root filesystem as the channel's image, mounted
  read-only, with `pyxis.live=1` (initrd-state already puts `/var` on tmpfs).
  The live entry's command line must find the root on the medium both when
  the medium is a disk (GPT partitions visible) and when it is `/dev/sr0`
  (the kernel does not scan partitions on CDs; `losetup -P -r` over the whole
  device makes them appear, or loop-mount a root image file). The lane picks
  the mechanism and documents it in `mkosi/README.md`. A shrunk copy of the
  root filesystem (`resize2fs -M`) is fine for the live root; what is
  installed is always the signed `.root.raw.xz`.
- Signing for dev builds uses the dev key the update campaign uses
  (`system/update/import-pubring.dev.gpg`, `scripts/pyxis-update-keygen.sh`).

### 5.2 `org.pyxis.setup` (lane `setup-svc`)

In-process in echo-daemon (`echo/src/services/setup.rs`), like
`org.pyxis.update`: every destructive step behind a `SetupRunner` trait so
tests use a fake. Capability **`system:setup`**, privileged, held only by the
image app `org.pyxis.setup` (and Root/Shell tiers); added to `access_rule`,
`signal_rule`, both bridge tables (`gecko/patches/pyxis/toolkit/actors/
PyxisBridgeParent.sys.mjs`), nova's and vroom's vocabularies (appinfo
`system.setup`). **Not** held for the root-access dialog: the live session's
user has no password. The gates are the mode and the typed confirmation.

Methods:

- `getMode` → `{mode: "live"|"first-boot"|"installed", version}`. `live` =
  `pyxis.live=1` on `/proc/cmdline`. `first-boot` = not live, no
  `/var/lib/pyxis/session-user`, and no `/etc/pyxis/dev-image` (the dev image
  keeps `geckouser`, which the harness needs). Else `installed`.
- `listDisks` → `{disks:[{id, model, vendor, sizeBytes, removable,
  bootMedium, transport}]}` (lsblk JSON; whole disks only, no loop/zram/sr).
  `id` = first 16 hex of sha256 of the disk's `/dev/disk/by-id` name (WWN or
  serial-based), stable across boots; a page never sees a path.
  `bootMedium` = the disk holding the medium (label `PYXIS_*`) or the
  running root. Disks smaller than 16 GiB are listed with `tooSmall: true`.
- `listKeyboards` → `{layouts:[{id, name}]}` (from xkb's `evdev.lst`, layouts
  only), `listLanguages` → `{languages:[{id:"en_US.UTF-8", name:"English (US)"}]}`
  (only what the image has; translations are alpha 13).
- `install {diskId, confirm, account:{name, fullName, password},
  timezone, keyboard, language, encryption:{passphrase}|null}`: **live mode
  only**; `confirm` must equal the disk's `model` exactly (the page asks the
  user to type it); refuses `bootMedium`, `tooSmall`, an invalid user name
  (`^[a-z_][a-z0-9_-]{0,31}$`, not an existing system name), an empty
  password, a timezone not in `zone1970.tab` (reuse `time.rs`). Answers at
  once `{ok:true, started:true}`; the work runs in a task and reports by
  signal. One install at a time.
- `createAccount {account, timezone, keyboard, language}`: **first-boot
  only**; creates the account on the running system and writes the session
  user, then answers `{ok, reboot:true}`. The page then calls `power.reboot`.
- Signals on `org.pyxis.setup`: `SetupProgress {step, progress}` (`step`
  one of `checking`, `partitioning`, `encrypting`, `writing`, `bootloader`,
  `account`, `finishing`; `progress` 0..1 overall) and `SetupFinished {ok,
  error}` (`error` is a sentence for the user).

What `install` does, in order (each a `SetupRunner` call):

1. Find the medium (`/dev/disk/by-label/PYXIS_*`), mount it read-only, verify
   `SHA256SUMS.gpg` with `gpgv` against the image's update pubring, and the
   two files' hashes. A bad medium stops here, nothing written.
2. `wipefs -a`, then `sfdisk` a GPT exactly as §1: ESP 1 GiB `PYXIS-ESP`,
   root A 3 GiB type root-x86-64 `pyxis_<ver>`, root B 3 GiB type root-x86-64
   `_empty`, data = rest, type linux-generic, `pyxis-data`. `udevadm settle`.
3. Data partition: without encryption, `mkfs.ext4 -L pyxis-data`. With it,
   LUKS2 per §5.3, then ext4 inside the mapping.
4. `xz -dc root.raw.xz | dd` into root A (progress from bytes written).
5. ESP: `mkfs.vfat -n PYXIS-ESP`, `bootctl install --esp-path=… ` (it adds
   the EFI boot entry), the UKI as `/EFI/Linux/pyxis_<ver>+3.efi`, the
   recovery UKI, `loader.conf` as the image's (`timeout`, `default
   pyxis_*`), and `/etc/kernel/tries` semantics unchanged.
6. Data partition contents: copy the image's own `/var` (the live root's
   `/var` is tmpfs, so copy from the medium's root: the live root mount's
   underlying `/var`, i.e. the read-only root's `/var` directory), then the
   account and settings into the **`/etc` overlay upper**
   (`/var/lib/pyxis/etc/upper/`): `passwd`, `group`, `shadow`, `gshadow`
   copied from the image's `/etc` with the new user appended (uid = first
   free from 1002, never 1000/1001; groups `video,render,audio,input`),
   `localtime` symlink and `timezone`, `vconsole.conf` (`XKBLAYOUT=`),
   `locale.conf` (`LANG=`). `/var/home/<name>` 0700 owned by the user,
   `/var/lib/pyxis/session-user` = the name. Password hashed with
   `crypt_r` yescrypt (reuse `accounts.rs`' hashing; no `chpasswd` on a
   target root).
7. `sync`, unmount, `SetupFinished {ok:true}`. The page offers Restart.

Keyboard at run time: `pyxis-evo.service` reads `XKBLAYOUT`/`XKBVARIANT`
from `/etc/vconsole.conf` into `XKB_DEFAULT_LAYOUT`/`XKB_DEFAULT_VARIANT`
(Evo uses `XkbConfig::default()`, which xkbcommon fills from those). Owned by
`setup-svc`.

### 5.3 Encrypted data (lane `luks`)

- The `pyxis-data` **partition** holds LUKS2 (`cryptsetup luksFormat --type
  luks2 --label pyxis-data`, argon2id, PBKDF memory capped at 512 MiB so a
  4 GB machine can unlock), opened as **`/dev/mapper/pyxis-data`**, ext4
  inside labelled `pyxis-data`. The setup service calls the lane's helper
  `/usr/libexec/pyxis/data-luks format DEV` (passphrase on stdin, never
  argv) so the parameters live in one place.
- **Boot**: `initrd-state` sees `crypto_LUKS` on `by-partlabel/pyxis-data`,
  asks for the passphrase with `systemd-ask-password` on the console (text;
  Plymouth's graphics are alpha 8, D6), retries three times, then the
  emergency path (which restarts for a counted boot, so after three
  wrong tries the machine restarts: a soft fail, not a loop, because the
  passphrase prompt is before the health check). The initrd gains
  `cryptsetup`. `/etc/crypttab` is not used (initrd-state already owns `/var`).
- **Carina**: `fsck`, "copy my files", "reset keeping files" and "erase"
  handle a LUKS data partition: ask for the passphrase on screen (and on the
  serial mirror), open, act, close. Erase needs no passphrase (it
  `wipefs`es). Behind Carina's `Backend` trait, with fake-backed tests.
- Harness: a suite that installs with encryption is the integration step's
  (`alpha7-install-luks`); the lane tests `data-luks` and initrd-state's
  branch on a loop device where it can (unprivileged: logic tests only).

### 5.4 The app (lane `setup-app`, pyxis-experience)

- `packages/apps/setup`, app id **`org.pyxis.setup`**, name "Install Pyxis"
  in live mode, "Welcome to Pyxis" in first-boot. Duyo wizard like the App
  Installer (`packages/apps/installer`). Built-in image app with
  `system:setup` (manifest permission `system.setup`).
- SDK `packages/app-sdk/src/setup.ts` (+ dev mock with two fake disks, one
  the boot medium, and a fake install that walks the steps; contract test
  that reads `setup.rs`' method and signal names, like `updateContract`).
- Pages, **live**: Welcome (Try Pyxis / Install), Language, Keyboard (with a
  test field), Disk (list from `listDisks`, boot medium and too-small shown
  disabled with why), Encryption (off by default; passphrase twice, a note
  that it can't be recovered), Account (full name, user name derived and
  editable, password twice), Time zone (search, from `time.listTimezones`),
  Summary (names the disk's vendor, model and size; "everything on it will
  be erased"; a field where the user types the model to enable Install),
  Progress (from `SetupProgress`), Done (Restart → `power.reboot`).
  **First-boot**: Welcome, Language, Keyboard, Account, Time zone, Summary
  (no disk), then `createAccount` and reboot.
- **Bloom** (React): at start, `setup.getMode`; `live` or `first-boot` →
  launch `org.pyxis.setup` maximized. In live mode "Try Pyxis" closes the
  window and the desktop has an "Install Pyxis" icon in the launch bar.
  Bloom reaches nothing else of setup.
- Suite selectors for the integration suite: `data-setup-page="<name>"` on
  each page, `data-setup-disk="<id>"`, `data-setup-next`,
  `data-setup-confirm` (the typed model field), `data-setup-install`.

## 6. Recovery v1: Carina ("Pyxis Recovery")

- Crate `carina/` (workspace member): Slint on `linuxkms`, a text mirror on
  the serial console (same menu, numbered) for the harness.
- Actions behind a `Backend` trait so the UI is testable with a fake: boot
  the other slot (`bootctl set-oneshot`), reset keeping files (clear the
  `/etc` upper and `/var/lib/pyxis` except `data/` and homes), erase
  everything (typed confirmation, no password), fsck the data partition,
  copy files to USB, reinstall from USB media, view boot logs, root shell
  (user's password or dev mode).
- Its own UKI, under 64 MB, built by `mkosi/recovery/` (a separate mkosi
  config; the main `mkosi.conf` only copies its output to the ESP).
- Ways in: a `Pyxis Recovery` boot entry, a held key (systemd-boot's menu),
  and automatic after both slots fail (entry sorted last, so it's what
  systemd-boot falls to).

## 7. Harness (`scripts/serial-test.py`)

`--cdrom ISO`, `--disk blank:SIZE` (a fresh qcow2 in `target/`, never the
scratchpad: /tmp is RAM), `--update-server DIR` (serves DIR over HTTP on a
free host port; the guest sees it at `http://10.0.2.2:<port>`, exported to
suites as `$UPDATE_URL`). Existing flags and suites unchanged.

## 8. Lanes

| Lane | Owns | Model |
|---|---|---|
| `image-ab` | `mkosi/` repart and boot, `/etc` overlay, `/var` mount, sysupdate transfers, health check unit, Evo's first-paint marker | Sonnet |
| `update-svc` | `echo/src/services/update.rs`, migrations, `actions.rs` `system.update`, capability plumbing, bridge entries | Sonnet |
| `state-move` | `/var/lib/pyxis/apps` move (Nova, installer, opkg.conf, vroom), session user (§3) | Sonnet |
| `harness` | §7 | Sonnet |
| `publish` | `scripts/pyxis-update-publish.py`, `pyxis-update-keygen.sh` (§4.1) | Haiku |
| `settings-updates` | pyxis-experience: SDK `update.ts` + mock, Settings → Updates | Sonnet |
| `files-makeover` | pyxis-experience: roadmap G | Sonnet |
| `carina` | §6 crate + `mkosi/recovery/` | Sonnet |
| wave 2 `setup-svc` | §5.2: `echo/src/services/setup.rs`, capability plumbing, bridge entries, evo keyboard env | Sonnet |
| wave 2 `iso` | §5.1: `scripts/build-iso.sh`, `make iso`, live boot from optical and USB, initrd-state's live branch | Sonnet |
| wave 2 `luks` | §5.3: `data-luks` helper, initrd unlock, Carina on LUKS | Sonnet |
| wave 2 `setup-app` | §5.4: pyxis-experience `packages/apps/setup`, SDK `setup.ts`, Bloom's launch | Sonnet |
| wave 2 integration | `alpha7-install` suites (ISO → blank disk → first login, with and without LUKS), image app staging | main session |

Wave 2 overlaps: `initrd-state` (`iso`'s live branch, `luks`' unlock branch:
keep each a function of its own), `security.rs`/`daemon.rs` (only
`setup-svc`), Carina (only `luks`), `mkosi.sync`'s app list (`setup-app`
adds `setup`; `mkosi.sync` lives in geckos, so the integration step stages it).

Overlaps to expect at merge: `security.rs` (`update-svc` rules, `state-move`
tiers), `daemon.rs` registration, the workspace `Cargo.toml`. Keep edits
there small and local.
