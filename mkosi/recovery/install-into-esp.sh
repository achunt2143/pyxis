#!/bin/bash
# Puts the recovery UKI where systemd-boot finds it, as the entry "Pyxis
# Recovery". The main image's build calls this from its mkosi.finalize (lane
# image-ab), with the ESP's root as $1 (in a mkosi build: "$BUILDROOT/efi"):
#
#   mkosi/recovery/install-into-esp.sh "$BUILDROOT/efi" [path/to/pyxis-recovery.efi]
#
# The file name is fixed, `pyxis-recovery.efi`: it does not start with
# `pyxis_`, so neither the update service nor Carina's slot list mistake it for
# a slot, and sysupdate's `InstancesMax=2` never rotates it away. systemd-boot
# builds the menu title ("Pyxis Recovery") from the UKI's own os-release
# (PRETTY_NAME), and sorts it last (SORT_KEY), see rootfs/usr/lib/os-release.
set -euo pipefail

esp="${1:?usage: install-into-esp.sh ESP_ROOT [UKI]}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
uki="${2:-$here/../../target/mkosi-recovery/pyxis-recovery.efi}"
limit=$((64 * 1024 * 1024))

[ -f "$uki" ] || { echo "install-into-esp: no recovery UKI at $uki (run mkosi/recovery/build.sh)" >&2; exit 1; }
size="$(stat -c %s "$uki")"
[ "$size" -le "$limit" ] || { echo "install-into-esp: $uki is $size bytes, over 64 MiB" >&2; exit 1; }

install -D -m 0644 "$uki" "$esp/EFI/Linux/pyxis-recovery.efi"
echo "install-into-esp: $esp/EFI/Linux/pyxis-recovery.efi ($size bytes)"
