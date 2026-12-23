#!/bin/bash
# alpha7-recovery: Recovery's own actions, on one persistent disk and NVRAM.
# Everything lands in target/a7-recovery. See README.md.
#
#   scripts/serial-tests/alpha7-recovery/run.sh [FROM_STAGE]
#
# Stages: disk seed fail2 fail3 recover1 after-reset recover2 after-erase first-boot.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../.."
here=scripts/serial-tests/alpha7-recovery
out=target/a7-recovery
disk=$out/disk.qcow2
nv=$out/nvram.fd
usb=$out/usb.img
A="$(cat VERSION)"
stages=(disk seed fail2 fail3 recover1 after-reset recover2 after-erase first-boot)
from="${1:-disk}"
go=0
log() { echo "[alpha7-recovery $(date +%T)] $*"; }
mkdir -p "$out/push"
printf 'A=%s\n' "$A" > "$out/push/env"

harness() {  # harness NAME ARGS...: one run over the disk, transcript kept
    local name=$1; shift
    scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" \
        --push "$out/push/env:/var/tmp/a7r/env" \
        --transcript "$out/$name.serial" "$@"
}

# A boot of A that fails its health check and restarts (which ends the run).
failing_boot() {
    harness "$@" --boot-timeout 400 --timeout 500 -c 'cat /proc/cmdline; sleep 400; echo NOT-RESTARTED' || true
    # Since alpha 8 the restart can come before the serial shell does, so which root
    # it was is printed only when the shell got that far; the restart is the check.
    grep -ao "root=PARTLABEL=pyxis_[^ ]*" "$out/$1.serial" | head -1 || true
    grep -aq "reboot: Restarting system" "$out/$1.serial" || { echo "$1: the boot did not restart"; exit 1; }
    if grep -aq NOT-RESTARTED "$out/$1.serial"; then echo "$1: the boot did not fail"; exit 1; fi
}

for stage in "${stages[@]}"; do
    [ "$stage" = "$from" ] && go=1
    [ "$go" = 1 ] || continue
    log "stage $stage"
    case "$stage" in
    disk)
        [ -f target/mkosi/pyxis.raw ] || { echo "no target/mkosi/pyxis.raw (make image-dev)"; exit 1; }
        rm -f "$disk" "$nv" "$usb"
        qemu-img convert -O qcow2 target/mkosi/pyxis.raw "$disk"
        # A FAT stick with no partition table, as many are.
        mkfs.vfat -n PYXISUSB -C "$usb" 262144 > /dev/null
        echo keep-home > "$out/push/keep-me.txt"
        echo keep-note > "$out/push/keep-note.txt"
        echo reset-me > "$out/push/reset-marker"
        : > "$out/push/health-fail" ;;
    seed)
        # First boot of A, with files in the home, an app's data and /etc, and
        # the dev image's forced health failure: try 1 of 3.
        failing_boot seed \
            --push "$out/push/keep-me.txt:/var/home/geckouser/keep-me.txt" \
            --push "$out/push/keep-note.txt:/var/lib/pyxis/data/org.pyxis.notes/keep-note.txt" \
            --push "$out/push/reset-marker:/etc/pyxis/a7-reset-marker" \
            --push "$out/push/health-fail:/etc/pyxis/health-fail" ;;
    fail2) failing_boot fail2 ;;
    fail3) failing_boot fail3 ;;
    recover1)
        # No one-shot was set: A is out of tries, so systemd-boot starts Recovery.
        python3 "$here/carina.py" "$disk" "$nv" "$out/recover1.serial" --usb "$usb" \
            menu=6 choice=1 log= choice=b \
            menu=3 done= \
            menu=2 confirm=y done= \
            menu=4 choice=@PYXISUSB done= \
            "menu=1" "choice=@$A" exit=bootslot
        grep -aq 'screen=log title="Last time Pyxis started"' "$out/recover1.serial" ||
            { echo "Read the logs showed no log"; exit 1; }
        log "the USB drive:"
        mdir -i "$usb" -/ :: | tee "$out/usb.list"
        backup=$(mdir -i "$usb" -b :: | grep -o 'Pyxis-backup-[0-9-]*' | head -1)
        [ -n "$backup" ] || { echo "no Pyxis-backup folder on the drive"; exit 1; }
        mtype -i "$usb" "::/$backup/home/geckouser/keep-me.txt" | grep -q keep-home ||
            { echo "keep-me.txt was not copied"; exit 1; }
        mtype -i "$usb" "::/$backup/app-data/org.pyxis.notes/keep-note.txt" | grep -q keep-note ||
            { echo "the app's data was not copied"; exit 1; }
        log "COPIED-TO-USB $backup" ;;
    after-reset) harness after-reset --timeout 600 --script "$here/after-reset.txt" ;;
    recover2)
        python3 "$here/carina.py" "$disk" "$nv" "$out/recover2.serial" \
            menu=8 "typed=erase everything" done= \
            menu=9 exit=reboot ;;
    after-erase) harness after-erase --timeout 600 --script "$here/after-erase.txt" ;;
    first-boot) harness first-boot --timeout 600 --script "$here/first-boot.txt" ;;
    esac
done
log "done"
