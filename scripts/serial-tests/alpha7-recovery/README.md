# alpha7-recovery: Pyxis Recovery's own actions

The exit-criterion suite for Recovery (plan section 6), on one persistent disk
and NVRAM, driven in order by `run.sh`. Needs `target/mkosi/pyxis.raw` from
`make image-dev` (Recovery's UKI is on its ESP). Output: `target/a7-recovery/`.

    scripts/serial-tests/alpha7-recovery/run.sh [FROM_STAGE]

| Stage | Boots | Checks |
|---|---|---|
| disk | - | a fresh qcow2 of the image and a 256 MiB FAT stick (no partition table) |
| seed | A, try 1 of 3 | pushes a file into the home, one into Notes' data, an `/etc` marker, and `/etc/pyxis/health-fail` (dev images: the health check fails and restarts) |
| fail2, fail3 | A, tries 2 and 3 | each fails its health check and restarts |
| recover1 | Pyxis Recovery, **with no one-shot set** | A is out of tries, so systemd-boot starts Recovery by itself. Over Carina's serial mirror (`carina.py`): Read the logs (last start), Check and repair my files, Reset Pyxis keeping my files, Copy my files to the stick, Start another version (A). The stick is read on the host: `Pyxis-backup-<date>/home/geckouser/keep-me.txt` and `app-data/org.pyxis.notes/keep-note.txt` |
| after-reset | A, by Recovery's one-shot | the three earlier starts each logged the forced failure; the home file and the app's data kept; the `/etc` marker and `health-fail` gone; healthy, blessed, the shell up; asks for Recovery next start |
| recover2 | Pyxis Recovery, by one-shot | Erase everything (the typed phrase), then Restart |
| after-erase | A | `/var` is a fresh data partition, the files are gone, healthy, the shell up |
| first-boot | A | the dev marker removed (a whiteout in the `/etc` overlay), so with no account this is first boot: after a shell restart Bloom opens "Welcome to Pyxis" by itself; `install` is refused; `createAccount` makes `ada` the session user with a password hash, writes the zone and layout; the mode is then `installed` and a second account is refused |

`carina.py DISK NVRAM TRANSCRIPT [--usb IMG] STEP...` takes steps `KIND=REPLY`
(`menu=2`, `confirm=y`, `choice=@TEXT`, `typed=erase everything`, `done=`,
`exit=reboot`) and fails on the first screen that isn't the one expected, or a
`done` screen without `[carina result=ok]`.

Things to know:

- The forced failure has to be in place before the first start's health check
  (it fails within 3 s), so it and the test files are `--push`ed, not written
  from the shell.
- A reset clears `/etc`, so the next start has a new machine id, and
  `journalctl` reads only the current machine's journal: look at earlier starts
  with `journalctl -D /var/log/journal/<old id>`.
- After an erase every app's data folder comes back, empty: Bloom's desktop
  search makes one per app at start-up.
