#!/bin/bash
# Dresses a set that stage.py has just started: Ada's things, the light, the
# update that waits, and each window at its size. About a minute and a half.
cd "$(dirname "$0")/../.."
C() { python3 -B promo/film/cue.py "$@"; }
P() { python3 -B promo/film/place.py "$@"; }
in=target/film/in
C "sh echo $(base64 -w0 promo/film/set.sh) | base64 -d > /tmp/set.sh; . /tmp/set.sh"
B=/usr/lib/pyxis-gecko
C 'sh for a in notes contacts tasks browser; do open $a; sleep 2; done; sleep 4; gone; sleep 2; ls /var/lib/pyxis/data'
push=""; for f in Parent Child; do push="$push gecko/patches/pyxis/toolkit/actors/PyxisBridge$f.sys.mjs:$B/actors/PyxisBridge$f.sys.mjs"; done
python3 -B promo/film/props.py $push $in/default-bookmarks.html:$B/browser/chrome/browser/content/browser/default-bookmarks.html \
    $in/sysupdate:/tmp/sysupdate $in/pyxis.json:/tmp/channel/stable/pyxis_0.8.1-alpha8.json
C 'sh chmod 755 /tmp/sysupdate; truncate -s 1034M /tmp/channel/stable/pyxis_0.8.1-alpha8.root.raw.xz
printf "base=file:///tmp/channel\nchannel=stable\n" > /etc/pyxis/update.conf
mkdir -p /run/systemd/system/pyxis-echo.service.d
printf "[Service]\nEnvironment=PYXIS_UPDATE_SYSUPDATE=/tmp/sysupdate\n" > /run/systemd/system/pyxis-echo.service.d/film.conf' \
  'sh P=/var/lib/pyxis/profiles; rm -rf $P/*/startupCache $P/org.pyxis.browser/places.sqlite* $P/org.pyxis.browser/bookmarkbackups; systemctl daemon-reload; systemctl restart pyxis-echo; sleep 2' \
  'sh S pyxis.location "{\"lat\":38.7,\"lon\":0,\"label\":\"Harbour\",\"source\":\"manual\"}"; S pyxis.theme "\"dark\""; S pyxis.lock.after null; S pyxis.clock24h false
echo-cli call org.pyxis.accounts setProfile --interface org.pyxis.accounts --args "{\"user\":\"geckouser\",\"display_name\":\"Ada\"}" >/dev/null
rm -rf /usr/share/pyxis/apps/org.pyxis.jukie /var/lib/pyxis/nova/native/org.pyxis.jukie
timedatectl set-ntp false 2>/dev/null; at 18:32; restart; sleep 9; date'
C 'sh open notes; sleep 3; act UnmaximizeWindow notes; sleep 0.6'; P notes 220 92 1000 590
C 'sh open contacts; sleep 3; act UnmaximizeWindow contacts; sleep 0.6'; P contacts 240 92 960 590
C 'sh open tasks; sleep 3; act UnmaximizeWindow tasks; sleep 0.6'; P tasks 270 100 900 580
C 'sh open files; sleep 3; act UnmaximizeWindow files; sleep 0.6'; P files 310 110 820 550
C 'sh open settings; sleep 3; act UnmaximizeWindow settings; sleep 0.6'; P settings 170 70 1100 640
C 'sh open browser; sleep 5; act UnmaximizeWindow browser; sleep 0.6'; P browser 130 60 1180 660
C 'sh windows; gone' 'move 1439 809'
