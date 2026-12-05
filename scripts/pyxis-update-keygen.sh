#!/usr/bin/env bash
# Make (or reuse) the dev key that signs Pyxis update channels, and export its
# public ring in the binary format systemd-sysupdate reads
# (/usr/lib/systemd/import-pubring.gpg in the image).
#
# Usage:
#   scripts/pyxis-update-keygen.sh [--keydir DIR] [--pubring FILE]
#
#   --keydir   private GNUPGHOME (default target/keys/update; gitignored, 0700)
#   --pubring  public ring to write (default system/update/import-pubring.dev.gpg,
#              which only the dev profile ships)
#
# The key is ed25519 with no passphrase. It is dev-only: the release key is the
# user's, kept offline. The fingerprint is the only thing printed on stdout;
# pass it to pyxis-update-publish.py as --key.
#
# Idempotent: an existing key in the GNUPGHOME is reused, and the ring is
# re-exported from it.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
keydir="$root/target/keys/update"
pubring="$root/system/update/import-pubring.dev.gpg"
uid="Pyxis dev update key <updates-dev@pyxis.invalid>"

while [ $# -gt 0 ]; do
    case "$1" in
        --keydir) keydir="$2"; shift 2 ;;
        --pubring) pubring="$2"; shift 2 ;;
        -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

mkdir -p "$keydir"
chmod 700 "$keydir"
keydir="$(cd "$keydir" && pwd)"
export GNUPGHOME="$keydir"

fpr_of_uid() {
    # gpg exits 2 when there is no such key; that is "not yet", not an error.
    { gpg --batch --with-colons --list-secret-keys "$uid" 2>/dev/null || true; } |
        awk -F: '$1 == "fpr" { print $10; exit }'
}

fpr="$(fpr_of_uid)"
if [ -z "$fpr" ]; then
    echo "generating dev update key in $keydir" >&2
    gpg --batch --pinentry-mode loopback --passphrase '' \
        --quick-gen-key "$uid" ed25519 sign never >&2
    fpr="$(fpr_of_uid)"
fi
[ -n "$fpr" ] || { echo "could not find or create the key" >&2; exit 1; }

mkdir -p "$(dirname "$pubring")"
tmp="$pubring.tmp.$$"
gpg --batch --export "$fpr" > "$tmp"
mv "$tmp" "$pubring"

gpgconf --homedir "$keydir" --kill gpg-agent 2>/dev/null || true

echo "wrote $pubring" >&2
echo "$fpr"
