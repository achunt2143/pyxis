#!/bin/bash
{ # read whole before it runs, so that it can be edited meanwhile
# See README.md. Output in target/w737/test/.
set -uo pipefail
cd "$(dirname "$0")/../../.."; export PATH=$PATH:/usr/sbin:/sbin MTOOLS_SKIP_CHECK=1
here=scripts/serial-tests/w737-install; from=target/w737/install; medium=target/w737/medium; T=target/w737/test
[ -s $from/pyxis-tablet/sums ] || { echo "nothing in $from (scripts/build-w737.sh)"; exit 1; }
export PYXIS_ARCH=arm64 PYXIS_DISPLAY=firmware
P1=$((256 * 4096))      # where the first partition of the tablet's disk begins

# --- the machine: a tablet with Windows, and the stick -------------------------------

noise() { dd if=/dev/urandom of="$1" bs=1M seek="$2" count="$3" conv=notrunc status=none; }
gpt() { sfdisk -q --sector-size "$1" "$2"; }
where() { sfdisk --json "$1" --sector-size "${3:-4096}" | python3 -c "import json,sys; p=json.load(sys.stdin)['partitiontable']['partitions'][$2-1]; print(p['start'], p['size'])"; }

new_machine() { # new_machine DIR [trial]: with the system that runs from the stick
    local d=$1 n trial=${2:-}
    rm -rf "$d"; mkdir -p "$d/esp/EFI/Microsoft/Boot" "$d/esp/EFI/BOOT"
    truncate -s 127607504896 "$d/ufs0.img"
    printf '%s\n' 'label: gpt' 'start=256, size=260M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="EFI system partition"' \
        'size=128M, type=E3C9E316-0B5C-4DB8-817D-F92DF00215AE, name="Microsoft reserved partition"' \
        'size=111.3G, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, name="Basic data partition"' \
        'size=683M, type=DE94BBA4-06D1-4D40-A16A-BFD50179D6AC, attrs="RequiredPartition GUID:63"' \
        'type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7, name="Basic data partition"' | gpt 4096 "$d/ufs0.img"
    for n in 2 3 4 5; do noise "$d/ufs0.img" $(($(where "$d/ufs0.img" $n | cut -d' ' -f1) * 4096 / 1048576 + 1)) 8; done
    echo "Windows' own starter" > "$d/esp/EFI/Microsoft/Boot/bootmgfw.efi"; cp "$d/esp/EFI/Microsoft/Boot/bootmgfw.efi" "$d/esp/EFI/BOOT/BOOTAA64.EFI"
    head -c 30M /dev/urandom > "$d/esp/EFI/Microsoft/Boot/BCD"
    truncate -s 260M "$d/p1"; mkfs.vfat -F 32 -S 4096 "$d/p1" > /dev/null; mcopy -s -i "$d/p1" "$d/esp/EFI" ::/
    dd if="$d/p1" of="$d/ufs0.img" bs=1M seek=1 conv=notrunc status=none; rm "$d/p1"
    n=0
    for s in 8M 8M 12M 256M 64M; do
        n=$((n + 1)); truncate -s $s "$d/ufs$n.img"; noise "$d/ufs$n.img" 0 4
        printf 'label: gpt\nsize=2M, name="%s"\nsize=1M, name="%s"\n' "$([ $n = 5 ] && echo modemst1 || echo "XBL$n")" "$([ $n = 5 ] && echo modemst2 || echo "SEC$n")" | gpt 4096 "$d/ufs$n.img"
    done
    # The stick: the Intel Pyxis on it has partitions of the same names. Its empty one is
    # where scripts/w737-stick.sh puts the system to try.
    truncate -s "$([ -n "$trial" ] && echo 6G || echo 3G)" "$d/stick.img"
    printf '%s\n' 'label: gpt' 'size=1022M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="PYXIS-ESP"' \
        "size=100M, type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name=\"$(cat target/w737/pyxis/label)\"" "size=$([ -n "$trial" ] && echo 3G || echo 100M), name=\"_empty\"" 'name="pyxis-data"' | gpt 512 "$d/stick.img"
    noise "$d/stick.img" 1024 90
    mkdir -p "$d/intel/EFI/BOOT" "$d/intel/EFI/Linux" "$d/files"; head -c 40M /dev/urandom > "$d/intel/EFI/Linux/pyxis.efi"; echo x86 > "$d/intel/EFI/BOOT/BOOTX64.EFI"
    truncate -s 1022M "$d/p1"; mkfs.vfat -F 32 -n PYXIS-ESP "$d/p1" > /dev/null
    mcopy -s -i "$d/p1" "$d/intel/EFI" ::/; mcopy -s -o -i "$d/p1" $from/EFI $from/pyxis-tablet ::/
    mmd -i "$d/p1" ::/pyxis-logs ::/pyxis-logs/live; echo "a start that stopped" | mcopy -i "$d/p1" - ::/pyxis-logs/live/kernel.txt
    cat > "$d/emulator.cfg" <<'G'
set dtb=""
set dtbs=""
set timeout=1
if [ "$installer" = "1" ]; then set screen="console=tty0 console=ttyAMA0,115200 systemd.default_timeout_start_sec=900 systemd.default_device_timeout_sec=900"
else set screen="console=tty0 console=ttyAMA0,115200 console=tty0 systemd.setenv=PYXIS_HEALTH_NO_REBOOT=1 systemd.default_timeout_start_sec=900 systemd.default_device_timeout_sec=900"; fi
G
    mcopy -i "$d/p1" "$d/emulator.cfg" ::/pyxis-tablet/
    # The installer without a desktop is the third line of the menu.
    [ -n "$trial" ] || { env_block 3 > "$d/grubenv"; mcopy -o -i "$d/p1" "$d/grubenv" ::/pyxis-tablet/grubenv; }
    dd if="$d/p1" of="$d/stick.img" bs=1M seek=1 conv=notrunc status=none; rm "$d/p1"
    echo "the stick's" > "$d/files/THE-STICKS"
    set -- $(where "$d/stick.img" 4 512)
    mkfs.ext4 -q -L pyxis-data -d "$d/files" -E offset=$(($1 * 512)) "$d/stick.img" "$2s"
    [ -n "$trial" ] || return 0
    set -- $(where "$d/stick.img" 3 512)
    mkfs.ext4 -q -L PYXIS_W737 -d "$medium" -E offset=$(($1 * 512)) "$d/stick.img" "$2s" || say "FAILED: the pretend stick has no system to try"
}
env_block() { { printf '# GRUB Environment Block\nnext=%s\n' "$1"; head -c 1024 /dev/zero | tr '\0' '#'; } | head -c 1024; }

part() { # part IMAGE NUMBER [SECTOR]: its sum
    set -- "$1" "$2" "${3:-4096}"; set -- "$1" "$3" $(where "$1" "$2" "$3")
    dd if="$1" bs=1M iflag=skip_bytes,count_bytes skip=$(($3 * $2)) count=$(($4 * $2)) status=none | sha256sum | cut -c1-16
}
# What nothing may change, whatever happens.
precious() { # precious DIR
    local n
    for n in 1 2 3 4 5; do sha256sum < "$1/ufs$n.img" | cut -c1-16; done
    for n in 2 4 5; do echo "disk $n $(part "$1/ufs0.img" $n) $(where "$1/ufs0.img" $n)"; done
    for n in 2 3 4; do echo "stick $n $(part "$1/stick.img" $n 512)"; done
    for n in Linux/pyxis.efi BOOT/BOOTX64.EFI; do mcopy -n -i "$1/stick.img@@1M" "::/EFI/$n" - | sha256sum | cut -c1-16; done
}
ufs() { # ufs DIR [NUMBERS]: the tablet's six disks. BAD=file: the first fails as that says
    local n drive
    echo "-device ufs,id=ufs0"
    for n in ${2:-0 1 2 3 4 5}; do
        drive=file=$1/ufs$n.img,format=raw
        [ "$n" != 0 ] || [ -z "${BAD:-}" ] || drive=driver=raw,file.driver=blkdebug,file.config=$BAD,file.image.driver=file,file.image.filename=$1/ufs0.img
        # cache=none: like the tablet's, this storage has what it was given. Otherwise this computer
        # keeps all 3 GB of the system until the installer asks for it to be saved, and when that
        # takes over a minute the kernel resets the storage, which the emulator's doesn't survive.
        echo "-drive $drive,if=none,cache=none,id=lu$n -device ufs-lu,drive=lu$n,bus=ufs0,lun=$n"
    done
}
say() { echo "$*"; case $* in *FAILED*) echo "$*" >> $T/failed ;; esac; }
is() { if [ "$2" = "$3" ]; then say "  $1: as it should be"; else say "  $1: FAILED"; diff <(echo "$2") <(echo "$3") | head -n 8; fi; }

# --- one start -----------------------------------------------------------------------

install() { # install DIR NAME ANSWER LAST-QUESTION HOW-IT-ENDS: the installer, from the stick
    local d=$1 ask=()
    [ "$3" = - ] || ask=(--boot-answer "only Enter to stop: =$3")
    precious "$d" > "$d/before"
    PYXIS_ROOT_BUS=usb PYXIS_QEMU_ARGS="$(ufs "$d" | tr '\n' ' ')" timeout 3000 python3 -u scripts/serial-test.py --image "$d/stick.img" \
        --no-overlay --memory 4096 --boot-timeout 2400 --transcript "$T/$2.serial" \
        "${ask[@]}" --boot-answer "$4=" --boot-watch "reboot: $5" > "$T/$2.out" 2>&1 \
        || say "$2: FAILED: $(tail -n 1 "$T/$2.out")"
    grep -q "saw .*reboot: $5" "$T/$2.out" && say "$2: reached the end"
    is "$2, the firmware, the recovery partitions and the rest of the stick" "$(cat "$d/before")" "$(precious "$d")"
}
start() { # start DIR SUITE [ENTRY] [with-stick]: the installed system
    local d=$1 e=${3:-} more="" image bus=virtio4k
    image=$d/helper.img
    # The emulator's firmware can't read this kind of storage, so a small disk with a copy
    # of the installed start-up partition starts it. `third` starts the installed disk
    # itself, on another kind of bus. So do live-*: GRUB counts the tries on it.
    if [ "$2" = third ] || [ "${2#live-}" != "$2" ]; then
        image=$d/ufs0.img bus=usb4k more=$(ufs "$d" "1 2 3 4 5" | tr '\n' ' ')
    else
        rm -f "$image"; truncate -s 270M "$image"
        printf 'label: gpt\nstart=256, size=66560, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="helper"\n' | gpt 4096 "$image"
        dd if="$d/ufs0.img" of="$image" bs=1M skip=1 seek=1 count=260 conv=notrunc status=none
        more=$(ufs "$d" | tr '\n' ' ')
    fi
    if [ -n "$e" ]; then
        env_block "$e" > "$d/grubenv"; mcopy -o -i "$image@@1M" "$d/grubenv" ::/pyxis/grubenv
    fi
    [ -z "${4:-}" ] || more="$more -device qemu-xhci,id=stickbus -drive file=$d/stick.img,format=raw,if=none,id=stick -device usb-storage,bus=stickbus.0,drive=stick"
    precious "$d" > "$d/before"
    set -- "$1" "$2" --timeout 900 --script $here/$2.txt
    # Nothing is typed before the start menu is past: it would take the first letters for itself.
    if [ "$2" != own-menu ]; then set -- "$@" --boot-answer "Loading Pyxis="; else set -- "$1" "$2" --boot-answer "only Enter to stop: =update pyxis" --boot-watch "PYXIS IS INSTALLED[^$]*Press Enter to restart"; fi
    PYXIS_ROOT_BUS=$bus PYXIS_QEMU_ARGS="$more" timeout 7200 python3 -u scripts/serial-test.py --image "$image" --no-overlay --memory 4096 \
        --boot-timeout 1800 --transcript "$T/$2.serial" "${@:3}" ${LIVE:-} > "$T/$2.out" 2>&1 || say "$2: FAILED: $(tail -n 1 "$T/$2.out")"
    say "$2: $(grep -c '✓ must' "$T/$2.out") passed, $(grep -c '✗' "$T/$2.out") not"
    grep '✗\|^\[fail' "$T/$2.out" && say "$2: FAILED"
    is "$2, the firmware, the recovery partitions and the rest of the stick" "$(cat "$d/before")" "$(precious "$d")"
}

# --- the parts -----------------------------------------------------------------------

part_no() { # nobody types the words: nothing is ever written to the tablet
    local d=$T/no was
    new_machine "$d"; was=$(stat -c '%n %y' "$d"/ufs?.img)
    install "$d" no "" "Press Enter to turn the tablet off" "Power down"
    is "no, all of the tablet" "$was" "$(stat -c '%n %y' "$d"/ufs?.img)"
    grep -q "Nothing on the tablet was changed" "$T/no.serial" || say "no: FAILED: it doesn't say so"
    mdir -b -i "$d/stick.img@@1M" ::/tablet-firmware ::/pyxis-logs/install
}
part_screen() { # as the owner meets it: on the screen, on a keyboard, with a mistake in the words
    local d=$T/screen was
    new_machine "$d"; was=$(stat -c '%n %y' "$d"/ufs?.img)
    sed -i 's/console=tty0 console=ttyAMA0,115200 systemd.default/console=ttyAMA0,115200 console=tty0 systemd.default/' "$d/emulator.cfg"
    mcopy -o -i "$d/stick.img@@1M" "$d/emulator.cfg" ::/pyxis-tablet/
    PYXIS_ROOT_BUS=usb PYXIS_QEMU_ARGS="$(ufs "$d" | tr '\n' ' ')" timeout 900 python3 $here/screen.py "$d" "erase window" "" > "$T/screen.out" 2>&1 \
        && say "screen: switched off; look at target/serial-shots/w737-install-*.png" || say "screen: FAILED: $(tail -n 1 "$T/screen.out")"
    is "screen, all of the tablet" "$was" "$(stat -c '%n %y' "$d"/ufs?.img)"
    rm -rf "$d"
}
part_errors() { # a disk that can't be read in one place, and then the same tablet at its slowest
    local d=$T/bad was
    new_machine "$d"; was=$(stat -c '%n %y' "$d"/ufs?.img)
    # In the fourth place the test reads: three eighths in, counted in 512 bytes.
    printf '[inject-error]\nevent = "read_aio"\nerrno = "5"\nsector = "%s"\n' $((127607504896 / 8 * 3 / 4194304 * 8192 + 64)) > "$d/bad.conf"
    BAD=$d/bad.conf install "$d" errors - "The next start from the stick runs it slower[^$]*Press Enter to turn the tablet off" "Power down"
    is "errors, all of the tablet" "$was" "$(stat -c '%n %y' "$d"/ufs?.img)"
    is "errors, the next start" "next=4" "$(mcopy -n -i "$d/stick.img@@1M" ::/pyxis-tablet/grubenv - | grep -a next=)"
    install "$d" slower "erase windows" "PYXIS IS INSTALLED[^$]*Press Enter to restart" "Restarting system"
    is "slower, the installed description" "$(sha256sum < $from/pyxis-tablet/tablet-slow.dtb)" "$(mcopy -n -i "$d/ufs0.img@@1M" ::/pyxis/tablet.dtb - | sha256sum)"
    is "slower, the installed menu" "set storage=slow" "$(mcopy -n -i "$d/ufs0.img@@1M" ::/pyxis/root.cfg - | grep '^set storage')"
    rm -rf "$d"
}
part_install() {
    local d=$T/yes n
    new_machine "$d"
    install "$d" install "Erase Windows" "PYXIS IS INSTALLED[^$]*Press Enter to restart" "Restarting system"
    sfdisk --sector-size 4096 -d "$d/ufs0.img" | tee "$T/table.txt"
    for n in Microsoft/Boot/bootmgfw BOOT/BOOTAA64; do
        is "$n.efi" "$(sha256sum < $from/EFI/BOOT/BOOTAA64.EFI)" "$(mcopy -n -i "$d/ufs0.img@@1M" "::/EFI/$n.efi" - | sha256sum)"
        is "$n-windows.efi" "Windows' own starter" "$(mcopy -n -i "$d/ufs0.img@@1M" "::/EFI/$n-windows.efi" -)"
    done
    is "the rest of Windows' start-up files" "$(sha256sum < "$d/esp/EFI/Microsoft/Boot/BCD")" "$(mcopy -n -i "$d/ufs0.img@@1M" ::/EFI/Microsoft/Boot/BCD - | sha256sum)"
    for n in 1 2 3 4 5; do
        is "the stick's copy of firmware $n" "$(sha256sum < "$d/ufs$n.img")" "$(mcopy -n -i "$d/stick.img@@1M" "::/tablet-firmware/$n.xz" - | xz -dc | sha256sum)"
    done
}
part_trial() { # as the owner meets it: the desktop from the stick, the Setup app, Restart, the tablet's own
    local d=$T/trial n s=$T/trial-live.txt
    new_machine "$d" trial
    # The Intel stick's test clicks the same pages. This emulator is many times slower.
    { cat $here/trial-before.txt; sed '/^#ENC /d; s/^sleep 1$/sleep 8/; s/^sleep [23]$/sleep 25/; s/^sleep 5$/sleep 40/
        s/--seconds 1500/--seconds 6000/g; s/seq 1 700/seq 1 2500/; s/^sleep 120; echo/sleep 600; echo/
        s/Unnamed disk/QEMU HARDDISK/; s|/var/tmp/|/run/|g' scripts/serial-tests/alpha7-install/1-live-clicks.txt; } > "$s"
    precious "$d" > "$d/before"
    # Drawn by this computer's graphics card, as the tablet's normal start is by its own. The
    # clock starts where the tablet's does.
    env -u PYXIS_DISPLAY PYXIS_RTC=1970-01-01T22:20:18 PYXIS_ROOT_BUS=usb PYXIS_QEMU_ARGS="$(ufs "$d" | tr '\n' ' ')" timeout 9000 python3 -u scripts/serial-test.py --image "$d/stick.img" \
        --no-overlay --memory 4096 --boot-timeout 1800 --boot-answer "Loading Pyxis=" --timeout 6000 --script "$s" --shot-dir "$T/shots" --transcript "$T/trial.serial" > "$T/trial.out" 2>&1
    say "trial: $(grep -c '✓ must' "$T/trial.out") passed, $(grep -c '✗' "$T/trial.out") not"; grep '✗' "$T/trial.out" && say "trial: FAILED"
    grep -q '✓ must: INSTALL-FINISHED-OK' "$T/trial.out" || say "trial: FAILED: not installed: $(tail -n 1 "$T/trial.out")"
    if tr -d '\r' < "$T/trial.serial" | grep -aq '^NOT-RESTARTED'; then say "trial: FAILED: the Restart button did not restart"; fi
    is "trial, the firmware, the recovery partitions and the rest of the stick" "$(cat "$d/before")" "$(precious "$d")"
    is "trial, the log of the start before" "a start that stopped" "$(mcopy -n -i "$d/stick.img@@1M" ::/pyxis-logs/live-before/kernel.txt -)"
    sfdisk --sector-size 4096 -d "$d/ufs0.img" | tee "$T/table-trial.txt"
    for n in Microsoft/Boot/bootmgfw BOOT/BOOTAA64; do
        is "trial, $n.efi" "$(sha256sum < $from/EFI/BOOT/BOOTAA64.EFI)" "$(mcopy -n -i "$d/ufs0.img@@1M" "::/EFI/$n.efi" - | sha256sum)"
        is "trial, $n-windows.efi" "Windows' own starter" "$(mcopy -n -i "$d/ufs0.img@@1M" "::/EFI/$n-windows.efi" -)"
    done
    mdir -b -i "$d/stick.img@@1M" ::/pyxis-logs/live
    # Only the installer copies the emulator's words.
    mcopy -o -i "$d/ufs0.img@@1M" "$d/emulator.cfg" ::/pyxis/
    start "$d" trial-after
}
part_update() { # from the stick, and again from the tablet's own menu
    env_block 3 > "$T/up/grubenv"; mcopy -o -i "$T/up/stick.img@@1M" "$T/up/grubenv" ::/pyxis-tablet/grubenv
    [ -n "${1:-}" ] || install "$T/up" update "update pyxis" "PYXIS IS INSTALLED[^$]*Press Enter to restart" "Restarting system"
    start "$T/up" own-menu 4 with-stick
    # An image made with W737_SSH=1 lets this computer's key in, and nobody else.
    /usr/sbin/debugfs -R "stat /usr/lib/pyxis/ssh/authorized_keys" target/w737/pyxis/root.img 2>/dev/null | grep -q Inode || { start "$T/up" updated; return; }
    export PYXIS_SSH_PORT=2237; ssh_in > "$T/ssh.txt" 2>&1 & start "$T/up" updated; wait $!
    is "SSH: root by key, no other way, the image's own keys not there" "$(printf '%s\n' root ssh.service:active other-key:refused password:refused image-keys:0 still-there | sort)" "$(grep -v '^waiting\|^ssh: \|^Connection\|^kex' "$T/ssh.txt" | sort)"
}
ssh_in() {
    local to="-p $PYXIS_SSH_PORT -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=8 -o IdentitiesOnly=yes -o IdentityAgent=none" i
    local mine="ssh $to -o BatchMode=yes -i target/w737/ssh-key root@127.0.0.1" no='Permission denied (publickey)'
    for i in $(seq 1 120); do
        $mine 'id -un; echo "ssh.service:$(systemctl is-active ssh)"; echo "image-keys:$(ls /etc/ssh/ssh_host_* 2>/dev/null | wc -l)"' 2>&1 && break
        echo "waiting $i"; sleep 5
    done
    # Refused in so many words: a machine that is gone refuses everybody.
    rm -f "$T/other-key"*; ssh-keygen -q -t ed25519 -N '' -f "$T/other-key"
    [[ $(ssh $to -o BatchMode=yes -i "$T/other-key" root@127.0.0.1 true 2>&1) == *"$no"* ]] && echo other-key:refused
    [[ $(ssh $to -o PubkeyAuthentication=no root@127.0.0.1 true < /dev/null 2>&1) == *"$no"* ]] && echo password:refused
    $mine 'touch /run/ssh-checked; echo still-there'
}
# --- an update over the network -------------------------------------------------------

board=mkosi/w737/tree/usr/libexec/pyxis/update-board     # the one here, whatever the image has
next_version() { # the system there is now, calling itself one newer, in $T/channel
    local v d=$T/channel key; v=$(sed 's/^pyxis_//' target/w737/pyxis/label)
    rm -rf "$d"; mkdir -p "$d/b"
    cp --sparse=always target/w737/pyxis/root.img "$d/root.img"
    debugfs -R "dump /usr/lib/os-release $d/os" "$d/root.img" 2> /dev/null
    sed -i "s/$v/$v.1/" "$d/os"; grep -q "IMAGE_VERSION=.*$v.1" "$d/os" || { say "live: FAILED: no newer version"; return 1; }
    debugfs -w -f - "$d/root.img" > /dev/null 2>&1 <<< "rm /usr/lib/os-release
write $d/os /usr/lib/os-release
sif /usr/lib/os-release mode 0100644
rm /usr/libexec/pyxis/update-board
write $board /usr/libexec/pyxis/update-board
sif /usr/libexec/pyxis/update-board mode 0100755"
    cp $from/pyxis-tablet/{linux,initrd,initrd-logs,initrd-install,tablet.dtb,tablet-slow.dtb,tablet-graphics.dtb,grubenv-new,installed.cfg,BOOTAA64.EFI} "$d/b/"
    sed "s/pyxis_$v/pyxis_$v.1/; s/root_sum=[0-9a-f]*/root_sum=$(sha256sum < "$d/root.img" | cut -d' ' -f1)/" $from/pyxis-tablet/facts > "$d/b/facts"
    tar -C "$d/b" -cf "$d/boot.tar" .; xz -T0 -1 "$d/root.img"
    key=$(GNUPGHOME=target/keys/update gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="fpr"{print $10; exit}')
    scripts/pyxis-update-publish.py --base "$d/www" --channel dev --version "$v.1" --root-image "$d/root.img.xz" --boot-files "$d/boot.tar" \
        --notes "Tablet test" --gpg-homedir target/keys/update --key "$key"
    rm -rf "$d/b" "$d/boot.tar" "$d/root.img.xz"
}
part_bad() { # three starts that say they are not healthy (only a dev image can be told to), then the one from before
    # Written on the disk itself: what the harness pushes in needs the marker already there.
    local n at i=$T/live-bad/ufs0.img etc=/lib/pyxis/etc/upper/pyxis; : > "$T/health-fail"
    at=$(sfdisk --json "$i" --sector-size 4096 2> /dev/null | python3 -c "import json,sys
for p in json.load(sys.stdin)['partitiontable']['partitions']:
    if p.get('name') == 'pyxis-data': print(p['start'] * 4096)")
    e2fsck -fy "$i?offset=$at" > /dev/null 2>&1
    for n in dev-image health-fail; do debugfs -w -R "write $T/health-fail $etc/$n" "$i?offset=$at" > /dev/null 2>&1; done
    debugfs -R "ls $etc" "$i?offset=$at" 2> /dev/null | grep -q health-fail || say "live: FAILED: the fault was not put in"
    for n in 1 2 3; do
        PYXIS_ROOT_BUS=usb4k PYXIS_QEMU_ARGS="$(ufs "$T/live-bad" "1 2 3 4 5" | tr '\n' ' ')" timeout 1800 python3 -u scripts/serial-test.py \
            --image "$T/live-bad/ufs0.img" --no-overlay --memory 4096 --boot-timeout 1500 --transcript "$T/bad-$n.serial" \
            --boot-answer "Loading Pyxis=" --boot-watch "reboot: Restarting system" > "$T/bad-$n.out" 2>&1
        # The start menu took one of its three tries for this start, so it was the new version's.
        [ "$(mcopy -o -i "$i@@1M" ::/pyxis/grubenv - | grep -E '^(trial|tries)=.' | tr '\n' ' ')" = "trial=/pyxis-2 tries=$((3 - n)) " ] && grep -q 'saw .*Restarting system' "$T/bad-$n.out" && say "live: start $n was not healthy, and it restarted" || say "live: FAILED: bad start $n"
    done
    LIVE="--push $board:/run/tree/update-board" start "$T/live-bad" live-3
}
part_live() { # LIVE: a good one stays; one that is not healthy three times is left again
    local d=$T/live n; next_version || return 1
    # The emulator is slow, but here it does start again when the check fails.
    sed 's/PYXIS_HEALTH_NO_REBOOT=1/PYXIS_HEALTH_TIMEOUT=160/' "$d/emulator.cfg" > "$d/e.cfg"; mcopy -o -i "$d/ufs0.img@@1M" "$d/e.cfg" ::/pyxis/emulator.cfg
    LIVE="--update-server $T/channel/www --push $board:/var/lib/pyxis/update-board" start "$d" live-1 1
    [ ! -e "$T/failed" ] || return 1
    copy "$d" "$T/live-bad"
    start "$d" live-2 &
    (export PYXIS_VM_SLOT=2; part_bad)
    wait
}
renew() { mcopy -s -o -i "${1:-$T/up}/stick.img@@1M" $from/EFI $from/pyxis-tablet ::/; }   # the build there is now
copy() { rm -rf "$2"; cp -r --sparse=always "$1" "$2"; }

mkdir -p $T; [ -n "${PYXIS_VM_SLOT:-}" ] || rm -f $T/failed
case ${1:-all} in
all)
    (export PYXIS_VM_SLOT=2; part_no; part_errors) > $T/part-no.txt 2>&1 & part_install
    # The rest starts what this installed: without it, each part would only wait for its time to be up.
    grep -q '^install: FAILED' $T/failed 2>/dev/null && { wait; cat $T/part-no.txt; echo "NOT INSTALLED, so the rest was not run:"; cat $T/failed; exit 1; }
    start $T/yes start "" with-stick
    start $T/yes desktop
    wait; cat $T/part-no.txt
    copy $T/yes $T/up
    part_screen > $T/part-screen.txt 2>&1 &
    (export PYXIS_VM_SLOT=2; part_update) > $T/part-update.txt 2>&1 &
    start $T/yes second 2; start $T/yes third 3
    wait; cat $T/part-screen.txt $T/part-update.txt; part_trial ;;
no) part_no ;;
screen) part_screen ;;
errors) part_errors ;;
install) part_install ;;
start) start $T/yes start "" with-stick ;;
desktop) start $T/yes desktop ;;
again) start $T/yes second 2; start $T/yes third 3 ;;
trial) part_trial ;;
trial-after) start $T/trial trial-after ;;
update) copy $T/yes $T/up; renew; part_update ;;
ssh) copy $T/yes $T/up; renew; part_update from-its-own-menu ;;
live) copy $T/yes $T/live; renew $T/live; env_block 3 > $T/live/grubenv; mcopy -o -i $T/live/stick.img@@1M $T/live/grubenv ::/pyxis-tablet/grubenv
    install $T/live update "update pyxis" "PYXIS IS INSTALLED[^$]*Press Enter to restart" "Restarting system"; part_live ;;
live-again) part_live ;;
live-bad) part_bad ;;
live-3) LIVE="--push $board:/run/tree/update-board" start "$T/live-bad" live-3 ;;
own-menu) copy $T/yes $T/up; part_update menu ;;
esac
if [ -e $T/failed ]; then echo "FAILED:"; cat $T/failed; exit 1; fi
echo "ALL OF IT PASSED"
exit 0
}
