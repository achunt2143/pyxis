#!/usr/bin/env bash
# Pyxis's Rust programs for ARM, cross-compiled here into target/arm64/cargo.
#
#   scripts/build-arm64.sh [cargo build arguments]     no root
#
# clang is the C compiler and linker; Debian's own ARM packages, unpacked into
# target/arm64/sysroot, are what it links against (the same release as the
# image; Vela's are there too, the last two lines of the list). The kernel is PYXIS_ARCH=arm64 scripts/build-kernel.sh, Vela
# gecko/mozconfig-vela-esr-arm64, the image `make image-arm64`.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd); out=$root/target/arm64; sys=$out/sysroot
llvm=${PYXIS_LLVM:-$HOME/.mozbuild/clang/bin}
triple=aarch64-unknown-linux-gnu
[ -x "$llvm/clang" ] || { echo "build-arm64: no clang in $llvm (PYXIS_LLVM)" >&2; exit 1; }
rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"

packages="libc6-dev libgcc-14-dev libstdc++-14-dev libinput-dev libseat-dev libudev-dev libsystemd-dev
    libxkbcommon-dev libgbm-dev libdrm-dev libwayland-dev libegl-dev libgles-dev libpixman-1-dev
    libdisplay-info-dev libxcb1-dev libcrypt-dev libssl-dev libfontconfig-dev libfreetype-dev zlib1g-dev libdbus-1-dev
    libgtk-3-dev libasound2-dev libpulse-dev libcups2-dev libxt-dev libx11-xcb-dev libxcb-shm0-dev libxcb-glx0-dev
    libxrandr-dev libxtst-dev libpci-dev libpipewire-0.3-dev libcurl4-openssl-dev"
if [ "$(cat "$sys.for" 2>/dev/null)" != "$packages" ]; then
    # A package list of its own: nothing of this machine's apt is read or changed.
    apt=$out/apt; mkdir -p "$apt"/{state/lists/partial,cache/archives/partial,etc/apt.conf.d,etc/preferences.d} "$out/debs/partial"
    : > "$apt/status"
    cat > "$apt/apt.conf" <<CONF
Dir "$apt";
Dir::State "$apt/state";
Dir::State::status "$apt/status";
Dir::Cache "$apt/cache";
Dir::Cache::archives "$out/debs";
Dir::Etc "$apt/etc";
APT::Architecture "arm64"; APT::Architectures { "arm64"; };
APT::Install-Recommends "false"; APT::Sandbox::User ""; Acquire::Languages "none";
CONF
    echo "deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] http://deb.debian.org/debian trixie main" > "$apt/etc/sources.list"
    export APT_CONFIG=$apt/apt.conf
    apt-get -q update
    # shellcheck disable=SC2086
    apt-get -q install -y --download-only $packages
    rm -rf "$sys"; mkdir -p "$sys"
    for d in bin sbin lib; do mkdir -p "$sys/usr/$d"; ln -s "usr/$d" "$sys/$d"; done
    find "$out/debs" -maxdepth 1 -name '*.deb' -print0 | xargs -0 -P 4 -I{} dpkg-deb -x {} "$sys"
    echo "$packages" > "$sys.for"
fi

flags="--target=aarch64-linux-gnu --sysroot=$sys"
export CARGO_TARGET_DIR=$out/cargo
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=$llvm/clang
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Clink-arg=--target=aarch64-linux-gnu -Clink-arg=--sysroot=$sys -Clink-arg=-fuse-ld=lld"
export CC_aarch64_unknown_linux_gnu=$llvm/clang CXX_aarch64_unknown_linux_gnu=$llvm/clang++ AR_aarch64_unknown_linux_gnu=$llvm/llvm-ar
export CFLAGS_aarch64_unknown_linux_gnu=$flags CXXFLAGS_aarch64_unknown_linux_gnu=$flags
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_gnu=$flags LIBCLANG_PATH=${llvm%/bin}/lib
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR=$sys PKG_CONFIG_PATH=
export PKG_CONFIG_LIBDIR=$sys/usr/lib/aarch64-linux-gnu/pkgconfig:$sys/usr/share/pkgconfig
cd "$root"
exec cargo build --release --target "$triple" "$@"
