#!/usr/bin/env bash
# Pyxis for the Samsung Galaxy Book2 tablet (SM-W737V): what a USB stick needs to start
# it there, to try it and to install it on the tablet's own storage. The stick keeps
# everything else it has.
#
#   scripts/build-w737.sh                 no root; about 12 minutes
#   W737_KEEP_IMAGE=1 scripts/build-w737.sh   the same system, everything else again
#   W737_SSH=1 scripts/build-w737.sh          with SSH for root, for this PC's key only
#   W737_VERSION=0.8.0-alpha8.1 scripts/build-w737.sh   a newer version, to offer as an update:
#                                         target/w737/medium/pyxis/ is its signed channel
#   W737_NOTES="..."                          what Settings says is new in it
#   scripts/w737-stick.sh /dev/disk/by-id/usb-...   adds it to a stick
#
# The ARM parts have to be built first (Makefile, image-arm64-dev). It is the ARM dev
# image with the tablet's firmware (mkosi/mkosi.conf.d/40-w737.conf). GRUB starts it
# with separate files, because a single EFI file resets this tablet (stage 1).
# Out comes target/w737/install/: EFI/ and pyxis-tablet/, as they go on the stick's start-up
# partition, and target/w737/medium/: the system that runs from the stick, and the signed
# files the Setup app installs (as on the Intel one, scripts/build-iso.sh).
# It holds Samsung's and Qualcomm's files: never publish anything of target/w737/.
set -euo pipefail
cd "$(dirname "$0")/.."; root=$PWD; work=$root/target/w737; parts=$work/pyxis; out=$work/install; img=$work/mkosi
export PATH=$PATH:/usr/sbin:/sbin
fw=${W737_FIRMWARE:-/home/andrew/geckos/w737-firmware}
grub=$work/tools/debs-arm/grub/usr/lib/grub/arm64-efi/monolithic/grubaa64.efi
objcopy=${PYXIS_OBJCOPY:-$(command -v aarch64-linux-gnu-objcopy || echo "$HOME/.mozbuild/clang/bin/llvm-objcopy")}
die() { echo "build-w737: $*" >&2; exit 1; }
[ -e "$grub" ] || die "no $grub (Debian's grub-efi-arm64-unsigned, unpacked)"
for t in "$objcopy" fdtput fdtget debugfs cpio xz; do command -v "$t" > /dev/null || die "missing: $t"; done

if [ -z "${W737_KEEP_IMAGE:-}" ]; then
    # The names the tablet's description asks for.
    tree=$work/pyxis-firmware/usr/lib/firmware; d=$tree/qcom/sdm850/samsung/w737
    rm -rf "$work/pyxis-firmware"; mkdir -p "$d" "$tree/ath10k/WCN3990/hw1.0"
    find_fw() { local n; n=$(find "$fw/FileRepository" -name "$1" | head -n 1); [ -n "$n" ] || die "no $1 in $fw"; echo "$n"; }
    for f in qcadsp850.mbn qccdsp850.mbn qcdsp1v2850.mbn qcdsp2850.mbn ipa_fws.elf wlanmdsp.mbn qcvss850.mbn qcdxkmsuc850.mbn; do
        n=$(find_fw "$f"); install -m 644 "$n" "$d/$f"
    done
    # The graphics chip's own two programs are the same on every tablet, and free to pass on.
    for f in a630_sqe.fw a630_gmu.bin; do
        zstd -dcq "/usr/lib/firmware/qcom/$f.zst" > "$tree/qcom/$f" || die "no $f on this PC (linux-firmware)"
    done
    n=$(find_fw bdwlan.bin); install -m 644 "$n" "$tree/ath10k/WCN3990/hw1.0/board.bin"

    scripts/strip-vela-arm64.sh
    mkdir -p "$img" "$work/mkosi.cache"
    tools=(); [ -d target/mkosi-dev/tools/usr ] && tools=(--tools-tree ../target/mkosi-dev/tools)
    ssh=()
    if [ -n "${W737_SSH:-}" ]; then
        [ -s "$work/ssh-key.pub" ] || ssh-keygen -q -t ed25519 -N '' -C pyxis-w737 -f "$work/ssh-key"
        rm -rf "$work/ssh-tree"; install -D -m 644 "$work/ssh-key.pub" "$work/ssh-tree/usr/lib/pyxis/ssh/authorized_keys"
        ssh=(--package=openssh-server --extra-tree=w737/ssh:/ --extra-tree=../target/w737/ssh-tree:/)
    fi
    mkosi --directory mkosi --architecture=arm64 --profile=dev,w737 --incremental \
        --output-directory ../target/w737/mkosi --cache-directory ../target/w737/mkosi.cache \
        "${tools[@]}" "${ssh[@]}" ${W737_VERSION:+--image-version="$W737_VERSION"} --force build
fi
[ -e "$img/pyxis.raw" ] || die "no image in $img"
rm -rf "$parts"; scripts/usb-install.sh prepare "$img/pyxis.raw" "$parts"
[ -z "${W737_VERSION:-}" ] || [ "$(cat "$parts/label")" = "pyxis_$W737_VERSION" ] || die "the image is $(cat "$parts/label"), not $W737_VERSION"

rm -rf "$out"; b=$out/pyxis-tablet; mkdir -p "$out/EFI/BOOT" "$out/EFI/debian" "$b"
# The big files, at the same time as the rest. Packed ones are kept by what is in them.
sum() { sha256sum "$1" | cut -d' ' -f1; }
pack_image() { # pack_image NAME: packed, and unpacked again to compare
    local was; was=$(sum "$parts/$1.img")
    mkdir -p "$work/packed"
    if [ ! -e "$work/packed/$was.xz" ]; then
        rm -f "$work/packed/$1".* "$work/packed/$(cat "$work/packed/last-$1" 2>/dev/null || echo none).xz"
        xz -T0 -6 -c "$parts/$1.img" > "$work/packed/$1.new"
        [ "$(xz -dc -T0 "$work/packed/$1.new" | sha256sum | cut -d' ' -f1)" = "$was" ] || die "the packed $1 is not the same"
        mv "$work/packed/$1.new" "$work/packed/$was.xz"
    fi
    echo "$was" > "$work/packed/last-$1"
    cp "$work/packed/$was.xz" "$b/$1.img.xz"
}
pack_image root & packing=$!
pack_image data & packing="$packing $!"

# --- what starts it -----------------------------------------------------------
cp "$grub" "$out/EFI/BOOT/BOOTAA64.EFI"
cp mkosi/w737/install/grub.cfg "$out/EFI/debian/grub.cfg"
cp "$grub" "$b/BOOTAA64.EFI"
# The tablet's own menu can start the stick's installer, with the words the stick's does.
words=$(sed -n 's/^set text="\(.*\)"$/\1/p' mkosi/w737/install/grub.cfg)
[ -n "$words" ] || die "the stick's menu has no words for the installer"
sed "s/@INSTALLER@/$words/" mkosi/w737/installed.cfg > "$b/installed.cfg"
cp "$img/pyxis.vmlinuz" "$b/linux"
# The whole of it: mkosi adds the drivers only as it makes the EFI file.
"$objcopy" --dump-section .initrd="$b/initrd" "$img/pyxis.efi" "$work/unused.efi"; rm -f "$work/unused.efi"
python3 scripts/list-initrd.py "$b/initrd" > "$work/initrd-files"
# The splash waits for the graphics driver (initrd-gpu), so all of that is there.
for f in ufs-qcom.ko phy-qcom-qmp-ufs.ko initrd-state initrd-gpu splash-firmware msm.ko dispcc-sdm845.ko \
        gpucc-sdm845.ko ti-sn65dsi86.ko panel-edp.ko; do
    grep -q "/$f$" "$work/initrd-files" || die "$f is not in the first files"
done
grep -q '/usb-storage\.ko$' target/arm64/kernel-modules/lib/modules/*/modules.builtin || die "the kernel can't read a stick by itself"
if grep -E '/(qcom_q6v5_(mss|pas|adsp)|ath10k_(snoc|pci|sdio|usb)|snd-soc-sdm845)\.ko|qcom/sdm850/' "$work/initrd-files"; then
    die "these would start before their firmware is there, and stop the tablet"
fi
# The graphics chip's files, for a driver that runs before the system is there. It doesn't
# name them, so mkosi can't know. (The other processors' files stay out: see above.)
add_graphics() {
    local f d=usr/lib/firmware/qcom
    mkdir -p "$1/$d/sdm850/samsung/w737"
    for f in a630_sqe.fw a630_gmu.bin sdm850/samsung/w737/qcdxkmsuc850.mbn; do
        debugfs -R "dump /$d/$f $1/$d/$f" "$parts/root.img" 2>/dev/null
        [ -s "$1/$d/$f" ] || die "no $d/$f in the system"
        chmod 644 "$1/$d/$f"
    done
}
pack() { (cd "$1" && find . | LC_ALL=C sort | cpio -o -H newc -R 0:0 --quiet) > "$2"; }
u=usr/lib/systemd/system
# With the installed system's first files: the logs from the first second on, and the
# rule that protects the tablet's firmware.
x=$work/initrd-logs; rm -rf "$x"
mkdir -p "$x/usr/libexec/pyxis" "$x/$u/initrd.target.wants" "$x/usr/lib/udev/rules.d"
install -m 755 system/libexec/live-logs "$x/usr/libexec/pyxis/live-logs"
cp mkosi/live/initrd.extra/$u/pyxis-live-logs.service "$x/$u/"
ln -s ../pyxis-live-logs.service "$x/$u/initrd.target.wants/pyxis-live-logs.service"
cp mkosi/w737/tree/usr/lib/udev/rules.d/60-pyxis-w737-storage.rules "$x/usr/lib/udev/rules.d/"
add_graphics "$x"
pack "$x" "$b/initrd-logs"
# With the first files of a start from the stick: what finds the system there (the same as
# the Intel stick's), the logs, and the protection.
x=$work/initrd-live; rm -rf "$x"
cp -a mkosi/live/initrd.extra "$x"; mkdir -p "$x/usr/lib/udev/rules.d"
install -m 755 system/libexec/live-logs "$x/usr/libexec/pyxis/live-logs"
cp mkosi/w737/tree/usr/lib/udev/rules.d/60-pyxis-w737-storage.rules "$x/usr/lib/udev/rules.d/"
add_graphics "$x"
pack "$x" "$b/initrd-live"
# The installer, and the tools the first files don't have, from the system itself.
x=$work/initrd-install; rm -rf "$x"
mkdir -p "$x/usr/libexec/pyxis" "$x/$u" "$x/usr/lib/udev/rules.d" "$x/usr/bin" "$x/usr/sbin" "$x/usr/lib/aarch64-linux-gnu"
install -m 755 mkosi/w737/install/w737-install "$x/usr/libexec/pyxis/"
cp mkosi/w737/install/pyxis-tablet-install.{service,target} "$x/$u/"
cp mkosi/w737/tree/usr/lib/udev/rules.d/60-pyxis-w737-storage.rules "$x/usr/lib/udev/rules.d/"
for f in usr/bin/xz usr/bin/du usr/bin/seq usr/sbin/sfdisk usr/sbin/blkid usr/lib/aarch64-linux-gnu/libreadline.so.8; do
    grep -qx "$f" "$work/initrd-files" && continue
    link=$(debugfs -R "stat /$f" "$parts/root.img" 2>/dev/null | sed -n 's/^Fast link dest: "\(.*\)"$/\1/p')
    if [ -n "$link" ]; then ln -s "$link" "$x/$f"; f=${f%/*}/$link; fi
    debugfs -R "dump /$f $x/$f" "$parts/root.img" 2>/dev/null
    [ -s "$x/$f" ] || die "no $f in the system"
    chmod 755 "$x/$f"
done
pack "$x" "$b/initrd-install"
# Everything the installer runs is there, and every library of what was added.
(cd "$x" && find . -type f -o -type l) | sed 's|^\./||' | cat - "$work/initrd-files" > "$work/install-files"
for t in awk bash blkid blockdev cat cmp cp cut dd dmesg du e2fsck find grep head journalctl mkdir modprobe mount \
        mountpoint mv readlink resize2fs rm sed seq sfdisk sha256sum sleep stat sync systemctl tr udevadm umount wc xz; do
    grep -qE "^usr/s?bin/$t$" "$work/install-files" || die "the installer has no $t"
done
for f in "$x"/usr/bin/* "$x"/usr/sbin/* "$x"/usr/lib/aarch64-linux-gnu/*; do
    for t in $(readelf -d "$f" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
        grep -q "/$t$" "$work/install-files" || die "$(basename "$f") needs $t"
    done
done

# The tablet's description. W737_CHARGING=0 makes a version that leaves the charger and the
# USB-C ports as the firmware set them. (A battery that names a charger waits for that one's
# driver, so it doesn't then.) The start menus keep the drivers out as well.
# tablet-graphics.dtb is the same tablet with Linux's drivers for the graphics chip and the screen.
dtb=$b/tablet.dtb; bus=/soc@0/geniqup@8c0000/i2c@89c000
cp target/arm64/boot/sdm850-samsung-w737.dtb "$dtb"
cp target/arm64/boot/sdm850-samsung-w737-graphics.dtb "$b/tablet-graphics.dtb"
[ "$(fdtget "$b/tablet-graphics.dtb" /soc@0/gpu@5000000 status)" = okay ] || die "the graphics chip is off in its own description"
[ "$(fdtget "$dtb" /soc@0/gpu@5000000 status)" = disabled ] || die "the graphics chip is on in the normal description"
if [ "${W737_CHARGING:-1}" = 0 ]; then
    for d in "$dtb" "$b/tablet-graphics.dtb"; do
        fdtput -t s "$d" $bus/charger@9 status disabled
        for port in /soc@0/geniqup@8c0000/i2c@880000 /soc@0/geniqup@ac0000/i2c@a90000; do fdtput -t s "$d" $port status disabled; done
        fdtput -d "$d" $bus/battery@b power-supplies sbs,disable-charger-broadcasts
        [ "$(fdtget "$d" $bus/charger@9 status)" = disabled ] || die "the charger is still on"
    done
    for f in "$b/installed.cfg" "$out/EFI/debian/grub.cfg"; do
        [ "$(grep -c 'modprobe.blacklist=' "$f")" = "$(grep -c 'modprobe.blacklist=.*isl9238_charger' "$f")" ] || die "a start menu lets the charger's driver in"
    done
else
    sed -i 's/,isl9238_charger//' "$b/installed.cfg" "$out/EFI/debian/grub.cfg"
    for d in "$dtb" "$b/tablet-graphics.dtb"; do
        [ "$(fdtget "$d" /soc@0/geniqup@8c0000/i2c@880000 status)" = okay ] || die "the charger's USB-C port is off"
    done
    echo "charging is on"
fi
# The same with the storage's link at its slowest, for when it makes errors at full speed.
cp "$dtb" "$b/tablet-slow.dtb"
fdtput -t u "$b/tablet-slow.dtb" /soc@0/ufshc@1d84000 limit-hs-gear 1
fdtput -t s "$b/tablet-slow.dtb" /soc@0/ufshc@1d84000 limit-gear-rate rate-a
{ printf '# GRUB Environment Block\nnext=1\n'; head -c 1024 /dev/zero | tr '\0' '#'; } | head -c 1024 > "$b/grubenv-new"
cp "$b/grubenv-new" "$b/grubenv"

for p in $packing; do wait "$p" || die "packing failed"; done
{
    echo "label='$(cat "$parts/label")' type='$(cat "$parts/type")'"
    echo "root_bytes=$(stat -c %s "$parts/root.img") root_sum=$(cat "$work/packed/last-root")"
    echo "data_bytes=$(stat -c %s "$parts/data.img") data_sum=$(cat "$work/packed/last-data")"
} > "$b/facts"
# Not the start menu's own note, which changes.
(cd "$out" && find EFI pyxis-tablet -type f ! -name grubenv ! -name sums | LC_ALL=C sort | xargs sha256sum) > "$b/sums"

# --- the system that runs from the stick, and what the Setup app installs -------
medium=$work/medium; label=$(cat "$parts/label"); ver=${label#pyxis_}; live=$work/live-root.img
rm -rf "$medium"; mkdir -p "$medium/live"
if [ "$(cat "$work/live-root.of" 2>/dev/null)" != "$(cat "$work/packed/last-root")" ]; then
    rm -f "$live" "$work/live-root.of"; cp --sparse=always "$parts/root.img" "$live"
    e2fsck -fy "$live" > /dev/null || [ $? -le 1 ] || die "the system's copy has errors"
    resize2fs -M "$live" > /dev/null 2>&1; e2label "$live" pyxis-live
    truncate -s "$(dumpe2fs -h "$live" 2>/dev/null | awk '/^Block count/ {b=$3} /^Block size/ {print b * $3}')" "$live"
    cp "$work/packed/last-root" "$work/live-root.of"
fi
ln "$live" "$medium/live/root.img"
(cd "$b" && tar -cf "$work/boot.tar" --owner=0 --group=0 linux initrd initrd-logs initrd-install tablet.dtb tablet-slow.dtb \
    tablet-graphics.dtb grubenv-new installed.cfg BOOTAA64.EFI facts)
keys=target/keys/update; ring=system/update/import-pubring.dev.gpg
key=$(GNUPGHOME=$keys gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="fpr"{print $10; exit}')
[ -n "$key" ] || die "no update key in $keys"
scripts/pyxis-update-publish.py --base "$work/channel.new" --channel dev --version "$ver" --root-image "$b/root.img.xz" \
    --boot-files "$work/boot.tar" --notes "${W737_NOTES:-Galaxy Book2 $ver}" --gpg-homedir "$keys" --key "$key"
scripts/pyxis-update-publish.py --base "$work/channel.new" --channel dev --verify --pubring "$ring" || die "the image would not trust these files"
mv "$work/channel.new/dev" "$medium/pyxis"; rm -r "$work/channel.new" "$work/boot.tar"
(cd "$medium" && find . -type f -printf '%P\n' | LC_ALL=C sort | xargs sha256sum) > "$work/medium.sums"

cat "$b/facts"; find "$out" "$medium" -type f -printf '%s  %P\n'; du -sm "$out" "$medium"
echo "PYXIS FOR THE TABLET IS READY IN $out"
