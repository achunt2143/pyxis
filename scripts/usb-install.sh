#!/usr/bin/env bash
# An installed Pyxis on a USB stick: the layout the installer makes
# (setup.rs), with no account yet, so the first start is first-boot setup.
# The computer's own disk is never involved. For trying a real install.
#
#   scripts/usb-install.sh prepare IMAGE DIR   no root; IMAGE is target/mkosi/pyxis.raw
#   sudo scripts/usb-install.sh write DIR DISK erases DISK, /dev/disk/by-id/usb-... only
#
# DISK may be a plain file, which is how it is tried in a VM: write the file, then
# run `grow DISK` inside a VM that has it as a USB disk.
set -euo pipefail
export PATH=$PATH:/usr/sbin:/sbin
die() { echo "usb-install: $*" >&2; exit 1; }
M=1048576

part() { # part IMAGE N FIELD: start or size of a partition, in sectors
    sfdisk -d "$1" 2>/dev/null | grep -E '^[^ ]+ : start=' | sed -n "$2p" | sed "s/.*$3= *\([0-9]*\).*/\1/"
}

prepare() {
    local image=$1 dir=$2 n name
    [ -f "$image" ] || die "no image at $image"
    mkdir -p "$dir"
    n=0
    for name in esp root empty data; do
        n=$((n + 1))
        [ $name = empty ] && continue
        dd if="$image" of="$dir/$name.img" bs=$M conv=sparse status=none \
            skip=$(($(part "$image" $n start) / 2048)) count=$(($(part "$image" $n size) / 2048))
    done
    sfdisk -d "$image" | sed -n 's/.*name="\(pyxis_[^"]*\)".*/\1/p' > "$dir/label"
    # With the dev marker the system takes itself for already set up.
    debugfs -w -R "rm /etc/pyxis/dev-image" "$dir/root.img" 2>/dev/null
    debugfs -R "stat /etc/pyxis/dev-image" "$dir/root.img" 2>&1 | grep -q "not found" || die "the dev marker is still there"
    e2fsck -fn "$dir/root.img" > /dev/null 2>&1 || die "the system partition has errors"
    # As small as it goes: less to write. It grows again on the stick.
    e2fsck -fp "$dir/data.img" > /dev/null || true
    resize2fs -M "$dir/data.img" > /dev/null 2>&1
    # resize2fs leaves the file its old length.
    truncate -s "$(dumpe2fs -h "$dir/data.img" 2>/dev/null | awk '/^Block count/ {b=$3} /^Block size/ {print b * $3}')" "$dir/data.img"
    (cd "$dir" && sha256sum esp.img root.img data.img > sums)
    du -ch --apparent-size "$dir"/{esp,root,data}.img
}

# The last partition's filesystem to the whole partition. The kernel makes the
# partition's node itself; udev is still locked out, so no desktop mounts it.
grow() {
    local node
    echo "Growing the storage to the whole stick"
    node=$(readlink -f "$1")4
    blockdev --rereadpt "$1" || die "the stick is in use: unplug it, plug it in and run this again"
    [ -b "$node" ] || die "no $node after partitioning"
    e2fsck -fp "$node" > /dev/null || [ $? -le 1 ] || die "the storage has errors"
    resize2fs "$node" > /dev/null 2>&1 || die "could not grow the storage"
    sync "$node"
}

write() {
    local dir=$1 disk=$2 sectors p label start size name
    [ -s "$dir/sums" ] || die "nothing prepared in $dir"
    label=$(cat "$dir/label")
    if [ -f "$disk" ]; then
        sectors=$(($(stat -c %s "$disk") / 512))
    else
        case "$disk" in /dev/disk/by-id/usb-*) ;; *) die "give the stick as /dev/disk/by-id/usb-..." ;; esac
        [ -b "$disk" ] || die "that stick is not plugged in"
        [ "$(lsblk -dno TYPE,TRAN "$disk" | tr -s ' ')" = "disk usb" ] || die "$disk is not a whole USB disk"
        for p in "$disk"-part*; do
            if [ -b "$p" ] && findmnt -no TARGET "$(readlink -f "$p")" > /dev/null; then umount "$p"; fi
        done
        sectors=$(blockdev --getsz "$disk")
        exec 9< "$disk"; flock 9  # udev keeps off until this ends
    fi
    [ "$sectors" -ge $((16 * 1000 * 1000 * 1000 / 512)) ] || die "Pyxis needs at least 16 GB"
    (cd "$dir" && sha256sum --quiet -c sums) || die "the prepared files are damaged"

    echo "Partitioning"
    dd if=/dev/zero of="$disk" bs=$M count=1 conv=notrunc status=none
    sfdisk --quiet --wipe always --no-tell-kernel "$disk" <<EOF
label: gpt
size=1GiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="PYXIS-ESP"
size=3GiB, type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name="$label"
size=3GiB, type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name="_empty"
type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name="pyxis-data"
EOF
    p=0
    for name in esp root empty data; do
        p=$((p + 1)); start=$(part "$disk" $p start)
        [ $name = empty ] && continue
        echo "Writing $name"
        dd if="$dir/$name.img" of="$disk" bs=4M seek=$((start * 512)) oflag=seek_bytes conv=notrunc,fsync status=progress
    done
    if [ -b "$disk" ]; then blockdev --flushbufs "$disk"; fi
    p=0
    for name in esp root empty data; do
        p=$((p + 1)); start=$(part "$disk" $p start)
        [ $name = empty ] && continue
        echo "Checking $name"
        size=$(stat -c %s "$dir/$name.img")
        [ "$(dd if="$disk" bs=4M skip=$((start * 512)) count="$size" iflag=skip_bytes,count_bytes status=none | sha256sum | cut -d' ' -f1)" \
            = "$(sed -n "s/  $name.img//p" "$dir/sums")" ] || die "what is on the stick is not what was written ($name)"
    done
    if [ -f "$disk" ]; then echo "written; grow it from a system that sees it as a disk"; return; fi
    grow "$disk"
    echo "PYXIS IS ON THE STICK"
}

case "${1:-}" in
    prepare) [ $# = 3 ] || die "prepare IMAGE DIR"; prepare "$2" "$3" ;;
    write) [ $# = 3 ] || die "write DIR DISK"; write "$2" "$3" ;;
    grow) [ $# = 2 ] || die "grow DISK"; exec 9< "$2"; flock 9; grow "$2"; echo GROWN ;;
    *) sed -n '2,10p' "$0"; exit 2 ;;
esac
