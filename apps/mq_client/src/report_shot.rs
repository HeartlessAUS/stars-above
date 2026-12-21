//! # A bug report's screenshot, smaller (fix run 5)
//!
//! **What it's for.** Every report keeps a picture of the screen as it was (`shot.png`). Full size they were up to
//! 3.7 MB each (a 1440p screenshot of the sea), and every report is kept in the project's history, so the picture is
//! now kept at most `dev.report_shot_width` wide (default 1280; 0 = full size):
//!
//! ```text
//!  get_screen_data() (RGBA, bottom row first) ──shrink──► RGB, top row first, 1/2 or 1/3… the size
//!                                              ──encode──► PNG at the best compression ──► shot.png
//! ```
//!
//! - **Shrinking by a whole number** (2, 3…), each new pixel the average of a 2×2 (3×3…) block. WHY averaging and not
//!   skipping pixels: a one-pixel detail (a lone water drop on stone, a gap at a hull's edge: the very things reports
//!   are about) still shows as a faint dot instead of vanishing. WHY whole numbers: every block is the same size, so
//!   pixel-art edges stay straight.
//! - **No see-through channel**: the screen is never see-through, so the 4th byte is dropped (smaller file).
//! - **Errors are returned, not panicked**: macroquad's own `export_png` panics when a file can't be written, and a
//!   panic while saving a report would turn a bug report into a crash.

use macroquad::prelude::Image;
use std::path::Path;

/// Write `img` (a `get_screen_data` picture) to `path` as a PNG at most `max_width` px wide (0 = full size).
pub fn write_shot(img: &Image, path: &Path, max_width: u32) -> Result<(), String> {
    let (w, h) = (img.width as usize, img.height as usize);
    let factor = shrink_factor(w, max_width);
    let (rgb, sw, sh) = shrink(&img.bytes, w, h, factor);
    let png = encode_png(&rgb, sw, sh)?;
    std::fs::write(path, png).map_err(|e| format!("can't write shot.png: {e}"))
}

/// The whole number to divide the width by so it's at most `max_width` (1 = keep; `max_width` 0 = keep).
pub fn shrink_factor(width: usize, max_width: u32) -> usize {
    match max_width as usize {
        0 => 1,
        max => width.div_ceil(max).max(1),
    }
}

/// `rgba` (`w`×`h`, bottom row first, as the screen is read) as RGB, top row first, `factor` times smaller each way
/// (each pixel the average of a `factor`×`factor` block; a part block at the right or bottom edge is averaged over
/// what it has). Returns the bytes and the new size.
pub fn shrink(rgba: &[u8], w: usize, h: usize, factor: usize) -> (Vec<u8>, usize, usize) {
    let f = factor.max(1);
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = Vec::with_capacity(sw * sh * 3);
    for sy in 0..sh {
        for sx in 0..sw {
            out.extend(block_average(rgba, w, h, (sx * f, sy * f), f));
        }
    }
    (out, sw, sh)
}

/// The average colour of the `f`×`f` block whose top-left is `(x0, y0)` (counted from the TOP of the picture).
fn block_average(rgba: &[u8], w: usize, h: usize, (x0, y0): (usize, usize), f: usize) -> [u8; 3] {
    let mut sum = [0u32; 3];
    let mut n = 0u32;
    for y in y0..(y0 + f).min(h) {
        let row = h - 1 - y; // the screen is read bottom row first
        for x in x0..(x0 + f).min(w) {
            let i = (row * w + x) * 4;
            if let Some(px) = rgba.get(i..i + 3) {
                for c in 0..3 {
                    sum[c] += u32::from(px[c]);
                }
                n += 1;
            }
        }
    }
    let n = n.max(1);
    // + n/2 rounds to the nearest value instead of always down.
    sum.map(|s| ((s + n / 2) / n) as u8)
}

/// The RGB bytes as a PNG file (best compression, the encoder picks a filter per row).
pub fn encode_png(rgb: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let mut png = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut png, CompressionType::Best, FilterType::Adaptive);
    encoder
        .write_image(rgb, w as u32, h as u32, image::ColorType::Rgb8)
        .map_err(|e| format!("can't make shot.png: {e}"))?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4×2 picture, bottom row first as the screen gives it.
    fn picture() -> Vec<u8> {
        let mut rgba = Vec::new();
        for (r, g, b) in [
            (0, 0, 0),
            (255, 255, 255),
            (10, 20, 30),
            (10, 20, 30), // bottom row
            (100, 100, 100),
            (200, 200, 200),
            (10, 20, 30),
            (10, 20, 30), // top row
        ] {
            rgba.extend([r, g, b, 255]);
        }
        rgba
    }

    #[test]
    fn the_factor_keeps_the_width_under_the_setting() {
        assert_eq!(shrink_factor(1920, 1280), 2);
        assert_eq!(shrink_factor(2560, 1280), 2);
        assert_eq!(shrink_factor(3840, 1280), 3);
        assert_eq!(shrink_factor(1280, 1280), 1);
        assert_eq!(shrink_factor(1920, 0), 1, "0 = full size");
    }

    /// Full size: the rows come out top first; halved: each pixel is its block's average (rounded).
    #[test]
    fn shrinking_flips_and_averages() {
        let (full, w, h) = shrink(&picture(), 4, 2, 1);
        assert_eq!((w, h), (4, 2));
        assert_eq!(&full[..6], &[100, 100, 100, 200, 200, 200], "top row first");
        let (half, w, h) = shrink(&picture(), 4, 2, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(half, vec![139, 139, 139, 10, 20, 30]);
        let png = encode_png(&half, w, h).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }

    /// A folder that isn't there gives an error, not a panic.
    #[test]
    fn a_failed_write_is_an_error() {
        let img = Image {
            bytes: picture(),
            width: 4,
            height: 2,
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/tmp/no-such-folder/x/shot.png");
        let e = write_shot(&img, &path, 0).unwrap_err();
        assert!(e.starts_with("can't write shot.png"), "{e}");
    }

    /// Measures fix run 5's size change on real report screenshots (read only; run by hand with --ignored). The
    /// report folders are private, so this test is skipped when they aren't there.
    #[test]
    #[ignore]
    fn measure_real_report_shots() {
        let issues = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../notes/issues");
        for name in [
            "E-0005-files",
            "E-0007-files",
            "E-0010-files",
            "E-0014-files",
        ] {
            let path = issues.join(name).join("shot.png");
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let old = image::load_from_memory(&bytes).unwrap().to_rgba8();
            let (w, h) = (old.width() as usize, old.height() as usize);
            // Turn it back into the screen's bottom-row-first order, as get_screen_data gives it.
            let mut rgba = Vec::with_capacity(w * h * 4);
            for y in (0..h).rev() {
                rgba.extend_from_slice(&old.as_raw()[y * w * 4..(y + 1) * w * 4]);
            }
            for max in [0u32, 1280, 960] {
                let f = shrink_factor(w, max);
                let (rgb, sw, sh) = shrink(&rgba, w, h, f);
                let png = encode_png(&rgb, sw, sh).unwrap();
                let out = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../target/agent/tmp/shots/{name}-{max}.png"));
                let _ = std::fs::create_dir_all(out.parent().unwrap());
                let _ = std::fs::write(&out, &png);
                println!(
                    "{name}: {w}x{h} {} B -> max {max}: {sw}x{sh} {} B",
                    bytes.len(),
                    png.len()
                );
            }
        }
    }
}
