//! Pyxis's look, as far as the recovery screen draws it.
//!
//! Copies of values that live elsewhere, kept in step by tests that read the
//! other file by name (`contract` below): the corner radii and the spinner's
//! shapes and colours from `evo/src/shell/identity.rs`, the dark glass and ink
//! from CLAUDE.md "Frosted title bar" (`#101228`, `#ece9e3`). The Slint file
//! (`ui/recovery.slint`) cannot import Rust, so it carries its own copy and a
//! test checks that too.

/// Frame corner radii in px: top-left, top-right, bottom-right, bottom-left.
/// The waterdrop.
pub const CORNER_RADII: [f64; 4] = [16.0, 4.0, 16.0, 16.0];

/// The spinner's circle.
pub const SPINNER_RED: [u8; 3] = [0xff, 0x4a, 0x4a];
pub const SPINNER_RED_OUTLINE: [u8; 3] = [0xa1, 0x2c, 0x2c];
/// The spinner's square.
pub const SPINNER_BLUE: [u8; 3] = [0x69, 0xcd, 0xff];
pub const SPINNER_BLUE_OUTLINE: [u8; 3] = [0x33, 0x64, 0x7c];
/// The spinner's downward triangle.
pub const SPINNER_YELLOW: [u8; 3] = [0xff, 0xb8, 0x0d];
pub const SPINNER_YELLOW_OUTLINE: [u8; 3] = [0x5d, 0x43, 0x05];

/// The dark theme's glass veil, and its ink.
pub const GLASS_DARK: [u8; 3] = [0x10, 0x12, 0x28];
pub const INK_DARK: [u8; 3] = [0xec, 0xe9, 0xe3];

/// The type. Mochi is not in the repo yet, so the recovery system draws with
/// DejaVu Sans (the `fonts-dejavu-core` package, 1.4 MB, the only font in the
/// recovery image). The Slint file names the family once, in `Type.family`.
pub const FONT_FAMILY: &str = "DejaVu Sans";

pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod contract {
    use super::*;
    use std::{fs, path::PathBuf};

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn rust_array(src: &str, name: &str) -> Vec<f64> {
        let at = src.find(&format!("pub const {name}")).unwrap_or_else(|| panic!("{name} not found"));
        let rest = &src[at..];
        let eq = rest.find('=').unwrap();
        let open = rest[eq..].find('[').unwrap() + eq;
        let close = rest[open..].find(']').unwrap() + open;
        rest[open + 1..close]
            .split(',')
            .filter_map(|t| {
                let t = t.trim();
                if let Some(h) = t.strip_prefix("0x") {
                    u8::from_str_radix(h, 16).ok().map(f64::from)
                } else {
                    t.parse().ok()
                }
            })
            .collect()
    }

    #[test]
    fn matches_the_compositors_identity() {
        let evo = fs::read_to_string(root().join("evo/src/shell/identity.rs")).unwrap();
        assert_eq!(rust_array(&evo, "CORNER_RADII"), CORNER_RADII);
        for (name, value) in [
            ("SPINNER_RED", SPINNER_RED),
            ("SPINNER_RED_OUTLINE", SPINNER_RED_OUTLINE),
            ("SPINNER_BLUE", SPINNER_BLUE),
            ("SPINNER_BLUE_OUTLINE", SPINNER_BLUE_OUTLINE),
            ("SPINNER_YELLOW", SPINNER_YELLOW),
            ("SPINNER_YELLOW_OUTLINE", SPINNER_YELLOW_OUTLINE),
        ] {
            let want: Vec<f64> = value.iter().map(|&b| f64::from(b)).collect();
            assert_eq!(rust_array(&evo, name), want, "{name}");
        }
    }

    #[test]
    fn the_slint_file_carries_the_same_values() {
        let ui = fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui/recovery.slint")).unwrap();
        for (name, rgb) in [
            ("red", SPINNER_RED),
            ("red-outline", SPINNER_RED_OUTLINE),
            ("blue", SPINNER_BLUE),
            ("blue-outline", SPINNER_BLUE_OUTLINE),
            ("yellow", SPINNER_YELLOW),
            ("yellow-outline", SPINNER_YELLOW_OUTLINE),
            ("glass", GLASS_DARK),
            ("ink", INK_DARK),
        ] {
            let line = format!("out property <color> {name}: {};", hex(rgb));
            assert!(ui.contains(&line), "ui/recovery.slint lacks `{line}`");
        }
        let [tl, tr, br, bl] = CORNER_RADII;
        for (prop, r) in [("tl", tl), ("tr", tr), ("br", br), ("bl", bl)] {
            let line = format!("out property <length> drop-{prop}: {r}px;");
            assert!(ui.contains(&line), "ui/recovery.slint lacks `{line}`");
        }
        assert!(ui.contains(&format!("out property <string> family: \"{FONT_FAMILY}\";")));
    }
}
