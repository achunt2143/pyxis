# Pyxis image: systemd + mkosi (lane C1)

Replaces `scripts/create-rootfs.sh`, `scripts/package.sh` and the generated
`pyxis-boot`. Nothing here is wired into the Makefile yet, and the old path is
untouched; a later lane switches the build over. Targets **mkosi v25** (uses
`Snapshot=`, `mkosi.sync`, `mkosi.repart/`, `*.chroot` scripts), Debian 13
"trixie", systemd 257 (trixie's; `Upholds=` and `DelegateSubgroup=` need 249/254).

**Nothing in this tree has been booted.** `systemd-analyze verify` passes on the
units (only "binary not found" warnings, as the binaries aren't on the host);
tmpfiles and sysusers parse; scripts pass `bash -n`. mkosi isn't installed on the
dev machine and was not run. Unverified spots are listed at the end.

## Build

```bash
# once: host tools (Ubuntu/Debian host)
sudo apt install pipx bubblewrap debian-archive-keyring dosfstools e2fsprogs \
    mtools python3-pefile systemd-ukify systemd-boot-efi systemd-repart \
    qemu-system-x86 ovmf rsync
pipx install git+https://github.com/systemd/mkosi.git@v25.3   # any v25.x
mkosi --version

# the inputs (as before): cargo build --release, scripts/build-kernel.sh,
# vela (gecko/BUILD_RUNBOOK.md), `npm run build` in pyxis-experience and each app
cd mkosi
mkosi --profile=dev build        # dev image: autologin root, unsigned .ipk, test overlay
mkosi build                      # release image
mkosi qemu                       # boot it (UEFI, virtio); or: qemu via scripts/emulate.sh
```

No sudo anywhere: mkosi uses a user namespace; `mkosi.sync` only reads build
outputs. The image lands in `target/mkosi/pyxis.raw`, packages are cached in
`target/mkosi.cache`. Both image profiles install the rendered
[Pyxis theme](../sounds/README.md) through `sounds/install.sh`. Move the package snapshot
with `mkosi --snapshot=YYYYMMDDTHHMMSSZ`.

## A/B layout (Alpha 7, lane image-ab)

Plan: `docs/internal/pyxis-install-update-recovery-plan.md` sections 1, 4.2, 4.3.
The built disk is GPT: `PYXIS-ESP` (1 GiB), root A `pyxis_<ver>` (3 GiB ext4,
read-only), root B `_empty` (3 GiB, no filesystem; sysupdate writes it),
`pyxis-data` (ext4, 4 GiB in the built image). `mkosi.repart/` has one file per
partition, and 10-root-a.conf records how the slot size was measured.

| Piece | Where |
|---|---|
| UKI name and command line | `mkosi.conf`: `KernelCommandLine=root=PARTLABEL=pyxis_%v ro ...`, `UnifiedKernelImageFormat=pyxis_%v+&c` (`%v` is `mkosi.version`; the tries come from `/etc/kernel/tries`, `system/etc/kernel/tries`, = 3). The partition label is `pyxis_%A` (repart reads `IMAGE_VERSION` from the image's os-release). |
| `/var` on `pyxis-data`, `/etc` overlay, `pyxis.live=1` | `mkosi.images/initrd/`: mkosi's default initrd plus `pyxis-state.service` (initrd), which mounts both under `/sysroot`. `mkosi.conf` uses its output (`Initrds=%O/initrd`). |
| `/home` | symlink to `/var/home`, made in `mkosi.postinst.chroot`; homes by `system/tmpfiles.d/pyxis.conf` |
| sysupdate | `system/sysupdate.d/{50-root,60-uki}.transfer` (-> `/usr/lib/sysupdate.d`); `system/libexec/pyxis-update-config` + `pyxis-update-config.service` turn `/etc/pyxis/update.conf` (`mkosi.sync`) into `/run/sysupdate.d` drop-ins. Packages: `systemd-container` (the only trixie package with systemd-sysupdate, binary `/usr/lib/systemd/systemd-sysupdate`), `gpg` (systemd-pull runs `gpg --verify`; `gpgv` alone fails every check); `systemd-bless-boot` is in `systemd-boot`. |
| health check | `system/libexec/pyxis-health-check`, `pyxis-health-check.service` (`RequiredBy=boot-complete.target`); Evo writes `/run/pyxis/shell-first-paint` (`evo/src/shell/first_paint.rs`) |
| dev profile | `mkosi/dev/`: `dev-usr-overlay` puts writable overlays on `/usr/{bin,sbin,lib,libexec,share,local}` (scratch layer in `/var/lib/pyxis/dev-usr`, wiped each boot), because `--push` writes there and the root is read-only |

Things that wrote under `/usr` or `/etc` at run time: `/etc` writes (shadow,
localtime, hostname, machine-id) land in the overlay and persist; the tmpfiles
`L /usr/share/geckoOS` line was removed (mkosi.sync makes the link), <!-- brand-lint: allow -->
`/etc/pyxis/keys` is made at build time. **Nova and opkg still install apps
under `/usr/pyxis/applications`, which no longer works on the read-only root**;
the `state-move` lane moves that to `/var/lib/pyxis/apps`.

The serial harness's QMP socket path is under the image's directory, which is
longer than the 108 bytes a unix socket allows in a worktree
(`.claude/worktrees/<name>/target/mkosi/.serial-test/run-*/qmp.sock`): hardlink
the image to a short directory and pass `--image` (hardlink again after each
rebuild).

## The install medium (Alpha 7 wave 2, lane iso)

`make iso` (`scripts/build-iso.sh`) writes `target/iso/pyxis-<ver>.iso`, about
2.3 GiB, from `target/mkosi/` (`pyxis.raw`, `pyxis.efi`, `pyxis.vmlinuz`,
`initrd.cpio.zst`) and `target/mkosi-recovery/pyxis-recovery.efi`; in a git
worktree with no `target/` of its own it reads the main checkout's. The version
is the image's (slot A's partition label), not the checkout's `VERSION`.
Environment overrides are in the script's header (`PYXIS_ISO_MKOSI`,
`_RECOVERY`, `_KEYDIR`, `_TOOLS`, `_WORK`, `_DEFAULT`). It needs no root.

**Host tools**: `sfdisk dd e2fsck resize2fs e2label mkfs.vfat mtools cpio xz gpg
objcopy python3` (e2fsprogs, dosfstools, mtools, cpio, xz-utils, gnupg,
binutils), the mkosi tools tree (its `ukify` and `pefile`; the tools tree has
no stub, so the systemd-stub is cut out of the image's own UKI with `objcopy`),
the dev update key in `target/keys/update` (`scripts/pyxis-update-keygen.sh`;
the script refuses a key that is not `system/update/import-pubring.dev.gpg`),
and **xorriso**. With no `xorriso` on `PATH` the script runs
`apt-get download xorriso libisoburn1t64 libburn4t64 libisofs6t64` and
`dpkg-deb -x` into `target/iso-tools/` and sets `LD_LIBRARY_PATH` (checked with
xorriso 1.5.6); `sudo apt install xorriso` does the same job.

**Layout.** GPT (xorriso `-appended_part_as_gpt`): partition 1 is the ISO9660
filesystem (volume label `PYXIS_<VER>`, version upper-cased, `.`/`-` to `_`),
partition 2 a 114 MiB FAT32 ESP, which is also the El Torito UEFI image. A disc
boots through El Torito, a stick through the ESP partition.

| Path | What |
|---|---|
| ESP `/EFI/BOOT/BOOTX64.EFI` | systemd-boot (the tools tree's) |
| ESP `/loader/loader.conf` and `entries/` | `timeout 3`; **Try or install Pyxis** (default, `/EFI/pyxis/live.efi`) and **Pyxis Recovery** (`/EFI/pyxis/recovery.efi`). Type 1 entries with `efi`, so the UKIs under `/EFI/pyxis` are not also auto-listed |
| ISO `/pyxis/` | the signed channel, exactly the update server's layout (`pyxis-update-publish.py`): `pyxis_<ver>.root.raw.xz` (slot A, the whole 3 GiB partition), `.efi`, `.json`, `SHA256SUMS`, `SHA256SUMS.gpg` |
| ISO `/live/root.img` | the live root: slot A copied, `e2fsck`, `resize2fs -M`, truncated, ext4 label `pyxis-live` (about 1.9 GiB) |
| ISO `/EFI/pyxis/pyxis-recovery.efi` | the recovery UKI as a file, for the installer to copy from the mounted medium (the ESP image cannot be mounted on a CD); also `/EFI/BOOT/BOOTX64.EFI` |

**Live root discovery** (one mechanism for disc and stick, because the kernel
does not scan partitions on `/dev/sr0`). The live UKI is built by `ukify` from
the image's own kernel and initrd **plus a second initrd** (`mkosi/live/initrd.extra`,
packed as a newc cpio; the main image's initrd is untouched) and the command
line `root=LABEL=pyxis-live rootfstype=ext4 ro pyxis.live=1 console=...`. The
extra initrd's `pyxis-live-root.service` (WantedBy `initrd-root-device.target`,
only runs with `pyxis.live=1`) runs `initrd-live-root`: wait for a device under
`/dev/disk/by-label/PYXIS_*` (the disc, or the stick's partition 1), mount it
read-only at `/run/pyxis/medium`, and `losetup --read-only` the file
`live/root.img`. udev then publishes `/dev/disk/by-label/pyxis-live`, which the
generated `sysroot.mount` waits for. The existing `initrd-state` live branch
puts `/var` on tmpfs. `/run/pyxis/medium` survives switch-root, so the live
session (and the setup service) read `/run/pyxis/medium/pyxis/` directly.

**Verified** by `scripts/serial-tests/alpha7-live/run.sh` (suite
`alpha7-live.txt`): the ISO booted as `--cdrom` and as `--usb` (a harness
option: xHCI `usb-storage`), and a copy whose default entry is Pyxis Recovery
(patched in the ESP with mtools) reaching Carina's `[carina screen=menu`.

## Layout

| Path | Becomes |
|---|---|
| `system/systemd/system/` | `/usr/lib/systemd/system` (units, `pyxis.slice`, `pyxis-session.target`, drop-ins for `user-runtime-dir@1000` and `tmp.mount`) |
| `system/systemd/system-generators/` | `/usr/lib/systemd/system-generators` (`pyxis-session-user`: drop-ins for a session user other than geckouser) |
| `system/systemd/user/` | `/usr/lib/systemd/user` (`pyxis-audio.target`) |
| `system/systemd/network/` | `/usr/lib/systemd/network` (DHCP on the real NIC) |
| `system/{tmpfiles.d,sysusers.d,sysctl.d}` | `/usr/lib/...` |
| `system/nftables/nftables.conf` | `/etc/nftables.conf` (Debian's `nftables.service` loads it) |
| `system/etc`, `system/pam.d`, `system/pipewire` | `/etc/...` (`session.env`, `os-release`, `opkg.conf`, sudoers, `pyxis-evo` PAM, the second Pulse socket) |
| `system/libexec`, `system/share` | `/usr/libexec/pyxis`, `/usr/share/pyxis` (helpers, shell `user.js`) |
| `mkosi/dev/` | dev profile only: `/etc/pyxis/dev-image`, `allow-unsigned-packages` |
| `mkosi/staging/` (generated) | binaries, vela, Bloom and apps, kernel and modules |

## What pyxis-boot did, in order, and where it went

| # | pyxis-boot / rcS step | Now |
|---|---|---|
| 0 | rcS: mount `/dev/pts`, `/dev/shm`, `/run`, `/tmp` tmpfs, cgroup2 | systemd; `/tmp` options in `tmp.mount.d/10-pyxis.conf` |
| 0 | rcS: apply `/etc/sysctl.d` by hand | `systemd-sysctl` reads `system/sysctl.d/90-pyxis-hardening.conf` (verbatim copy) |
| 0 | rcS: `nft -f /etc/nftables.conf` | `nftables.service` (enabled in `mkosi.postinst.chroot`), `system/nftables/nftables.conf` (verbatim) |
| 0 | rcS: `/run/user/1000` chown 1000, chmod 711, `/tmp/.X11-unix` 1777 | `user-runtime-dir@1000` drop-in (chmod 0711) + `tmpfiles.d/pyxis.conf` (fallback `d 0711`, `.X11-unix`) |
| 1 | `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY`, `GDK_BACKEND`, `QT_QPA_PLATFORM` exports | `/etc/pyxis/session.env` (`EnvironmentFile=`) |
| 2 | set kernel hostname from `/etc/hostname` | systemd |
| 3 | test overlay from virtio disk serial `pyxisin` | `pyxis-test-overlay.service` + `libexec/apply-test-overlay`, dev images only |
| 4 | `start_daemon` / `supervise_daemon` shell loops | systemd `Restart=always`, `RestartSec=1` |
| 5 | `systemd-udevd` standalone, `udevadm trigger/settle` | systemd's own |
| 6 | DHCP on the first NIC with a `device` link (udhcpc + `default.script`) | `systemd-networkd`, `80-pyxis-wired.network` (`Type=ether`, `Kind=!*`) |
| 7 | `shift-daemon` | `pyxis-shift.service` |
| 8 | `echo-daemon` (supervised), wait for socket, chown dir + sock to 1000 | `pyxis-echo.service`: `ExecStartPost=handover ... --parent`; `PYXIS_SHELL_APPS` from `session.env` |
| 9 | `seatd -g video`, `LIBSEAT_BACKEND=seatd` | **logind**: `pyxis-evo.service` has `PAMName=pyxis-evo` (`system/pam.d/pyxis-evo`), `LIBSEAT_BACKEND=logind`. seatd dropped. |
| 10 | `evo --tty-udev` (unsupervised), wait for `wayland-0`, chown 1000, chmod 600 | `pyxis-evo.service` (**now `Restart=always`**), `ExecStartPost=handover wayland-0 ... 0600` |
| 11 | `/run/pyxis/pulse` 1000 0755; pipewire, wireplumber, pipewire-pulse via `setpriv --groups audio`; wait for Pulse socket | `tmpfiles.d` for the dir; user units of the session user (`pyxis-audio.target`; lingering via tmpfiles `f /var/lib/systemd/linger/geckouser`); `pipewire-pulse.conf.d/10-pyxis-apps.conf` shipped; `pyxis-shell` waits for the socket with `handover` |
| 12 | wipe and recreate the shell profile (in memory: it lasts one run), write `user.js` (+ overlay prefs) | `ExecStartPre=+prepare-shell-profile`, `share/shell-user.js`, `share/shell-overlay-user.js` (copied from the heredocs) |
| 13 | geckouser / pyxisapp cache and config dirs | `tmpfiles.d` |
| 14 | `setpriv --reuid=1000 --groups video,render ... vela --kiosk ...` (supervised, guarded by Evo's socket) | `pyxis-shell.service` (`User=geckouser`, `SupplementaryGroups=video render audio`, `libexec/start-shell`); `PartOf=` + `Requires=pyxis-evo` restarts it with Evo |
| 15 | rockhopper (`PYXIS_ENABLE_ROCKHOPPER=1`) | not ported (was opt-in and does nothing) |
| 16 | boot sound on first shell paint | Evo, as the splash opens into the desktop (`evo/src/shell/reveal.rs`) |
| 17 | BusyBox as PID 1, `/etc/inittab`, root bash on tty1/ttyS0 | systemd; consoles from mkosi (`Autologin=yes` in the dev profile) |

`pyxis-session.target` (`WantedBy=graphical.target`) `Wants=` and `Upholds=`
echo, evo and the shell. Dependencies: evo and the shell `Wants`+`After` echo (an
echo restart doesn't kill the desktop); the shell `Requires`+`PartOf` evo.
Restart limits: 10 starts per 120 s, then the unit stays failed (the old loop
gave up after 5 in 2 minutes).

**The session user is geckouser (1000) by default, in a handful of places**,
each marked `session-user`: `sysusers.d`, `tmpfiles.d` (several lines),
`session.env` (`XDG_RUNTIME_DIR`), `pyxis-echo/evo/shell.service`
(`user-runtime-dir@1000`, `user@1000`, `/run/user/1000`, `User=`,
`PYXIS_SHELL_OWNER`), the drop-in's file name `user-runtime-dir@1000.service.d`.
`etc/sudoers.d/pyxis` grants the `sudo` group, which geckouser joins in
`sysusers.d`. Alpha 7 (plan section 3) lets
`/var/lib/pyxis/session-user` (one line, a user name, written by the installer
and first-boot setup) name another account: `libexec/session-user` resolves it
(same rules as `echo/src/session_user.rs`, which a test checks against it), and
the system generator `pyxis-session-user` writes drop-ins that replace the
marked unit lines, a `/run/tmpfiles.d` snippet and an env file that overrides
`session.env`. For the default user the generator writes only what starts that
user's session (`user@1000`, its linger file), so exactly one account runs PipeWire. Not verified on a device: the non-default path
(host-tested only), and the generator needs `/var/lib/pyxis/session-user`
readable when generators run (else the writer must `systemctl daemon-reload`).
The installer still has to put that user in `sudo` (which `sudoers.d/pyxis`
grants) and the `video render audio input` groups the shell needs.
`grep -rn 'session-user\|1000' system/` lists the places.

## Constants a test reads (do not drift)

`echo/src/services/nova.rs` (`the_context_helper_is_configured_with_what_the_rootfs_makes`)
reads **`scripts/create-rootfs.sh`** for `pyxisapp:x:1001:1001:`, `pyxisapp:x:1001:`,
`/home/pyxisapp`, `\nvideo:x:`, `\nrender:x:`, `chmod 711 /run/user/1000`,
`"unix:/run/pyxis/pulse/native"`, `mkdir -p /run/pyxis/pulse` and the 0600 chmod,
and the `max_resumed_crashes` pref. This lane **left create-rootfs.sh alone**, so the
test still passes; `system/sysusers.d/pyxis.conf` carries the same ids. When the
build switches, repoint that test (and `no_profile_can_fall_into_safe_mode`) at
`system/`.

## AppHost cgroups

systemd rejects `Delegate=` on a slice (`systemd-analyze verify`: "not supported
for this unit type"), so `pyxis.slice` only groups accounting, and the delegated
subtree is **`pyxis-echo.service`**: `Delegate=yes`, `DelegateSubgroup=daemon`
(echo itself sits in `.../pyxis-echo.service/daemon`, freeing the unit's cgroup for
AppHost's leaves), and `PYXIS_CGROUP_ROOT=/sys/fs/cgroup/pyxis.slice/pyxis-echo.service`,
the override `apphost.rs` already reads. **So the build works with no Rust change.**
Stopping echo kills the apps (they are in its cgroup tree). Changes worth making
(not done, per brief), in `echo/src/services/apphost.rs`:

- **:61** `DEFAULT_CGROUP_ROOT = "/sys/fs/cgroup/pyxis.slice"` no longer exists as a
  delegated node; make the default `/sys/fs/cgroup/pyxis.slice/pyxis-echo.service`
  or derive it from `/proc/self/cgroup` (the parent of the `daemon` subgroup) so the
  env var is unnecessary.
- **:1171-1175** `cgroup_root()`: same.
- **:1243-1245** `create_dir_all(cgroup_root)` would silently create an unmanaged
  cgroup outside systemd if the path is wrong; fail loudly instead.
- **:1250-1253** the `let _ = fs::write` of `memory.high`, `memory.max`, `pids.max`
  ignore errors, which is exactly what a missing controller looks like; log them.
- **:1254-1256** writes only the launched pid to `cgroup.procs`, after the spawn
  (**:443-444**): anything the helper already forked stays behind. Create the leaf
  before exec (`pre_exec` write of `0` to `cgroup.procs`, or `CLONE_INTO_CGROUP`).
- **:1269-1272** `cleanup_cgroup` uses `remove_dir`, which fails with procs left; write
  `1` to `cgroup.kill` first.
- **:649, :671, :693-699, :798** (`set_cgroup_freeze`, cleanup callers): no change
  needed, they follow `cgroup_root()`.
- Tests at **:1753-1777** use a tempdir root and are unaffected.

## Other Rust/doc places that assume BusyBox init (follow-ups, not this lane)

`echo/src/services/power.rs` (`busybox poweroff/reboot`, header says "no systemd"):
use `systemctl poweroff/reboot`. `network.rs` (header: udhcpc, no NetworkManager)
and `time.rs` (links `/etc/localtime`: fine under systemd). `sound.rs`, `nova.rs`
comments name create-rootfs.sh. The serial harness (`scripts/serial-test.py`,
`rebuild-and-verify.sh`) expects a bash prompt on ttyS0, `/var/log/{echo,evo,vela}.log`
(kept: `StandardOutput=append:`) and `--push`'s boot-time overlay (kept, dev only).

## create-rootfs.sh stages: where each lives

| Stage | Now |
|---|---|
| prepare rootfs / debootstrap / chroot mounts / base packages | mkosi (`mkosi.conf`, `mkosi.conf.d/10-packages.conf`) |
| `stage_opkg` (build, signing-key dir, unsigned marker) | `mkosi.build`; `/etc/pyxis/keys` by tmpfiles; marker in `mkosi/dev/` |
| `stage_rootfs_dirs` | `tmpfiles.d/pyxis.conf`; the `wayland-sessions/pyxis.desktop` stub is **not ported** (nothing reads it) |
| `stage_system_config`: hosts, hostname, locale, tz | mkosi (`Hostname=`, `Locale=`, `Timezone=`) |
| `/etc/fstab` | not needed (systemd mounts; GPT auto-discovery) |
| `/etc/environment` (`XDG_CONFIG_HOME=/etc/pyxis`, ...) | not ported (only affected a console login); `session.env` for the units |
| passwd/group/shadow | `sysusers.d/pyxis.conf` |
| sudoers, os-release, opkg.conf, pipewire conf | `system/etc`, `system/pipewire` (`os-release` is trimmed: no URLs until the domain, D4, exists; `/etc/pyxis/config.toml`, `motd` **not ported**) |
| `stage_busybox_init`, `stage_services` (inittab, rcS, udhcpc script, pyxis-boot) | systemd (table above); BusyBox not shipped |
| sysctl, nftables | `system/sysctl.d`, `system/nftables` |
| `stage_binaries` | `mkosi.sync` (same list; `pyxis-wlctx`, `echo-daemon`, `evo` required) |
| `stage_gecko` | `mkosi.sync` (rsync -aL + strip) |
| `stage_pyxis_smoketest_app` | not ported (opt-in `PYXIS_INCLUDE_TESTAPP`) |
| `stage_bloom_app`, terminal/browser/files/notes/contacts/tasks/settings/installer | `mkosi.sync` (manifests as before) |
| `stage_system_sounds` | `mkosi.sync` runs `sounds/install.sh` |
| `stage_test_fixtures` | `mkosi.sync` |
| `stage_boot_assets` (grub.cfg, kernel, initramfs) | mkosi: custom kernel from `mkosi.sync`, systemd-boot + UKI, mkosi's own initrd (`init.cpio.gz` and GRUB are not used) |
| `stage_userspace_apps` (`apps/*`, prune) | not ported (`apps/` doesn't exist in the tree) |
| `stage_permissions` | tmpfiles, `mkosi.postinst.chroot` (sudoers 0440) |
| `package.sh` (loop devices, GPT, GRUB, root=UUID) | `mkosi.repart/` (ESP + ext4 root), systemd-boot, UKI; `scripts/emulate.sh` replaced by `mkosi qemu` |

## Not yet ported, or unverified

- **Never booted.** Highest risk: Evo under logind (`PAMName`, `LIBSEAT_BACKEND=logind`).
  Fallback if it fails: install `seatd`, add `Requires=seatd.service` and
  `LIBSEAT_BACKEND=seatd` (the proven pyxis-boot path) to a drop-in.
- `user-runtime-dir@1000` and a lingering `user@1000` own `/run/user/1000` now; the
  `0711` chmod and the "echo starts after the mount" ordering are what keep
  Echo's directory and apps' access working. Check `ls -ld /run/user/1000`.
- PipeWire socket activation with the second Pulse address (`unix:/run/pyxis/pulse/native`):
  expected to work; if `pipewire-pulse` doesn't create the second socket, disable
  the `.socket` units and start the services directly.
- The snapshot date, trixie package names (t64 renames, `libdisplay-info2`, no glycin),
  `mkosi` option spellings (`SplitArtifacts=uki,kernel`, `BuildSources=`), and the
  repart `CopyFiles=/boot:/` for a UKI layout are written from memory of the v25 docs.
- A/B slots, `/var` partition, verity, Secure Boot, TPM: alpha 7 and 12.
- Tests that read `create-rootfs.sh` (above); the CLAUDE.md component notes still describe pyxis-boot.
- Release image console login (the old `PYXIS_DEV_IMAGE=0` getty path): mkosi default getty, root locked, no account until alpha 7's installer.
- `shift-daemon` is started but still launches nothing; "Shift as policy layer over systemd" is for a later lane.
