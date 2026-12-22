# Third-Party Notices (Pyxis)

Pyxis code in this repository is licensed under the Apache License, Version 2.0
(see `LICENSE`). Mozilla-derived Gecko/Firefox patches under `gecko/patches/`
remain licensed under the Mozilla Public License Version 2.0 (MPL-2.0, see
`gecko/patches/LICENSE`).

## Runtime & System Components

- **Mozilla Firefox / Gecko (Vela)**: MPL-2.0 (see `gecko/patches/LICENSE`).
- **Debian 13 (Trixie) base packages**: GPL / LGPL / MIT / BSD / Apache-2.0 per Debian package copyright (`/usr/share/doc/*/copyright` on the image).
- **AMD and Intel graphics firmware** (Debian `firmware-amd-graphics`, `firmware-intel-graphics`, from linux-firmware): redistributable binaries under their makers' licences, **not open source** (`/usr/share/doc/firmware-*/copyright` on the image).
- **opkg 0.10.0**: GPL-2.0-or-later (Yocto Project).
- **Mochi / Lato / DejaVu fonts**: SIL Open Font License 1.1 / Bitstream Vera / DejaVu license.

## Rust Crates (535 resolved dependencies)

| Crate | Version | License | Repository |
|---|---|---|---|
| `ab_glyph` | `0.2.32` | Apache-2.0 | https://github.com/alexheretic/ab-glyph |
| `ab_glyph_rasterizer` | `0.1.10` | Apache-2.0 | https://github.com/alexheretic/ab-glyph |
| `adler2` | `2.0.1` | 0BSD OR MIT OR Apache-2.0 | https://github.com/oyvindln/adler2 |
| `ahash` | `0.8.12` | MIT OR Apache-2.0 | https://github.com/tkaitchuck/ahash |
| `aho-corasick` | `1.1.4` | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| `aliasable` | `0.1.3` | MIT | https://github.com/avitex/rust-aliasable |
| `aligned` | `0.4.3` | MIT OR Apache-2.0 | https://github.com/rust-embedded-community/aligned |
| `aligned-vec` | `0.6.4` | MIT | https://github.com/sarah-ek/aligned-vec/ |
| `allocator-api2` | `0.2.21` | MIT OR Apache-2.0 | https://github.com/zakarumych/allocator-api2 |
| `android-activity` | `0.6.0` | MIT OR Apache-2.0 | https://github.com/rust-mobile/android-activity |
| `android-properties` | `0.2.2` | MIT | https://github.com/miklelappo/android-properties |
| `android_system_properties` | `0.1.5` | MIT/Apache-2.0 | https://github.com/nical/android_system_properties |
| `anstream` | `0.6.21` | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle` | `1.0.13` | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle-parse` | `0.2.7` | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle-query` | `1.1.5` | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anstyle-wincon` | `3.0.11` | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `anyhow` | `1.0.100` | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |
| `appendlist` | `1.4.0` | MIT | https://github.com/danieldulaney/appendlist |
| `approx` | `0.4.0` | Apache-2.0 | https://github.com/brendanzab/approx |
| `arbitrary` | `1.4.2` | MIT OR Apache-2.0 | https://github.com/rust-fuzz/arbitrary/ |
| `arg_enum_proc_macro` | `0.3.4` | MIT | https://github.com/lu-zero/arg_enum_proc_macro |
| `arrayvec` | `0.7.6` | MIT OR Apache-2.0 | https://github.com/bluss/arrayvec |
| `as-raw-xcb-connection` | `1.0.1` | MIT OR Apache-2.0 | https://github.com/psychon/as-raw-xcb-connection |
| `as-slice` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/japaric/as-slice |
| `ash` | `0.38.0+1.3.281` | MIT OR Apache-2.0 | https://github.com/ash-rs/ash |
| `async-broadcast` | `0.5.1` | MIT OR Apache-2.0 | https://github.com/smol-rs/async-broadcast |
| `async-channel` | `2.5.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-channel |
| `async-executor` | `1.13.3` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-executor |
| `async-fs` | `1.6.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-fs |
| `async-io` | `1.13.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-io |
| `async-io` | `2.6.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-io |
| `async-lock` | `2.8.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-lock |
| `async-lock` | `3.4.2` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-lock |
| `async-process` | `1.8.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-process |
| `async-recursion` | `1.1.1` | MIT OR Apache-2.0 | https://github.com/dcchut/async-recursion |
| `async-signal` | `0.2.13` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-signal |
| `async-task` | `4.7.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-task |
| `async-trait` | `0.1.89` | MIT OR Apache-2.0 | https://github.com/dtolnay/async-trait |
| `atomic-waker` | `1.1.2` | Apache-2.0 OR MIT | https://github.com/smol-rs/atomic-waker |
| `atomic_float` | `1.1.0` | Apache-2.0 OR MIT OR Unlicense | https://github.com/thomcc/atomic_float |
| `autocfg` | `1.5.0` | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| `av-scenechange` | `0.14.1` | MIT | https://github.com/rust-av/av-scenechange |
| `av1-grain` | `0.2.5` | BSD-2-Clause | https://github.com/rust-av/av1-grain |
| `avif-serialize` | `0.8.6` | BSD-3-Clause | https://github.com/kornelski/avif-serialize |
| `bincode` | `1.3.3` | MIT | https://github.com/servo/bincode |
| `bit_field` | `0.10.3` | Apache-2.0/MIT | https://github.com/phil-opp/rust-bit-field |
| `bitflags` | `1.3.2` | MIT/Apache-2.0 | https://github.com/bitflags/bitflags |
| `bitflags` | `2.10.0` | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| `bitstream-io` | `4.9.0` | MIT/Apache-2.0 | https://github.com/tuffy/bitstream-io |
| `block-buffer` | `0.10.4` | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `block-sys` | `0.2.1` | MIT | https://github.com/madsmtm/objc2 |
| `block2` | `0.3.0` | MIT | https://github.com/madsmtm/objc2 |
| `block2` | `0.5.1` | MIT | https://github.com/madsmtm/objc2 |
| `blocking` | `1.6.2` | Apache-2.0 OR MIT | https://github.com/smol-rs/blocking |
| `built` | `0.8.0` | MIT | https://github.com/lukaslueg/built |
| `bumpalo` | `3.19.1` | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo |
| `bytemuck` | `1.25.0` | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| `bytemuck_derive` | `1.10.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| `byteorder` | `1.5.0` | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| `byteorder-lite` | `0.1.0` | Unlicense OR MIT | https://github.com/image-rs/byteorder-lite |
| `bytes` | `1.11.0` | MIT | https://github.com/tokio-rs/bytes |
| `calloop` | `0.12.4` | MIT | https://github.com/Smithay/calloop |
| `calloop` | `0.13.0` | MIT | https://github.com/Smithay/calloop |
| `calloop` | `0.14.3` | MIT | https://github.com/Smithay/calloop |
| `calloop-wayland-source` | `0.3.0` | MIT | https://github.com/smithay/calloop-wayland-source |
| `calloop-wayland-source` | `0.4.1` | MIT | https://github.com/smithay/calloop-wayland-source |
| `cc` | `1.2.55` | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `cesu8` | `1.1.0` | Apache-2.0/MIT | https://github.com/emk/cesu8-rs |
| `cfg-expr` | `0.20.6` | MIT OR Apache-2.0 | https://github.com/EmbarkStudios/cfg-expr |
| `cfg-if` | `1.0.4` | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| `cfg_aliases` | `0.1.1` | MIT | https://github.com/katharostech/cfg_aliases |
| `cfg_aliases` | `0.2.1` | MIT | https://github.com/katharostech/cfg_aliases |
| `cgl` | `0.3.2` | MIT / Apache-2.0 | https://github.com/servo/cgl-rs |
| `cgmath` | `0.18.0` | Apache-2.0 | https://github.com/rustgd/cgmath |
| `chrono` | `0.4.43` | MIT OR Apache-2.0 | https://github.com/chronotope/chrono |
| `clap` | `4.5.56` | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `clap_builder` | `4.5.56` | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `clap_derive` | `4.5.55` | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `clap_lex` | `0.7.7` | MIT OR Apache-2.0 | https://github.com/clap-rs/clap |
| `color_quant` | `1.1.0` | MIT | https://github.com/image-rs/color_quant.git |
| `colorchoice` | `1.0.4` | MIT OR Apache-2.0 | https://github.com/rust-cli/anstyle.git |
| `combine` | `4.6.7` | MIT | https://github.com/Marwes/combine |
| `concurrent-queue` | `2.5.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/concurrent-queue |
| `core-foundation` | `0.9.4` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-foundation-sys` | `0.8.7` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-graphics` | `0.23.2` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-graphics-types` | `0.1.3` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core2` | `0.4.0` | Apache-2.0 OR MIT | https://github.com/bbqsrc/core2 |
| `cpufeatures` | `0.2.17` | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `crc32fast` | `1.5.0` | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast |
| `crossbeam-channel` | `0.5.15` | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-deque` | `0.8.6` | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-epoch` | `0.9.18` | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-utils` | `0.8.21` | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crunchy` | `0.2.4` | MIT | https://github.com/eira-fransham/crunchy |
| `crypto-common` | `0.1.7` | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `cursor-icon` | `1.2.0` | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/cursor-icon |
| `dashmap` | `5.5.3` | MIT | https://github.com/xacrimon/dashmap |
| `dashmap` | `6.1.0` | MIT | https://github.com/xacrimon/dashmap |
| `derivative` | `2.2.0` | MIT/Apache-2.0 | https://github.com/mcarton/rust-derivative |
| `digest` | `0.10.7` | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `dirs` | `5.0.1` | MIT OR Apache-2.0 | https://github.com/soc/dirs-rs |
| `dirs` | `6.0.0` | MIT OR Apache-2.0 | https://github.com/soc/dirs-rs |
| `dirs-sys` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/dirs-dev/dirs-sys-rs |
| `dirs-sys` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/dirs-dev/dirs-sys-rs |
| `dispatch` | `0.2.0` | MIT | http://github.com/SSheldon/rust-dispatch |
| `dlib` | `0.5.2` | MIT | https://github.com/elinorbgr/dlib |
| `downcast` | `0.11.0` | MIT | https://github.com/fkoep/downcast-rs |
| `downcast-rs` | `1.2.1` | MIT/Apache-2.0 | https://github.com/marcianx/downcast-rs |
| `dpi` | `0.1.2` | Apache-2.0 AND MIT | https://github.com/rust-windowing/winit |
| `drm` | `0.14.1` | MIT | https://github.com/Smithay/drm-rs |
| `drm-ffi` | `0.9.0` | MIT | https://github.com/Smithay/drm-rs |
| `drm-fourcc` | `2.2.0` | MIT | https://github.com/danielzfranklin/drm-fourcc-rs |
| `drm-sys` | `0.8.0` | MIT | https://github.com/Smithay/drm-rs |
| `either` | `1.15.0` | MIT OR Apache-2.0 | https://github.com/rayon-rs/either |
| `encoding_rs` | `0.8.35` | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://github.com/hsivonen/encoding_rs |
| `enumflags2` | `0.7.12` | MIT OR Apache-2.0 | https://github.com/meithecatte/enumflags2 |
| `enumflags2_derive` | `0.7.12` | MIT OR Apache-2.0 | https://github.com/meithecatte/enumflags2 |
| `env_filter` | `0.1.4` | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| `env_logger` | `0.11.8` | MIT OR Apache-2.0 | https://github.com/rust-cli/env_logger |
| `equator` | `0.4.2` | MIT | https://github.com/sarah-ek/equator/ |
| `equator-macro` | `0.4.2` | MIT | https://github.com/sarah-ek/equator/ |
| `equivalent` | `1.0.2` | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| `errno` | `0.3.14` | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno |
| `event-listener` | `2.5.3` | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener |
| `event-listener` | `3.1.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener |
| `event-listener` | `5.4.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener |
| `event-listener-strategy` | `0.5.4` | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener-strategy |
| `exr` | `1.74.0` | BSD-3-Clause | https://github.com/johannesvollmer/exrs |
| `fallible-iterator` | `0.3.0` | MIT/Apache-2.0 | https://github.com/sfackler/rust-fallible-iterator |
| `fallible-streaming-iterator` | `0.1.9` | MIT/Apache-2.0 | https://github.com/sfackler/fallible-streaming-iterator |
| `fastrand` | `1.9.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand |
| `fastrand` | `2.3.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand |
| `fax` | `0.2.6` | MIT | https://github.com/pdf-rs/fax |
| `fax_derive` | `0.2.0` | MIT | https://github.com/pdf-rs/fax |
| `fdeflate` | `0.3.7` | MIT OR Apache-2.0 | https://github.com/image-rs/fdeflate |
| `filetime` | `0.2.29` | MIT/Apache-2.0 | https://github.com/alexcrichton/filetime |
| `find-msvc-tools` | `0.1.9` | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `flate2` | `1.1.8` | MIT OR Apache-2.0 | https://github.com/rust-lang/flate2-rs |
| `foreign-types` | `0.5.0` | MIT/Apache-2.0 | https://github.com/sfackler/foreign-types |
| `foreign-types-macros` | `0.2.3` | MIT/Apache-2.0 | https://github.com/sfackler/foreign-types |
| `foreign-types-shared` | `0.3.1` | MIT/Apache-2.0 | https://github.com/sfackler/foreign-types |
| `fragile` | `2.0.1` | Apache-2.0 | https://github.com/mitsuhiko/fragile |
| `futures` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-channel` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-core` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-executor` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-io` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-lite` | `1.13.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/futures-lite |
| `futures-lite` | `2.6.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/futures-lite |
| `futures-macro` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-sink` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-task` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-util` | `0.3.31` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `gbm` | `0.18.0` | MIT | https://github.com/Smithay/gbm.rs |
| `gbm-sys` | `0.4.0` | MIT | https://github.com/Drakulix/gbm.rs/tree/master/gbm-sys |
| `generic-array` | `0.14.7` | MIT | https://github.com/fizyk20/generic-array.git |
| `gethostname` | `1.1.0` | Apache-2.0 | https://codeberg.org/swsnr/gethostname.rs.git |
| `getrandom` | `0.2.17` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `getrandom` | `0.3.4` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `gif` | `0.14.1` | MIT OR Apache-2.0 | https://github.com/image-rs/image-gif |
| `gl` | `0.14.0` | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| `gl_generator` | `0.14.0` | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| `glow` | `0.16.0` | MIT OR Apache-2.0 OR Zlib | https://github.com/grovesNL/glow |
| `glutin` | `0.31.3` | Apache-2.0 | https://github.com/rust-windowing/glutin |
| `glutin_egl_sys` | `0.6.0` | Apache-2.0 | https://github.com/rust-windowing/glutin |
| `glutin_glx_sys` | `0.5.0` | Apache-2.0 | https://github.com/rust-windowing/glutin |
| `glutin_wgl_sys` | `0.5.0` | Apache-2.0 | https://github.com/rust-windowing/glutin |
| `goblin` | `0.8.2` | MIT | https://github.com/m4b/goblin |
| `half` | `2.7.1` | MIT OR Apache-2.0 | https://github.com/VoidStarKat/half-rs |
| `hashbrown` | `0.14.5` | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashbrown` | `0.16.1` | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashlink` | `0.8.4` | MIT OR Apache-2.0 | https://github.com/kyren/hashlink |
| `heck` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| `hermit-abi` | `0.3.9` | MIT OR Apache-2.0 | https://github.com/hermit-os/hermit-rs |
| `hermit-abi` | `0.5.2` | MIT OR Apache-2.0 | https://github.com/hermit-os/hermit-rs |
| `hex` | `0.4.3` | MIT OR Apache-2.0 | https://github.com/KokaKiwi/rust-hex |
| `home` | `0.5.12` | MIT OR Apache-2.0 | https://github.com/rust-lang/cargo |
| `iana-time-zone` | `0.1.65` | MIT OR Apache-2.0 | https://github.com/strawlab/iana-time-zone |
| `iana-time-zone-haiku` | `0.1.2` | MIT OR Apache-2.0 | https://github.com/strawlab/iana-time-zone |
| `icrate` | `0.0.4` | MIT | https://github.com/madsmtm/objc2 |
| `image` | `0.25.9` | MIT OR Apache-2.0 | https://github.com/image-rs/image |
| `image-webp` | `0.2.4` | MIT OR Apache-2.0 | https://github.com/image-rs/image-webp |
| `imgref` | `1.12.0` | CC0-1.0 OR Apache-2.0 | https://github.com/kornelski/imgref |
| `indexmap` | `2.13.0` | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| `input` | `0.9.1` | MIT | https://github.com/Drakulix/input.rs |
| `input-sys` | `1.18.0` | MIT | https://github.com/Drakulix/input.rs/tree/master/input-sys |
| `instant` | `0.1.13` | BSD-3-Clause | https://github.com/sebcrozet/instant |
| `interpolate_name` | `0.2.4` | MIT | https://github.com/lu-zero/interpolate_name |
| `io-lifetimes` | `1.0.11` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/io-lifetimes |
| `is_terminal_polyfill` | `1.70.2` | MIT OR Apache-2.0 | https://github.com/polyfill-rs/is_terminal_polyfill |
| `itertools` | `0.14.0` | MIT OR Apache-2.0 | https://github.com/rust-itertools/itertools |
| `itoa` | `1.0.17` | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| `jiff` | `0.2.18` | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jiff-static` | `0.2.18` | Unlicense OR MIT | https://github.com/BurntSushi/jiff |
| `jni` | `0.21.1` | MIT/Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-sys` | `0.3.0` | MIT/Apache-2.0 | https://github.com/sfackler/rust-jni-sys |
| `jobserver` | `0.1.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/jobserver-rs |
| `js-sys` | `0.3.85` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys |
| `khronos_api` | `3.1.0` | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| `lazy_static` | `1.5.0` | MIT OR Apache-2.0 | https://github.com/rust-lang-nursery/lazy-static.rs |
| `lebe` | `0.5.3` | BSD-3-Clause | https://github.com/johannesvollmer/lebe |
| `libc` | `0.2.180` | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| `libdisplay-info` | `0.3.0` | MIT | https://github.com/Smithay/libdisplay-info-rs |
| `libdisplay-info-derive` | `0.1.1` | MIT | https://github.com/Smithay/libdisplay-info-rs |
| `libdisplay-info-sys` | `0.3.0` | MIT | https://github.com/Smithay/libdisplay-info-rs |
| `libfuzzer-sys` | `0.4.10` | (MIT OR Apache-2.0) AND NCSA | https://github.com/rust-fuzz/libfuzzer |
| `libloading` | `0.8.9` | ISC | https://github.com/nagisa/rust_libloading/ |
| `libredox` | `0.1.12` | MIT | https://gitlab.redox-os.org/redox-os/libredox.git |
| `libseat` | `0.2.4` | MIT | https://github.com/PolyMeilex/libseat-rs |
| `libseat-sys` | `0.2.0` | MIT | https://github.com/PolyMeilex/libseat-rs |
| `libsqlite3-sys` | `0.27.0` | MIT | https://github.com/rusqlite/rusqlite |
| `libudev-sys` | `0.1.4` | MIT | https://github.com/dcuddeback/libudev-sys |
| `linux-raw-sys` | `0.1.4` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `linux-raw-sys` | `0.11.0` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `linux-raw-sys` | `0.3.8` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `linux-raw-sys` | `0.4.15` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `linux-raw-sys` | `0.6.5` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `lock_api` | `0.4.14` | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `log` | `0.4.29` | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| `loop9` | `0.1.5` | MIT | https://gitlab.com/kornelski/loop9.git |
| `matchers` | `0.2.0` | MIT | https://github.com/hawkw/matchers |
| `maybe-rayon` | `0.1.1` | MIT | https://github.com/shssoichiro/maybe-rayon |
| `memchr` | `2.7.6` | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| `memmap2` | `0.8.0` | MIT OR Apache-2.0 | https://github.com/RazrFalcon/memmap2-rs |
| `memmap2` | `0.9.9` | MIT OR Apache-2.0 | https://github.com/RazrFalcon/memmap2-rs |
| `memoffset` | `0.7.1` | MIT | https://github.com/Gilnaa/memoffset |
| `memoffset` | `0.9.1` | MIT | https://github.com/Gilnaa/memoffset |
| `miniz_oxide` | `0.8.9` | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `mio` | `1.1.1` | MIT | https://github.com/tokio-rs/mio |
| `mockall` | `0.12.1` | MIT OR Apache-2.0 | https://github.com/asomers/mockall |
| `mockall_derive` | `0.12.1` | MIT OR Apache-2.0 | https://github.com/asomers/mockall |
| `moxcms` | `0.7.11` | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/moxcms.git |
| `ndk` | `0.9.0` | MIT OR Apache-2.0 | https://github.com/rust-mobile/ndk |
| `ndk-context` | `0.1.1` | MIT OR Apache-2.0 | https://github.com/rust-windowing/android-ndk-rs |
| `ndk-sys` | `0.6.0+11769913` | MIT OR Apache-2.0 | https://github.com/rust-mobile/ndk |
| `neon` | `0.10.1` | MIT/Apache-2.0 | https://github.com/neon-bindings/neon |
| `neon-build` | `0.10.1` | MIT/Apache-2.0 | https://github.com/neon-bindings/neon |
| `neon-runtime` | `0.10.1` | MIT/Apache-2.0 | https://github.com/neon-bindings/neon |
| `neon-sys` | `0.10.1` | MIT/Apache-2.0 |  |
| `new_debug_unreachable` | `1.0.6` | MIT | https://github.com/mbrubeck/rust-debug-unreachable |
| `nix` | `0.26.4` | MIT | https://github.com/nix-rust/nix |
| `nix` | `0.27.1` | MIT | https://github.com/nix-rust/nix |
| `nom` | `8.0.0` | MIT | https://github.com/rust-bakery/nom |
| `noop_proc_macro` | `0.3.0` | MIT | https://github.com/lu-zero/noop_proc_macro |
| `nu-ansi-term` | `0.50.3` | MIT | https://github.com/nushell/nu-ansi-term |
| `num` | `0.4.3` | MIT OR Apache-2.0 | https://github.com/rust-num/num |
| `num-bigint` | `0.4.6` | MIT OR Apache-2.0 | https://github.com/rust-num/num-bigint |
| `num-complex` | `0.4.6` | MIT OR Apache-2.0 | https://github.com/rust-num/num-complex |
| `num-derive` | `0.4.2` | MIT OR Apache-2.0 | https://github.com/rust-num/num-derive |
| `num-integer` | `0.1.46` | MIT OR Apache-2.0 | https://github.com/rust-num/num-integer |
| `num-iter` | `0.1.45` | MIT OR Apache-2.0 | https://github.com/rust-num/num-iter |
| `num-rational` | `0.4.2` | MIT OR Apache-2.0 | https://github.com/rust-num/num-rational |
| `num-traits` | `0.2.19` | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| `num_enum` | `0.7.5` | BSD-3-Clause OR MIT OR Apache-2.0 | https://github.com/illicitonion/num_enum |
| `num_enum_derive` | `0.7.5` | BSD-3-Clause OR MIT OR Apache-2.0 | https://github.com/illicitonion/num_enum |
| `objc-sys` | `0.3.5` | MIT | https://github.com/madsmtm/objc2 |
| `objc2` | `0.4.1` | MIT | https://github.com/madsmtm/objc2 |
| `objc2` | `0.5.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-app-kit` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-cloud-kit` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-contacts` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-data` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-image` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-location` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-encode` | `3.0.0` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-encode` | `4.1.0` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-foundation` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-link-presentation` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-metal` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-quartz-core` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-symbols` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-ui-kit` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-uniform-type-identifiers` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-user-notifications` | `0.2.2` | MIT | https://github.com/madsmtm/objc2 |
| `once_cell` | `1.21.3` | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| `once_cell_polyfill` | `1.70.2` | MIT OR Apache-2.0 | https://github.com/polyfill-rs/once_cell_polyfill |
| `option-ext` | `0.2.0` | MPL-2.0 | https://github.com/soc/option-ext.git |
| `orbclient` | `0.3.50` | MIT | https://gitlab.redox-os.org/redox-os/orbclient |
| `ordered-stream` | `0.2.0` | MIT OR Apache-2.0 | https://github.com/danieldg/ordered-stream |
| `owned_ttf_parser` | `0.25.1` | Apache-2.0 | https://github.com/alexheretic/owned-ttf-parser |
| `parking` | `2.2.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/parking |
| `parking_lot` | `0.12.5` | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `parking_lot_core` | `0.9.12` | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `paste` | `1.0.15` | MIT OR Apache-2.0 | https://github.com/dtolnay/paste |
| `pastey` | `0.1.1` | MIT OR Apache-2.0 | https://github.com/as1100k/pastey |
| `percent-encoding` | `2.3.2` | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `pin-project` | `1.1.10` | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project |
| `pin-project-internal` | `1.1.10` | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project |
| `pin-project-lite` | `0.2.16` | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite |
| `pin-utils` | `0.1.0` | MIT OR Apache-2.0 | https://github.com/rust-lang-nursery/pin-utils |
| `piper` | `0.2.4` | MIT OR Apache-2.0 | https://github.com/smol-rs/piper |
| `pixman` | `0.2.1` | MIT | https://github.com/cmeissl/pixman-rs |
| `pixman-sys` | `0.1.0` | MIT | https://github.com/cmeissl/pixman-rs |
| `pkg-config` | `0.3.32` | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| `plain` | `0.2.3` | MIT/Apache-2.0 | https://github.com/randomites/plain |
| `png` | `0.18.0` | MIT OR Apache-2.0 | https://github.com/image-rs/image-png |
| `polling` | `2.8.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/polling |
| `polling` | `3.11.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/polling |
| `portable-atomic` | `1.13.1` | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic |
| `portable-atomic-util` | `0.2.5` | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic |
| `ppv-lite86` | `0.2.21` | MIT OR Apache-2.0 | https://github.com/cryptocorrosion/cryptocorrosion |
| `predicates` | `3.1.3` | MIT OR Apache-2.0 | https://github.com/assert-rs/predicates-rs |
| `predicates-core` | `1.0.9` | MIT OR Apache-2.0 | https://github.com/assert-rs/predicates-rs/tree/master/crates/core |
| `predicates-tree` | `1.0.12` | MIT OR Apache-2.0 | https://github.com/assert-rs/predicates-rs/tree/master/crates/tree |
| `proc-macro-crate` | `1.3.1` | MIT OR Apache-2.0 | https://github.com/bkchr/proc-macro-crate |
| `proc-macro-crate` | `3.4.0` | MIT OR Apache-2.0 | https://github.com/bkchr/proc-macro-crate |
| `proc-macro2` | `1.0.106` | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| `procfs` | `0.15.1` | MIT OR Apache-2.0 | https://github.com/eminence/procfs |
| `profiling` | `1.0.17` | MIT OR Apache-2.0 | https://github.com/aclysma/profiling |
| `profiling-procmacros` | `1.0.17` | MIT OR Apache-2.0 | https://github.com/aclysma/profiling |
| `pxfm` | `0.1.27` | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/pxfm |
| `qoi` | `0.4.1` | MIT/Apache-2.0 | https://github.com/aldanor/qoi-rust |
| `quick-error` | `2.0.1` | MIT/Apache-2.0 | http://github.com/tailhook/quick-error |
| `quick-xml` | `0.38.4` | MIT | https://github.com/tafia/quick-xml |
| `quote` | `1.0.44` | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| `r-efi` | `5.3.0` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| `rand` | `0.8.5` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand` | `0.9.2` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_chacha` | `0.3.1` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_chacha` | `0.9.0` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_core` | `0.6.4` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_core` | `0.9.5` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rav1e` | `0.8.1` | BSD-2-Clause | https://github.com/xiph/rav1e/ |
| `ravif` | `0.12.0` | BSD-3-Clause | https://github.com/kornelski/cavif-rs |
| `raw-window-handle` | `0.5.2` | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/raw-window-handle |
| `raw-window-handle` | `0.6.2` | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/raw-window-handle |
| `rayon` | `1.11.0` | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| `rayon-core` | `1.13.0` | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| `redox_syscall` | `0.4.1` | MIT | https://gitlab.redox-os.org/redox-os/syscall |
| `redox_syscall` | `0.5.18` | MIT | https://gitlab.redox-os.org/redox-os/syscall |
| `redox_syscall` | `0.7.0` | MIT | https://gitlab.redox-os.org/redox-os/syscall |
| `redox_users` | `0.4.6` | MIT | https://gitlab.redox-os.org/redox-os/users |
| `redox_users` | `0.5.2` | MIT | https://gitlab.redox-os.org/redox-os/users |
| `regex` | `1.12.2` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-automata` | `0.4.13` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-syntax` | `0.8.8` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `rgb` | `0.8.52` | MIT | https://github.com/kornelski/rust-rgb |
| `rusqlite` | `0.30.0` | MIT | https://github.com/rusqlite/rusqlite |
| `rustix` | `0.36.17` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| `rustix` | `0.37.28` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| `rustix` | `0.38.44` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| `rustix` | `1.1.3` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| `rustversion` | `1.0.22` | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion |
| `same-file` | `1.0.6` | Unlicense/MIT | https://github.com/BurntSushi/same-file |
| `scoped-tls` | `1.0.1` | MIT/Apache-2.0 | https://github.com/alexcrichton/scoped-tls |
| `scopeguard` | `1.2.0` | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| `scroll` | `0.12.0` | MIT | https://github.com/m4b/scroll |
| `scroll_derive` | `0.12.1` | MIT | https://github.com/m4b/scroll |
| `semver` | `0.9.0` | MIT/Apache-2.0 | https://github.com/steveklabnik/semver |
| `semver` | `1.0.27` | MIT OR Apache-2.0 | https://github.com/dtolnay/semver |
| `semver-parser` | `0.7.0` | MIT/Apache-2.0 | https://github.com/steveklabnik/semver-parser |
| `serde` | `1.0.228` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_core` | `1.0.228` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_derive` | `1.0.228` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_json` | `1.0.149` | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| `serde_repr` | `0.1.20` | MIT OR Apache-2.0 | https://github.com/dtolnay/serde-repr |
| `serde_spanned` | `0.6.9` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `serde_spanned` | `1.0.4` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `sha1` | `0.10.6` | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `sha2` | `0.10.9` | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `sharded-slab` | `0.1.7` | MIT | https://github.com/hawkw/sharded-slab |
| `shellexpand` | `3.1.1` | MIT/Apache-2.0 | https://gitlab.com/ijackson/rust-shellexpand |
| `shlex` | `1.3.0` | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| `signal-hook-registry` | `1.4.8` | MIT OR Apache-2.0 | https://github.com/vorner/signal-hook |
| `simd-adler32` | `0.3.8` | MIT | https://github.com/mcountryman/simd-adler32 |
| `simd_helpers` | `0.1.0` | MIT | https://github.com/lu-zero/simd_helpers |
| `slab` | `0.4.12` | MIT | https://github.com/tokio-rs/slab |
| `slotmap` | `1.1.1` | Zlib | https://github.com/orlp/slotmap |
| `smallvec` | `1.15.1` | MIT OR Apache-2.0 | https://github.com/servo/rust-smallvec |
| `smithay` | `0.7.0` | MIT | https://github.com/Smithay/smithay |
| `smithay-client-toolkit` | `0.19.2` | MIT | https://github.com/smithay/client-toolkit |
| `smithay-client-toolkit` | `0.20.0` | MIT | https://github.com/smithay/client-toolkit |
| `smithay-drm-extras` | `0.1.0` | MIT |  |
| `smol_str` | `0.2.2` | MIT OR Apache-2.0 | https://github.com/rust-analyzer/smol_str |
| `socket2` | `0.4.10` | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 |
| `socket2` | `0.6.2` | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 |
| `stable_deref_trait` | `1.2.1` | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait |
| `static_assertions` | `1.1.0` | MIT OR Apache-2.0 | https://github.com/nvzqz/static-assertions-rs |
| `strsim` | `0.11.1` | MIT | https://github.com/rapidfuzz/strsim-rs |
| `syn` | `1.0.109` | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `syn` | `2.0.114` | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `system-deps` | `7.0.7` | MIT OR Apache-2.0 | https://github.com/gdesmott/system-deps |
| `tar` | `0.4.46` | MIT OR Apache-2.0 | https://github.com/composefs/tar-rs |
| `target-lexicon` | `0.13.3` | Apache-2.0 WITH LLVM-exception | https://github.com/bytecodealliance/target-lexicon |
| `tempfile` | `3.24.0` | MIT OR Apache-2.0 | https://github.com/Stebalien/tempfile |
| `termtree` | `0.5.1` | MIT | https://github.com/rust-cli/termtree |
| `thiserror` | `1.0.69` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror` | `2.0.18` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | `1.0.69` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | `2.0.18` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thread_local` | `1.1.9` | MIT OR Apache-2.0 | https://github.com/Amanieu/thread_local-rs |
| `tiff` | `0.10.3` | MIT | https://github.com/image-rs/image-tiff |
| `tokio` | `1.49.0` | MIT | https://github.com/tokio-rs/tokio |
| `tokio-macros` | `2.6.0` | MIT | https://github.com/tokio-rs/tokio |
| `tokio-stream` | `0.1.18` | MIT | https://github.com/tokio-rs/tokio |
| `tokio-util` | `0.7.18` | MIT | https://github.com/tokio-rs/tokio |
| `toml` | `0.8.23` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml` | `0.9.11+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_datetime` | `0.6.11` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_datetime` | `0.7.5+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_edit` | `0.19.15` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_edit` | `0.22.27` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_edit` | `0.23.10+spec-1.0.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_parser` | `1.0.6+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_write` | `0.1.2` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_writer` | `1.0.6+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `tracing` | `0.1.44` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-attributes` | `0.1.31` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-core` | `0.1.36` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-log` | `0.2.0` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-subscriber` | `0.3.22` | MIT | https://github.com/tokio-rs/tracing |
| `ttf-parser` | `0.25.1` | MIT OR Apache-2.0 | https://github.com/harfbuzz/ttf-parser |
| `typenum` | `1.19.0` | MIT OR Apache-2.0 | https://github.com/paholg/typenum |
| `udev` | `0.9.3` | MIT | https://github.com/Smithay/udev-rs |
| `uds_windows` | `1.1.0` | MIT | https://github.com/haraldh/rust_uds_windows |
| `unicode-ident` | `1.0.22` | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| `unicode-segmentation` | `1.12.0` | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-segmentation |
| `users` | `0.11.0` | MIT | https://github.com/ogham/rust-users |
| `utf8parse` | `0.2.2` | Apache-2.0 OR MIT | https://github.com/alacritty/vte |
| `uuid` | `1.20.0` | Apache-2.0 OR MIT | https://github.com/uuid-rs/uuid |
| `v_frame` | `0.3.9` | BSD-2-Clause | https://github.com/rust-av/v_frame |
| `valuable` | `0.1.1` | MIT | https://github.com/tokio-rs/valuable |
| `vcpkg` | `0.2.15` | MIT/Apache-2.0 | https://github.com/mcgoo/vcpkg-rs |
| `version-compare` | `0.2.1` | MIT | https://gitlab.com/timvisee/version-compare |
| `version_check` | `0.9.5` | MIT/Apache-2.0 | https://github.com/SergioBenitez/version_check |
| `waker-fn` | `1.2.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/waker-fn |
| `walkdir` | `2.5.0` | Unlicense/MIT | https://github.com/BurntSushi/walkdir |
| `wasi` | `0.11.1+wasi-snapshot-preview1` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi |
| `wasip2` | `1.0.2+wasi-0.2.9` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs |
| `wasm-bindgen` | `0.2.108` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen |
| `wasm-bindgen-futures` | `0.4.58` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures |
| `wasm-bindgen-macro` | `0.2.108` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro |
| `wasm-bindgen-macro-support` | `0.2.108` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro-support |
| `wasm-bindgen-shared` | `0.2.108` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared |
| `wayland-backend` | `0.3.12` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-client` | `0.31.12` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-csd-frame` | `0.3.0` | MIT | https://github.com/rust-windowing/wayland-csd-frame |
| `wayland-cursor` | `0.31.12` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-egl` | `0.32.9` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-protocols` | `0.32.10` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-protocols-experimental` | `20251230.0.1` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-protocols-misc` | `0.3.10` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-protocols-plasma` | `0.3.10` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-protocols-wlr` | `0.3.10` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-scanner` | `0.31.8` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-server` | `0.31.11` | MIT | https://github.com/smithay/wayland-rs |
| `wayland-sys` | `0.31.8` | MIT | https://github.com/smithay/wayland-rs |
| `web-sys` | `0.3.85` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys |
| `web-time` | `1.1.0` | MIT OR Apache-2.0 | https://github.com/daxpedda/web-time |
| `weezl` | `0.1.12` | MIT OR Apache-2.0 | https://github.com/image-rs/weezl |
| `which` | `5.0.0` | MIT | https://github.com/harryfei/which-rs.git |
| `winapi` | `0.3.9` | MIT/Apache-2.0 | https://github.com/retep998/winapi-rs |
| `winapi-i686-pc-windows-gnu` | `0.4.0` | MIT/Apache-2.0 | https://github.com/retep998/winapi-rs |
| `winapi-util` | `0.1.11` | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util |
| `winapi-x86_64-pc-windows-gnu` | `0.4.0` | MIT/Apache-2.0 | https://github.com/retep998/winapi-rs |
| `windows-core` | `0.62.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-implement` | `0.60.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-interface` | `0.59.3` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-result` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-strings` | `0.5.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.45.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.48.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.52.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.59.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.60.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.61.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.53.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnullvm` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.48.5` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.53.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `winit` | `0.30.12` | Apache-2.0 | https://github.com/rust-windowing/winit |
| `winnow` | `0.5.40` | MIT | https://github.com/winnow-rs/winnow |
| `winnow` | `0.7.14` | MIT | https://github.com/winnow-rs/winnow |
| `wit-bindgen` | `0.51.0` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen |
| `x11` | `2.21.0` | MIT | https://github.com/AltF02/x11-rs.git |
| `x11-dl` | `2.21.0` | MIT | https://github.com/AltF02/x11-rs.git |
| `x11rb` | `0.13.2` | MIT OR Apache-2.0 | https://github.com/psychon/x11rb |
| `x11rb-protocol` | `0.13.2` | MIT OR Apache-2.0 | https://github.com/psychon/x11rb |
| `xattr` | `1.6.1` | MIT OR Apache-2.0 | https://github.com/Stebalien/xattr |
| `xcursor` | `0.3.10` | MIT | https://github.com/esposm03/xcursor-rs |
| `xdg-home` | `1.3.0` | MIT | https://github.com/zeenix/xdg-home |
| `xkbcommon` | `0.7.0` | MIT | https://github.com/rust-x-bindings/xkbcommon-rs |
| `xkbcommon` | `0.8.0` | MIT | https://github.com/rust-x-bindings/xkbcommon-rs |
| `xkbcommon` | `0.9.0` | MIT | https://github.com/rust-x-bindings/xkbcommon-rs |
| `xkbcommon-dl` | `0.4.2` | MIT | https://github.com/rust-windowing/xkbcommon-dl |
| `xkeysym` | `0.2.1` | MIT OR Apache-2.0 OR Zlib | https://github.com/notgull/xkeysym |
| `xml-rs` | `0.8.28` | MIT | https://github.com/kornelski/xml-rs |
| `y4m` | `0.8.0` | MIT | https://github.com/image-rs/y4m.git |
| `zbus` | `3.15.2` | MIT | https://github.com/dbus2/zbus/ |
| `zbus_macros` | `3.15.2` | MIT | https://github.com/dbus2/zbus/ |
| `zbus_names` | `2.6.1` | MIT | https://github.com/dbus2/zbus/ |
| `zerocopy` | `0.8.37` | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy |
| `zerocopy-derive` | `0.8.37` | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy |
| `zmij` | `1.0.19` | MIT | https://github.com/dtolnay/zmij |
| `zune-core` | `0.4.12` | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/dev/zune-core |
| `zune-core` | `0.5.1` | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image |
| `zune-inflate` | `0.2.54` | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/main/zune-inflate |
| `zune-jpeg` | `0.4.21` | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |
| `zune-jpeg` | `0.5.12` | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |
| `zvariant` | `3.15.2` | MIT | https://github.com/dbus2/zbus/ |
| `zvariant_derive` | `3.15.2` | MIT | https://github.com/dbus2/zbus/ |
| `zvariant_utils` | `1.0.1` | MIT | https://github.com/dbus2/zbus/ |
