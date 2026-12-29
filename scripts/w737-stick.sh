#!/usr/bin/env bash
# Puts Pyxis for the Galaxy Book2 tablet (scripts/build-w737.sh) on a stick that has an
# Intel Pyxis on it, beside that one:
#
#   partition 1, its start-up files    the tablet's own are added
#   partition 3, "_empty"              the system to try and install from. It is the room
#                                      the Intel one keeps for its next version, and
#                                      it has to be empty, or hold this from before
#
# The rest stays: the partitions themselves, the Intel system, its accounts and files,
# and every other start-up file, whose sums are compared before and after. No root
# (udisks does it).
#
#   scripts/w737-stick.sh /dev/disk/by-id/usb-...          both
#   scripts/w737-stick.sh --check /dev/disk/by-id/usb-...  only looks whether it would fit
set -euo pipefail
cd "$(dirname "$0")/.."; from=$PWD/target/w737/install; medium=$PWD/target/w737/medium; label=PYXIS_W737
die() { echo "w737-stick: $*" >&2; exit 1; }
check=; [ "${1:-}" != --check ] || { check=1; shift; }
[ -s "$from/pyxis-tablet/sums" ] && [ -s "$medium/live/root.img" ] && [ -s target/w737/medium.sums ] || die "nothing in $from (scripts/build-w737.sh)"
[ ! -e "$from/pyxis-tablet/emulator.cfg" ] || die "these files are for the emulator"
disk=$(readlink -f "${1:?which stick? /dev/disk/by-id/usb-...}"); part=${disk}1; room=${disk}3
is() { lsblk -dnro "$1" "$2"; }
[ "$(is TRAN "$disk")" = usb ] || die "$disk is not a USB stick"
[ "$(is PARTLABEL "$part") $(is FSTYPE "$part")" = "PYXIS-ESP vfat" ] || die "$part is not a Pyxis start-up partition"
[ "$(is PARTLABEL "$room")" = _empty ] || die "$room is not the room for the next version: it is called $(is PARTLABEL "$room")"
case "$(is FSTYPE "$room") $(is LABEL "$room")" in " "|"ext4 $label") ;; *) die "$room is not empty" ;; esac
for p in "$disk"?; do [ -z "$(findmnt -no TARGET "$p")" ] || die "$p is in use: eject it first"; done

at=; mounted=; ours='^\./(EFI/BOOT/BOOTAA64\.EFI|EFI/debian/|pyxis-tablet/)'
on() { udisksctl mount -b "$1" > /dev/null; mounted=$1; at=$(findmnt -no TARGET "$1"); }
off() { [ -z "$mounted" ] || udisksctl unmount -b "$mounted" > /dev/null; mounted=; }
trap off EXIT
theirs() { (cd "$at" && find . -type f -print0 | LC_ALL=C sort -z | grep -zvE "$ours" | xargs -0 sha256sum); }
# The list of partitions, and how much was ever written to the Intel system and its files.
rest() { lsblk -nro NAME,START,SIZE,PARTUUID,PARTTYPE,PARTLABEL "$disk"; for n in 2 4; do awk '{print "written", $7}' "/sys/class/block/${disk#/dev/}$n/stat"; done; }

on "$part"; before=$(theirs); rest_before=$(rest)
# What it needs, less what it replaces.
need=$(du -sm "$from" | cut -f1); free=$(df -m --output=avail "$at" | tail -n 1)
if [ -d "$at/pyxis-tablet" ]; then free=$((free + $(du -sm "$at/pyxis-tablet" | cut -f1))); fi
# 350 MB more for the copy of the tablet's firmware, which the installer makes.
[ "$free" -ge $((need + 350)) ] || die "the stick has $((free)) MB free, and this needs $((need + 350))"
big=$(du -sm "$medium" | cut -f1); has=$(($(lsblk -dnbo SIZE "$room") / 1048576))
[ "$has" -ge $((big + big / 20 + 100)) ] || die "$room has $has MB, and the system needs $big"
if [ -n "$check" ]; then echo "fits: $need MB on $part, $big MB on $room"; exit 0; fi

rm -rf "$at/pyxis-tablet"; mkdir -p "$at/EFI/BOOT" "$at/EFI/debian"
cp -r "$from/pyxis-tablet" "$at/"; cp "$from/EFI/BOOT/BOOTAA64.EFI" "$at/EFI/BOOT/"; cp "$from/EFI/debian/grub.cfg" "$at/EFI/debian/"
sync -f "$at"; off
# The room: a new file system in the partition, which itself stays as it is.
gdbus call --system --timeout 300 --dest org.freedesktop.UDisks2 --object-path "/org/freedesktop/UDisks2/block_devices/${room#/dev/}" \
    --method org.freedesktop.UDisks2.Block.Format ext4 "{'label': <'$label'>, 'take-ownership': <true>, 'update-partition-type': <false>}" > /dev/null
udevadm settle
on "$room"
# With their times: the signed files' is what the tablet sets its clock by.
cp -rp "$medium/." "$at/"; sync -f "$at"; off

# Read again from the stick itself, not from memory.
on "$part"
(cd "$at" && sha256sum --quiet -c pyxis-tablet/sums) || die "the stick did not keep the start-up files right"
[ "$(theirs)" = "$before" ] || die "another file on the stick changed"
echo "added: $(du -sm "$at/pyxis-tablet" | cut -f1) MB, $(df -m --output=avail "$at" | tail -n 1 | tr -d ' ') MB still free; $(wc -l <<< "$before") other files are as they were"
off; on "$room"
(cd "$at" && sha256sum --quiet -c -) < target/w737/medium.sums || die "the stick did not keep the system right"
echo "the system to try: $big MB, all as built"
off
[ "$(rest)" = "$rest_before" ] || die "the rest of the stick changed"
echo "the partitions, the Intel system and its files were not written to"
echo "the stick can be taken out"
