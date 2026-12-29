#!/usr/bin/env bash
# Starts target/w737/stick/ in an ARM machine, from a pretend copy of the Pyxis
# stick: a USB disk whose first partition is PYXIS-ESP. No tablet hardware in it,
# so most checks say no; what it shows is that the menu, the screen messages and the
# notes work.
#
#   emulate.sh [SECONDS] [TRY]     TRY: which menu entry the stick is set to
#
# Screen pictures land in target/w737/emu-TRY/ every few seconds.
set -euo pipefail
cd "$(dirname "$0")/../../target/w737"; export PATH=$PATH:/sbin:/usr/sbin
q=$PWD/tools/root; try=${2:-1}; d=emu-$try; rm -rf "$d"; mkdir "$d"; img=$d/stick.img
truncate -s 1100M $img
printf 'label: gpt\nstart=2048, size=1048576K, type=uefi, name="PYXIS-ESP"\n' | sfdisk -q $img
mkfs.vfat -F 32 -n PYXIS-ESP --offset 2048 $img 1048576 > /dev/null 2>&1
export MTOOLS_SKIP_CHECK=1
mcopy -s -i $img@@1M stick/EFI stick/book2 ::/
echo "intel file, must survive" > $d/keep.txt; mcopy -i $img@@1M $d/keep.txt ::/EFI/BOOT/BOOTX64.EFI
mcopy -i $img@@1M $d/keep.txt ::/book2/emulator
{ printf '# GRUB Environment Block\nnext=%s\n' "$try"; head -c 1024 /dev/zero | tr '\0' '#'; } | head -c 1024 > $d/env
mcopy -o -i $img@@1M $d/env ::/book2/grubenv
# BAD=part: as if an earlier start had stopped at that part.
if [ -n "${BAD:-}" ]; then
    mmd -i $img@@1M ::/book2-logs ::/book2-logs/1; echo "$BAD" > $d/bad; mcopy -i $img@@1M $d/bad ::/book2-logs/1/last-part.txt
fi
cp "$q/usr/share/AAVMF/AAVMF_VARS.fd" $d/vars.fd
timeout "${1:-420}" "$q/usr/bin/qemu-system-aarch64" -L "$q/usr/share/qemu" -M virt -cpu cortex-a72 \
    -accel tcg,thread=multi -smp 4 -m 4096 -display none -serial file:$d/serial.log \
    -monitor unix:$d/mon,server=on,wait=off -device ramfb \
    -drive if=pflash,format=raw,readonly=on,file="$q/usr/share/AAVMF/AAVMF_CODE.no-secboot.fd" \
    -drive if=pflash,format=raw,file=$d/vars.fd \
    -device qemu-xhci -drive if=none,id=s,format=raw,file=$img -device usb-storage,drive=s,bootindex=0 \
    -device usb-kbd -netdev user,id=n -device virtio-net-pci,netdev=n,romfile= &
vm=$!
python3 - "$d" "$vm" <<'P' || true
import os, socket, sys, time
d, vm = sys.argv[1], int(sys.argv[2]); n = 0
while os.path.exists(f"/proc/{vm}") and n < 100:
    time.sleep(3)
    try:
        s = socket.socket(socket.AF_UNIX); s.connect(d + "/mon"); s.settimeout(2)
        s.sendall(f"screendump {d}/screen-{n:02}.ppm\n".encode())
        if n > 25: s.sendall(b"sendkey a\n")  # something for the hands-on step to record; time.sleep(0.3); s.close()
    except OSError: pass
    n += 1
P
wait $vm || [ $? = 124 ]
