# alpha7-luks: an encrypted pyxis-data, end to end, rootless

Contract: `docs/internal/pyxis-install-update-recovery-plan.md` section 5.3.

    scripts/serial-tests/alpha7-luks/run.sh [FROM_STAGE]

Needs `target/mkosi/pyxis.raw` from `make image-dev` built with this lane's
initrd (`cryptsetup-bin`, `dmsetup`, `data-luks`, `initrd-luks`) and, for the
last stage, `target/mkosi-recovery/pyxis-recovery.efi` (`mkosi/recovery/build.sh
--dev`). No root. Everything is under `target/alpha7-luks`.

| Stage | What it does |
|---|---|
| `convert` | copies the image (sparse), renames the copy's partition labels so they do not clash, boots the original with the copy as a second disk, runs `data-luks format` on the copy's partition 4 in the guest (asserts LUKS2, argon2id, memory <= 524288 KiB, ext4 labelled pyxis-data inside), copies `/var` onto it, closes it, and gives the copy its labels back. Test passphrase: `pyxis-luks-test`. |
| `unlock` | boots only the copy. The initrd asks on ttyS0 (`try 1 of 3`), the harness answers (`--boot-answer`), then asserts `/var` is `/dev/mapper/pyxis-data`, the partition is `crypto_LUKS`, `/etc` overlays on it, and echo, evo and the shell come up. |
| `wrong` | puts a boot counter back on the UKI (mtools), answers three wrong passphrases, and expects the restart message (`--boot-watch restarting`; QEMU's `-no-reboot` ends the run). A blessed boot gets the emergency shell instead, as designed. |
| `again` | one wrong, then the right passphrase: boots as `unlock`. |
| `carina` | Pyxis Recovery over the LUKS disk: "Check my files" asks for the passphrase on the serial mirror, refuses a wrong one, accepts the right one, runs e2fsck, closes. |

The initrd's prompt reaches the serial console because `initrd-luks` starts a
`systemd-tty-ask-password-agent --console=/dev/ttyS0` for every `console=`
other than the last (`/dev/console`, the screen, has systemd's own agent).

## Known gaps

- The typed answer is echoed on ttyS0 (seen in `unlock.serial` and
  `wrong.serial`) even with `--echo=no`; the screen console was not checked.
  The unlock itself is unaffected, but a serial observer sees the passphrase.
