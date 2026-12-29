#!/usr/bin/env bash
# vela-id.sh DIR: names the scripts in a build of vela. Gecko keeps a compiled
# copy of them in every profile, and drops it only for another build number,
# which a change to scripts alone does not make. mkosi.sync writes this name
# into the image, and Nova clears the copies when it is a new one.
set -euo pipefail
cd "$1"
{
    grep -h '^BuildID=' platform.ini
    find -L . -type f \( -name '*.js' -o -name '*.mjs' -o -name '*.xhtml' -o -name '*.css' -o -name '*.ftl' -o -name '*.properties' \) \
        ! -path './browser/defaults/*' | LC_ALL=C sort | xargs -d '\n' sha256sum
} | sha256sum | cut -c1-32
