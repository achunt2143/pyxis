#!/bin/bash
# Brand lint: the old names must not appear in tracked files.
#
# Usage: scripts/brand-lint.sh [--report] [REPO_PATH]
#   REPO_PATH  repo to lint (default: this one). The allow-list is
#              REPO_PATH/scripts/brand-lint.allow if present, else this repo's.
#   --report   print match counts per top-level directory, exit 0.
# Without --report: print every match and exit 1 if there is any.
#
# Banned (case-sensitive): geckoOS GeckoOS GECKOOS geckoos, gaia (as a word),
# Nightly. Binary files are skipped. A line carrying the marker
# `brand-lint: allow` (a compat shim kept on purpose) is skipped too; whole
# files go in the allow-list instead.
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPORT=0; TARGET=""
for a in "$@"; do
  case "$a" in
    --report) REPORT=1 ;;
    -*) echo "unknown flag $a" >&2; exit 2 ;;
    *) TARGET="$a" ;;
  esac
done
TARGET="$(cd "${TARGET:-$HERE/..}" && pwd)" || exit 2
ALLOW="$TARGET/scripts/brand-lint.allow"
[ -f "$ALLOW" ] || ALLOW="$HERE/brand-lint.allow"

mapfile -t PATS < <(sed -e 's/#.*//' -e 's/^[[:space:]]*//;s/[[:space:]]*$//' "$ALLOW" | grep -v '^$')
RE='geckoOS|GeckoOS|GECKOOS|geckoos|(^|[^A-Za-z0-9_])gaia($|[^A-Za-z0-9_])|Nightly'

allowed() {
  local p
  for p in "${PATS[@]}"; do
    # shellcheck disable=SC2053  # the allow-list entries are globs on purpose
    [[ $1 == $p ]] && return 0
  done
  return 1
}

cd "$TARGET" || exit 2
tmp=$(mktemp); trap 'rm -f "$tmp"' EXIT
git ls-files -z | while IFS= read -r -d '' f; do
  [ -f "$f" ] || continue
  allowed "$f" && continue
  grep -InE -- "$RE" "$f" | grep -v 'brand-lint: allow' | sed "s|^|$f:|"
done > "$tmp"

if [ "$REPORT" = 1 ]; then
  echo "brand-lint report for $TARGET (matching lines per top-level dir)"
  awk -F: '{ f=$1; i=index(f,"/"); d=(i ? substr(f,1,i-1) : "(root files)"); c[d]++; t++ }
           END { for (d in c) printf "%6d  %s\n", c[d], d; printf "%6d  TOTAL\n", t }' "$tmp" | sort -rn
  exit 0
fi
if [ -s "$tmp" ]; then
  cat "$tmp"
  echo "brand-lint: $(wc -l < "$tmp") offending lines (allow-list: $ALLOW)" >&2
  exit 1
fi
echo "brand-lint: clean"
