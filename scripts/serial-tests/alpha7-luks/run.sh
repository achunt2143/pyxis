#!/bin/bash
# alpha7-luks: boot a dev image whose pyxis-data partition is LUKS2.
#
#   scripts/serial-tests/alpha7-luks/run.sh [FROM_STAGE]
#
# Stages: convert unlock wrong again carina. `convert` needs the dev image in
# target/mkosi (make image-dev, built with this lane's initrd and cryptsetup)
# and no root: it boots that image in QEMU, formats the copy's data
# partition with data-luks in the guest and copies /var onto it. Everything
# lands in target/alpha7-luks (never /tmp, which is RAM).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../.."
here=scripts/serial-tests/alpha7-luks
out=target/alpha7-luks
pass=pyxis-luks-test
disk=$out/boot.raw
nv=$out/nvram.fd
stages=(convert unlock wrong again carina)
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
        # A sparse copy: same GPT, ESP, UKIs and root A, so the guest only has to
        # replace partition 4 (the image has no sfdisk).
        cp --sparse=always target/mkosi/pyxis.raw "$disk"
        # While both disks are in the guest their partition labels would clash
        # (the initrd would pick the copy's pyxis-data): rename the copy's, and
        # give it back its own after the guest is done.
        mapfile -t names < <(sfdisk -J "$disk" | python3 -c 'import json,sys; [print(p["name"]) for p in json.load(sys.stdin)["partitiontable"]["partitions"]]')
        for n in 1 2 3 4; do sfdisk --quiet --part-label "$disk" "$n" "copy-$n"; done
        sfdisk --quiet --disk-id "$disk" 0x$(openssl rand -hex 4) 2>/dev/null || true
        scripts/serial-test.py --disk "$disk" --timeout 600 \
            --transcript "$out/convert.serial" --script "$here/1-convert.txt"
        for n in 1 2 3 4; do sfdisk --quiet --part-label "$disk" "$n" "${names[$((n - 1))]}"; done
        sfdisk -J "$disk" | grep '"name"' ;;
    unlock)
        # The prompt reaches ttyS0 before any shell: the harness answers it.
        scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" --timeout 300 \
            --boot-answer "try 1 of 3=$pass" \
            --transcript "$out/unlock.serial" --script "$here/2-unlock.txt" ;;
    wrong)
        # Three wrong passphrases: the initrd gives up and the counted boot
        # restarts (QEMU's -no-reboot ends the run there). Only a boot whose
        # UKI still has a counter restarts (a blessed one gets the emergency
        # shell, as designed), and the earlier runs blessed it: put a counter back.
        uki=$(mdir -b -i "$disk@@1048576" ::/EFI/Linux | grep -i '/pyxis_.*\.efi$' | head -1)
        base=${uki%%+*}; base=${base%.efi}
        [ "$uki" = "$base+3.efi" ] || mren -i "$disk@@1048576" "$uki" "$base+3.efi"
        scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" \
            --boot-answer "try 1 of 3=wrong-one" --boot-answer "try 2 of 3=wrong-two" \
            --boot-answer "try 3 of 3=wrong-three" --boot-watch "restarting" \
            --transcript "$out/wrong.serial"
        # (pyxis-state's own "did not unlock" lines go to tty0, not serial.)
        [ "$(grep -ac 'Passphrase for your Pyxis files' "$out/wrong.serial")" = 3 ] || { echo "FAIL: not exactly three prompts"; exit 1; }
        # KNOWN GAP (README): the typed answer is echoed on ttyS0 by the guest's tty.
        grep -aq "wrong-" "$out/wrong.serial" && echo "NOTE: typed text echoed on serial (known gap)"
        echo "WRONG-REFUSED" ;;
    again)
        # Right after wrong: a second boot asks again, and the right one works.
        scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" --timeout 300 \
            --boot-answer "try 1 of 3=bad" --boot-answer "try 2 of 3=$pass" \
            --transcript "$out/again.serial" --script "$here/2-unlock.txt" ;;
    carina)
        # Pyxis Recovery over the LUKS disk (the rebuilt recovery UKI, mkosi/recovery/build.sh
        # --dev): a copy whose ESP holds only the recovery entry, so it is what boots.
        cp --sparse=always "$disk" "$out/recovery.raw"
        e="$out/recovery.raw@@1048576"
        mdir -b -i "$e" ::/EFI/Linux | grep -i '/pyxis_.*\.efi$' | while read -r f; do mdel -i "$e" "$f"; done
        mcopy -o -i "$e" target/mkosi-recovery/pyxis-recovery.efi ::/EFI/Linux/pyxis-recovery.efi
        "$here/carina-fsck.py" "$out/recovery.raw" "$pass" "$out/carina.serial" ;;
    esac
done
log "done"
