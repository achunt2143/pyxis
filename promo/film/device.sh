#!/bin/bash
# The night shoot from this side: tells the real device what to do.
#
#   device.sh ADDRESS prepare | play | lock | restart | restore
#
# "restart" is take 1: the device starts again, so that its start is filmed.
# It reaches only a device with our key (target/w737/ssh-key), and asks it who
# it is first.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ $# = 2 ] || { sed -n '4,8s/^# \{0,1\}//p' "$0" >&2; exit 2; }
ip=$1 there=/var/lib/pyxis/film
to=(-i target/w737/ssh-key -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o ConnectTimeout=6
    -o UserKnownHostsFile=target/w737/ssh-known)
on() { ssh "${to[@]}" "root@$ip" "$@"; }
on 'grep -aq w737 /proc/device-tree/compatible' || { echo "that is not the device" >&2; exit 1; }
case "$2" in
prepare)
    dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT
    python3 -B promo/film/props.py --json "$dir"
    tar -C "$dir" -cf - . -C "$PWD/promo/film" show.sh | on "mkdir -p $there && tar --no-same-owner -C $there -xf - && sh $there/show.sh prepare" ;;
play | lock | restore) on "sh $there/show.sh $2" ;;
restart) on 'sleep 5; systemctl reboot' || true ;;
*) echo "no such take: $2" >&2; exit 2 ;;
esac
