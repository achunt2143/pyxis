# alpha7-install

From the install ISO to a blank disk, then the installed disk booting on its own
(plan `docs/internal/pyxis-install-update-recovery-plan.md` §5).

    make iso
    scripts/serial-tests/alpha7-install/run.sh plain   # no encryption
    scripts/serial-tests/alpha7-install/run.sh luks    # data partition LUKS2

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

The install is driven through the service, not by clicking the app: the app's
pages are covered by its own tests in pyxis-experience; this suite shows the
window opens (`install-welcome.png`) and that the service does what the pages
ask. Output: `target/a7-install/<plain|luks>/`.
