# alpha7-install

From the install ISO to a blank disk, then the installed disk booting on its own
(plan `docs/internal/pyxis-install-update-recovery-plan.md` §5).

    make iso
    scripts/serial-tests/alpha7-install/run.sh plain   # no encryption
    scripts/serial-tests/alpha7-install/run.sh luks    # data partition LUKS2
    scripts/serial-tests/alpha7-install/run.sh clicks       # by clicks, no encryption
    scripts/serial-tests/alpha7-install/run.sh clicks-luks  # by clicks, LUKS2

1. `1-live.txt`, booted from the ISO (`--cdrom`) with a fresh 24 GiB disk:
   live mode, Bloom opened the installer by itself, `listDisks`, the medium and
   a wrong typed model are refused, then `install` (account `ada`, Europe/London,
   `gb` keyboard; passphrase `correct horse battery` for `luks`) through
   `echo-cli` as root, waiting for `SetupFinished`, and the disk's GPT and data
   filesystem checked. The NVRAM is kept: `bootctl install` put the EFI entry
   in it.
2. `2-installed.txt`, the disk alone with that NVRAM (and, for `luks`, the
   passphrase answered at the initrd's prompt): slot A booted, `/var` on the
   data partition (or `/dev/mapper/pyxis-data`), `ada` is the session user and
   the shell runs as her, the timezone and keyboard took, both boot entries,
   the health check passed.

`plain` and `luks` drive the service from the shell, which also checks its
refusals (the medium, a wrong model). `clicks` and `clicks-luks` run
`1-live-clicks.txt` instead: every page of the installer clicked and typed into
over the virtio tablet and keyboard (Install, Next, the `gb` layout, the blank
disk's row, the encryption toggle and passphrase, name and password, London,
the model typed back, Finish), then its Restart button, which ends the run. The
shell only waits and looks (`listDisks` for the blank disk's row,
`SetupFinished`), and shots `click-*.png` show each page. The coordinates were
measured in the setup dev server at the maximized window's client size,
1280x667 at 0,68 (`FRAME` prints the window's frame); a layout change to the
installer's pages needs them measured again.

On this host's QEMU (10.2.1) the Restart click is often lost: `bootctl
install` writes an EFI variable, and an EFI variable write while the guest
draws makes QEMU kill the guest's GL contexts (`eglMakeCurrent failed:
EGL_BAD_ACCESS` in the output), so the window freezes or the screen goes black.
`run.sh` then says so, lets the harness power off, and boots the installed
disk as usual; any other missing restart fails the run. Output:
`target/a7-install/<kind>/`.
