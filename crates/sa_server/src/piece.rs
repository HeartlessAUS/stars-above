//! # A falling piece's own pixels (M4 slice 2), without any physics engine in sight
//!
//! **What it's for.** When an island of blocks loses its support it breaks off (`crumble.rs`): its rock pixels are
//! MOVED out of the world into a [`Bitmap`] (one byte a pixel, material and flags kept exactly, so nothing is made
//! or lost), and the piece falls as a Rapier body (`physics.rs`). This file holds the parts that only need plain
//! maths, so they're easy to test:
//! - [`Bitmap`]: the piece's pixels, row by row, 0 = empty.
//! - [`merge_rects`]: turn the piece's block grid into a few rectangles for its collider (decision D-0020: merged
//!   rectangles are about half the cost of one box per block when pieces pile up).
//! - [`Pose`] and [`footprint`]: where the piece is now (its centre in world pixels and how far it has turned), and
//!   which world pixels it covers there. The footprint is what sand, water and players treat as solid.
//!
//! **Coordinates.** World pixels, y DOWN, x wrapping round the planet (as everywhere outside `physics.rs`). A pose's
//! `angle` turns the bitmap clockwise on screen (y down), in radians.

use sa_world::BLOCK_PX;
use std::collections::BTreeMap;

/// A piece's pixels: `w` × `h`, row by row from the top-left, one byte each (exactly as they were in the world).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub w: i64,
    pub h: i64,
    pub cells: Vec<u8>,
}

impl Bitmap {
    /// An empty bitmap of this size.
    pub fn new(w: i64, h: i64) -> Bitmap {
        Bitmap {
            w,
            h,
            cells: vec![0; (w * h).max(0) as usize],
        }
    }

    /// The byte at (x, y) inside the bitmap; 0 outside it.
    pub fn get(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return 0;
        }
        self.cells[(y * self.w + x) as usize]
    }

    /// Set the byte at (x, y) (ignored outside the bitmap).
    pub fn set(&mut self, x: i64, y: i64, cell: u8) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.cells[(y * self.w + x) as usize] = cell;
        }
    }

    /// How many pixels aren't empty.
    pub fn count(&self) -> usize {
        self.cells.iter().filter(|&&c| c != 0).count()
    }

    /// Every block cell (8 × 8 pixels, measured from the bitmap's top-left) holding any pixel: its pixel count and the
    /// box round its pixels (x0, y0, x1, y1, ends excluded, 0..8 inside the cell).
    fn cells_with_pixels(&self) -> BTreeMap<(i64, i64), (u32, [i64; 4])> {
        let mut out: BTreeMap<(i64, i64), (u32, [i64; 4])> = BTreeMap::new();
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y) == 0 {
                    continue;
                }
                let (cx, cy, lx, ly) = (x / BLOCK_PX, y / BLOCK_PX, x % BLOCK_PX, y % BLOCK_PX);
                let e = out.entry((cx, cy)).or_insert((0, [lx, ly, lx + 1, ly + 1]));
                e.0 += 1;
                e.1 = [
                    e.1[0].min(lx),
                    e.1[1].min(ly),
                    e.1[2].max(lx + 1),
                    e.1[3].max(ly + 1),
                ];
            }
        }
        out
    }

    /// The collider: rectangles in bitmap PIXELS, each with the sides that get the 1 cm inset (review V-0010, H3).
    /// - Cells with at least `hold_px` pixels are whole blocks, merged into a few rectangles ([`merge_rects`]).
    /// - Every other cell with pixels gets a box round just its pixels.
    ///
    /// WHY every cell: a piece's pixels and its collider must match, or what the eye sees isn't what collides. Leaving
    /// out the weak cells (the old rule) gave a hanging stalactite no collider: it sank into players' heads and into
    /// floor rock. And a box round the pixels (not a whole block) keeps a 1-pixel crumb from colliding like a block.
    pub fn collider_rects(&self, hold_px: u32) -> Vec<ColliderRect> {
        let cells = self.cells_with_pixels();
        let strong = |c: &(i64, i64)| cells.get(c).is_some_and(|e| e.0 >= hold_px.max(1));
        // Does the cell at `c` reach right up to its own `side` border (so it touches whatever is beyond)?
        let reaches = |c: (i64, i64), side: usize| match cells.get(&c) {
            None => false,
            Some(_) if strong(&c) => true,
            Some((_, b)) => match side {
                0 => b[0] == 0,
                1 => b[2] == BLOCK_PX,
                2 => b[1] == 0,
                _ => b[3] == BLOCK_PX,
            },
        };
        let strong_cells: Vec<(i64, i64)> = cells.keys().copied().filter(|c| strong(c)).collect();
        let mut out: Vec<ColliderRect> = merge_rects(&strong_cells)
            .into_iter()
            .map(|r| ColliderRect {
                x: r[0] * BLOCK_PX,
                y: r[1] * BLOCK_PX,
                w: r[2] * BLOCK_PX,
                h: r[3] * BLOCK_PX,
                inset: outline_sides_by(r, |c, side| reaches(c, facing(side))),
            })
            .collect();
        for (&(cx, cy), &(_, b)) in cells.iter().filter(|(c, _)| !strong(c)) {
            // A side is inset unless it lies on the cell's border AND the cell beyond reaches back to it.
            let beyond = [(cx - 1, cy), (cx + 1, cy), (cx, cy - 1), (cx, cy + 1)];
            let inset = [0, 1, 2, 3]
                .map(|side| !(reaches((cx, cy), side) && reaches(beyond[side], facing(side))));
            out.push(ColliderRect {
                x: cx * BLOCK_PX + b[0],
                y: cy * BLOCK_PX + b[1],
                w: b[2] - b[0],
                h: b[3] - b[1],
                inset,
            });
        }
        out
    }

    /// Run-length size in bytes (a run = one byte for the length, one for the value): roughly what sending this
    /// bitmap once costs (slice 5 measures the real numbers).
    pub fn run_length_bytes(&self) -> usize {
        let mut runs = 0;
        let mut last: Option<(u8, usize)> = None;
        for &c in &self.cells {
            match last {
                Some((v, n)) if v == c && n < 255 => last = Some((v, n + 1)),
                _ => {
                    runs += 1;
                    last = Some((c, 1));
                }
            }
        }
        runs * 2
    }
}

/// Greedy-merge grid cells into a few rectangles `[x, y, w, h]` (in cells). Copied in spirit from the collider bench
/// (`bench/physbench/examples/collider_bench.rs`, `merge_rects`).
///
/// How: scan rows top-down, left to right. From each cell not yet covered, grow right as far as the row allows, then
/// grow that run downward while the whole run below is filled and not yet covered. Not the fewest rectangles
/// possible (that's a harder problem), but close for blocky shapes, and every cell is visited only a few times.
pub fn merge_rects(cells: &[(i64, i64)]) -> Vec<[i64; 4]> {
    if cells.is_empty() {
        return Vec::new();
    }
    let minx = cells.iter().map(|c| c.0).min().unwrap_or(0);
    let miny = cells.iter().map(|c| c.1).min().unwrap_or(0);
    let maxx = cells.iter().map(|c| c.0).max().unwrap_or(0);
    let maxy = cells.iter().map(|c| c.1).max().unwrap_or(0);
    let (w, h) = ((maxx - minx + 1) as usize, (maxy - miny + 1) as usize);
    let mut filled = vec![false; w * h];
    for c in cells {
        filled[(c.1 - miny) as usize * w + (c.0 - minx) as usize] = true;
    }
    let mut used = vec![false; w * h];
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !filled[i] || used[i] {
                continue;
            }
            let mut rw = 1;
            while x + rw < w && filled[i + rw] && !used[i + rw] {
                rw += 1;
            }
            let mut rh = 1;
            'grow: while y + rh < h {
                for xx in x..x + rw {
                    let k = (y + rh) * w + xx;
                    if !filled[k] || used[k] {
                        break 'grow;
                    }
                }
                rh += 1;
            }
            for yy in y..y + rh {
                for xx in x..x + rw {
                    used[yy * w + xx] = true;
                }
            }
            out.push([minx + x as i64, miny + y as i64, rw as i64, rh as i64]);
        }
    }
    out
}

/// Which sides of rectangle `r` (cells `[x, y, w, h]`) lie on the piece's OUTLINE, i.e. have no cell of the piece
/// just beyond any part of them: (left, right, top, bottom). Those sides get the 1 cm inset (D-0020). WHY not every
/// side: insetting sides shared by two rectangles of the same piece would open thin slots inside it that other
/// pieces' corners can catch in (the collider bench saw 28 cm overlaps that way). (The collider itself uses
/// [`outline_sides_by`] through [`Bitmap::collider_rects`]; this simple form is kept for the tests.)
#[cfg(test)]
pub fn outline_sides(r: [i64; 4], cells: &[(i64, i64)]) -> [bool; 4] {
    outline_sides_by(r, |c, _| cells.contains(&c))
}

/// [`outline_sides`] with a test for "is there collider just beyond": `beyond(cell, side)` is asked about each cell just
/// past `side` of the rectangle (0 left, 1 right, 2 top, 3 bottom). A side is outline if no cell beyond it answers yes.
fn outline_sides_by(r: [i64; 4], beyond: impl Fn((i64, i64), usize) -> bool) -> [bool; 4] {
    let [x, y, w, h] = r;
    [
        (y..y + h).all(|j| !beyond((x - 1, j), 0)),
        (y..y + h).all(|j| !beyond((x + w, j), 1)),
        (x..x + w).all(|i| !beyond((i, y - 1), 2)),
        (x..x + w).all(|i| !beyond((i, y + h), 3)),
    ]
}

/// The side that faces `side` from the other cell (left ↔ right, top ↔ bottom).
fn facing(side: usize) -> usize {
    side ^ 1
}

/// One rectangle of a piece's collider ([`Bitmap::collider_rects`]): x, y, w, h in bitmap pixels, and which sides
/// (left, right, top, bottom) are pulled in by the 1 cm inset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColliderRect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    pub inset: [bool; 4],
}

/// Where a piece is: the centre of its bitmap in world pixels (x wrapped into the planet strip) and how far it has
/// turned (radians, clockwise on screen).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
}

/// Every world pixel the `bitmap` covers at `pose`: a pixel counts if its centre, turned back into the bitmap,
/// lands on a non-empty bitmap pixel (nearest pixel, no blending). Positions are not wrapped (x may be outside the
/// strip; anything that stores them wraps).
///
/// WHY work backwards from world pixels: turning each bitmap pixel forward and rounding leaves holes and doubles
/// (two bitmap pixels landing on one world pixel). Asking "what is under this world pixel?" gives every covered
/// pixel exactly once, so sand can't leak in through a hole.
pub fn footprint(bitmap: &Bitmap, pose: Pose) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    scan(bitmap, pose, |wx, wy, lx, ly| {
        if bitmap.get(lx, ly) != 0 {
            out.push((wx, wy));
        }
    });
    out
}

/// Call `f(wx, wy, lx, ly)` for every world pixel (wx, wy) whose centre, turned back by `pose`, lands inside the
/// bitmap's rectangle, with the bitmap pixel (lx, ly) it lands on. (A few pixels just outside may be offered too,
/// with lx or ly outside the bitmap; `Bitmap::get` reads those as empty.)
///
/// WHY row by row (review V-0010, M2): looking at every pixel of the circle round the piece cost a long thin piece
/// its length squared (1,024 × 8 px at 30°: 525,960 pixels looked at). Each world row only needs the stretch where
/// the turned rectangle crosses it, worked out with a little algebra ([`crossing`]), plus a pixel each side for
/// rounding: about w × h pixels in all.
fn scan(bitmap: &Bitmap, pose: Pose, mut f: impl FnMut(i64, i64, i64, i64)) {
    let (s, c) = pose.angle.sin_cos();
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    // The turned bitmap fits in a circle this big round the centre (the old scan's square; still the outer limit).
    let r = (hw * hw + hh * hh).sqrt() + 1.0;
    let (x0, x1) = ((pose.x - r).floor() as i64, (pose.x + r).ceil() as i64);
    // Its rows: the turned rectangle's half height, plus one for rounding.
    let ey = hw * s.abs() + hh * c.abs() + 1.0;
    let (y0, y1) = ((pose.y - ey).floor() as i64, (pose.y + ey).ceil() as i64);
    for wy in y0..y1 {
        let dy = wy as f64 + 0.5 - pose.y;
        // Where along the row (t = distance from the centre) the pixel lands inside the bitmap, both ways.
        let (Some(a), Some(b)) = (
            crossing(c, dy * s + hw, bitmap.w as f64),
            crossing(-s, dy * c + hh, bitmap.h as f64),
        ) else {
            continue;
        };
        let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
        if lo > hi {
            continue;
        }
        let first = ((lo + pose.x - 0.5).floor() as i64 - 1).max(x0);
        let last = ((hi + pose.x - 0.5).ceil() as i64 + 1).min(x1 - 1);
        for wx in first..=last {
            let dx = wx as f64 + 0.5 - pose.x;
            // Turn back by the pose's angle (the inverse of a clockwise turn on screen).
            let lx = dx * c + dy * s + hw;
            let ly = -dx * s + dy * c + hh;
            if lx < 0.0 || ly < 0.0 {
                continue;
            }
            f(wx, wy, lx.floor() as i64, ly.floor() as i64);
        }
    }
}

/// For what t is `a × t + b` inside 0..`len`? The range (lowest, highest) of t, or None if no t is. With `a` (almost)
/// 0, the answer doesn't depend on t: every t, or none.
fn crossing(a: f64, b: f64, len: f64) -> Option<(f64, f64)> {
    if a.abs() < 1e-12 {
        return (0.0..len).contains(&b).then_some((f64::MIN, f64::MAX));
    }
    let (t0, t1) = (-b / a, (len - b) / a);
    Some((t0.min(t1), t0.max(t1)))
}

/// The bitmap pixel (x, y) under world pixel (wx, wy) when the piece is at `pose`, by the same rule as [`footprint`]
/// (the world pixel's centre turned back into the bitmap); None if that lands outside the bitmap. `wx` unwrapped,
/// as in a footprint.
pub fn pixel_under(bitmap: &Bitmap, pose: Pose, wx: i64, wy: i64) -> Option<(i64, i64)> {
    let (s, c) = pose.angle.sin_cos();
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    let (dx, dy) = (wx as f64 + 0.5 - pose.x, wy as f64 + 0.5 - pose.y);
    let (lx, ly) = (dx * c + dy * s + hw, -dx * s + dy * c + hh);
    let (bx, by) = (lx.floor() as i64, ly.floor() as i64);
    (lx >= 0.0 && ly >= 0.0 && bx < bitmap.w && by < bitmap.h).then_some((bx, by))
}

/// The rectangle (x0, y0, x1, y1), ends excluded, round a list of pixels; None for an empty list.
pub fn bounds(pixels: &[(i64, i64)]) -> Option<(i64, i64, i64, i64)> {
    let x0 = pixels.iter().map(|p| p.0).min()?;
    let y0 = pixels.iter().map(|p| p.1).min()?;
    let x1 = pixels.iter().map(|p| p.0).max()? + 1;
    let y1 = pixels.iter().map(|p| p.1).max()? + 1;
    Some((x0, y0, x1, y1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An L of cells: a 3-tall column with a 2-wide foot.
    fn ell() -> Vec<(i64, i64)> {
        vec![(0, 0), (0, 1), (0, 2), (1, 2)]
    }

    #[test]
    fn merged_rectangles_cover_every_cell_exactly_once() {
        let cells = ell();
        let rects = merge_rects(&cells);
        assert_eq!(rects, vec![[0, 0, 1, 3], [1, 2, 1, 1]]);
        let mut covered: Vec<(i64, i64)> = rects
            .iter()
            .flat_map(|r| {
                (r[1]..r[1] + r[3]).flat_map(move |y| (r[0]..r[0] + r[2]).map(move |x| (x, y)))
            })
            .collect();
        covered.sort();
        let mut want = cells.clone();
        want.sort();
        assert_eq!(covered, want);
        // A solid 4 × 3 block is one rectangle; a ragged shape stays exact.
        let full: Vec<(i64, i64)> = (0..3).flat_map(|y| (0..4).map(move |x| (x, y))).collect();
        assert_eq!(merge_rects(&full), vec![[0, 0, 4, 3]]);
        assert!(merge_rects(&[]).is_empty());
    }

    #[test]
    fn only_outline_sides_are_inset() {
        let cells = ell();
        // The column: its right side touches the foot on the bottom row, so it isn't outline; the rest are.
        assert_eq!(
            outline_sides([0, 0, 1, 3], &cells),
            [true, false, true, true]
        );
        // The foot: its left side touches the column.
        assert_eq!(
            outline_sides([1, 2, 1, 1], &cells),
            [false, true, true, true]
        );
    }

    /// A 16 × 8 bitmap: stone on the left half, dirt on the right.
    fn two_tone() -> Bitmap {
        let mut b = Bitmap::new(16, 8);
        for y in 0..8 {
            for x in 0..16 {
                b.set(x, y, if x < 8 { 3 } else { 2 });
            }
        }
        b
    }

    #[test]
    fn an_unturned_footprint_is_exactly_the_bitmap() {
        let b = two_tone();
        let f = footprint(
            &b,
            Pose {
                x: 108.0,
                y: 54.0,
                angle: 0.0,
            },
        );
        assert_eq!(f.len(), 128);
        assert_eq!(bounds(&f), Some((100, 50, 116, 58)));
    }

    #[test]
    fn a_turned_footprint_has_no_holes_and_about_the_same_area() {
        let b = two_tone();
        for deg in [10.0f64, 30.0, 45.0, 90.0, 137.0] {
            let pose = Pose {
                x: 200.3,
                y: 100.7,
                angle: deg.to_radians(),
            };
            let f = footprint(&b, pose);
            let n = f.len() as f64;
            assert!((n - 128.0).abs() <= 16.0, "{deg}°: {n} pixels");
            // No holes: every pixel inside the footprint's rows between its first and last pixel is covered
            // (the shape is convex).
            let (_, y0, _, y1) = bounds(&f).unwrap();
            for y in y0..y1 {
                let row: Vec<i64> = f.iter().filter(|p| p.1 == y).map(|p| p.0).collect();
                let (lo, hi) = (*row.iter().min().unwrap(), *row.iter().max().unwrap());
                assert_eq!(row.len() as i64, hi - lo + 1, "{deg}°: hole in row {y}");
            }
        }
        // A quarter turn clockwise on screen: the 16-wide, 8-tall bitmap becomes 8 wide and 16 tall.
        let f = footprint(
            &b,
            Pose {
                x: 100.0,
                y: 100.0,
                angle: std::f64::consts::FRAC_PI_2,
            },
        );
        assert_eq!(bounds(&f), Some((96, 92, 104, 108)));
    }

    /// The old footprint: every world pixel in the circle round the piece (kept here to check the new scan against).
    fn footprint_by_circle(bitmap: &Bitmap, pose: Pose) -> Vec<(i64, i64)> {
        let (s, c) = pose.angle.sin_cos();
        let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
        let r = (hw * hw + hh * hh).sqrt() + 1.0;
        let mut out = Vec::new();
        for wy in (pose.y - r).floor() as i64..(pose.y + r).ceil() as i64 {
            for wx in (pose.x - r).floor() as i64..(pose.x + r).ceil() as i64 {
                let (dx, dy) = (wx as f64 + 0.5 - pose.x, wy as f64 + 0.5 - pose.y);
                let (lx, ly) = (dx * c + dy * s + hw, -dx * s + dy * c + hh);
                if lx >= 0.0 && ly >= 0.0 && bitmap.get(lx.floor() as i64, ly.floor() as i64) != 0 {
                    out.push((wx, wy));
                }
            }
        }
        out
    }

    /// V-0010 M2: the footprint looked at every pixel in the circle round the piece, so a long thin piece cost its
    /// length squared (a 128-block bridge 1.9 ms a tick, 256 blocks 6.9 ms). Now each world row looks only where
    /// the turned rectangle crosses it: about w × h pixels. Same footprint, pixel for pixel.
    #[test]
    fn the_footprint_looks_at_about_its_own_area_and_finds_the_same_pixels() {
        let mut long = Bitmap::new(1024, 8);
        for y in 0..8 {
            for x in 0..1024 {
                long.set(x, y, 3);
            }
        }
        let pose = Pose {
            x: 3000.4,
            y: 700.6,
            angle: 30f64.to_radians(),
        };
        let mut looked = 0;
        scan(&long, pose, |_, _, _, _| looked += 1);
        assert!(
            looked < 3 * 1024 * 8,
            "looked at {looked} pixels for a {} pixel piece",
            1024 * 8
        );
        for b in [long, two_tone()] {
            for deg in [0.0f64, 10.0, 30.0, 45.0, 89.9, 90.0, 137.0, 180.0, 271.0] {
                let pose = Pose {
                    x: 200.3,
                    y: 100.7,
                    angle: deg.to_radians(),
                };
                assert_eq!(footprint(&b, pose), footprint_by_circle(&b, pose), "{deg}°");
            }
        }
    }

    #[test]
    fn collider_rects_and_bytes() {
        let mut b = Bitmap::new(16, 8);
        for y in 0..8 {
            for x in 0..8 {
                b.set(x, y, 3); // a full block on the left
            }
        }
        b.set(10, 3, 3); // one stray pixel in the right block
        let none = [false; 4];
        assert_eq!(
            b.collider_rects(32),
            vec![
                ColliderRect {
                    x: 0,
                    y: 0,
                    w: 8,
                    h: 8,
                    inset: [true; 4] // the stray pixel doesn't reach the shared border: every side is outline
                },
                ColliderRect {
                    x: 10,
                    y: 3,
                    w: 1,
                    h: 1,
                    inset: [true; 4]
                },
            ],
            "the full block, and a 1 px box round the stray pixel (V-0010 H3)"
        );
        // A weak cell that reaches the strong block's side: neither side of their shared border is inset.
        for y in 0..8 {
            b.set(8, y, 3);
        }
        let rects = b.collider_rects(32);
        assert_eq!(rects[0].inset, [true, false, true, true]);
        assert_eq!(
            (rects[1].x, rects[1].y, rects[1].w, rects[1].h),
            (8, 0, 3, 8)
        );
        assert_eq!(rects[1].inset, [false, true, true, true]);
        // Nothing strong (a tiny piece): boxes round its pixels only, never whole blocks (V-0010 M8).
        assert!(
            b.collider_rects(65)
                .iter()
                .all(|r| r.w <= 8 && r.inset != none)
        );
        assert_eq!(b.count(), 73);
        assert!(b.run_length_bytes() < 128 / 2, "{}", b.run_length_bytes());
    }
}
