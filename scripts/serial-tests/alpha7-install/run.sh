#!/bin/bash
# alpha7-install: from the ISO to a blank disk, then the installed disk on its own.
#   scripts/serial-tests/alpha7-install/run.sh [plain|luks|clicks|clicks-luks] [ISO]
# plain and luks drive org.pyxis.setup from the shell; clicks and clicks-luks
# click through the installer's pages (1-live-clicks.txt) and restart with its
# Restart button.
# MEDIUM=cdrom (default) or usb: how the ISO is attached for the live run.
# Output: target/a7-install/<kind>/{1-live,2-installed}.{out,serial}
set -uo pipefail
cd "$(dirname "$0")/../../.."
kind="${1:-plain}"; iso="${2:-$(ls -t target/iso/pyxis-*.iso | head -1)}"
here=scripts/serial-tests/alpha7-install
out=target/a7-install/$kind; rm -rf "$out"; mkdir -p "$out"
nv="$out/nvram.fd"; cp /usr/share/OVMF/OVMF_VARS_4M.fd "$nv"
name="a7-install-$kind"; disk="target/serial-disks/$name.qcow2"; rm -f "$disk"
enc=0; answer=(); case "$kind" in *luks) enc=1; answer=(--boot-answer "try 1 of 3=correct horse battery");; esac
script="$here/1-live.txt"
if [ "${kind#clicks}" != "$kind" ]; then
    # The encryption page's lines are kept, uncommented, only for clicks-luks.
    script="$out/1-live-clicks.txt"
    if [ "$enc" = 1 ]; then sed 's/^#ENC //' "$here/1-live-clicks.txt"; else grep -v '^#ENC ' "$here/1-live-clicks.txt"; fi > "$script"
fi
# PUSH="local:/remote ..." lays files over the live session (a fix being
# tested without rebuilding the ISO; the installed system is the ISO's image).
push=(); for p in ${PUSH:-}; do push+=(--push "$p"); done
count() { sed 's/\x1b\[[0-9;]*m//g' "$1" | grep -c "$2"; }
export A7_ENCRYPT=$enc
medium=(--cdrom "$iso"); [ "${MEDIUM:-cdrom}" = usb ] && medium=(--usb "$iso")
scripts/serial-test.py "${medium[@]}" --disk "blank:24G:$name" --keep-disk --nvram "$nv" "${push[@]}" \
    --memory 4096 --boot-timeout 400 --timeout 1300 --transcript "$out/1-live.serial" \
    -c "export A7_ENCRYPT=$enc" --script "$script" --shot-dir "$out/shots" > "$out/1-live.out" 2>&1; r1=$?
echo "1-live: exit $r1 ($(count "$out/1-live.out" '✓') passed, $(count "$out/1-live.out" '✗') failed)"
if [ "$script" != "$here/1-live.txt" ]; then
    # The Restart button ends the run (QEMU runs with -no-reboot), so judge it by
    # its checks: none failed, the install finished, and the guest did restart.
    # Host QEMU 10.2's bug: an EFI variable write (bootctl install) makes the
    # pflash flush run display work on a vCPU thread (eglMakeCurrent:
    # EGL_BAD_ACCESS), and the guest's GL contexts are killed, so the screen
    # freezes or goes black and the Restart button can't be reached. The
    # install itself is unaffected; run 2 still boots the disk.
    if [ "$(count "$out/1-live.out" '✗')" != 0 ] || ! grep -aq "must: INSTALL-FINISHED-OK" "$out/1-live.out"; then
        r1=1
    elif ! tr -d '\r' < "$out/1-live.serial" | grep -aq "^NOT-RESTARTED"; then
        echo "1-live: restarted by the Restart button"; r1=0
    elif grep -aq "EGL_BAD_ACCESS" "$out/1-live.out"; then
        echo "1-live: installed by clicks; the Restart click was lost to the host's GL bug (EGL_BAD_ACCESS), so the harness powered off"; r1=0
    else
        echo "1-live: the Restart button did not restart"; r1=1
    fi
fi
[ $r1 = 0 ] || exit 1
scripts/serial-test.py --image none --disk "$disk" --nvram "$nv" "${answer[@]}" \
    --memory 4096 --boot-timeout 400 --timeout 300 --transcript "$out/2-installed.serial" \
    -c "export A7_ENCRYPT=$enc" --script "$here/2-installed.txt" > "$out/2-installed.out" 2>&1; r2=$?
echo "2-installed: exit $r2 ($(count "$out/2-installed.out" '✓') passed, $(count "$out/2-installed.out" '✗') failed)"
exit $r2
