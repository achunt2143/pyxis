# Helpers for the shell of the film set (dress.sh puts them there).
S() { echo-cli call org.pyxis.settings set --interface org.pyxis.settings --args "{\"key\":\"$1\",\"value\":$2}" >/dev/null; }
evo() { echo-cli call org.pyxis.evo "$1" --interface org.pyxis.evo --args "${2:-{\}}" 2>/dev/null; }
windows() { evo ListWindows | tr -d ' \n' | sed 's/{"app_id/\n{"app_id/g' | sed -n 's/.*"app_id":"\([^"]*\)".*"height":\([0-9]*\).*"minimized":\([a-z]*\).*"width":\([0-9]*\),"window_id":\([0-9]*\),"x":\(-\{0,1\}[0-9]*\),"y":\(-\{0,1\}[0-9]*\).*/\5 \1 \6 \7 \4 \2 \3/p' | grep -v bloom; }
window() { windows | awk -v a="org.pyxis.$1" '$2 == a { print $1; exit }'; }
act() { evo "$1" "{\"window_id\":$(window "$2")}" >/dev/null; }
open() { pyxis-appctl launch "org.pyxis.$1" >/dev/null 2>&1; }
at() { date -s "2027-03-26 $1:00" >/dev/null; }
gone() { for w in $(windows | cut -d' ' -f1); do evo CloseWindow "{\"window_id\":$w}" >/dev/null; done; }
restart() { rm -f /run/pyxis/revealed; systemctl restart pyxis-evo pyxis-shell; }
