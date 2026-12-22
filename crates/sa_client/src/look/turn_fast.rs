//! # RotSprite, faster and with exactly the same pixels (fix run 10b, issues E-0048 / E-0063 / E-0064)
//!
//! **What it's for.** In the harbour, a boat that bobs (its angle changes) or floods (its room water changes) needs a
//! new turned picture on almost every tick. With the RotSprite look (`look.rotation`), the agent window measured
//! 6-27 ms of window work per turn of the harbour boat (`target/agent` speed CSVs, column `turn_cpu_us`), more than a
//! whole 144 Hz refresh: the "uneven frames" Hearty's game kept reporting there. `pixel_turn.rs` holds the plain,
//! readable version; this file gives the SAME pixels in less time:
//!
//! 1. **Rows in parallel** (`graphics.turn_threads`, default 4): every output pixel depends only on the big picture,
//!    so bands of rows are turned on helper threads at once (`std::thread::scope`, joined before returning).
//! 2. **No work for pixels that can't be hit:** an output pixel's 8 × 8 sample points lie inside the square spanned
//!    by its 4 corner samples (the turn is a straight-line map), so when all 4 corners fall off the same side of the
//!    big picture, every sample does: the pixel is see-through. (A turned picture's bounding box has see-through
//!    corners; the margin [`OUTSIDE_MARGIN`] keeps float rounding from ever deciding it.)
//! 3. **One colour, no counting:** when all 64 samples are the same colour, that colour wins without the count.
//! 4. The sample offsets are worked out once per turn, not 64 times per pixel; every coordinate is still computed
//!    with the same expression, in the same order, so it rounds exactly as the plain version does.
//!
//! Scale2x's three passes (`upscale8`) run their rows in parallel too.
//!
//! **Proof:** `tests` turn random grainy sprites at many angles with both versions and every thread count, and
//! demand identical pictures. The plain versions stay in `pixel_turn.rs` as the reference.

use super::pixel_turn::{
    CLEAR, ROTSPRITE_SCALE, Rgba, Sprite, most_common, scale2x_pixel, source_point, turned_size,
};

/// How far (in big-picture pixels) all 4 corner samples must be outside the big picture before a pixel is skipped as
/// see-through. Float rounding in the sample points is ~1e-12 px; this is far above it and far below a pixel.
pub const OUTSIDE_MARGIN: f64 = 1e-6;

/// The most threads a turn uses (the setting's top).
pub const MAX_THREADS: usize = 16;

/// [`super::pixel_turn::upscale8`] with each Scale2x pass's rows shared out over `threads` threads.
pub fn upscale8(src: &Sprite, threads: usize) -> Sprite {
    scale2x(&scale2x(&scale2x(src, threads), threads), threads)
}

/// [`super::pixel_turn::scale2x`], rows in parallel: source row y makes output rows 2y and 2y + 1.
pub fn scale2x(src: &Sprite, threads: usize) -> Sprite {
    let (w, h) = (src.w, src.h);
    let mut out = Sprite::new(w * 2, h * 2);
    in_bands(&mut out.px, w * 2 * 2, h, threads, |y, rows| {
        let (top, bottom) = rows.split_at_mut(w * 2);
        for x in 0..w {
            let q = scale2x_pixel(src, x as i64, y as i64);
            top[x * 2] = q[0];
            top[x * 2 + 1] = q[1];
            bottom[x * 2] = q[2];
            bottom[x * 2 + 1] = q[3];
        }
    });
    out
}

/// [`super::pixel_turn::rotsprite_from_big`] with the speed-ups in the file header, rows shared out over `threads`.
pub fn rotsprite_from_big(big: &Sprite, w: usize, h: usize, angle: f64, threads: usize) -> Sprite {
    let (tw, th) = turned_size(w, h, angle);
    let mut out = Sprite::new(tw, th);
    let turn = Turn::new(big, (w, h), (tw, th), angle);
    in_bands(&mut out.px, tw, th, threads, |j, row| {
        for (i, px) in row.iter_mut().enumerate() {
            *px = turn.pixel(i, j);
        }
    });
    out
}

/// Everything one turn needs for each output pixel.
struct Turn<'a> {
    big: &'a Sprite,
    sc: (f64, f64),
    size: (f64, f64),
    /// Half the output's width and height (as the plain version computes them).
    half: (f64, f64),
    /// Where in a pixel each of the 8 sample rows/columns sits: (s + 0.5) / 8.
    offs: [f64; ROTSPRITE_SCALE],
}

impl<'a> Turn<'a> {
    fn new(
        big: &'a Sprite,
        (w, h): (usize, usize),
        (tw, th): (usize, usize),
        angle: f64,
    ) -> Turn<'a> {
        let k = ROTSPRITE_SCALE;
        let mut offs = [0.0; ROTSPRITE_SCALE];
        for (s, o) in offs.iter_mut().enumerate() {
            *o = (s as f64 + 0.5) / k as f64;
        }
        Turn {
            big,
            sc: angle.sin_cos(),
            size: (w as f64, h as f64),
            half: (tw as f64 / 2.0, th as f64 / 2.0),
            offs,
        }
    }

    /// Sample (sa, sb) of output pixel (i, j) in big-picture coordinates (not yet floored). The same expressions, in
    /// the same order, as `pixel_turn::rotsprite_from_big`, so the floats round identically.
    fn sample(&self, i: usize, j: usize, sa: usize, sb: usize) -> (f64, f64) {
        let k = ROTSPRITE_SCALE as f64;
        let p = (
            i as f64 + self.offs[sa] - self.half.0,
            j as f64 + self.offs[sb] - self.half.1,
        );
        let (u, v) = source_point(p, self.sc, self.size);
        (u * k, v * k)
    }

    /// Are all 4 corner samples of pixel (i, j) off the same side of the big picture (so every sample is)?
    fn off_the_picture(&self, i: usize, j: usize) -> bool {
        let last = ROTSPRITE_SCALE - 1;
        let c = [
            self.sample(i, j, 0, 0),
            self.sample(i, j, last, 0),
            self.sample(i, j, 0, last),
            self.sample(i, j, last, last),
        ];
        let (bw, bh) = (self.big.w as f64, self.big.h as f64);
        c.iter().all(|p| p.0 < -OUTSIDE_MARGIN)
            || c.iter().all(|p| p.1 < -OUTSIDE_MARGIN)
            || c.iter().all(|p| p.0 >= bw + OUTSIDE_MARGIN)
            || c.iter().all(|p| p.1 >= bh + OUTSIDE_MARGIN)
    }

    /// Output pixel (i, j): see-through off the picture, else the most common of its 64 samples.
    fn pixel(&self, i: usize, j: usize) -> Rgba {
        if self.off_the_picture(i, j) {
            return CLEAR;
        }
        let k = ROTSPRITE_SCALE;
        let mut samples = [CLEAR; ROTSPRITE_SCALE * ROTSPRITE_SCALE];
        for sb in 0..k {
            for sa in 0..k {
                let (bx, by) = self.sample(i, j, sa, sb);
                samples[sb * k + sa] = self.big.get(bx.floor() as i64, by.floor() as i64);
            }
        }
        let first = samples[0];
        if samples.iter().all(|s| *s == first) {
            return first; // one colour: what most_common would answer, without counting
        }
        most_common(&samples, (k / 2) * k + k / 2)
    }
}

/// Fill `px` (rows of `row_len` pixels, `units` of them) by calling `fill(unit, its slice)`, sharing the units out
/// over up to `threads` threads in contiguous bands. One thread (or a tiny picture) = no helper threads at all.
fn in_bands(
    px: &mut [Rgba],
    row_len: usize,
    units: usize,
    threads: usize,
    fill: impl Fn(usize, &mut [Rgba]) + Sync,
) {
    if row_len == 0 || units == 0 {
        return;
    }
    let threads = threads.clamp(1, MAX_THREADS).min(units);
    if threads == 1 {
        for (u, rows) in px.chunks_mut(row_len).enumerate() {
            fill(u, rows);
        }
        return;
    }
    let per = units.div_ceil(threads);
    std::thread::scope(|scope| {
        for (b, band) in px.chunks_mut(per * row_len).enumerate() {
            let fill = &fill;
            scope.spawn(move || {
                for (n, rows) in band.chunks_mut(row_len).enumerate() {
                    fill(b * per + n, rows);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::pixel_turn;
    use super::*;

    /// A grainy test sprite with see-through holes and edges (a small, cheap random generator: same every run).
    fn grainy(w: usize, h: usize, seed: u64) -> Sprite {
        let mut s = seed | 1;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut out = Sprite::new(w, h);
        for p in out.px.iter_mut() {
            let r = next();
            *p = match r % 5 {
                0 => CLEAR,
                1 => [90 + (r >> 8) as u8 % 30, 70, 50, 255], // "wood" with grain
                2 => [120, 120, 130 + (r >> 8) as u8 % 20, 255], // "stone"
                3 => [40, 90, 200, 200],                      // "room water"
                _ => [200, 180, 60, 255],
            };
        }
        out
    }

    /// The fast versions give exactly the plain versions' pixels: random sprites, many angles, 1-5 threads.
    #[test]
    fn fast_rotsprite_matches_the_plain_one_exactly() {
        for (n, (w, h)) in [(1, 1), (3, 2), (17, 9), (32, 8), (40, 33)]
            .into_iter()
            .enumerate()
        {
            let src = grainy(w, h, 7 + n as u64);
            let plain_big = pixel_turn::upscale8(&src);
            for threads in 1..=5 {
                assert_eq!(
                    upscale8(&src, threads),
                    plain_big,
                    "{w}x{h} upscale, {threads} threads"
                );
            }
            for step in 0..48 {
                let angle = step as f64 * std::f64::consts::TAU / 48.0 + 0.013 * n as f64;
                let plain = pixel_turn::rotsprite_from_big(&plain_big, w, h, angle);
                for threads in [1, 3, 4] {
                    let fast = rotsprite_from_big(&plain_big, w, h, angle, threads);
                    assert_eq!(fast, plain, "{w}x{h} at step {step}, {threads} threads");
                }
            }
        }
    }

    /// Mutation check of the proof above: a corner test that skipped pixels it shouldn't (no margin, the wrong side)
    /// must make the comparison fail, so the test really looks at the corners.
    #[test]
    fn a_wrong_corner_rule_would_be_caught() {
        let src = grainy(17, 9, 3);
        let big = pixel_turn::upscale8(&src);
        let angle = 0.4;
        let (tw, th) = turned_size(17, 9, angle);
        let turn = Turn::new(&big, (17, 9), (tw, th), angle);
        let plain = pixel_turn::rotsprite_from_big(&big, 17, 9, angle);
        // Skipping every pixel whose FIRST corner alone is off the picture loses real pixels.
        let mut wrong = Sprite::new(tw, th);
        for j in 0..th {
            for i in 0..tw {
                let c = turn.sample(i, j, 0, 0);
                wrong.px[j * tw + i] = if c.0 < 0.0 || c.1 < 0.0 {
                    CLEAR
                } else {
                    turn.pixel(i, j)
                };
            }
        }
        assert_ne!(wrong, plain);
    }
}
