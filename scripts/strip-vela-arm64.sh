#!/usr/bin/env bash
# Vela's ARM build, without its symbols, in target/arm64/vela for mkosi.sync.
# The image's build runs with the tools tree's strip, which reads only this PC's
# own kind of program; this uses clang's, which reads both.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd); llvm=${PYXIS_LLVM:-$HOME/.mozbuild/clang/bin}
src=${1:-$root/target/gecko-src/esr153/obj-vela-esr153-arm64/dist/bin}; out=$root/target/arm64/vela
[ -x "$src/vela" ] || { echo "no ARM vela in $src (gecko/mozconfig-vela-esr-arm64)" >&2; exit 1; }
mkdir -p "$out"
# -L: dist/bin is links into the build folder. nsinstall is the build's own
# helper, made for this PC; Vela has no use for it.
rsync -aL --delete --delete-excluded --exclude=/nsinstall "$src/" "$out/"
find "$out" -maxdepth 1 -type f -print0 | while IFS= read -r -d '' f; do
    if file -b "$f" | grep -q 'ELF.*aarch64'; then
        "$llvm/llvm-strip" --strip-unneeded -p "$f"
    elif file -b "$f" | grep -q '^ELF'; then
        echo "$f is not an ARM program: $(file -b "$f" | cut -c1-60)" >&2; exit 1
    fi
done
du -sh "$out" | cut -f1
