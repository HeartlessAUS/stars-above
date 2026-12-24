//! # Three shears: turning a piece's pixels into grid cells without losing one (M4 slice 3, G-0015)
//!
//! **What it's for.** When a resting piece settles back into the world (`crumble/settle.rs`), each of its bitmap
//! pixels must land in exactly one world pixel: none lost, none doubled. A piece is usually turned a little. The
//! obvious way, "turn each pixel's centre and round it to the nearest cell", is NOT exact: two pixels can round to
//! the same cell (one is lost) and some cells get none (holes). Up to a fifth of the pixels go missing at 45°.
//!
//! **The trick (Alan Paeth, 1986).** Any turn can be done as three *shears* in a row:
//!
//! ```text
//!   shear sideways         shear up/down          shear sideways
//!   by a = −tan(θ/2)       by b = sin θ           by a again
//!   ┌────┐                 ┌────┐                  ╱╲
//!   │    │   ──►  ╱───╱    ──►   ╱│     ──►        ╱  ╲   = the same square turned by θ
//!   └────┘       ╱───╱          │╱                  ╲  ╱
//!                                                    ╲╱
//! ```
//!
//! A sideways shear slides each ROW of pixels left or right by its own amount (more for rows further from the
//! centre). If we round that amount to a whole number of pixels, every pixel of a row moves by the SAME whole
//! number, so two pixels of one row can never land on the same cell, and rows never mix. So a rounded shear is a
//! perfect shuffle: every pixel goes somewhere, no two to the same place. The same holds for the up/down shear (it
//! slides each COLUMN). Three perfect shuffles in a row are still a perfect shuffle. That's why it's exact.
//!
//! WHY the three shears make a turn (the maths, for checking): a sideways shear is the matrix [[1, a], [0, 1]], an
//! up/down shear [[1, 0], [b, 1]]. Multiplying shear × shear × shear gives [[1 + ab, a(2 + ab)], [b, 1 + ab]]. With
//! a = −tan(θ/2) and b = sin θ = 2t/(1 + t²) (t = tan(θ/2)), 1 + ab = (1 − t²)/(1 + t²) = cos θ and a(2 + ab) =
//! −2t/(1 + t²) = −sin θ: exactly the turn [[cos θ, −sin θ], [sin θ, cos θ]].
//!
//! **Big angles.** tan(θ/2) grows huge near 180°, so the shears would smear pixels a long way. Instead the turn is
//! split: first whole quarter turns (exact: a quarter turn just swaps x and y), then three shears for what's left,
//! which is never more than 45° either way.
//!
//! **Coordinates.** As `piece.rs`: y DOWN, a positive angle turns clockwise on screen, so a pixel at (x, y) from the
//! centre goes to (x cos θ − y sin θ, x sin θ + y cos θ). Pixel centres are measured from the bitmap's centre in
//! HALF pixels (doubled), so a bitmap 8 pixels wide has centres at −7, −5, … 5, 7: whole numbers either way.

use crate::piece::Bitmap;
use std::f64::consts::FRAC_PI_2;

/// One turned pixel: where its centre is, in HALF pixels from the bitmap's centre (u to the right, v down), and its
/// byte (material and flags, unchanged).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Turned {
    pub u: i64,
    pub v: i64,
    pub cell: u8,
}

/// Split an angle (radians) into whole quarter turns and what's left (at most 45° either way).
pub fn quarter_turns(angle: f64) -> (i64, f64) {
    let k = (angle / FRAC_PI_2).round();
    (k as i64, angle - k * FRAC_PI_2)
}

/// Turn every pixel of `bitmap` by `angle` (radians, clockwise on screen) about its centre, exactly: the result has
/// one entry per non-empty pixel, and no two entries share a spot (see the file header).
pub fn turn(bitmap: &Bitmap, angle: f64) -> Vec<Turned> {
    let (k, rest) = quarter_turns(angle);
    let a = -(rest / 2.0).tan();
    let b = rest.sin();
    let mut out = Vec::with_capacity(bitmap.count());
    for y in 0..bitmap.h {
        for x in 0..bitmap.w {
            let cell = bitmap.get(x, y);
            if cell == 0 {
                continue;
            }
            // The pixel's centre from the bitmap's centre, in half pixels.
            let (u, v) = (2 * x + 1 - bitmap.w, 2 * y + 1 - bitmap.h);
            let (u, v) = quarter_turn(u, v, k);
            let (u, v) = three_shears(u, v, a, b);
            out.push(Turned { u, v, cell });
        }
    }
    out
}

/// Turn (u, v) by `k` quarter turns clockwise on screen. One quarter turn: (u, v) → (−v, u). Exact.
fn quarter_turn(u: i64, v: i64, k: i64) -> (i64, i64) {
    match k.rem_euclid(4) {
        0 => (u, v),
        1 => (-v, u),
        2 => (-u, -v),
        _ => (v, -u),
    }
}

/// The three rounded shears (sideways by `a`, up/down by `b`, sideways by `a`), in half pixels. Each shear moves a
/// whole row (or column) by the same whole number of PIXELS (2 half pixels each), which is what keeps it exact.
fn three_shears(u: i64, v: i64, a: f64, b: f64) -> (i64, i64) {
    // How many whole pixels a row (or column) at `half` half-pixels from the centre slides, for a shear of `s`.
    let slide = |s: f64, half: i64| 2 * (s * half as f64 / 2.0).round() as i64;
    let u = u + slide(a, v);
    let v = v + slide(b, u);
    let u = u + slide(a, v);
    (u, v)
}

/// The world pixel of a turned pixel, for a piece whose centre is at `centre` (world pixels, x not wrapped).
/// WHY floor(centre + half pixels / 2): an unturned piece centred at x 104.0 with 8 columns has its left column's
/// centre at 104 − 3.5 = 100.5, inside world pixel 100. Every pixel of a piece has the same half-pixel parity, so
/// they all land the same way and stay one per cell.
pub fn world_pixel(t: Turned, centre: (f64, f64)) -> (i64, i64) {
    (
        (centre.0 + t.u as f64 / 2.0).floor() as i64,
        (centre.1 + t.v as f64 / 2.0).floor() as i64,
    )
}

/// Where a body lay when it settled into blocks (fix run 21): its piece id, the angle its pixels were turned by (after the
/// snap to a quarter turn) and the centre they were turned about (after the slide onto the block grid). [`turn`] and
/// [`world_pixel`] with these give each picture pixel's world cell, so what lay in its rooms can follow it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettledAt {
    pub id: u32,
    pub angle: f64,
    pub centre: (f64, f64),
}

/// The size (w, h) of a `w` × `h` bitmap after `k` quarter turns.
pub fn turned_size(w: i64, h: i64, k: i64) -> (i64, i64) {
    if k.rem_euclid(2) == 0 { (w, h) } else { (h, w) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    /// A bitmap filled from a list of bytes (0 = empty).
    fn bitmap(w: i64, h: i64, cells: &[u8]) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for (i, &c) in cells.iter().enumerate() {
            b.set(i as i64 % w, i as i64 / w, c);
        }
        b
    }

    #[test]
    fn a_quarter_turn_moves_the_top_left_pixel_to_the_top_right() {
        let mut b = Bitmap::new(4, 2);
        b.set(0, 0, 7);
        let t = turn(&b, FRAC_PI_2);
        assert_eq!(t.len(), 1);
        // The top-left pixel (−1.5, −0.5) turned clockwise: (0.5, −1.5). In half pixels (−3, −1) → (1, −3).
        assert_eq!((t[0].u, t[0].v, t[0].cell), (1, -3, 7));
        assert_eq!(turned_size(4, 2, 1), (2, 4));
        // Placed at a centre of (10, 10): world pixel (10, 8), the top row of the 2-wide, 4-tall result.
        assert_eq!(world_pixel(t[0], (10.0, 10.0)), (10, 8));
    }

    #[test]
    fn no_turn_puts_every_pixel_back_where_it_was() {
        let b = bitmap(8, 8, &[3; 64]);
        let t = turn(&b, 0.0);
        let mut cells: Vec<(i64, i64)> = t.iter().map(|&p| world_pixel(p, (104.0, 54.0))).collect();
        cells.sort();
        let want: Vec<(i64, i64)> = (100..108)
            .flat_map(|x| (50..58).map(move |y| (x, y)))
            .collect();
        assert_eq!(cells, want);
    }

    #[test]
    fn plain_rounding_loses_pixels_where_three_shears_keep_them_all() {
        // WHY this file exists: a solid 16 × 16 piece at 45°, turned by rounding each pixel's turned centre.
        let b = bitmap(16, 16, &[3; 256]);
        let (s, c) = std::f64::consts::FRAC_PI_4.sin_cos();
        let rounded: BTreeSet<(i64, i64)> = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x as f64 - 7.5, y as f64 - 7.5)))
            .map(|(x, y)| {
                (
                    (x * c - y * s).round() as i64,
                    (x * s + y * c).round() as i64,
                )
            })
            .collect();
        assert!(
            rounded.len() < 240,
            "rounding lost pixels: {} of 256 kept",
            rounded.len()
        );
        let sheared: BTreeSet<(i64, i64)> = turn(&b, std::f64::consts::FRAC_PI_4)
            .iter()
            .map(|t| (t.u, t.v))
            .collect();
        assert_eq!(sheared.len(), 256, "three shears keep every one");
    }

    proptest! {
        /// The spec's proptest (G-0015): random bitmaps and angles keep the count and never put two pixels in one
        /// cell. And each pixel ends near where a true turn would put it (within 2 px), so it really is a turn.
        #[test]
        fn three_shears_keep_every_pixel_and_never_double_up(
            w in 1i64..24,
            h in 1i64..24,
            seed in any::<u64>(),
            angle in -7.0f64..7.0,
            cx in -50.0f64..50.0,
            cy in -50.0f64..50.0,
        ) {
            let cells: Vec<u8> = (0..w * h)
                .map(|i| if sa_world::noise::hash01(seed, i, 0) < 0.6 { (i % 7 + 1) as u8 } else { 0 })
                .collect();
            let b = bitmap(w, h, &cells);
            let turned = turn(&b, angle);
            prop_assert_eq!(turned.len(), b.count());
            let spots: BTreeSet<(i64, i64)> = turned.iter().map(|&t| world_pixel(t, (cx, cy))).collect();
            prop_assert_eq!(spots.len(), b.count(), "two pixels landed in one cell");
            // Materials kept exactly (the same bytes, the same number of each).
            let mut before: Vec<u8> = cells.iter().copied().filter(|&c| c != 0).collect();
            let mut after: Vec<u8> = turned.iter().map(|t| t.cell).collect();
            before.sort();
            after.sort();
            prop_assert_eq!(before, after);
            // Close to the true turn.
            let (s, c) = angle.sin_cos();
            let mut i = 0;
            for y in 0..h {
                for x in 0..w {
                    if b.get(x, y) == 0 {
                        continue;
                    }
                    let (px, py) = (x as f64 + 0.5 - w as f64 / 2.0, y as f64 + 0.5 - h as f64 / 2.0);
                    let (tx, ty) = (px * c - py * s, px * s + py * c);
                    let t = turned[i];
                    let (dx, dy) = (t.u as f64 / 2.0 - tx, t.v as f64 / 2.0 - ty);
                    prop_assert!(dx.abs() <= 2.0 && dy.abs() <= 2.0, "pixel ({}, {}) off by ({:.2}, {:.2})", x, y, dx, dy);
                    i += 1;
                }
            }
        }
    }
}
