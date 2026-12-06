#!/bin/bash
# A small disk laid out the way plan §1 says an installed Pyxis is, for trying
# Recovery against something that looks real. Rootless: sfdisk and mke2fs/mkfs.vfat
# work on a file, and `mke2fs -d` fills the filesystems.
#
#   mkosi/recovery/test/make-test-disk.sh OUT.img [PASSWORD]
#
# Partitions (PARTLABEL): PYXIS-ESP (vfat, with a healthy 0.7.0 UKI and a 0.7.1
# whose boot tries ran out), pyxis_0.7.0 and pyxis_0.7.1 (root slots; the first
# one's /etc/shadow knows PASSWORD, default "pyxis", for geckouser), and
# pyxis-data (ext4, a home with a file in it and Pyxis state to reset). The UKIs
# here are placeholders: the disk shows Recovery the layout, it does not boot.
# Needs: sfdisk, mke2fs, mkfs.vfat, mcopy, mmd, openssl, jq.
set -euo pipefail

out="${1:?usage: make-test-disk.sh OUT.img [PASSWORD]}"
password="${2:-pyxis}"
work="$(mktemp -d "${TMPDIR_RECOVERY:-$(dirname "$out")}/disk.XXXXXX")"
trap 'rm -rf "$work"' EXIT

MiB=$((1024 * 1024))
ESP=$((64 * MiB)) ROOT=$((48 * MiB)) DATA=$((96 * MiB))
total=$((1 * MiB + ESP + ROOT + ROOT + DATA + 1 * MiB))
rm -f "$out"
truncate -s "$total" "$out"

sfdisk --quiet "$out" <<SFDISK
label: gpt
size=$((ESP / 512)), type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="PYXIS-ESP"
size=$((ROOT / 512)), type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name="pyxis_0.7.0"
size=$((ROOT / 512)), type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name="pyxis_0.7.1"
size=$((DATA / 512)), type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name="pyxis-data"
SFDISK
start() { sfdisk --json "$out" | jq -r ".partitiontable.partitions[$1].start"; }

# ESP
s1=$(start 0)
mkfs.vfat -F 32 -n PYXISESP --offset="$s1" "$out" $((ESP / 1024)) >/dev/null
mmd -i "$out@@$((s1 * 512))" ::/EFI ::/EFI/Linux
echo "placeholder uki 0.7.0" > "$work/u0"
echo "placeholder uki 0.7.1" > "$work/u1"
mcopy -i "$out@@$((s1 * 512))" "$work/u0" ::/EFI/Linux/pyxis_0.7.0.efi
mcopy -i "$out@@$((s1 * 512))" "$work/u1" ::/EFI/Linux/pyxis_0.7.1+0-3.efi

# root slots
hash="$(openssl passwd -6 -salt carinatest "$password")"
mkdir -p "$work/rootA/etc" "$work/rootB/etc"
printf 'root:*:19000:0:99999:7:::\ngeckouser:%s:19000:0:99999:7:::\n' "$hash" > "$work/rootA/etc/shadow"
echo 'ID=pyxis VERSION_ID=0.7.0' > "$work/rootA/etc/os-release"
echo 'ID=pyxis VERSION_ID=0.7.1' > "$work/rootB/etc/os-release"
mke2fs -q -t ext4 -L root-a -d "$work/rootA" -E offset=$(($(start 1) * 512)) "$out" $((ROOT / 1024))k
mke2fs -q -t ext4 -L root-b -d "$work/rootB" -E offset=$(($(start 2) * 512)) "$out" $((ROOT / 1024))k

# data: what a used system leaves
d="$work/data"
mkdir -p "$d/home/alex/Documents" "$d/lib/pyxis/etc/upper" "$d/lib/pyxis/etc/work" \
         "$d/lib/pyxis/apps/weather" "$d/lib/pyxis/data/org.pyxis.notes" "$d/lib/pyxis/profiles/bloom"
echo "my thesis" > "$d/home/alex/Documents/thesis.txt"
echo "a note" > "$d/lib/pyxis/data/org.pyxis.notes/n1.txt"
echo '{"high_water":10000,"apps":{}}' > "$d/lib/pyxis/uids.json"
echo '{}' > "$d/lib/pyxis/apps/weather/appinfo.json"
echo 'geckouser:*:19000:::::' > "$d/lib/pyxis/etc/upper/shadow.x"
echo 'old pref' > "$d/lib/pyxis/profiles/bloom/prefs.js"
mke2fs -q -t ext4 -L pyxis-data -d "$d" -E offset=$(($(start 3) * 512)) "$out" $((DATA / 1024))k

echo "$out: $(sfdisk --list "$out" | grep -c '^'"$out"'[0-9]') partitions"
