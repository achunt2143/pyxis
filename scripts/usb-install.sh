#!/usr/bin/env bash
# An installed Pyxis on a USB stick: the layout the installer makes
# (setup.rs), with no account yet, so the first start is first-boot setup.
# The computer's own disk is never involved. For trying a real install.
#
#   scripts/usb-install.sh prepare IMAGE DIR   no root; IMAGE is target/mkosi/pyxis.raw
#   sudo scripts/usb-install.sh write DIR DISK erases DISK, /dev/disk/by-id/usb-... only
#   sudo scripts/usb-install.sh update DIR DISK  a newer system onto such a stick;
#                                              accounts, files and settings stay
#   sudo scripts/usb-install.sh sound-logs DISK FILE  what its last starts said about sound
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
    # Intel's and ARM's system partitions have different types.
    sfdisk -d "$image" | sed -n 's/.*type=\([0-9A-F-]*\),.*name="pyxis_.*/\1/p' > "$dir/type"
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

# Checks what was prepared and that DISK is a USB disk nothing is using, and
# keeps udev off it until this ends. Sets `sectors`.
claim() { # claim DIR DISK
    local dir=$1 disk=$2 p
    [ -s "$dir/sums" ] || die "nothing prepared in $dir"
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
    (cd "$dir" && sha256sum --quiet -c sums) || die "the prepared files are damaged"
}

copy() { # copy DIR DISK NAME N: write NAME.img to partition N
    echo "Writing $3"
    dd if="$1/$3.img" of="$2" bs=4M seek=$(($(part "$2" "$4" start) * 512)) oflag=seek_bytes conv=notrunc,fsync status=progress
}

check() { # check DIR DISK NAME N: read it back
    local size
    echo "Checking $3"
    size=$(stat -c %s "$1/$3.img")
    [ "$(dd if="$2" bs=4M skip=$(($(part "$2" "$4" start) * 512)) count="$size" iflag=skip_bytes,count_bytes status=none | sha256sum | cut -d' ' -f1)" \
        = "$(sed -n "s/  $3.img//p" "$1/sums")" ] || die "what is on the stick is not what was written ($3)"
}

write() {
    local dir=$1 disk=$2 sectors type
    claim "$dir" "$disk"
    type=$(cat "$dir/type" 2>/dev/null) || type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709
    [ "$sectors" -ge $((16 * 1000 * 1000 * 1000 / 512)) ] || die "Pyxis needs at least 16 GB"

    echo "Partitioning"
    dd if=/dev/zero of="$disk" bs=$M count=1 conv=notrunc status=none
    sfdisk --quiet --wipe always --no-tell-kernel "$disk" <<EOF
label: gpt
size=1GiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="PYXIS-ESP"
size=3GiB, type=$type, name="$(cat "$dir/label")"
size=3GiB, type=$type, name="_empty"
type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name="pyxis-data"
EOF
    copy "$dir" "$disk" esp 1; copy "$dir" "$disk" root 2; copy "$dir" "$disk" data 4
    if [ -b "$disk" ]; then blockdev --flushbufs "$disk"; fi
    check "$dir" "$disk" esp 1; check "$dir" "$disk" root 2; check "$dir" "$disk" data 4
    if [ -f "$disk" ]; then echo "written; grow it from a system that sees it as a disk"; return; fi
    grow "$disk"
    echo "PYXIS IS ON THE STICK"
}

# The system and its boot files, over the ones there. The storage partition is
# never opened for writing: only partitions 1 and 2 are touched.
update() {
    local dir=$1 disk=$2 sectors n name names
    claim "$dir" "$disk"
    names=$(sfdisk -d "$disk" 2>/dev/null | sed -n 's/.*name="\([^"]*\)".*/\1/p' | tr '\n' ' ')
    [ "$names" = "PYXIS-ESP $(cat "$dir/label") _empty pyxis-data " ] \
        || die "this stick doesn't hold this version of Pyxis (found: ${names:-nothing}); nothing was changed"
    for n in 1 2; do
        name=$([ $n = 1 ] && echo esp || echo root)
        [ "$(stat -c %s "$dir/$name.img")" -le $(($(part "$disk" $n size) * 512)) ] \
            || die "$name is too big for its partition; nothing was changed"
    done
    copy "$dir" "$disk" esp 1; copy "$dir" "$disk" root 2
    if [ -b "$disk" ]; then blockdev --flushbufs "$disk"; fi
    check "$dir" "$disk" esp 1; check "$dir" "$disk" root 2
    echo "PYXIS IS UPDATED; YOUR FILES ARE STILL THERE"
}

# What the stick says about its last starts' sound, copied to FILE. The storage
# is mounted read-only, without replaying anything; nothing on it changes.
sound_logs() {
    local disk=$1 to=$2 at b f
    case "$disk" in /dev/disk/by-id/usb-*) ;; *) die "give the stick as /dev/disk/by-id/usb-..." ;; esac
    [ -b "$disk-part4" ] || die "that stick is not plugged in"
    at=$(mktemp -d); mount -o ro,noload "$disk-part4" "$at"
    trap "umount '$at'; rmdir '$at'" EXIT
    {
        journalctl -D "$at/log/journal" --list-boots --no-pager | tail -8
        for b in -2 -1 0; do
            echo "##### start $b"
            journalctl -D "$at/log/journal" -b "$b" --no-pager -o short-monotonic 2>/dev/null \
                | grep -iE 'snd|hda|alsa|sound|audio|pipewire|wireplumber|pulse|i915|user@' || true
        done
        for f in "$at"/lib/alsa/asound.state "$at"/home/*/.local/state/wireplumber/*; do
            if [ -f "$f" ]; then echo "##### ${f#"$at"}"; cat "$f"; fi
        done
    } > "$to"
    chown "${SUDO_UID:-0}:${SUDO_GID:-0}" "$to"
    echo "SAVED $to"
}

case "${1:-}" in
    prepare) [ $# = 3 ] || die "prepare IMAGE DIR"; prepare "$2" "$3" ;;
    write) [ $# = 3 ] || die "write DIR DISK"; write "$2" "$3" ;;
    update) [ $# = 3 ] || die "update DIR DISK"; update "$2" "$3" ;;
    sound-logs) [ $# = 3 ] || die "sound-logs DISK FILE"; sound_logs "$2" "$3" ;;
    grow) [ $# = 2 ] || die "grow DISK"; exec 9< "$2"; flock 9; grow "$2"; echo GROWN ;;
    *) sed -n '2,13p' "$0"; exit 2 ;;
esac
