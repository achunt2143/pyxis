#!/bin/bash
# alpha7-luks: boot a dev image whose pyxis-data partition is LUKS2.
#
#   scripts/serial-tests/alpha7-luks/run.sh [FROM_STAGE]
#
# Stages: convert unlock wrong again. `convert` needs the dev image in
# target/mkosi (make image-dev, built with this lane's initrd and cryptsetup)
# and no root: it boots that image in QEMU, formats a spare disk's data
# partition with data-luks in the guest and copies /var onto it. Everything
# lands in target/alpha7-luks (never /tmp, which is RAM).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../.."
here=scripts/serial-tests/alpha7-luks
out=target/alpha7-luks
pass=pyxis-luks-test
disk=target/serial-disks/luks-boot.qcow2
nv=$out/nvram.fd
stages=(convert unlock wrong again)
from="${1:-convert}"
go=0
mkdir -p "$out"
log() { echo "[alpha7-luks $(date +%T)] $*"; }

for stage in "${stages[@]}"; do
    [ "$stage" = "$from" ] && go=1
    [ "$go" = 1 ] || continue
    log "stage $stage"
    case "$stage" in
    convert)
        [ -f target/mkosi/pyxis.raw ] || { echo "no target/mkosi/pyxis.raw (make image-dev)"; exit 1; }
        rm -f "$disk" "$nv"
        scripts/serial-test.py --disk blank:12G:luks-boot --keep-disk --timeout 600 \
            --transcript "$out/convert.serial" --script "$here/1-convert.txt" ;;
    unlock)
        # The prompt reaches ttyS0 before any shell: the harness answers it.
        scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" --timeout 300 \
            --boot-answer "try 1 of 3=$pass" \
            --transcript "$out/unlock.serial" --script "$here/2-unlock.txt" ;;
    wrong)
        # Three wrong passphrases: the initrd gives up and the counted boot
        # restarts (QEMU's -no-reboot ends the run there).
        scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" \
            --boot-answer "try 1 of 3=wrong-one" --boot-answer "try 2 of 3=wrong-two" \
            --boot-answer "try 3 of 3=wrong-three" --boot-watch "restarting" \
            --transcript "$out/wrong.serial"
        grep -aq 'did not unlock' "$out/wrong.serial" || { echo "FAIL: no refusal in the transcript"; exit 1; }
        ! grep -aq "$pass" "$out/wrong.serial" || { echo "FAIL: the passphrase was echoed"; exit 1; }
        echo "WRONG-REFUSED" ;;
    again)
        # Right after wrong: a second boot asks again, and the right one works.
        scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" --timeout 300 \
            --boot-answer "try 1 of 3=bad" --boot-answer "try 2 of 3=$pass" \
            --transcript "$out/again.serial" --script "$here/2-unlock.txt" ;;
    esac
done
log "done"
