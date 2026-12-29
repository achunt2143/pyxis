#!/bin/sh
# What a real device does while it is filmed (the night shoot, ALPHA8_PLAN.md).
# Runs on the device as root; promo/film/device.sh sends it there.
#
#   show.sh prepare   a clean desktop. The user's settings, notes, contacts and
#                     tasks are put aside first, and Ada's are shown instead.
#                     Stops if windows are open: closing them is the user's.
#   show.sh play      the show, about 25 s, after five still seconds
#   show.sh lock      the windows blur away, the clock stays
#   show.sh restore   everything of the user's back where it was
#
# It uses only what Pyxis can already be asked to do, and no pointer: windows
# are opened, sent away and fetched by name, and the cards come by their key.
export XDG_RUNTIME_DIR=${PYXIS_RUNTIME_DIR:-$(ls -d /run/user/*/pyxis/echo.sock 2>/dev/null | head -n 1 | sed 's|/pyxis/echo.sock||')}
HERE=/var/lib/pyxis/film            # not /tmp: one take restarts the device
KEPT=$HERE/settings
KEYS="pyxis.wallpaper pyxis.wallpaper.motion pyxis.wallpaper.pinnedTime pyxis.location pyxis.theme pyxis.dnd pyxis.lock.after"
APPS="notes contacts tasks"
DATA=/var/lib/pyxis/data

evo() { echo-cli call org.pyxis.evo "$1" --interface org.pyxis.evo --args "${2:-{\}}" 2> /dev/null; }
setting() { echo-cli call org.pyxis.settings "$1" --interface org.pyxis.settings --args "$2" 2> /dev/null; }
put() { setting set "{\"key\":\"$1\",\"value\":$2}" > /dev/null; }
# The windows as "id app_id", front ones last.
windows() { evo ListWindows | tr -d ' \n' | sed 's/{"/\n{"/g' | sed -n 's/.*"app_id":"\([^"]*\)".*"window_id":"\{0,1\}\([^",}]*\).*/\2 \1/p' | grep -v bloom; }
window() { windows | awk -v a="$1" '$2 == a { print $1; exit }'; }
act() { id=$(window "$2"); [ -n "$id" ] && evo "$1" "{\"window_id\":$id}" > /dev/null; }
open() { pyxis-appctl launch "org.pyxis.$1" > /dev/null 2>&1; }

# Keys go in as the keyboard's own: a write to its event device is an event of
# it. 24 bytes each on a 64-bit machine: 16 of time, type, code, value.
keyboard() { for e in /sys/class/input/event*; do
    # The one with a Tab, a Super and letters.
    set -- $(cat "$e/device/capabilities/key"); eval "low=\${$#}"
    case $low in *fffffffffffffe | *ffffffffffffffe) echo "/dev/input/${e##*/}"; return ;; esac
done; }
raw() { printf '\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0'"$(printf '\\%03o\\%03o\\%03o\\%03o\\%03o\\0\\0\\0' "$1" 0 $(($2 % 256)) $(($2 / 256)) "$3")"; }
press() { for k in "$@"; do { raw 1 "$k" 1; raw 0 0 0; } > "$KB"; sleep 0.04; done
          for k in "$@"; do { raw 1 "$k" 0; raw 0 0 0; } > "$KB"; done; }
close_ours() { for a in $APPS; do act CloseWindow org.pyxis.$a; done; }
close_all() { for w in $(windows | cut -d' ' -f1); do evo CloseWindow "{\"window_id\":$w}" > /dev/null; done; }
DUSK=1097
SUPER=125 TAB=15 D=32 ESC=1

case "$1" in
prepare)
    [ -z "$(windows)" ] || { echo "still open, close them first: $(windows | cut -d' ' -f2 | tr '\n' ' ')"; exit 1; }
    if [ ! -e "$KEPT" ]; then
        for k in $KEYS; do echo "$k $(setting get "{\"key\":\"$k\"}" | tr -d '\n')"; done > "$KEPT.new" && mv "$KEPT.new" "$KEPT"
    fi
    # Theirs is renamed, never written to; a second "prepare" leaves it be.
    for a in $APPS; do
        d=$DATA/org.pyxis.$a; [ -d "$d" ] && [ -s "$HERE/film-$a.json" ] || { echo "nothing to show in $a"; exit 1; }
        [ -e "$d/$a.json.mine" ] || [ -e "$d/$a.json.none" ] || { [ -e "$d/$a.json" ] && mv "$d/$a.json" "$d/$a.json.mine" || : > "$d/$a.json.none"; }
        cp "$HERE/film-$a.json" "$d/$a.json" && chown "$(stat -c %u:%g "$d")" "$d/$a.json" && chmod 600 "$d/$a.json"
    done
    put pyxis.wallpaper '"daylight"'; put pyxis.wallpaper.motion '"flow"'; put pyxis.theme '"dark"'
    # At the equator the sun sets at six all year: the colours are the same on any day.
    put pyxis.location "{\"lat\":0,\"lon\":$(date +%z | awk '{ s = substr($0, 1, 1) == "-" ? -1 : 1; print s * (substr($0, 2, 2) + substr($0, 4, 2) / 60) * 15 }'),\"label\":\"Film\",\"source\":\"manual\"}"
    put pyxis.wallpaper.pinnedTime $DUSK; put pyxis.dnd true; put pyxis.lock.after null
    # Each app once, so the first showing is as quick as the second.
    for a in $APPS; do open $a; sleep 3; done
    close_all
    echo "ready: keyboard $(keyboard)" ;;
play)
    KB=$(keyboard); close_ours; put pyxis.wallpaper.pinnedTime 350
    sleep 5
    open tasks; sleep 2.2
    open notes; sleep 2.2
    open contacts; sleep 2.4
    # The last one opened: this also takes a fresh picture of it for the cards.
    act MinimizeWindow org.pyxis.contacts; sleep 1.3
    act RestoreWindow org.pyxis.contacts; sleep 1.4
    # A day in three seconds.
    for m in $(seq 350 18 $DUSK); do put pyxis.wallpaper.pinnedTime "$m"; sleep 0.06; done
    sleep 0.6
    press $SUPER $TAB; sleep 2.4
    press $ESC; sleep 1
    press $SUPER $D; sleep 1.8
    press $SUPER $D; sleep 1.6
    sleep 3; echo cut ;;
lock)
    sleep 5; evo Lock > /dev/null; sleep 6; echo cut ;;
restore)
    close_all; sleep 2                      # or an app writes Ada's over theirs
    for a in $APPS; do
        d=$DATA/org.pyxis.$a
        if [ -e "$d/$a.json.mine" ]; then mv "$d/$a.json.mine" "$d/$a.json"
        elif [ -e "$d/$a.json.none" ]; then rm -f "$d/$a.json" "$d/$a.json.none"; fi
    done
    [ -e "$KEPT" ] || { echo "no settings were kept"; exit 1; }
    while read -r k said; do
        v=$(printf '%s' "$said" | sed -n 's/.*"value": *\({[^}]*}\|"[^"]*"\|[^,}]*\).*/\1/p')
        case $said in
        *'"exists": false'* | *'"exists":false'*) setting delete "{\"key\":\"$k\"}" > /dev/null ;;
        *) [ -n "$v" ] && put "$k" "$v" ;;
        esac
    done < "$KEPT"
    rm -rf "$HERE"; echo "everything of yours is back" ;;
*) echo "show.sh prepare|play|lock|restore" >&2; exit 2 ;;
esac
