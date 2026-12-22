# Pyxis Recovery (Carina): the recovery UKI

A second, tiny image next to the system's. It builds **one file**,
`target/mkosi-recovery/pyxis-recovery.efi`: a unified kernel image whose
initrd is the whole recovery system (`Format=uki`), under 64 MB, with no Gecko,
no Bloom, no Evo and no root partition of its own. Its menu is `carina/` (Slint
on linuxkms, plus a numbered mirror on the serial console). Contract:
`docs/internal/pyxis-install-update-recovery-plan.md` §6.

Owned by the `carina` lane: nothing outside `mkosi/recovery/` and `carina/` is
edited by it. The main image only copies the output (below).

## Build

Same host tools as `../README.md` (mkosi v25, bubblewrap, systemd-ukify, ...).
No sudo.

```bash
# the system's kernel, where mkosi.sync looks: target/boot/vmlinuz-pyxis and
# target/kernel-modules/ (scripts/build-kernel.sh makes both; a fresh worktree
# copies them from the checkout that built it)
mkosi/recovery/build.sh --dev     # dev recovery: shell without a password, unsigned media, serial shell
mkosi/recovery/build.sh           # release recovery
PYXIS_TOOLS_TREE=target/mkosi/tools mkosi/recovery/build.sh   # reuse the main image's tools tree
```

`build.sh` fails if the UKI is over 64 MiB. Output, cache and build state are
`target/mkosi-recovery{,.cache,.build}`; nothing goes to `/tmp` (it is RAM).

`mkosi.build.chroot` builds `pyxis-carina` **inside the image's chroot**, with
rustup's toolchain (Debian's rustc is too old for Slint), against trixie's own
glibc and libinput/libxkbcommon/libudev. That is on purpose: a host-built
binary on Ubuntu 26.04 links `atan2f@GLIBC_2.43`, which trixie (2.41) lacks, so
it would not start. It builds `carina` alone, in a throw-away workspace, so the
Smithay dependency tree of the real workspace is not fetched.

## How the main image gets it as "Pyxis Recovery"

`install-into-esp.sh ESP_ROOT [UKI]` copies the UKI to
`ESP_ROOT/EFI/Linux/pyxis-recovery.efi` and refuses one over 64 MiB. The main
image's `mkosi.finalize` (lane `image-ab`) calls it with `"$BUILDROOT/efi"`, so
the repart `CopyFiles=/efi:/` puts it on the ESP with the slot UKIs. Nothing
else is needed:

- **Title.** systemd-boot builds the menu entry from the UKI's own os-release;
  ours (`rootfs/usr/lib/os-release`) says `PRETTY_NAME="Pyxis Recovery"`.
- **Not a slot.** The file name has a hyphen (`pyxis-recovery.efi`), the slots
  are `pyxis_<ver>[+N-M].efi`. Neither Carina's slot list nor the update
  service's slot logic matches it, and `sysupdate`'s `InstancesMax=2` leaves it
  alone (its `MatchPattern` is `pyxis_@v`).
- **Last in the menu, first when it matters.** systemd-boot sorts entries with
  no boot tries left *after* every other entry, then by sort key. The recovery
  entry has no counter, so when both slots have used up their tries it is the
  first entry left standing and is what the loader falls to: the "automatic
  after both slots fail" way in. While a slot still has tries, `SORT_KEY=
  zz-pyxis-recovery` sorts it after the slots (whose key is `pyxis`), so it is
  never the default of a healthy system.
- **Held key.** systemd-boot shows its menu when a key is held at start, or
  when `loader.conf` says `timeout`. That is the image's `loader.conf`
  (lane `image-ab`); recovery adds nothing.

Updates: a new release ships a new `pyxis-recovery.efi` with the same version
as its root image; the update service (or `sysupdate`) replaces it by name like
any file (a `70-recovery.transfer` of type `regular-file`, `InstancesMax=1`, is
the natural follow-up; not written here: the transfers are the `image-ab`
lane's).

## What is in it

`mkosi.conf`: systemd (udev, journald, `bootctl`), bash and coreutils,
util-linux (`lsblk`, `mount`, `wipefs`, `blkdiscard`) and `fdisk` (`sfdisk`),
e2fsprogs, cryptsetup, xz-utils, gpgv, nano, and the screen's libraries
(libinput, xkbcommon, fontconfig, Lato and DejaVu). `rootfs/` is laid over it:

| Path | What |
|---|---|
| `usr/lib/os-release` | the entry's name and sort key |
| `usr/lib/systemd/system/pyxis-carina.service` | runs the launcher on tty1, restarts it forever |
| `usr/libexec/pyxis-recovery/launch` | picks screen and/or serial, runs a root shell on tty1 when carina exits 42 |
| `etc/systemd/system/*` -> `/dev/null` | no getty, no network, no time sync |
| `etc/systemd/journald.conf.d` | volatile journal |

`mkosi.sync` stages the system's kernel (and its modules) and the public
signing keys (`system/update/import-pubring*.gpg`, once the `publish` lane has
made them) into `/usr/lib/pyxis-recovery/keys/`. With no key a release
recovery refuses every signed drive ("no key to check install files with").

The UKI's command line carries `pyxis.recovery=1`; the dev profile adds
`pyxis.recovery.dev=1` (root shell without a password),
`pyxis.recovery.unsigned=1` (unsigned install media) and
`pyxis.recovery.shell=serial` (shell on the serial console, for the harness).
A release build has none of them.

## Kernel features Recovery needs

Recovery boots the **system's** kernel. As built on 2026-12-05
(`target/kernel/linux-7.0.1/.config`) it lacks several things Recovery's menu
depends on; they belong in `scripts/build-kernel.sh`'s `ensure_y` list (not in
this lane):

| Option | Why |
|---|---|
| `CONFIG_USB_STORAGE`, `CONFIG_USB_UAS` | "copy to USB", "reinstall from USB": no USB drive shows up without them |
| `CONFIG_BLK_DEV_NVME` | the internal disk on most current laptops |
| `CONFIG_DM_CRYPT`, `CONFIG_CRYPTO_XTS`, `CONFIG_CRYPTO_AES` (+ `_NI_INTEL`) | unlocking a LUKS2 data partition (wave 2) |
| `CONFIG_DRM_VIRTIO_GPU` is already `y`; i915/amdgpu are not | on real hardware the screen runs on simpledrm/efifb (`SYSFB_SIMPLEFB=y`) until alpha 9 |

## Not verified on a device

See the hand-over in `docs/` of the carina commit message and the notes
folder: the UKI is built and its size checked; booting it under QEMU+OVMF is
described there with what was and was not seen.
