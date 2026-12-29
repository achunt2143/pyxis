#!/usr/bin/env bash
# A test Linux for the Galaxy Book2 (SM-W737V) that runs from memory.
#
#   mkosi/w737-test/build.sh        no root; writes target/w737/stick/
#
# What is in stick/ goes onto the start-up partition of the USB stick as it is:
# EFI/BOOT/BOOTAA64.EFI, the name ARM machines start, is Debian's GRUB; the rest is
# in book2/. It holds the tablet's own firmware: never publish it.
# (One file with everything in it reset the tablet as Linux started.)
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD; here=$root/mkosi/w737-test; work=$root/target/w737; out=$work/out
fw=${W737_FIRMWARE:-/home/andrew/geckos/w737-firmware}
tools=${W737_TOOLS:-$root/target/mkosi-dev/tools}
grub=$work/tools/debs-arm/grub/usr/lib/grub/arm64-efi/monolithic/grubaa64.efi
die() { echo "w737: $*" >&2; exit 1; }
[ -d "$tools/usr" ] || die "no mkosi tools tree in $tools (make image-dev makes one)"
[ -e "$grub" ] || die "no $grub (Debian's grub-efi-arm64-bin or -unsigned, unpacked)"

# The tablet's firmware, under the names the kernel asks for.
tree=$work/firmware-tree; d=$tree/usr/lib/firmware/qcom/sdm850/samsung/w737
rm -rf "$tree"; mkdir -p "$d" "$tree/usr/lib/firmware/ath10k/WCN3990/hw1.0" "$tree/root/.ssh"
for f in qcadsp850.mbn qccdsp850.mbn qcdsp1v2850.mbn qcdsp2850.mbn ipa_fws.elf wlanmdsp.mbn; do
    n=$(find "$fw/FileRepository" -name "$f" | head -n 1)
    [ -n "$n" ] || die "no $f in $fw"
    install -m 644 "$n" "$d/$f"
done
# Radio settings of last resort, if Debian's list doesn't know this tablet.
install -m 644 "$(find "$fw/FileRepository" -name bdwlan.bin | head -n 1)" \
    "$tree/usr/lib/firmware/ath10k/WCN3990/hw1.0/board.bin"
[ -e "$work/ssh-key" ] || ssh-keygen -q -t ed25519 -N '' -C book2-test -f "$work/ssh-key"
install -m 600 "$work/ssh-key.pub" "$tree/root/.ssh/authorized_keys"; chmod 700 "$tree/root/.ssh"

mkdir -p "$out" "$work/cache"
(cd "$here" && mkosi --tools-tree "$tools" --extra-tree "$tree:/" \
    --output-directory "$out" --cache-directory "$work/cache" --workspace-directory "$work" --incremental --force build)
initrd=$out/book2-test.cpio.zst; [ -e "$initrd" ] || initrd=$out/book2-test
[ -s "$initrd" ] || die "mkosi left no image in $out"

dtc -q -I dtb -O dts -o "$work/kernel.dts" "$out/kernel.dtb"
python3 "$here/add-touch.py" "$work/kernel.dts" "$work/book2.dts"
dtc -q -I dts -O dtb -o "$work/book2.dtb" "$work/book2.dts"

s=$work/stick; rm -rf "$s"; mkdir -p "$s/EFI/BOOT" "$s/EFI/debian" "$s/book2"
cp "$grub" "$s/EFI/BOOT/BOOTAA64.EFI"
cp "$here/stick/grub.cfg" "$s/EFI/debian/grub.cfg"
cp "$out/vmlinuz" "$s/book2/linux"
cp "$initrd" "$s/book2/system"
cp "$work/book2.dtb" "$s/book2/touch.dtb"
cp "$out/kernel.dtb" "$s/book2/plain.dtb"
{ printf '# GRUB Environment Block\nnext=1\n'; head -c 1024 /dev/zero | tr '\0' '#'; } | head -c 1024 > "$s/book2/grubenv"
find "$s" -type f -printf '%s  %P\n'
