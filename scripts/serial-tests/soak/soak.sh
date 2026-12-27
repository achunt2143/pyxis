export XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0
call() { timeout 60 echo-cli call org.pyxis.$1 "$2" --interface org.pyxis.$1 --args "${3:-{\}}"; }
wids() { call evo ListWindows 2>/dev/null | awk '/"app_id"/{on=(index($0,"org.pyxis.")>0&&index($0,"bloom")==0&&index($0,"stress")==0)} on&&/"window_id":/{gsub(/[",:]/,"");print $2;on=0}'; }
wid() { call evo ListWindows 2>/dev/null | awk -v a="$1" '/"app_id"/{on=index($0,"\"org.pyxis." a "\"")>0} on&&/"window_id":/{gsub(/[",:]/,"");print $2;exit}'; }
act() { call evo "$1" "{\"window_id\":$2}" >/dev/null 2>&1 || echo "FAIL $1 $2"; }
ms() { echo $(( $(date +%s%N)/1000000 )); }
pss() { local t=0 v; for p in "$@"; do v=$(awk '/^Pss:/{print $2}' /proc/$p/smaps_rollup 2>/dev/null); t=$((t+${v:-0})); done; echo $((t/1024)); }
cpu() { awk '{s+=$14+$15} END{print s+0}' $(for p in "$@"; do echo /proc/$p/stat; done) 2>/dev/null; }
sample() { # label
  local e=$(pgrep -xo evo) d=$(pgrep -xo echo-daemon) s=$(pgrep -u geckouser | tr '\n' ' ') a=$(ps -eo pid=,uid= | awk '$2>=10000{print $1}' | tr '\n' ' ')
  echo "SAMPLE $1 up=$(cut -d. -f1 /proc/uptime) evo=$(pss $e) evofd=$(ls /proc/$e/fd | wc -l) evoth=$(ls /proc/$e/task | wc -l) echo=$(pss $d) echofd=$(ls /proc/$d/fd | wc -l) echoth=$(ls /proc/$d/task | wc -l) shell=$(pss $s) shellproc=$(echo $s | wc -w) apps=$(pss $a) appproc=$(echo $a | wc -w) avail=$(awk '/MemAvail/{print int($2/1024)}' /proc/meminfo) slab=$(awk '/^Slab/{print int($2/1024)}' /proc/meminfo) shmem=$(awk '/^Shmem:/{print int($2/1024)}' /proc/meminfo) wmb=$(awk '$3=="vda"{print int($10/2048)}' /proc/diskstats) rmb=$(awk '$3=="vda"{print int($6/2048)}' /proc/diskstats) log=$(du -sm /var/log | cut -f1) var=$(df -m /var | awk 'NR==2{print $3}') zomb=$(ps -eo stat | grep -c ^Z) procs=$(ls -d /proc/[0-9]* | wc -l) anim=$(call evo GetAnimationState 2>/dev/null | awk '/"active"/{gsub(/[^0-9]/,"");print;exit}') wins=$(wids | wc -l)"; }
idle() { local e=$(pgrep -xo evo) d=$(pgrep -xo echo-daemon) s="$(pgrep -u geckouser | tr '\n' ' ')"; local a=$(cpu $e) b=$(cpu $d) c=$(cpu $s) w=$(awk '$3=="vda"{print $10}' /proc/diskstats); sleep $1; echo "IDLE$2 secs=$1 evo_pct=$(( ($(cpu $e)-a)/$1 )) echo_pct=$(( ($(cpu $d)-b)/$1 )) shell_pct=$(( ($(cpu $s)-c)/$1 )) write_kb=$(( ($(awk '$3=="vda"{print $10}' /proc/diskstats)-w)/2 ))"; }
launch1() { local t=$(ms) w=; call nova Launch "{\"appId\":\"org.pyxis.$1\"}" >/dev/null 2>&1 || echo "FAIL launch $1"; for i in $(seq 1 300); do w=$(wid $1); [ -n "$w" ] && break; sleep .1; done; echo "LAUNCH $1 $(( $(ms)-t )) ${w:-NEVER}"; }
launchall() { for a in files notes settings contacts tasks terminal; do launch1 $a; done; }
browse() { for i in 1 2 3; do call nova OpenExternalBrowser "{\"url\":\"$UPDATE_URL/heavy.html?$RANDOM\"}" >/dev/null 2>&1 || echo "FAIL browse"; sleep 4; done; echo "BROWSER $(wid browser)"; }
lat() { (stress frames 8 & stress watch 8 org.pyxis.system ping & stress watch 8 org.pyxis.evo ListWindows & stress watch 8 org.pyxis.nova List & wait) 2>&1 | grep -E 'STRESS|rror' | sed "s/^/$1 /"; }
churn() { local w; for r in 1 2 3 4; do for w in $(wids); do act MinimizeWindow $w; sleep .15; done; sleep .5; for w in $(wids); do act RestoreWindow $w; sleep .15; done; for w in $(wids | head -3); do act MaximizeWindow $w; sleep .3; act UnmaximizeWindow $w; done; done; echo "CHURN done"; }
services() { local i f=0; for i in $(seq 1 25); do
  call settings set "{\"key\":\"soak.k$((i%5))\",\"value\":$RANDOM}" >/dev/null 2>&1 || f=$((f+1))
  call notification show "{\"title\":\"Soak $i\",\"body\":\"A long run\"}" >/dev/null 2>&1 || f=$((f+1))
  call sound play '{"name":"notification"}' >/dev/null 2>&1 || f=$((f+1))
  call audio setVolume "{\"volume\":$((30+i))}" >/dev/null 2>&1 || f=$((f+1))
  call filesystem writeFile "{\"scope\":\"user\",\"path\":\"~/soak$i.txt\",\"content\":\"$i\"}" >/dev/null 2>&1 || f=$((f+1))
  done; call settings set '{"key":"pyxis.theme","value":"dark"}' >/dev/null; sleep 2; call settings set '{"key":"pyxis.theme","value":"light"}' >/dev/null; call notification closeAll >/dev/null 2>&1; echo "SERVICES failed=$f"; }
lock() { call session lock >/dev/null 2>&1; sleep 3; call session unlock '{"password":""}' | tr -d ' \n' | cut -c1-80; echo; sleep 2; echo "LOCKED-AFTER $(call evo GetLockState | grep -c '"locked": true')"; }
closeall() { local t=$(ms) w i n; for w in $(wids); do act CloseWindow $w; done; for i in $(seq 1 200); do n=$(ps -eo uid= | awk '$1>=10000' | wc -l); [ $n = 0 ] && [ -z "$(wids)" ] && break; sleep .2; done; echo "CLOSED $(( $(ms)-t )) leftover_procs=$n wins=$(wids | wc -l)"; [ $n = 0 ] || ps -eo uid=,pid=,etimes=,stat=,args= | awk '$1>=10000' | cut -c1-130 | head -6; }
health() { echo "HEALTH active=$(systemctl is-active pyxis-evo pyxis-echo pyxis-shell | sort -u | tr '\n' ,) restarts=$(systemctl show -p NRestarts --value pyxis-evo pyxis-echo pyxis-shell | grep -v '^$' | paste -sd,) failed=$(systemctl --failed --no-legend | wc -l) kernel=$(dmesg | grep -ciE 'oom|blocked for|segfault|gpu hang|call trace') panics=$(grep -c panicked /var/log/evo.log /var/log/echo.log 2>/dev/null | cut -d: -f2 | paste -sd,)"; }
