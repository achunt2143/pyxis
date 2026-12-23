#!/bin/bash
# alpha7-update: build B and C from the tree (A is the image already in
# target/mkosi), publish them to a dev channel as each run needs, and drive the
# runs in README.md over one disk and NVRAM. Everything lands in target/a7-update.
#
#   scripts/serial-tests/alpha7-update/run.sh [FROM_STAGE]
#
# Stages: images publish-b disk run1 publish-c run2 fail run3 recovery run4.
# FROM_STAGE resumes (earlier stages' outputs must be there). Signing needs the
# dev update key in target/keys/update (scripts/pyxis-update-keygen.sh), the
# one whose public half is system/update/import-pubring.dev.gpg.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../.."
# The dev update key: this checkout's, else the main checkout's (a worktree has none).
keydir=target/keys/update
[ -d "$keydir" ] || keydir="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/target/keys/update"
here=scripts/serial-tests/alpha7-update
out=target/a7-update
disk=$out/disk.qcow2
nv=$out/nvram.fd
chan=$out/channel
key="${PYXIS_UPDATE_KEY:-AC4937D9EEC002603C537611EF8DF51EE3B6E51A}"
A="$(cat VERSION)"; B="$A.1"; C="$A.2"
mkdir -p "$out"
printf 'A=%s\nB=%s\nC=%s\n' "$A" "$B" "$C" > "$out/versions.env"
stages=(images publish-b disk run1 publish-c run2 fail run3 recovery run4)
from="${1:-images}"
go=0
log() { echo "[alpha7-update $(date +%T)] $*"; }

harness() {  # harness NAME ARGS...: one run over the disk, transcript kept
    local name=$1; shift
    scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" \
        --push "$out/versions.env:/var/tmp/a7/versions.env" \
        --transcript "$out/$name.serial" "$@"
}

# The root partition (GPT entry 2, slot A, labelled pyxis_<ver>) out of a raw disk.
extract_root() {
    local raw=$1 dst=$2 start size
    read -r start size < <(sfdisk -J "$raw" | python3 -c 'import json,sys; p=json.load(sys.stdin)["partitiontable"]["partitions"][1]; print(p["start"], p["size"])')
    dd if="$raw" of="$dst" bs=1M iflag=skip_bytes,count_bytes conv=sparse status=none \
        skip=$((start * 512)) count=$((size * 512))
}

publish() {  # publish VERSION
    local v=$1
    scripts/pyxis-update-publish.py --base "$chan" --channel dev --version "$v" \
        --root-image "$out/$v/root.raw" --uki "$out/$v/pyxis.efi" --notes "alpha7-update test $v" \
        --gpg-homedir "$keydir" --key "$key"
    scripts/pyxis-update-publish.py --base "$chan" --channel dev --verify \
        --pubring system/update/import-pubring.dev.gpg
}

for stage in "${stages[@]}"; do
    [ "$stage" = "$from" ] && go=1
    [ "$go" = 1 ] || continue
    log "stage $stage"
    case "$stage" in
    images)
        # A: the image make image-dev built. B, C: the same tree, newer versions.
        [ -f target/mkosi/pyxis.raw ] || { echo "no target/mkosi/pyxis.raw (make image-dev)"; exit 1; }
        mkdir -p "$out/$A"; cp --reflink=auto target/mkosi/pyxis.raw target/mkosi/pyxis.efi "$out/$A/"
        for v in "$B" "$C"; do
            # --force before the verb: after it, mkosi ignores it, finds the old
            # output and exits 0 having built nothing.
            rm -f target/mkosi/pyxis.raw target/mkosi/pyxis.efi
            mkosi --directory mkosi --profile=dev --image-version="$v" --force build > "$out/build-$v.log" 2>&1 ||
                { echo "mkosi build of $v failed: $out/build-$v.log"; exit 1; }
            mkdir -p "$out/$v"; mv target/mkosi/pyxis.raw target/mkosi/pyxis.efi "$out/$v/"
            grep -aq "root=PARTLABEL=pyxis_$v " "$out/$v/pyxis.efi" || { echo "$v: UKI names another version"; exit 1; }
            extract_root "$out/$v/pyxis.raw" "$out/$v/root.raw"
            rm "$out/$v/pyxis.raw"
        done
        # Put A back where make image-dev left it.
        cp --reflink=auto "$out/$A/pyxis.raw" "$out/$A/pyxis.efi" target/mkosi/
        rm "$out/$A/pyxis.efi" ;;
    publish-b) rm -rf "$chan"; publish "$B" ;;
    disk)
        rm -f "$disk" "$nv"
        qemu-img convert -O qcow2 "$out/$A/pyxis.raw" "$disk" ;;
    run1) harness run1 --update-server "$chan" --timeout 900 --script "$here/1-first.txt" ;;
    publish-c) publish "$C" ;;
    run2) harness run2 --update-server "$chan" --timeout 900 --script "$here/2-updated.txt" ;;
    fail)
        # Three boots of C, each failing its health check and rebooting (which
        # ends the run). Asserted afterwards, by run 3.
        for try in 1 2 3; do
            harness "fail$try" --boot-timeout 400 --timeout 500 \
                -c '. /var/tmp/a7/versions.env; cat /proc/cmdline; grep -q "pyxis_$C" /proc/cmdline && sleep 400; echo NOT-C' || true
            grep -ao "root=PARTLABEL=pyxis_[^ ]*" "$out/fail$try.serial" | head -1 || true
        done ;;
    run3) harness run3 --timeout 300 --script "$here/3-rolledback.txt" ;;
    recovery) python3 "$here/recovery.py" "$disk" "$nv" "$C" "$out/recovery.serial" ;;
    run4) harness run4 --timeout 300 --script "$here/4-otherslot.txt" ;;
    esac
done
log "done"
