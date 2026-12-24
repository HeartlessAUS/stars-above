//! # A shoot as pixels
//!
//! **What it's for.** The points of a shoot move smoothly; what is drawn is whole world pixels, like everything else in
//! the world. Two steps, both without the engine:
//!
//! ```text
//!   points ──shown──► the pixel each point is drawn in. A point must be well inside the next pixel before it changes
//!                     (a small dead zone), or grass that hardly moves would flicker between two pixels
//!   pixels ──runs───► straight lines between them, joined into runs of one colour (a few rectangles a shoot)
//! ```
//!
//! Colours: the ground pixel under the shoot, darker at the foot and lighter towards the tip, so a patch of long
//! grass has depth. Blown over, the upper part turns paler, as real grass shows its underside: that is what makes a
//! gust readable as a wave from far away.

/// How far (px) from the middle of its pixel a point may be before it is drawn in another one (0.5 = no dead zone).
const DEAD_ZONE: f32 = 0.72;

/// A rectangle of one colour, in pixels from its grass patch's top-left corner (y down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub x: i16,
    pub y: i16,
    pub w: u8,
    pub h: u8,
    pub rgb: [u8; 3],
}

/// The pixel (columns right of the foot, rows above it) a point at `p` is drawn in, given the one it was in.
pub fn shown(p: [f32; 2], was: [i16; 2]) -> [i16; 2] {
    let keep = |v: f32, was: i16| {
        if (v - was as f32).abs() <= DEAD_ZONE {
            was
        } else {
            v.round() as i16
        }
    };
    [keep(p[0], was[0]), keep(p[1] - 0.5, was[1]).max(0)]
}

/// How a shoot is painted.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    /// The pixel above the ground pixel it stands on (this patch's pixels, y down).
    pub foot: (i16, i16),
    pub wide: u8,
    pub len: f32,
    pub rgb: [u8; 3],
    /// How much paler the top is now (colour steps).
    pub shine: f32,
    pub flower: Option<[u8; 3]>,
}

impl Paint {
    /// The colour of band `b` of `bands` (0 = the foot).
    fn band(&self, b: usize, bands: usize) -> [u8; 3] {
        let up = if bands < 2 {
            0.5
        } else {
            b as f32 / (bands - 1) as f32
        };
        let step = -24.0 + 34.0 * up + self.shine * up;
        // Pale, not just bright: a little less blue, so it stays grass.
        let steps = [step, step, step * 0.8];
        std::array::from_fn(|c| (self.rgb[c] as f32 + steps[c]).clamp(0.0, 255.0) as u8)
    }

    /// Add the shoot's runs to `out`: from its foot through the pixels in `points`.
    pub fn runs(&self, points: &[[i16; 2]], out: &mut Vec<Run>) {
        let steps_to = |a: [i16; 2], b: [i16; 2]| (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
        let mut total = 1;
        let mut from = [0i16, 0];
        for &p in points {
            total += steps_to(from, p);
            from = p;
        }
        let bands = (self.len as usize).div_ceil(2).clamp(1, 3);
        // The band now, the dot the next one starts at, and the dot from which a wide shoot is one pixel wide: the
        // upper third, so it still has a point.
        let starts = |b: usize| (b as i16 * total + bands as i16 - 1) / bands as i16;
        let (mut band, mut next) = (0, starts(1));
        let thin = (2 * total + 2) / 3;
        let mut rgb = self.band(0, bands);
        let mut pen = Pen {
            out,
            foot: self.foot,
            last: None,
        };
        pen.dot([0, 0], if thin > 0 { self.wide } else { 1 }, rgb);
        let (mut k, mut from) = (0i16, [0i16, 0]);
        for &p in points {
            let n = steps_to(from, p);
            // Straight lines in whole numbers: 16 more bits hold the fraction.
            let slope = [0, 1].map(|c| ((p[c] - from[c]) as i32 * 65_536) / (n as i32).max(1));
            let mut at = [0, 1].map(|c| from[c] as i32 * 65_536 + 32_768);
            for i in 1..=n {
                k += 1;
                if k >= next && band + 1 < bands {
                    band += 1;
                    next = starts(band + 1);
                    rgb = self.band(band, bands);
                }
                at = [at[0] + slope[0], at[1] + slope[1]];
                let dot = if i == n {
                    p
                } else {
                    [(at[0] >> 16) as i16, (at[1] >> 16) as i16]
                };
                let rgb = match self.flower {
                    Some(f) if k == total - 1 => f,
                    _ => rgb,
                };
                pen.dot(dot, if k < thin { self.wide } else { 1 }, rgb);
            }
            from = p;
        }
    }
}

/// Joins dots into runs as they come.
struct Pen<'a> {
    out: &'a mut Vec<Run>,
    foot: (i16, i16),
    /// The run being drawn is `out`'s last, and the dot that ended it: `None` before the first dot.
    last: Option<[i16; 2]>,
}

impl Pen<'_> {
    fn dot(&mut self, at: [i16; 2], w: u8, rgb: [u8; 3]) {
        let was = self.last.replace(at);
        if let (Some(was), Some(run)) = (was, self.out.last_mut())
            && run.rgb == rgb
        {
            let (dx, dy) = (at[0] - was[0], at[1] - was[1]);
            if dx == 0 && dy == 1 && run.w == w {
                run.y -= 1; // straight up: one taller
                run.h += 1;
                return;
            }
            if dy == 0 && dx.abs() == 1 && run.h == 1 {
                run.x += dx.min(0); // along the row: one longer
                run.w += 1;
                return;
            }
        }
        self.out.push(Run {
            x: self.foot.0 + at[0],
            y: self.foot.1 - at[1],
            w,
            h: 1,
            rgb,
        });
    }
}
