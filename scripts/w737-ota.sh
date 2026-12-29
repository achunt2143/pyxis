#!/usr/bin/env bash
# Offer the Galaxy Book2 tablet a system update, for Settings > Updates to find there.
#
#   scripts/w737-ota.sh [ADDRESS]    until Ctrl+C; without an address it looks on this network
#
# The files are target/w737/medium/pyxis, from `W737_SSH=1 W737_VERSION=... scripts/build-w737.sh`.
# They hold Samsung's firmware, so they are not put on the network: they go through the SSH
# connection, and the tablet finds them at an address of its own (127.0.0.1).
set -euo pipefail
cd "$(dirname "$0")/.."; work=$PWD/target/w737; port=8123
die() { echo "w737-ota: $*" >&2; exit 1; }
[ -s "$work/medium/pyxis/SHA256SUMS" ] || die "no update in $work/medium/pyxis"
to=(-i "$work/ssh-key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o ConnectTimeout=5
    -o UserKnownHostsFile="$work/ssh-known" -o StrictHostKeyChecking=accept-new -o LogLevel=ERROR)
is_tablet() { ssh "${to[@]}" "root@$1" 'grep -aq w737 /proc/device-tree/compatible' 2> /dev/null; }
ip=${1:-}
if [ -z "$ip" ]; then
    net=$(ip -4 route show default | sed -n 's/.* src \([0-9.]*\)\.[0-9]* .*/\1/p' | head -n 1)
    for n in $(seq 1 254); do ping -c1 -W1 -q "$net.$n" > /dev/null 2>&1 & [ $((n % 32)) != 0 ] || wait; done; wait
    for i in $(ip neigh show | awk '/lladdr/ && $1 ~ /^[0-9.]+$/ {print $1}'); do
        timeout 3 bash -c "exec 3<>/dev/tcp/$i/22" 2> /dev/null && is_tablet "$i" && { ip=$i; break; }
    done
fi
[ -n "$ip" ] && is_tablet "$ip" || die "the tablet doesn't answer: is it on, and on this Wi-Fi?"
offered=$(cd "$work/medium/pyxis" && ls pyxis_*.root.raw.xz | sed 's/^pyxis_\(.*\)\.root\.raw\.xz$/\1/' | tail -n 1)
echo "the tablet is at $ip; offering $offered"

www=$(mktemp -d); trap 'kill $(jobs -p) 2> /dev/null; rm -rf "$www"' EXIT
ln -s "$work/medium/pyxis" "$www/dev"
python3 scripts/pyxis-update-publish.py --base "$www" --serve $port > "$www/log" 2>&1 &
# The tablet's own helper may be older than this and unable to finish an update: use the tree's.
ssh "${to[@]}" "root@$ip" 'cat > /var/lib/pyxis/update-board.new && chmod 755 /var/lib/pyxis/update-board.new && mv /var/lib/pyxis/update-board.new /var/lib/pyxis/update-board' \
    < mkosi/w737/tree/usr/libexec/pyxis/update-board
ssh "${to[@]}" "root@$ip" "set -e
mkdir -p /etc/pyxis; printf 'base=http://127.0.0.1:$port\nchannel=dev\n' > /etc/pyxis/update.conf
/usr/libexec/pyxis/pyxis-update-config
d=/run/systemd/system/pyxis-echo.service.d
if ! cmp -s /var/lib/pyxis/update-board /usr/libexec/pyxis/update-board && [ ! -e \$d/helper.conf ]; then
    /var/lib/pyxis/update-board boot
    mkdir -p \$d; printf '[Service]\nEnvironment=PYXIS_UPDATE_BOARD=/var/lib/pyxis/update-board\n' > \$d/helper.conf
    systemctl daemon-reload; systemctl restart pyxis-echo
fi"
# The tablet looks at once, as in its daily check: that shows in Settings, and as a notification.
# Then its state, whenever that changes, for as long as the connection lasts.
echo "on the tablet: Settings > Updates. Leave this running until it says ready."
ssh "${to[@]}" -o ExitOnForwardFailure=yes -o ServerAliveInterval=15 -R $port:127.0.0.1:$port "root@$ip" '
export XDG_RUNTIME_DIR=/run/user/$(id -u "$(cat /var/lib/pyxis/session-user)")
call() { echo-cli call org.pyxis.update "$@" 2>&1; }
for i in $(seq 1 60); do echo-cli ping > /dev/null 2>&1 && break; sleep 1; done
call check --args "{\"automatic\": true}" > /dev/null; was=
while :; do
    is=$(call getState | grep -E "\"(state|progress|error)\"" | tr -s " \n" " ")
    [ "$is" = "$was" ] && echo -n . || echo "$(date +%T)$is"; was=$is; sleep 10
done' < /dev/null || true
echo "the connection to the tablet has ended"
