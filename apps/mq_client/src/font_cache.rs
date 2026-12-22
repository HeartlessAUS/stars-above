//! # Warm the font before the first frame (fix run 8, E-0040)
//!
//! **The bug.** M3 run 6a saw the yellow status line ("Auto-report saved (...)") drawn with most letters missing: it
//! read "to r ort d ( r t d ...". The letters that DID show (t, o, r, d, i, the brackets and the colon) are exactly
//! the ones in "Block: dirt (Q/E)", the hint drawn every frame since the start; every letter the window had never drawn
//! at that size before was blank.
//!
//! **Why that points at the font's glyph cache.** macroquad draws text from one picture of letters (the font atlas)
//! and adds each new letter, at each new size, the first time it is drawn or measured. When the picture is full it is
//! remade twice as big and every letter moves (`text/atlas.rs` `cache_sprite`, then `texture()` deletes the old
//! texture and makes a new one) while that frame's text is already queued against the old one. NOT pinned down: the
//! exact frame order that blanks the new letters (it needs an auto-report in a fresh window to see it again).
//!
//! **The fix (small and safe either way).** Before the first frame, every printable ASCII letter (plus the few
//! others the game prints) is put in the atlas at every size the game draws text, so during play no letter is ever
//! new and the atlas never grows. Costs about a megabyte of graphics memory, once.

use macroquad::prelude::*;

/// Every text size (px) the window draws or measures with macroquad's own font: the status lines and hints (12-26),
/// the scenario menu's rows and title (up to 42). A size not listed still works; its letters are cached when first
/// drawn, as before.
const TEXT_SIZES: [u16; 9] = [12, 14, 16, 18, 20, 22, 24, 26, 42];

/// Letters beyond printable ASCII the game prints: the middle dot in hints, degrees, the arrows and the ellipsis.
const EXTRA_CHARS: [char; 5] = ['·', '°', '←', '→', '…'];

/// Put every letter the game prints into the default font's atlas, at every size in [`TEXT_SIZES`], scaled for the
/// screen the same way `draw_text` scales them (so they are the very same cache entries).
pub fn warm_default_font() {
    let font = get_default_font();
    let chars: Vec<char> = (' '..='~').chain(EXTRA_CHARS).collect();
    let dpi = miniquad::window::dpi_scale();
    for size in TEXT_SIZES {
        font.populate_font_cache(&chars, (size as f32 * dpi).ceil() as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sizes are in order with no repeats (each one costs atlas room), and include the status line's 22 px.
    #[test]
    fn the_sizes_are_sorted_once_each_and_include_the_status_line() {
        assert!(TEXT_SIZES.windows(2).all(|w| w[0] < w[1]));
        assert!(
            TEXT_SIZES.contains(&22),
            "report_box::draw_message draws at 22"
        );
    }
}
