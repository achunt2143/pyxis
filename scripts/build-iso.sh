#!/usr/bin/env bash
# Build the Pyxis install medium: target/iso/pyxis-<ver>.iso, rootless.
#
# A hybrid UEFI image that boots as optical media (El Torito) and as a USB disk
# (GPT: partition 1 the ISO9660 filesystem, partition 2 the ESP). Plan:
# docs/internal/pyxis-install-update-recovery-plan.md 5.1; mechanism notes and
# tool requirements: mkosi/README.md ("The install medium").
#
#   scripts/build-iso.sh [--out FILE]
#
# Inputs (all overridable by environment; defaults are this checkout's
# target/, or, in a git worktree that has none, the main checkout's):
#   PYXIS_ISO_MKOSI      dir with pyxis.raw pyxis.efi pyxis.vmlinuz initrd.cpio.zst
#   PYXIS_ISO_RECOVERY   dir with pyxis-recovery.efi
#   PYXIS_ISO_KEYDIR     gpg homedir of the dev update key (target/keys/update);
#                        its public half must be system/update/import-pubring.dev.gpg
#   PYXIS_ISO_TOOLS      the mkosi tools tree (ukify, pefile): target/mkosi/tools
#   PYXIS_ISO_WORK       scratch, several GB (default target/iso-work)
#   PYXIS_ISO_DEFAULT    boot entry the menu picks: live (default) | recovery
#
# What it does: slot A is partition 2 of pyxis.raw (sfdisk offsets + dd). That
# exact partition is xz-compressed into the signed /pyxis/ channel (what the
# installer writes). A shrunk copy of it (fsck, resize2fs -M) is the live root,
# /live/root.img. The live UKI is made with ukify from the image's own kernel
# and initrd plus an extra initrd (mkosi/live/) that finds the medium and
# attaches the root: the main image's initrd is not touched.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
export PATH="$PATH:/usr/sbin:/sbin"

# A worktree has no target/mkosi of its own; the main checkout does.
main="$root"
common="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
[ -n "$common" ] && main="$(dirname "$common")"
pick() {  # pick RELPATH: this checkout's if present, else the main checkout's
    if [ -e "$root/$1" ] || [ "$main" = "$root" ]; then echo "$root/$1"; else echo "$main/$1"; fi
}

mkosi_out="${PYXIS_ISO_MKOSI:-$(pick target/mkosi)}"
recovery_out="${PYXIS_ISO_RECOVERY:-$(pick target/mkosi-recovery)}"
keydir="${PYXIS_ISO_KEYDIR:-$(pick target/keys/update)}"
tools="${PYXIS_ISO_TOOLS:-$(pick target/mkosi/tools)}"
work="${PYXIS_ISO_WORK:-$root/target/iso-work}"
default_entry="${PYXIS_ISO_DEFAULT:-live}"
pubring="$root/system/update/import-pubring.dev.gpg"
out=""
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="$2"; shift 2 ;;
        -h|--help) sed -n '2,28p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

log() { echo "[build-iso $(date +%T)] $*" >&2; }
die() { echo "[build-iso] $*" >&2; exit 1; }

for f in pyxis.raw pyxis.efi pyxis.vmlinuz initrd.cpio.zst; do
    [ -e "$mkosi_out/$f" ] || die "no $mkosi_out/$f (make image-dev, or set PYXIS_ISO_MKOSI)"
done
[ -e "$recovery_out/pyxis-recovery.efi" ] || die "no $recovery_out/pyxis-recovery.efi (mkosi/recovery/build.sh)"
[ -d "$keydir" ] || die "no dev update key in $keydir (scripts/pyxis-update-keygen.sh)"
[ -x "$tools/usr/bin/ukify" ] || die "no ukify in $tools (the mkosi tools tree, or PYXIS_ISO_TOOLS)"
for t in sfdisk dd e2fsck resize2fs e2label mkfs.vfat mcopy mmd cpio xz gpg gpgv objcopy python3 sha256sum; do
    command -v "$t" >/dev/null || die "missing host tool: $t (see mkosi/README.md, The install medium)"
done

# xorriso: the host's, else the Debian/Ubuntu package unpacked into target/ (no root).
xorriso_bin="$(command -v xorriso || true)"
if [ -z "$xorriso_bin" ]; then
    xroot="$root/target/iso-tools/root"
    if [ ! -x "$xroot/usr/bin/xorriso" ]; then
        log "no xorriso on PATH: fetching the packages into target/iso-tools (apt-get download, dpkg-deb -x)"
        mkdir -p "$root/target/iso-tools/debs"
        (cd "$root/target/iso-tools/debs" &&
            apt-get download xorriso libisoburn1t64 libburn4t64 libisofs6t64 >&2 &&
            for d in *.deb; do dpkg-deb -x "$d" "$xroot"; done)
    fi
    export LD_LIBRARY_PATH="$xroot/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    xorriso_bin="$xroot/usr/bin/xorriso"
fi

mkdir -p "$work"
# --- slot A out of the disk image ------------------------------------------
read -r start size name < <(sfdisk -J "$mkosi_out/pyxis.raw" | python3 -c '
import json, sys
p = json.load(sys.stdin)["partitiontable"]["partitions"][1]
print(p["start"], p["size"], p["name"])')
case "$name" in pyxis_*) ver="${name#pyxis_}" ;; *) die "partition 2 of pyxis.raw is '$name', not a root slot" ;; esac
# The version is the image's (its slot label), which is what the UKI and the
# channel must carry; the checkout's VERSION may have moved on since the build.
label="PYXIS_$(echo "$ver" | tr 'a-z.-' 'A-Z__')"; label="${label:0:32}"
out="${out:-$root/target/iso/pyxis-$ver.iso}"
mkdir -p "$work" "$(dirname "$out")"
work="$(cd "$work" && pwd)"
log "version $ver, volume label $label"
log "inputs: $mkosi_out, $recovery_out"
if [ ! -e "$work/root.a" ] || [ "$mkosi_out/pyxis.raw" -nt "$work/root.a" ]; then
    log "extracting root A ($((size * 512 / 1048576)) MiB)"
    rm -f "$work/root.a"
    dd if="$mkosi_out/pyxis.raw" of="$work/root.a" bs=1M iflag=skip_bytes,count_bytes conv=sparse status=none \
        skip=$((start * 512)) count=$((size * 512))
fi

# --- the live root: a shrunk, relabelled copy -------------------------------
if [ ! -e "$work/root.img" ] || [ "$work/root.a" -nt "$work/root.img" ]; then
    log "shrinking a copy of the root (live/root.img)"
    rm -f "$work/root.img"
    cp --sparse=always "$work/root.a" "$work/root.img"
    e2fsck -fy "$work/root.img" >/dev/null || [ $? -le 1 ] || die "e2fsck of the live root copy failed"
    resize2fs -M "$work/root.img" >&2
    e2label "$work/root.img" pyxis-live
    blocks="$(dumpe2fs -h "$work/root.img" 2>/dev/null | awk -F: '/^Block count/ {gsub(/ /,"",$2); print $2}')"
    bsize="$(dumpe2fs -h "$work/root.img" 2>/dev/null | awk -F: '/^Block size/ {gsub(/ /,"",$2); print $2}')"
    truncate -s $((blocks * bsize)) "$work/root.img"
fi
log "live root: $(du -h --apparent-size "$work/root.img" | cut -f1)"

# --- the signed channel (/pyxis/) -------------------------------------------
fpr="$(GNUPGHOME="$keydir" gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="fpr"{print $10; exit}')"
[ -n "$fpr" ] || die "no secret key in $keydir"
GNUPGHOME="$keydir" gpg --batch --export "$fpr" 2>/dev/null | cmp -s - "$pubring" ||
    die "the key in $keydir is not the one in $pubring: the image would not trust this channel"
chan="$work/channel"
if [ ! -e "$chan/dev/pyxis_$ver.root.raw.xz" ] || [ "$work/root.a" -nt "$chan/dev/pyxis_$ver.root.raw.xz" ] ||
   [ "$mkosi_out/pyxis.efi" -nt "$chan/dev/pyxis_$ver.efi" ]; then
    log "publishing the channel (xz of the root: a few minutes)"
    rm -rf "$chan"
    scripts/pyxis-update-publish.py --base "$chan" --channel dev --version "$ver" \
        --root-image "$work/root.a" --uki "$mkosi_out/pyxis.efi" \
        --notes "install medium $ver" --gpg-homedir "$keydir" --key "$fpr" >&2
fi
scripts/pyxis-update-publish.py --base "$chan" --channel dev --verify --pubring "$pubring" >&2

# --- the live UKI -----------------------------------------------------------
log "extra initrd (mkosi/live/initrd.extra) and the live UKI"
rm -rf "$work/initrd.extra"; cp -a mkosi/live/initrd.extra "$work/initrd.extra"
install -m 0755 system/libexec/live-logs "$work/initrd.extra/usr/libexec/pyxis/live-logs"
(cd "$work/initrd.extra" && find . | LC_ALL=C sort | cpio -o -H newc -R 0:0 --quiet) > "$work/live-extra.cpio"
# The installed system's whole initrd: mkosi adds the kernel's modules and their
# firmware to initrd.cpio.zst only as it makes the UKI. Without them the stick
# had no graphics driver until half way through the splash (initrd-gpu).
objcopy --dump-section .initrd="$work/system-initrd" "$mkosi_out/pyxis.efi" "$work/uki-copy.efi"
# A driver that starts in the initrd without its firmware is dead for the whole
# session (mkosi.conf, KernelModulesInitrdExclude).
{ zstd -dcq "$work/system-initrd" 2>/dev/null || true; } | cpio -t --quiet 2>/dev/null > "$work/initrd-files" || true
grep -q '/i915\.ko' "$work/initrd-files" || { echo "the initrd has no graphics driver (or could not be listed)" >&2; exit 1; }
if grep -E '/kernel/(drivers/(net|bluetooth)|net|sound)/.*\.ko' "$work/initrd-files"; then
  echo "these drivers would start in the initrd, without their firmware" >&2; exit 1
fi
rm -f "$work/uki-copy.efi"
# systemd-stub from the image's own UKI (the tools tree ships only the signed
# bootloader, no stub): its code sections without the payload ones.
objcopy -R .osrel -R .cmdline -R .uname -R .linux -R .initrd "$mkosi_out/pyxis.efi" "$work/stub.efi"
sed -e 's/^PRETTY_NAME=.*/PRETTY_NAME="Pyxis '"$ver"' (live)"/' \
    <(debugfs -R 'cat /usr/lib/os-release' "$work/root.a" 2>/dev/null) > "$work/live-os-release"
grep -q "^PRETTY_NAME=" "$work/live-os-release" || die "could not read os-release from the root"
cmdline="root=LABEL=pyxis-live rootfstype=ext4 ro pyxis.live=1 console=ttyS0,115200 console=tty0 quiet splash loglevel=3 plymouth.ignore-serial-consoles plymouth.use-simpledrm vt.global_cursor_default=0 rd.udev.log_level=3 SYSTEMD_DEFAULT_MOUNT_RATE_LIMIT_BURST=100"
PYTHONPATH="$tools/usr/lib/python3/dist-packages${PYTHONPATH:+:$PYTHONPATH}" \
python3 "$tools/usr/bin/ukify" build \
    --stub "$work/stub.efi" \
    --linux "$mkosi_out/pyxis.vmlinuz" \
    --initrd "$work/system-initrd" --initrd "$work/live-extra.cpio" \
    --cmdline "$cmdline" --os-release "@$work/live-os-release" \
    --output "$work/pyxis-live.efi" >&2

# --- the ESP image ----------------------------------------------------------
recovery="$recovery_out/pyxis-recovery.efi"
bootefi="$tools/usr/lib/systemd/boot/efi/systemd-bootx64.efi.signed"
[ -e "$bootefi" ] || bootefi="$tools/usr/lib/systemd/boot/efi/systemd-bootx64.efi"
[ -e "$bootefi" ] || die "no systemd-boot in the tools tree"
esp="$work/esp.img"
bytes=$(( $(stat -L -c %s "$work/pyxis-live.efi") + $(stat -L -c %s "$recovery") + $(stat -c %s "$bootefi") ))
mib=$(( bytes / 1048576 + 24 ))
log "ESP image ${mib} MiB"
rm -f "$esp"; truncate -s "${mib}M" "$esp"
mkfs.vfat -F 32 -n PYXIS-ESP "$esp" >/dev/null
entry_live="pyxis-live.conf"; entry_basic="pyxis-live-basic.conf"; entry_rec="pyxis-recovery.conf"
case "$default_entry" in live) dflt="$entry_live" ;; recovery) dflt="$entry_rec" ;; *) die "PYXIS_ISO_DEFAULT: live or recovery" ;; esac
{ echo "default $dflt"; echo "timeout 3"; echo "console-mode keep"; echo "editor no"; } > "$work/loader.conf"
printf 'title   Try or install Pyxis\nsort-key 10-live\nversion %s\nefi     /EFI/pyxis/live.efi\n' "$ver" > "$work/$entry_live"
# The same system with the graphics drivers left out: the picture the firmware
# set up, drawn in software. For a machine whose own driver shows nothing.
# (systemd-stub takes an entry's options in place of its own command line
# unless Secure Boot is on.)
printf 'title   Try or install Pyxis (basic graphics)\nsort-key 20-live-basic\nversion %s\nefi     /EFI/pyxis/live.efi\noptions %s nomodeset\n' "$ver" "$cmdline" > "$work/$entry_basic"
printf 'title   Pyxis Recovery\nsort-key 90-recovery\nversion %s\nefi     /EFI/pyxis/recovery.efi\n' "$ver" > "$work/$entry_rec"
mmd -i "$esp" ::/EFI ::/EFI/BOOT ::/EFI/pyxis ::/loader ::/loader/entries
mcopy -i "$esp" "$bootefi" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$esp" "$work/pyxis-live.efi" ::/EFI/pyxis/live.efi
mcopy -i "$esp" "$recovery" ::/EFI/pyxis/recovery.efi
mcopy -i "$esp" "$work/loader.conf" ::/loader/loader.conf
mcopy -i "$esp" "$work/$entry_live" "$work/$entry_basic" "$work/$entry_rec" ::/loader/entries/

# --- the ISO tree and the image ---------------------------------------------
tree="$work/tree"
rm -rf "$tree"; mkdir -p "$tree/live" "$tree/EFI/pyxis" "$tree/EFI/BOOT"
cp "$bootefi" "$tree/EFI/BOOT/BOOTX64.EFI"      # a copy of the ESP tree, for tools that read the ISO filesystem
cp -al "$chan/dev" "$tree/pyxis"
ln "$work/root.img" "$tree/live/root.img" 2>/dev/null || cp --reflink=auto "$work/root.img" "$tree/live/root.img"
# The recovery UKI is also a plain file, for the installer to copy from a
# mounted medium (the ESP image is not mountable on a CD).
cp --reflink=auto "$recovery" "$tree/EFI/pyxis/pyxis-recovery.efi"
cat > "$tree/README.txt" <<EOF
Pyxis $ver install medium.
  pyxis/               the signed update channel (same layout as an update server)
  live/root.img        the live session's root filesystem (read-only)
  EFI/pyxis/           the recovery environment
Boot it in UEFI mode, from a disc or a USB stick.
EOF

# What file managers show for the medium: Windows, GNOME and KDE, macOS.
cp brand/pyxis.ico brand/pyxis-icon-512.png "$tree/"
cp brand/pyxis.icns "$tree/.VolumeIcon.icns"
printf '[autorun]\r\nlabel=Pyxis %s\r\nicon=pyxis.ico\r\n' "$ver" > "$tree/autorun.inf"
printf '[Volume Info]\nName=Pyxis %s\nIconFile=pyxis-icon-512.png\n' "$ver" > "$tree/.xdg-volume-info"

log "writing the ISO"
rm -f "$out.tmp"
"$xorriso_bin" -as mkisofs -r -iso-level 3 -full-iso9660-filenames \
    -volid "$label" -publisher "Pyxis" \
    -partition_offset 16 -appended_part_as_gpt \
    -append_partition 2 C12A7328-F81F-11D2-BA4B-00A0C93EC93B "$esp" \
    -e --interval:appended_partition_2:all:: -no-emul-boot -isohybrid-gpt-basdat \
    -o "$out.tmp" "$tree" >&2
mv "$out.tmp" "$out"
log "done: $out ($(du -h --apparent-size "$out" | cut -f1))"
echo "$out"
