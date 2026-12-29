#!/usr/bin/env bash
# The ISL9238 charger driver against a pretend charger and battery, and the S2MM005
# USB-C driver against two pretend ports (the rules are in *_test.c). The kernel runs as an ordinary program on this PC, with its
# clock sped up: hours of charging take seconds. Uses the patches beside this
# folder, on a copy of the kernel in target/charger-test. About 3 minutes the
# first time, 15 s after.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../.." && pwd)
work=$root/target/charger-test; src=$work/linux; ps=drivers/power/supply
version=${KERNEL_VERSION:-7.0.1}; tar=$root/target/kernel/linux-$version.tar.xz
[ -f "$tar" ] || { echo "no $tar (scripts/build-kernel.sh fetches it)" >&2; exit 1; }
mkdir -p "$src" "$work/um" "$work/tmp"; export TMPDIR=$work/tmp
[ -f "$src/Makefile" ] || tar -xf "$tar" -C "$src" --strip-components=1
# From the patch each time, so that a changed one is what gets tested.
rm -f "$src/$ps/isl9238-charger.c" "$src/$ps/s2mm005_power.c"
tar -xf "$tar" -C "$src" --strip-components=1 "linux-$version/$ps/Kconfig" "linux-$version/$ps/Makefile"
for p in "$here"/../arm64-0002-*.patch "$here"/../arm64-0024-*.patch; do patch -s -d "$src" -p1 < "$p"; done
cp "$here/isl9238_test.c" "$here/s2mm005_test.c" "$src/$ps/"
echo 'obj-$(CONFIG_CHARGER_ISL9238_KUNIT) += isl9238_test.o s2mm005_test.o' >> "$src/$ps/Makefile"
sed -i 's/^config CHARGER_ISP1704$/config CHARGER_ISL9238_KUNIT\n\ttristate "test only"\n\tdepends on KUNIT\n\n&/' "$src/$ps/Kconfig"
cd "$src"
cp "$here/um.kunitconfig" "$work/um/.config"
make -s ARCH=um O="$work/um" olddefconfig
make -s ARCH=um O="$work/um" -j"${JOBS:-$(nproc)}" linux > "$work/build.log" 2>&1 || { tail -n 20 "$work/build.log"; exit 1; }
timeout 100 "$work/um/linux" mem=1G kunit.enable=1 kunit.timeout=20000 'kunit.filter_glob=*' \
    kunit_shutdown=halt time-travel=inf-cpu console=tty con0=fd:0,fd:1 con=null </dev/null > "$work/run.log" 2>&1
grep -E '^ +(not )?ok |EXPECTATION|Expected|^# (isl9238|s2mm005):' "$work/run.log" || true
if grep -E 'WARNING|BUG:|KASAN|ODEBUG|possible' "$work/run.log"; then echo "the kernel complained" >&2; exit 1; fi
for t in isl9238 s2mm005; do grep -qE "^# $t: pass:[1-9][0-9]* fail:0" "$work/run.log"; done
