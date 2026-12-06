#!/bin/bash
# Builds the recovery UKI, rootless: target/mkosi-recovery/pyxis-recovery.efi.
#
#   mkosi/recovery/build.sh [--dev] [mkosi args...]
#
# Needs what ../README.md lists (mkosi v25, bubblewrap, ukify...), the system's
# kernel in target/ (scripts/build-kernel.sh makes target/boot/vmlinuz-pyxis and
# target/kernel-modules; PYXIS_TOOLS_TREE=<dir> reuses a tools tree), and network for the package mirror and rustup.
# Fails if the UKI is over 64 MB (plan §6).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
limit=$((64 * 1024 * 1024))

profile=()
if [ "${1:-}" = "--dev" ]; then
    profile=(--profile=dev)
    shift
fi

# A tools tree another build already made (target/mkosi/tools, the main
# image's) saves downloading a second 1.6 GB one.
tools=()
if [ -n "${PYXIS_TOOLS_TREE:-}" ]; then
    tools=(--tools-tree="$(realpath "$PYXIS_TOOLS_TREE")")  # before the cd below
fi

cd "$here"
mkosi "${profile[@]}" "${tools[@]}" --force "$@" build

uki="$root/target/mkosi-recovery/pyxis-recovery.efi"
if [ ! -f "$uki" ]; then
    echo "build.sh: no $uki (mkosi wrote: $(ls "$root/target/mkosi-recovery" 2>/dev/null | tr '\n' ' '))" >&2
    exit 1
fi
size="$(stat -c %s "$uki")"
printf 'pyxis-recovery.efi: %s bytes (%d.%d MiB), limit 64 MiB\n' "$size" $((size / 1048576)) $((size * 10 / 1048576 % 10))
if [ "$size" -gt "$limit" ]; then
    echo "build.sh: over the 64 MiB limit" >&2
    exit 1
fi
