# w737-install

Pyxis put on a pretend Galaxy Book2 tablet from a stick, and started there. The emulated
ARM machine has the tablet's six disks (UFS, 4096-byte sectors, the real layout with
Windows on the first), a stick that also holds an Intel Pyxis whose partitions have the
same names, a screen drawn in software, and 4 GB. It is not the tablet: none of its chips
are there, so its storage's link errors, graphics, sound, Wi-Fi, touch and the battery are not
tried here.

    scripts/build-w737.sh
    scripts/serial-tests/w737-install/run.sh            # all, about an hour
    scripts/serial-tests/w737-install/run.sh trial|no|screen|errors|install|start|desktop|again|update|own-menu|ssh|live|live-again|live-bad

| Part | What it shows |
|---|---|
| trial | the first line of the stick's menu: Pyxis runs from the stick, the Setup app is clicked through (the pages of `alpha7-install`), its Restart button, and the tablet's own Pyxis with that account. Drawn by this computer's graphics card; the clock starts in 1970 |
| no | the installer without a desktop, and nobody types the words: the tablet is never written to |
| screen | the same on the screen itself, with a keyboard and a mistake in the words; pictures in `target/serial-shots/` |
| errors | a disk that fails one read: the installer stops with nothing changed, and the next start installs with the storage at its slowest |
| install | Windows' partition becomes Pyxis; the recovery partitions, the firmware disks and everything else on the stick stay as they were; the firmware's copy on the stick is right |
| start | the first start with the stick still in: it runs from its own disk and not the stick's Pyxis, the firmware disks can't be written, "Welcome to Pyxis", an account |
| desktop | without the stick: that account's desktop, an app, the logs it kept |
| again | the start menu after a start that never reached the desktop: entry 2, then entry 3 |
| update | "update pyxis" puts the system in again, from the stick and from the tablet's own menu, and the account is still there |
| ssh | "update pyxis" with a build that has SSH: this PC's key opens it, any other key and none are refused |
| live | an update over the network, as Settings does it, into the other system partition. A good one stays; one whose health check fails three times is left again |
| live-again | the same on the disk the last `live` left, without the update from the stick before it |
| live-bad | only its second half, on the disk `live` keeps for it (`target/w737/test/live-bad`, just updated): three starts that are told to fail, then the version from before. The fault is written on the disk: an installed system without `/etc/pyxis/dev-image` ignores what the harness pushes in |

`install` makes the machine anew and is what the others go on from. The emulator's firmware
can't read UFS, so a small disk with a copy of the installed start-up partition starts it;
`again` ends with a start of the installed disk itself, on another bus. What the installer
may erase, and what it counts as a storage error: `scripts/tests/test_w737_install.py`.
