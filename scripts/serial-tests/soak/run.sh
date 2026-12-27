#!/bin/bash
# run.sh soak|break|why|lock [CYCLES] [normal|stick]   (README.md)
# IMAGE=path picks another image. Everything it writes is in target/soak/.
set -u
cd "$(dirname "$0")/../../.." || exit 1
S=scripts/serial-tests/soak O=target/soak; mkdir -p $O/shots
kind=${1:?soak, break, why or lock} cycles=${2:-22} speed=${3:-normal} name=$1 script=$S/$1.txt
if [ "$kind" = soak ]; then name=soak-$speed script=$O/$name.txt; python3 $S/gen.py "$cycles" "$script"; fi
[ "$speed" = stick ] && export PYXIS_DISK_READ_IOPS=1500 PYXIS_DISK_WRITE_IOPS=60
cargo build --release -p pyxis-echo --example stress || exit 1
push=(); for f in soak.sh why.sh dead.pl; do push+=(--push "$S/$f:/usr/bin/$f"); done
python3 scripts/serial-test.py --memory 4096 --image "${IMAGE:-target/mkosi/pyxis.raw}" --timeout 500 \
  --push target/release/examples/stress:/usr/bin/stress "${push[@]}" --update-server $S/www \
  --script "$script" --shot-dir "$O/shots/$name" --pull /var/log/echo.log:$O/$name-echo.log \
  --pull /var/log/evo.log:$O/$name-evo.log --pull /var/log/vela.log:$O/$name-vela.log > "$O/$name.out" 2>&1
code=$?
[ "$kind" = soak ] && python3 $S/summary.py "$O/$name.out"
echo "exit $code, $O/$name.out"; exit $code
