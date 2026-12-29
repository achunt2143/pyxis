#!/usr/bin/env bash
# Make the ready-made start of an app's Gecko profile.
#
#   scripts/make-profile-seed.sh [VELA_DIR [OUT]]
#
# An app's first start builds a whole browser profile: a dozen databases, a
# 16 MB start-up cache and, 30 seconds later, some 50 MB of certificate
# revocations and other reference lists, all with about 150 flushed writes. On
# a USB stick that kept the disk busy for a minute, once for every app. So this
# starts vela once here, headless on a blank page, and keeps what every profile
# has in common. Nova copies it into a new app's profile, which then
# only fetches what changed since.
#
# What is an app's own is left out: keys and certificates (key4.db, cert9.db),
# prefs. There are no cookies or history on a blank page.
# Needs the network, for today's lists. mkosi.sync stages the result.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# The vela mkosi.sync would take.
vela="${1:-${VELA_DIST:-$root/target/gecko-src/esr153/obj-vela-esr153/dist/bin}}"
out="${2:-$root/target/profile-seed}"
app=/usr/lib/pyxis-gecko
[ -x "$vela/vela" ] || { echo "no vela at $vela: no profile seed"; exit 0; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -m 700 "$work/run" "$work/home" "$work/p"
# The prefs Nova gives an app, so the seed holds what an app would make.
awk '/let prefs = r#"/{f=1;sub(/.*r#"/,"")} /^const NO_BLOCKLISTS/{f=1;sub(/.*r#"/,"")} f&&/^"#;/{f=0} f' \
    "$root/echo/src/services/nova.rs" > "$work/p/user.js"
sed -n 's/^pref(/user_pref(/p' "$root/system/share/vela-defaults.js" >> "$work/p/user.js"
grep -q 'safebrowsing' "$work/p/user.js" && grep -q 'max_resumed_crashes' "$work/p/user.js" ||
    { echo "could not read the app prefs out of nova.rs" >&2; exit 1; }

# At its place on the device: the start-up cache is keyed by path. Nobody but
# root can add a folder to /usr/lib, so /usr is put together again from its parts.
usr=(--tmpfs /usr)
for d in /usr/*; do [ "$d" = /usr/lib ] || usr+=(--ro-bind "$d" "$d"); done
for d in /usr/lib/*; do
    if [ -L "$d" ]; then usr+=(--symlink "$(readlink "$d")" "$d"); elif [ "$d" != "$app" ]; then usr+=(--ro-bind "$d" "$d"); fi
done
timeout -s TERM "${SEED_SECONDS:-75}" bwrap --dev-bind / / "${usr[@]}" \
    --ro-bind "$vela" "$app" --unshare-pid --die-with-parent --clearenv \
    --setenv PATH /usr/bin:/bin --setenv HOME "$work/home" --setenv XDG_RUNTIME_DIR "$work/run" \
    --setenv MOZ_HEADLESS 1 --setenv MOZ_NO_REMOTE 1 \
    "$app/vela" --headless --no-remote --profile "$work/p" about:blank > "$work/log" 2>&1 || true

[ -f "$work/p/places.sqlite" ] || { echo "vela made no profile:" >&2; tail -5 "$work/log" >&2; exit 1; }
mkdir -p "$(dirname "$out")"
rm -rf "$out.new"
python3 -I - "$work/p" "$out.new" <<'PY'
import shutil, sqlite3, sys
from pathlib import Path
src, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True)
for name in ("places", "favicons", "cookies", "permissions", "content-prefs", "bounce-tracking-protection"):
    shutil.copy(src / f"{name}.sqlite", out)
    if (src / f"{name}.sqlite-wal").exists():
        shutil.copy(src / f"{name}.sqlite-wal", out)
for name in ("logins.db", "storage.sqlite", "compatibility.ini"):
    shutil.copy(src / name, out)
for name in ("startupCache", "security_state", "storage"):
    shutil.copytree(src / name, out / name)
# Fold each log into its database, and drop the room Gecko reserves to grow.
for db in [*out.rglob("*.sqlite"), out / "logins.db"]:
    c = sqlite3.connect(db)
    mode = c.execute("pragma journal_mode").fetchone()[0]
    c.execute("pragma wal_checkpoint(truncate)")
    c.execute("pragma journal_mode=delete")
    try:
        c.execute("vacuum")
    except sqlite3.OperationalError as e:  # needs one of Gecko's own functions
        print(f"{db.name}: not compacted ({e})")
    if mode == "wal":
        c.execute("pragma journal_mode=wal")
    c.close()
for left in [*out.rglob("*-wal"), *out.rglob("*-shm"), *out.rglob("*-journal")]:
    left.unlink()
assert not list(out.rglob("key4*")) and not list(out.rglob("cert9*"))
if not (out / "security_state" / "crlite.filter").exists():
    print("warning: no certificate revocations in the seed (no network?)", file=sys.stderr)
PY
grep -q "LastPlatformDir=$app\$" "$out.new/compatibility.ini"
rm -rf "$out"; mv "$out.new" "$out"
# Which vela it is for: Gecko throws another build's start-up cache away.
stat -L -c '%s %Y' "$vela/libxul.so" > "$out.for"
"$root/scripts/vela-id.sh" "$vela" > "$out.id"
du -sh "$out"
