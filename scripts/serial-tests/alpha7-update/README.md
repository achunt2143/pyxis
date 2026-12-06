# alpha7-update: A/B update, rollback and recovery on one persistent disk

The exit-criterion suite for Alpha 7's update half (plan sections 4 and 6). A
guest reboot ends a harness run (`-no-reboot`), so this is several runs over one
disk and one NVRAM, driven in order by `run.sh`:

| Run | Boots | Checks |
|---|---|---|
| 1-first | A (the built image) | read-only root, `/var` on pyxis-data, `/etc` overlay, health check, entry blessed, Recovery entry present; fetches B |
| 2-updated | B (newest, 3 tries) | booted B, blessed, `/etc` write from run 1 kept, history; fetches C, then forces C's health check to fail |
| (3 boots) | C, three times | each try fails the health check and reboots (not asserted, transcripts kept) |
| 3-rolledback | B again | systemd-boot gave up on C (`+0-3`), `getState` reports the rollback and why; asks for Recovery next boot |
| recovery | Pyxis Recovery | Carina's serial menu: "Boot the other slot" (`recovery.py`) |
| 4-otherslot | C, by one-shot | Recovery's choice booted C, which (now healthy) is blessed |

Each run sources `/var/tmp/a7/versions.env` (`A=`, `B=`, `C=`), pushed by
`run.sh`, so nothing here names a version.
