#!/bin/bash
# alpha7-live: boot the install ISO three ways and run the suite.
#   scripts/serial-tests/alpha7-live/run.sh [ISO]
# Output lands in target/iso/live-<way>.{out,serial}.
#   cdrom      the ISO as /dev/sr0           -> alpha7-live.txt
#   usb        the ISO as a USB disk         -> alpha7-live.txt
#   recovery   a copy of the ISO whose loader.conf defaults to "Pyxis Recovery"
#              (patched in the ESP partition with mtools), as a USB disk
#              -> expects Carina's serial menu, `[carina screen=menu`
set -uo pipefail
cd "$(dirname "$0")/../../.."
iso="${1:-$(ls -t target/iso/pyxis-*.iso | head -1)}"
suite=scripts/serial-tests/alpha7-live.txt
rc=0
for way in cdrom usb; do
    scripts/serial-test.py --$way "$iso" --memory 4096 --boot-timeout 400 --timeout 120 \
        --transcript "target/iso/live-$way.serial" --script "$suite" > "target/iso/live-$way.out" 2>&1 || rc=1
    echo "$way: exit $? ($(sed 's/\x1b\[[0-9;]*m//g' "target/iso/live-$way.out" | grep -c '✓') passed, $(sed 's/\x1b\[[0-9;]*m//g' "target/iso/live-$way.out" | grep -c '✗') failed)"
done

# The recovery entry: make it the default in a copy and watch the serial console.
rec=target/iso/recovery-test.iso
cp --reflink=auto "$iso" "$rec"
off=$(sfdisk -J "$rec" | python3 -c 'import json,sys; print([p for p in json.load(sys.stdin)["partitiontable"]["partitions"] if p["type"].startswith("C12A7328")][0]["start"]*512)')
printf 'default pyxis-recovery.conf\ntimeout 1\nconsole-mode keep\neditor no\n' > target/iso/loader.conf.rec
mcopy -o -i "$rec@@$off" target/iso/loader.conf.rec ::/loader/loader.conf
cp /usr/share/OVMF/OVMF_VARS_4M.fd target/iso/ovmf-vars.fd
timeout 150 qemu-system-x86_64 -machine q35 -m 2048 -enable-kvm -cpu host -vga std -display none -serial stdio -monitor none -no-reboot \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file=target/iso/ovmf-vars.fd \
    -device qemu-xhci -drive file="$rec",format=raw,if=none,id=u,readonly=on -device usb-storage,drive=u,bootindex=0 \
    > target/iso/live-recovery.serial 2>&1 < /dev/null
if grep -aq '\[carina screen=menu' target/iso/live-recovery.serial; then echo "recovery: Carina menu seen"; else echo "recovery: NO CARINA MENU"; rc=1; fi
rm -f "$rec"
exit $rc
