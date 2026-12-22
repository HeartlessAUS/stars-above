//! # Turning pixel pictures without blur: pixel-locked and RotSprite (visual bench, plan G-0028 steps 3-4)
//!
//! **What it's for.** Today a turning piece or ship is a texture the graphics card turns: its pixels turn with it and
//! leave the world's pixel grid. The bench's two other turning styles make a NEW, unturned picture whose pixels sit
//! on the grid, and draw that instead:
//!
//! ```text
//!   pixel-locked:  every output pixel's middle ──turned back──► the source pixel under it (nearest neighbour)
//!   RotSprite:     source ──Scale2x ×3 (edge-aware, = ×8)──► big picture
//!                  every output pixel: 8 × 8 sample points ──turned back──► big picture's pixels ──► most common colour
//! ```
//!
//! **RotSprite credit.** The algorithm is Xenowhirl's (2007, described publicly on the Sonic Retro forums and in the
//! RotSprite write-ups): scale the sprite up 8 times with a Scale2x-style rule that keeps edges sharp, turn it with
//! nearest-neighbour sampling, then scale it back down. Scale2x (EPX) is Andrea Mazzoleni's public rule. Everything
//! here is re-implemented from those descriptions. The `rotsprite` crate is AGPL-3.0 and is NOT used or copied
//! (research note R-0008); this file is GPL-3.0 like the rest of Stars Above.
//!
//! **Neither style makes a new colour:** every output pixel is a copy of a source pixel (or see-through), so a
//! piece's edges stay its own colours. The tests below check that, and that a quarter turn is exact.
//!
//! Turning is clockwise for a positive angle with y pointing down, the same as the server's pieces and macroquad's
//! texture rotation, so the three styles agree on direction.

/// One pixel: red, green, blue, alpha (0 = see-through).
pub type Rgba = [u8; 4];

/// See-through: where a piece has no pixel.
pub const CLEAR: Rgba = [0, 0, 0, 0];

/// RotSprite's scale: three Scale2x passes make 8.
pub const ROTSPRITE_SCALE: usize = 8;

/// Two colours count as "the same" for Scale2x's edge rule when no channel differs by more than this. WHY not exact
/// equality: a piece's pixels carry grain (each stone pixel a slightly different shade, `view::piece_rgba`), so with
/// exact equality almost no edge would be found and RotSprite would look like pixel-locked. 48 keeps one material's
/// shades together while different materials (and see-through) stay different.
pub const SIMILAR: u8 = 48;

/// A small picture in memory, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgba>,
}

impl Sprite {
    /// A see-through picture `w` × `h`.
    pub fn new(w: usize, h: usize) -> Sprite {
        Sprite {
            w,
            h,
            px: vec![CLEAR; w * h],
        }
    }

    /// From RGBA bytes (4 a pixel, row by row), e.g. `view::piece_rgba`'s. Missing bytes read as see-through.
    pub fn from_bytes(w: usize, h: usize, bytes: &[u8]) -> Sprite {
        let px = (0..w * h)
            .map(|i| match bytes.get(i * 4..i * 4 + 4) {
                Some(b) => [b[0], b[1], b[2], b[3]],
                None => CLEAR,
            })
            .collect();
        Sprite { w, h, px }
    }

    /// The RGBA bytes (for a texture).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.px.iter().flatten().copied().collect()
    }

    /// The pixel at (x, y); see-through outside the picture.
    pub fn get(&self, x: i64, y: i64) -> Rgba {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            CLEAR
        } else {
            self.px[y as usize * self.w + x as usize]
        }
    }
}

/// The size of a `w` × `h` picture turned by `angle`: its bounding box, rounded up to whole pixels. WHY the odd/even
/// rule: the picture is turned about its middle, and the output's pixel middles must sit where the source's do at a
/// quarter turn (and at no turn), so the width keeps the parity of the side it is closest to lying along (w near 0°
/// and 180°, h near 90° and 270°). Without it a quarter turn of a 32 × 8 picture would sample exactly on pixel
/// edges and come out shifted.
pub fn turned_size(w: usize, h: usize, angle: f64) -> (usize, usize) {
    let (s, c) = angle.sin_cos();
    let (wf, hf) = (w as f64, h as f64);
    // -1e-6: a quarter turn's cos is 6e-17, not 0; without the margin 8.000000000000002 rounds up to 9.
    let tw = (wf * c.abs() + hf * s.abs() - 1e-6).ceil().max(0.0) as usize;
    let th = (wf * s.abs() + hf * c.abs() - 1e-6).ceil().max(0.0) as usize;
    let (pw, ph) = if c.abs() >= s.abs() { (w, h) } else { (h, w) };
    (match_parity(tw, pw), match_parity(th, ph))
}

/// `n`, or one more, so it has the same odd/even as `like`.
fn match_parity(n: usize, like: usize) -> usize {
    if (n + like) % 2 == 1 { n + 1 } else { n }
}

/// Where an output pixel's point (x, y), measured from the output's middle, came from in a picture `w` × `h`
/// (source pixels, from its top-left): the turn undone. WHY these signs: turning clockwise by `a` (y down) maps
/// (u, v) to (u·cos − v·sin, u·sin + v·cos), so undoing it is (x·cos + y·sin, −x·sin + y·cos).
pub(crate) fn source_point(
    (x, y): (f64, f64),
    (s, c): (f64, f64),
    (w, h): (f64, f64),
) -> (f64, f64) {
    (x * c + y * s + w / 2.0, -x * s + y * c + h / 2.0)
}

/// Pixel-locked turning: each output pixel takes the source pixel under its middle (nearest neighbour). Crisp, every
/// pixel on the grid, but edges get jaggy steps.
pub fn rotate_nearest(src: &Sprite, angle: f64) -> Sprite {
    let (tw, th) = turned_size(src.w, src.h, angle);
    let mut out = Sprite::new(tw, th);
    let sc = angle.sin_cos();
    let size = (src.w as f64, src.h as f64);
    for j in 0..th {
        for i in 0..tw {
            let p = (
                i as f64 + 0.5 - tw as f64 / 2.0,
                j as f64 + 0.5 - th as f64 / 2.0,
            );
            let (u, v) = source_point(p, sc, size);
            out.px[j * tw + i] = src.get(u.floor() as i64, v.floor() as i64);
        }
    }
    out
}

/// Do two colours count as the same for Scale2x's rule ([`SIMILAR`])? See-through only matches see-through.
fn similar(a: Rgba, b: Rgba) -> bool {
    match (a[3] == 0, b[3] == 0) {
        (true, true) => true,
        (false, false) => (0..3).all(|k| a[k].abs_diff(b[k]) <= SIMILAR),
        _ => false,
    }
}

/// One Scale2x (EPX) pass: each pixel E becomes 2 × 2. Looking at its neighbours B (above), D (left), F (right) and
/// H (below): where two neighbours that meet at a corner match each other but not the ones across, that corner
/// takes their colour, so a staircase edge becomes a diagonal. Otherwise the 4 copies are E. Outside the picture is
/// see-through (a sprite's outer corners round off a little, which is RotSprite's look).
pub fn scale2x(src: &Sprite) -> Sprite {
    let (w, h) = (src.w, src.h);
    let mut out = Sprite::new(w * 2, h * 2);
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let quad = scale2x_pixel(src, x, y);
            let (ox, oy) = (x as usize * 2, y as usize * 2);
            out.px[oy * w * 2 + ox] = quad[0];
            out.px[oy * w * 2 + ox + 1] = quad[1];
            out.px[(oy + 1) * w * 2 + ox] = quad[2];
            out.px[(oy + 1) * w * 2 + ox + 1] = quad[3];
        }
    }
    out
}

/// Scale2x's rule for one source pixel (x, y): its 2 × 2 output, top-left, top-right, bottom-left, bottom-right.
/// (Fix run 10b: split out of [`scale2x`] so `turn_fast.rs` uses exactly the same rule.)
pub(crate) fn scale2x_pixel(src: &Sprite, x: i64, y: i64) -> [Rgba; 4] {
    let e = src.get(x, y);
    let (b, d, f, hh) = (
        src.get(x, y - 1),
        src.get(x - 1, y),
        src.get(x + 1, y),
        src.get(x, y + 1),
    );
    if !similar(b, hh) && !similar(d, f) {
        [
            if similar(d, b) { d } else { e },
            if similar(b, f) { f } else { e },
            if similar(d, hh) { d } else { e },
            if similar(hh, f) { f } else { e },
        ]
    } else {
        [e; 4]
    }
}

/// RotSprite's first step: three Scale2x passes, 8 times bigger. Worth keeping per piece (it doesn't depend on the
/// angle), so a turning piece only pays for [`rotsprite_from_big`] at each new angle.
pub fn upscale8(src: &Sprite) -> Sprite {
    scale2x(&scale2x(&scale2x(src)))
}

/// RotSprite in one call: [`upscale8`] then [`rotsprite_from_big`].
pub fn rotsprite(src: &Sprite, angle: f64) -> Sprite {
    rotsprite_from_big(&upscale8(src), src.w, src.h, angle)
}

/// RotSprite's turn and scale-down, from the 8× picture `big` of a `w` × `h` sprite: each output pixel looks at an
/// 8 × 8 grid of points across it, turns each back into the big picture (nearest neighbour), and takes the most
/// common colour (see-through counts as a colour, so edges stay sharp). A tie goes to the colour under the pixel's
/// middle point, so a thin line isn't broken by a coin toss.
pub fn rotsprite_from_big(big: &Sprite, w: usize, h: usize, angle: f64) -> Sprite {
    let k = ROTSPRITE_SCALE;
    let (tw, th) = turned_size(w, h, angle);
    let mut out = Sprite::new(tw, th);
    let sc = angle.sin_cos();
    let size = (w as f64, h as f64);
    let mut samples: Vec<Rgba> = Vec::with_capacity(k * k);
    for j in 0..th {
        for i in 0..tw {
            samples.clear();
            for sb in 0..k {
                for sa in 0..k {
                    let p = (
                        i as f64 + (sa as f64 + 0.5) / k as f64 - tw as f64 / 2.0,
                        j as f64 + (sb as f64 + 0.5) / k as f64 - th as f64 / 2.0,
                    );
                    let (u, v) = source_point(p, sc, size);
                    let (bx, by) = ((u * k as f64).floor(), (v * k as f64).floor());
                    samples.push(big.get(bx as i64, by as i64));
                }
            }
            out.px[j * tw + i] = most_common(&samples, (k / 2) * k + k / 2);
        }
    }
    out
}

/// The most common colour in `samples`; a tie goes to `samples[middle]`'s colour if it is one of the tied, else to
/// the tied colour seen first.
pub(crate) fn most_common(samples: &[Rgba], middle: usize) -> Rgba {
    let mut counts: Vec<(Rgba, u32)> = Vec::with_capacity(8);
    for s in samples {
        match counts.iter_mut().find(|(c, _)| c == s) {
            Some((_, n)) => *n += 1,
            None => counts.push((*s, 1)),
        }
    }
    let best = counts.iter().map(|(_, n)| *n).max().unwrap_or(0);
    let mid = samples.get(middle).copied().unwrap_or(CLEAR);
    if counts.iter().any(|(c, n)| *c == mid && *n == best) {
        return mid;
    }
    counts
        .iter()
        .find(|(_, n)| *n == best)
        .map_or(CLEAR, |(c, _)| *c)
}

#[cfg(test)]
mod tests;
