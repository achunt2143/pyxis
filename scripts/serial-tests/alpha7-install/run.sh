#!/bin/bash
# alpha7-install: from the ISO to a blank disk, then the installed disk on its own.
#   scripts/serial-tests/alpha7-install/run.sh [plain|luks] [ISO]
# Output: target/a7-install/<kind>/{1-live,2-installed}.{out,serial}
set -uo pipefail
cd "$(dirname "$0")/../../.."
kind="${1:-plain}"; iso="${2:-$(ls -t target/iso/pyxis-*.iso | head -1)}"
here=scripts/serial-tests/alpha7-install
out=target/a7-install/$kind; rm -rf "$out"; mkdir -p "$out"
nv="$out/nvram.fd"; cp /usr/share/OVMF/OVMF_VARS_4M.fd "$nv"
name="a7-install-$kind"; disk="target/serial-disks/$name.qcow2"; rm -f "$disk"
enc=0; answer=(); [ "$kind" = luks ] && { enc=1; answer=(--boot-answer "try 1 of 3=correct horse battery"); }
# PUSH="local:/remote ..." lays files over the live session (a fix being
# tested without rebuilding the ISO; the installed system is the ISO's image).
push=(); for p in ${PUSH:-}; do push+=(--push "$p"); done
count() { sed 's/\x1b\[[0-9;]*m//g' "$1" | grep -c "$2"; }
export A7_ENCRYPT=$enc
scripts/serial-test.py --cdrom "$iso" --disk "blank:24G:$name" --keep-disk --nvram "$nv" "${push[@]}" \
    --memory 4096 --boot-timeout 400 --timeout 1300 --transcript "$out/1-live.serial" \
    -c "export A7_ENCRYPT=$enc" --script "$here/1-live.txt" > "$out/1-live.out" 2>&1; r1=$?
echo "1-live: exit $r1 ($(count "$out/1-live.out" '✓') passed, $(count "$out/1-live.out" '✗') failed)"
[ $r1 = 0 ] || exit 1
scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" "${answer[@]}" \
    --memory 4096 --boot-timeout 400 --timeout 300 --transcript "$out/2-installed.serial" \
    -c "export A7_ENCRYPT=$enc" --script "$here/2-installed.txt" > "$out/2-installed.out" 2>&1; r2=$?
echo "2-installed: exit $r2 ($(count "$out/2-installed.out" '✓') passed, $(count "$out/2-installed.out" '✗') failed)"
exit $r2
