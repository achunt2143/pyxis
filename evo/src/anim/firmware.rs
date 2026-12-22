//! The computer maker's logo, as the firmware left it on the screen.
//!
//! The kernel keeps the picture and its place (`/sys/firmware/acpi/bgrt`). The
//! splash leaves it up with the shapes moving beneath it, and Evo's first
//! frames are that picture again, until the boot animation starts.
//!
//! The rule for where it goes is repeated in `system/plymouth/pyxis/pyxis.script`
//! and which logos count in `system/libexec/splash-firmware`: change them
//! together. A test here reads the script.

use std::path::Path;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::memory::MemoryRenderBuffer,
    },
    utils::{Physical, Rectangle, Size, Transform},
};

pub const BGRT: &str = "/sys/firmware/acpi/bgrt";

/// The logo's pixels, opaque BGRA, and its top left in the firmware's mode.
pub struct Logo {
    pub size: (i32, i32),
    pub at: (i32, i32),
    pub buffer: MemoryRenderBuffer,
}

impl Logo {
    /// `None` when there is none, or the splash would not have kept it.
    pub fn read(dir: &Path) -> Option<Self> {
        let number = |name: &str| std::fs::read_to_string(dir.join(name)).ok()?.trim().parse::<i32>().ok();
        // Bit 0: it is on the screen. Bits 1 and 2: it is drawn turned.
        if number("status")? & 7 != 1 {
            return None;
        }
        let at = (number("xoffset")?, number("yoffset")?);
        let (w, h, px) = bmp(&std::fs::read(dir.join("image")).ok()?)?;
        let buffer = MemoryRenderBuffer::from_slice(&px, Fourcc::Argb8888, (w, h), 1, Transform::Normal, None);
        Some(Self { size: (w, h), at, buffer })
    }

    /// Where it is on `screen`, and the middle of the shapes' row under it.
    pub fn place(&self, screen: Size<i32, Physical>, unit: f64) -> Option<(Rectangle<i32, Physical>, i32)> {
        place(self.size, self.at, screen, unit)
    }
}

fn place(
    (w, h): (i32, i32),
    (mut x, mut y): (i32, i32),
    screen: Size<i32, Physical>,
    unit: f64,
) -> Option<(Rectangle<i32, Physical>, i32)> {
    if w > screen.w || h > screen.h {
        return None;
    }
    // Where the firmware drew it, unless the screen has changed size since:
    // then its middle goes where makers put it.
    if (x * 2 + w - screen.w).abs() > 2 || y + h > screen.h {
        x = (screen.w - w) / 2;
        y = ((screen.h as f64 * 0.382 - h as f64 / 2.0) as i32).max(0);
    }
    let row = (y + h + (56.0 * unit) as i32).max(screen.h * 70 / 100).min(screen.h * 86 / 100);
    Some((Rectangle::new((x, y).into(), (w, h).into()), row))
}

/// An uncompressed 24 or 32 bit BMP, which is what firmware keeps: the size
/// and opaque BGRA pixels, top row first.
fn bmp(file: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
    let i32_at = |at: usize| Some(i32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
    if file.get(..2)? != b"BM" {
        return None;
    }
    let (start, w, tall) = (i32_at(10)?, i32_at(18)?, i32_at(22)?);
    let (depth, packing) = (u16_at(28)?, i32_at(30)?);
    let h = tall.checked_abs()?;
    // 0: none. 3: 32 bits with the channels' places, which are these.
    if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) || !matches!((depth, packing), (24, 0) | (32, 0 | 3)) {
        return None;
    }
    let step = usize::from(depth) / 8;
    let stride = (w as usize * step).div_ceil(4) * 4;
    let body = file.get(usize::try_from(start).ok()?..)?;
    if body.len() < stride * h as usize {
        return None;
    }
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h as usize {
        let row = if tall > 0 { h as usize - 1 - row } else { row };
        for p in body[row * stride..][..w as usize * step].chunks_exact(step) {
            px.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
    }
    Some((w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: i32, h: i32, depth: u16) -> Vec<u8> {
        let mut f = b"BM".to_vec();
        f.extend([0; 8]);
        for v in [54, 40, w, h] {
            f.extend(v.to_le_bytes());
        }
        f.extend(1u16.to_le_bytes());
        f.extend(depth.to_le_bytes());
        f.extend([0; 24]);
        let stride = (w as usize * depth as usize / 8).div_ceil(4) * 4;
        for y in 0..h.abs() {
            let mut row: Vec<u8> = (0..w).flat_map(|x| [x as u8, y as u8, 9, 0][..depth as usize / 8].to_vec()).collect();
            row.resize(stride, 0);
            f.extend(row);
        }
        f
    }

    #[test]
    fn it_reads_the_bmps_firmware_keeps() {
        for depth in [24, 32] {
            // Bottom row first, so the file's last row is the top.
            let (w, h, px) = bmp(&picture(3, 2, depth)).unwrap();
            assert_eq!((w, h), (3, 2));
            assert_eq!(px[..8], [0, 1, 9, 255, 1, 1, 9, 255]);
            assert_eq!(bmp(&picture(3, -2, depth)).unwrap().2[..4], [0, 0, 9, 255]);
        }
        assert!(bmp(&picture(3, 2, 8)).is_none());
        assert!(bmp(&picture(3, 2, 24)[..60]).is_none(), "cut short");
        assert!(bmp(b"").is_none());
        assert!(bmp(b"BM").is_none());
    }

    #[test]
    fn it_stays_where_the_firmware_drew_it() {
        let at = |size, at, screen: (i32, i32)| {
            place(size, at, screen.into(), 1.0).map(|(r, row)| ((r.loc.x, r.loc.y), row))
        };
        // The virtual machine's: in the middle, the row well under it.
        assert_eq!(at((193, 58), (543, 371), (1280, 800)), Some(((543, 371), 560)));
        // A low logo pushes the row down, but not off the screen.
        assert_eq!(at((200, 200), (860, 600), (1920, 1080)), Some(((860, 600), 856)));
        assert_eq!(at((1920, 1080), (0, 0), (1920, 1080)), Some(((0, 0), 928)));
        // Another mode since: centred, its middle at 38 %.
        assert_eq!(at((200, 100), (412, 334), (1920, 1080)), Some(((860, 362), 756)));
        assert_eq!(at((2000, 100), (0, 0), (1920, 1080)), None);
    }

    #[test]
    fn the_splash_uses_the_same_rule() {
        let script = include_str!("../../../system/plymouth/pyxis/pyxis.script");
        for line in [
            "off = firmware_x * 2 + logo_w - width;",
            "if (off < -2 || off > 2 || firmware_y + logo_h > height)",
            "Math.Int(height * 382 / 1000 - logo_h / 2)",
            "row_centre = firmware_y + logo_h + 56 * k;",
            "height * 70 / 100",
            "height * 86 / 100",
        ] {
            assert!(script.contains(line), "{line}");
        }
        assert!(script.lines().any(|l| l == "firmware = 0;"), "splash-firmware edits this line");
    }
}
