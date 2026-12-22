//! **The gap look, cached** (Spike 1 M3 run 5b, the sea tick's speed).
//!
//! A surface water pixel with nothing beside it to flow to looks along the row just BELOW it, through the water it
//! rests on, for a gap (`liquid.rs` `gap_below`): up to `water_search_px` (128) pixels each way. On a calm sea every
//! surface pixel does that every step and finds nothing, about 200,000 pixel reads a tick on the E-0014 replay: the
//! biggest single cost in the sea's tick.
//!
//! The answer only depends on where the first NON-water pixel along that row is (then: is it free air? yes = the
//! gap, no = the body ends). So for the row being looked at, this keeps one bit per pixel, "is it water?", over the
//! window the current chunk's pixels can reach, and finds the first 0 bit with a few word operations instead of a
//! pixel walk:
//!
//! ```text
//!   row y + 1:   ~~~~~~~~~~~~~~~~~~~~#~~~~~ ~~~      (~ water, # rock, space = air)
//!   bits:        11111111111111111111011111011     first 0 to the right of x → look there with the real rules
//! ```
//!
//! It stays exact because every write during the step goes through `Pass::swap`, which updates the bits
//! ([`Pass::gap_note_write`]); pieces and players don't move during a step, and the free-air check at the found pixel
//! is the real one. The window is rebuilt when the row, the chunk or the look's range changes. Proof: the test
//! `still_rows_change_nothing` (`still_rows.rs`) steps a busy pool with every shortcut on and off and compares every
//! byte after every step; the harness scripts and the E-0014 sea replay print the same fingerprints.

use super::Pass;
use sa_world::{Behaviour, CHUNK_PX};

/// The longest window kept (pixels). A bigger `water_search_px` (an F5 experiment) skips the cache: the plain walk
/// runs instead, so nothing changes but the speed.
const MAX_WINDOW_PX: i64 = 4096;

/// One row's "is it water?" bits over a window of pixels (x as the step sees it, not wrapped).
pub(super) struct RowBits {
    /// The row (world y).
    y: i64,
    /// The first pixel of the window, and its length.
    lo: i64,
    len: i64,
    /// The chunk's left edge and the look's range it was built for (a different one needs another window).
    x0: i64,
    range: i64,
    /// Bit i of word i / 64 = pixel `lo + i` is water.
    water: Vec<u64>,
}

impl RowBits {
    /// Is window pixel i water?
    fn get(&self, i: i64) -> bool {
        self.water[(i / 64) as usize] & (1 << (i % 64)) != 0
    }

    /// Set window pixel i's bit.
    fn set(&mut self, i: i64, water: bool) {
        let (w, b) = ((i / 64) as usize, i % 64);
        if water {
            self.water[w] |= 1 << b;
        } else {
            self.water[w] &= !(1 << b);
        }
    }

    /// The first window pixel at or after `from` and at or before `to` that isn't water, walking forward
    /// (`step` = 1) or backward (`step` = −1). Word at a time where the bits allow, else bit by bit.
    fn first_dry(&self, from: i64, to: i64, step: i64) -> Option<i64> {
        let mut i = from;
        while (step > 0 && i <= to) || (step < 0 && i >= to) {
            let word = !self.water[(i / 64) as usize];
            let bit = i % 64;
            if step > 0 {
                let rest = word >> bit; // bits i, i + 1, … of this word
                if rest != 0 {
                    let p = i + rest.trailing_zeros() as i64;
                    return (p <= to).then_some(p);
                }
                i = (i / 64 + 1) * 64;
            } else {
                let rest = word << (63 - bit); // bits i, i − 1, … at the top
                if rest != 0 {
                    let p = i - rest.leading_zeros() as i64;
                    return (p >= to).then_some(p);
                }
                i = (i / 64) * 64 - 1;
            }
        }
        None
    }
}

impl Pass<'_> {
    /// The gap look (`gap_below`'s answer) through the cached bits: the first non-water pixel along row `y` from
    /// `x` in direction `dx` within `range`, if it is free air. `None` from the outer Option = the cache can't
    /// answer (a window too big); then the caller walks as before.
    pub(super) fn gap_cached(&self, x: i64, y: i64, dx: i64, range: i64) -> Option<Option<i64>> {
        let x0 = self.sim.coords(self.current).0 * CHUNK_PX;
        let len = CHUNK_PX + 2 * range + 2;
        if !self.sim.shortcuts || len > MAX_WINDOW_PX || range < 1 {
            return None;
        }
        let mut cache = self.gap_rows.borrow_mut();
        let fresh = cache
            .as_ref()
            .is_some_and(|c| c.y == y && c.x0 == x0 && c.range == range);
        if !fresh {
            *cache = Some(self.build_row_bits(y, x0, range, len));
        }
        let c = cache.as_ref()?;
        let (from, to) = (x + dx - c.lo, x + dx * range - c.lo);
        if from < 0 || to < 0 || from >= c.len || to >= c.len {
            return None; // outside the window (a pixel not in this chunk): walk instead
        }
        let found = c.first_dry(from, to, dx).map(|i| c.lo + i);
        Some(found.filter(|&nx| self.free_for_liquid(nx, y)))
    }

    /// Read row `y`'s water bits over the window round the chunk at `x0` that a look of `range` can reach.
    fn build_row_bits(&self, y: i64, x0: i64, range: i64, len: i64) -> RowBits {
        let lo = x0 - range - 1;
        let mut c = RowBits {
            y,
            lo,
            len,
            x0,
            range,
            water: vec![0; (len as usize).div_ceil(64)],
        };
        for i in 0..len {
            let cell = self.world.get_cell(lo + i, y);
            c.set(i, self.table.kind(cell) == Behaviour::Liquid);
        }
        c
    }

    /// `swap` wrote `cell` at (x, y): keep the cached bits true. (x may stand for several window pixels on a world
    /// narrower than the window: every one of them is updated.)
    pub(super) fn gap_note_write(&self, x: i64, y: i64, cell: u8) {
        let mut cache = self.gap_rows.borrow_mut();
        let Some(c) = cache.as_mut().filter(|c| c.y == y) else {
            return;
        };
        let water = self.table.kind(cell) == Behaviour::Liquid;
        let mut p = c.lo + (x - c.lo).rem_euclid(self.width);
        while p < c.lo + c.len {
            let i = p - c.lo;
            if c.get(i) != water {
                c.set(i, water);
            }
            p += self.width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RowBits;

    /// A window of 200 pixels with dry spots at 5, 70, 130 and 199.
    fn bits() -> RowBits {
        let mut c = RowBits {
            y: 0,
            lo: 0,
            len: 200,
            x0: 0,
            range: 0,
            water: vec![0; 4],
        };
        for i in 0..200 {
            c.set(i, ![5, 70, 130, 199].contains(&i));
        }
        c
    }

    /// The word-at-a-time search finds exactly what a pixel walk finds, both ways, from every start.
    #[test]
    fn first_dry_matches_a_walk() {
        let c = bits();
        for from in 0..200 {
            for to in [0, 3, 63, 64, 65, 127, 128, 150, 199] {
                let step = if to >= from { 1 } else { -1 };
                let walk = std::iter::successors(Some(from), |&i| Some(i + step))
                    .take_while(|&i| if step > 0 { i <= to } else { i >= to })
                    .find(|&i| !c.get(i));
                assert_eq!(c.first_dry(from, to, step), walk, "from {from} to {to}");
            }
        }
    }
}
