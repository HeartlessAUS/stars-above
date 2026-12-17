//! # The current map: wakes, flow and surges (Spike 1 M2, slice E; research R-0007 Option B2; plan G-0023)
//!
//! **What it's for.** Water that remembers which way it was going, coarsely: a swimmer leaves a wake that helps
//! someone following them, water pouring sideways keeps going that way, a current that hits a wall turns upward and
//! surges, and a strong surface current makes ripples. All of it on the server only, and it all dies away, so still
//! water costs nothing.
//!
//! ```text
//!   per chunk holding water: 8 × 8 blocks of 8 × 8 px, each a (vx, vy) in units of 4 px/s (small whole numbers)
//!   written by:  a swimmer moving through water ──► the blocks a block-width BEHIND them are raised toward their
//!                sideways velocity × share (sideways only: see `sa_server` `water_waves.rs`)
//!                a water pixel flowing sideways (not near a player) ──► its block raised toward ±15 units (60 px/s,
//!                how fast pixel water flows)
//!   each tick:   a block pushing into solid rock turns half of that upward (raised, not added up);
//!                every number shrinks by `damping` / 256 (at least 1 a tick), so a wake empties within ~1.5 s;
//!                a chunk whose blocks are all 0 is freed
//!   read by:     water (flows the current's way first when it's stronger than plain flow), surface water (rises
//!                1 px in a strong upward current), swimmers (drift with it, `water.currents_push`), waves (strong
//!                surface currents kick ripples)
//! ```
//!
//! WHY behind the swimmer and not under them: a swimmer must never push themselves along (script `no-self-push`),
//! but someone following in their wake is helped. WHY not beside a player for flow: the water a swimmer pushes aside
//! flows round them every tick and would otherwise build a current at their own spot.
//!
//! **Sleep (a change from the plan, which kept every chunk with a current awake):** only blocks strong enough to
//! surge are woken (`surging_blocks`). Steering only matters to water that is moving anyway (awake), so keeping
//! whole chunks awake for it cost big-pool-swim's bottom walk 5,124 chunk steps where 100 is its gate. The map
//! itself still decays every tick, awake or not, so it empties on time.
//!
//! **Whole numbers only** (units of 4 px/s, an at-least-1 decay), stored in a plain vector by chunk and walked in
//! chunk order, so runs repeat exactly. A chunk costs 256 bytes while it has any current.

use sa_world::{CHUNK_PX, World, WorldSize};
use std::collections::BTreeSet;

/// A block's side, px (8 × 8 blocks to a chunk).
pub const BLOCK_PX: i64 = 8;
/// Blocks along a chunk's side.
const BLOCKS: i64 = CHUNK_PX / BLOCK_PX;
/// One unit of current, px/s.
pub const UNIT_PX_S: i64 = 4;
/// The strongest a block's current gets, units (1,020 px/s).
const MAX_UNITS: i64 = 255;

/// One block's current, in units of 4 px/s (+x right, +y DOWN, like the world).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    pub vx: i16,
    pub vy: i16,
}

impl Flow {
    fn is_zero(&self) -> bool {
        self.vx == 0 && self.vy == 0
    }
}

/// One chunk's 64 blocks, row by row.
type ChunkFlows = [Flow; (BLOCKS * BLOCKS) as usize];

/// Every chunk's blocks (see the file header).
#[derive(Clone, Debug)]
pub struct Currents {
    chunks_x: i64,
    chunks_y: i64,
    /// By chunk list index (cy × chunks_x + cx); None = no current anywhere in that chunk.
    maps: Vec<Option<Box<ChunkFlows>>>,
    /// The chunks that have a map, in order (what `step` walks).
    live: BTreeSet<usize>,
    /// The strongest current seen since the last [`Currents::take_peak`], units.
    pub peak_units: i64,
}

/// Shrink `c` toward 0 by `damping` / 256 of itself, and by at least 1.
fn decay(c: i16, damping: i64) -> i16 {
    if c == 0 {
        return 0;
    }
    let d = (c as i64 * damping / 256)
        .abs()
        .max(1)
        .min((c as i64).abs());
    (c as i64 - d * (c as i64).signum()) as i16
}

impl Currents {
    /// No current anywhere, for a world this size.
    pub fn new(size: WorldSize) -> Currents {
        let n = (size.chunks_x * size.chunks_y) as usize;
        Currents {
            chunks_x: size.chunks_x as i64,
            chunks_y: size.chunks_y as i64,
            maps: vec![None; n],
            live: BTreeSet::new(),
            peak_units: 0,
        }
    }

    /// No current anywhere?
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// Forget every current (the map switched off, or the model switched to Spike 0). Pixels aren't touched.
    pub fn clear(&mut self) {
        for ci in std::mem::take(&mut self.live) {
            self.maps[ci] = None;
        }
    }

    /// (chunk index, block index) of world pixel (x, y), or None above/below the world.
    fn index(&self, x: i64, y: i64) -> Option<(usize, usize)> {
        let cy = y.div_euclid(CHUNK_PX);
        if !(0..self.chunks_y).contains(&cy) {
            return None;
        }
        let cx = x.div_euclid(CHUNK_PX).rem_euclid(self.chunks_x);
        let (lx, ly) = (x.rem_euclid(CHUNK_PX), y.rem_euclid(CHUNK_PX));
        let bi = (ly / BLOCK_PX) * BLOCKS + lx / BLOCK_PX;
        Some(((cy * self.chunks_x + cx) as usize, bi as usize))
    }

    /// The current at world pixel (x, y) (none = zero).
    pub fn at(&self, x: i64, y: i64) -> Flow {
        self.index(x, y)
            .and_then(|(ci, bi)| self.maps[ci].as_ref().map(|m| m[bi]))
            .unwrap_or_default()
    }

    /// The average current over the blocks a box (x, y, w, h) overlaps, in units (whole numbers, rounded toward 0):
    /// what a swimmer in that box drifts with. WHY the box's blocks and not the block at its middle: water is pushed
    /// out of a player's box, and flow right beside a player is never written (`liquid.rs` `note_flow`), so the
    /// middle block of a swimmer is always still; the blocks round its edges carry the flow it's in.
    pub fn average_over(&self, x: i64, y: i64, w: i64, h: i64) -> (i64, i64) {
        let (bx0, by0) = (x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX));
        let (bx1, by1) = (
            (x + w - 1).div_euclid(BLOCK_PX),
            (y + h - 1).div_euclid(BLOCK_PX),
        );
        let (mut sx, mut sy, mut n) = (0i64, 0i64, 0i64);
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                let f = self.at(bx * BLOCK_PX, by * BLOCK_PX);
                (sx, sy, n) = (sx + f.vx as i64, sy + f.vy as i64, n + 1);
            }
        }
        (sx / n.max(1), sy / n.max(1))
    }

    /// Add (dvx, dvy) units to the block holding (x, y), each kept within ±255.
    pub fn add(&mut self, x: i64, y: i64, dvx: i64, dvy: i64) {
        self.change(x, y, |f| {
            f.vx = (f.vx as i64 + dvx).clamp(-MAX_UNITS, MAX_UNITS) as i16;
            f.vy = (f.vy as i64 + dvy).clamp(-MAX_UNITS, MAX_UNITS) as i16;
        });
    }

    /// Raise the block holding (x, y) toward (tx, ty) units: each component moves to the target if the target is
    /// stronger in its direction, and is left alone otherwise. WHY not `add`: a swimmer writes its wake every tick,
    /// and water flows every step; adding those up ran every busy block to the 1,020 px/s cap within a second.
    /// Raising toward "as fast as what made it" keeps a current as strong as its cause, never stronger.
    pub fn raise_toward(&mut self, x: i64, y: i64, tx: i64, ty: i64) {
        let toward = |now: i16, t: i64| -> i16 {
            let t = t.clamp(-MAX_UNITS, MAX_UNITS);
            match t.signum() {
                1 if (now as i64) < t => t as i16,
                -1 if (now as i64) > t => t as i16,
                _ => now,
            }
        };
        self.change(x, y, |f| {
            f.vx = toward(f.vx, tx);
            f.vy = toward(f.vy, ty);
        });
    }

    /// Change the block holding (x, y) with `f`, making its chunk's map if it needs one.
    fn change(&mut self, x: i64, y: i64, f: impl FnOnce(&mut Flow)) {
        let Some((ci, bi)) = self.index(x, y) else {
            return;
        };
        let map = self.maps[ci].get_or_insert_with(|| Box::new([Flow::default(); 64]));
        self.live.insert(ci);
        let flow = &mut map[bi];
        f(flow);
        let units = (flow.vx as i64).abs().max((flow.vy as i64).abs());
        self.peak_units = self.peak_units.max(units);
    }

    /// One tick: currents pushing into rock turn upward, everything decays, empty chunks are freed. `solid` says
    /// whether a pixel byte is something water can't flow into (not air, not a liquid).
    pub fn step(&mut self, world: &World, solid: impl Fn(u8) -> bool, damping: i64) {
        let live: Vec<usize> = self.live.iter().copied().collect();
        for ci in live {
            let (cx, cy) = (ci as i64 % self.chunks_x, ci as i64 / self.chunks_x);
            let Some(map) = self.maps[ci].as_mut() else {
                continue;
            };
            for (bi, f) in map.iter_mut().enumerate() {
                if f.is_zero() {
                    continue;
                }
                let x0 = cx * CHUNK_PX + (bi as i64 % BLOCKS) * BLOCK_PX;
                let y0 = cy * CHUNK_PX + (bi as i64 / BLOCKS) * BLOCK_PX;
                turn_at_wall(world, &solid, f, x0, y0);
                f.vx = decay(f.vx, damping);
                f.vy = decay(f.vy, damping);
            }
            if map.iter().all(Flow::is_zero) {
                self.maps[ci] = None;
                self.live.remove(&ci);
            }
        }
    }

    /// Blocks with any current now.
    pub fn blocks(&self) -> usize {
        (self.live.iter())
            .filter_map(|&ci| self.maps[ci].as_ref())
            .map(|m| m.iter().filter(|f| !f.is_zero()).count())
            .sum()
    }

    /// The chunks (cx, cy) with any current (for the F3 overlay and tests).
    pub fn live_chunks(&self) -> Vec<(i64, i64)> {
        (self.live.iter())
            .map(|&ci| (ci as i64 % self.chunks_x, ci as i64 / self.chunks_x))
            .collect()
    }

    /// The top-left pixels of the blocks whose upward current is at least `units` (the server wakes those, so their
    /// surface can surge; see `liquid.rs` `surges`).
    pub fn surging_blocks(&self, units: i64) -> Vec<(i64, i64)> {
        (self.iter_blocks().into_iter())
            .filter(|(_, f)| -(f.vy as i64) >= units.max(1))
            .map(|(at, _)| at)
            .collect()
    }

    /// Every block with a current: (its top-left world pixel, its flow), in chunk then block order (saves, waves).
    pub fn iter_blocks(&self) -> Vec<((i64, i64), Flow)> {
        let mut out = Vec::new();
        for &ci in &self.live {
            let (cx, cy) = (ci as i64 % self.chunks_x, ci as i64 / self.chunks_x);
            if let Some(map) = self.maps[ci].as_ref() {
                for (bi, f) in map.iter().enumerate().filter(|(_, f)| !f.is_zero()) {
                    let x0 = cx * CHUNK_PX + (bi as i64 % BLOCKS) * BLOCK_PX;
                    let y0 = cy * CHUNK_PX + (bi as i64 / BLOCKS) * BLOCK_PX;
                    out.push(((x0, y0), *f));
                }
            }
        }
        out
    }

    /// The strongest current since the last call, units; starts again from now.
    pub fn take_peak(&mut self) -> i64 {
        let now = (self.iter_blocks().iter())
            .map(|(_, f)| (f.vx as i64).abs().max((f.vy as i64).abs()))
            .max()
            .unwrap_or(0);
        std::mem::replace(&mut self.peak_units, now)
    }
}

/// A block whose sideways current points into solid rock just past its edge (at its middle row) turns half of it
/// upward (−y): its upward current is raised to at least that half (not added up tick after tick). WHY not added:
/// water flowing into a wall keeps its block's sideways current topped up, and adding the turned half every tick
/// built a surge out of plain flow; the surge then made more flow, and a pool never settled (water-jump-in).
/// Raised, plain flow (15 units at most) turns into 7, under the surge threshold; only a real rush surges.
fn turn_at_wall(world: &World, solid: &impl Fn(u8) -> bool, f: &mut Flow, x0: i64, y0: i64) {
    if f.vx == 0 {
        return;
    }
    let edge = if f.vx > 0 { x0 + BLOCK_PX } else { x0 - 1 };
    if solid(world.get_cell(edge, y0 + BLOCK_PX / 2)) {
        let half = f.vx / 2;
        f.vx -= half;
        f.vy = f.vy.min(-half.abs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::Material;

    fn world() -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Water,
        );
        for y in 0..128 {
            w.set(200, y, Material::Stone); // a wall
        }
        w
    }

    fn solid(c: u8) -> bool {
        c != 0 && c != Material::Water as u8
    }

    /// Ticks until a block holding `units` is empty at `damping`.
    fn empty_after(units: i64, damping: i64) -> u32 {
        let w = world();
        let mut c = Currents::new(w.size());
        c.add(40, 40, units, 0);
        for t in 1..1000 {
            c.step(&w, solid, damping);
            if c.is_empty() {
                return t;
            }
        }
        1000
    }

    /// E0 (measure first): how long a full wake (a swimmer's 64 units = 256 px/s in one block) takes to empty at
    /// candidate damping values. The default (`sa_server` `water_tuning.rs`, 12) empties it within 1.5 s (90 ticks).
    #[test]
    fn e0_how_long_a_wake_takes_to_empty() {
        let row: Vec<String> = [4, 8, 12, 16, 24, 32]
            .iter()
            .map(|&d| format!("d{d}: {} ticks", empty_after(64, d)))
            .collect();
        println!("E0 a 64-unit wake empties after: {}", row.join(", "));
        assert!(empty_after(64, 12) <= 90);
        assert!(
            empty_after(MAX_UNITS, 12) <= 150,
            "even the strongest current dies away"
        );
    }

    /// Decay is bounded and exact: a current never grows by itself, never changes sign, and ends at exactly 0; the
    /// chunk's memory is freed (still water costs nothing).
    #[test]
    fn currents_decay_to_exactly_zero_and_free_their_chunk() {
        let w = world();
        let mut c = Currents::new(w.size());
        c.add(10, 10, 100, -50);
        let mut last = (100, 50);
        while !c.is_empty() {
            c.step(&w, solid, 8);
            let f = c.at(10, 10);
            assert!(f.vx >= 0 && f.vy <= 0, "no sign change: {f:?}");
            assert!(
                (f.vx as i64) <= last.0 && (-f.vy as i64) <= last.1,
                "never grows"
            );
            last = (f.vx as i64, -f.vy as i64);
        }
        assert_eq!((c.blocks(), c.live_chunks().len()), (0, 0));
    }

    /// A current pushing into a wall turns upward; across the wrap seam blocks are found the same way.
    #[test]
    fn a_current_into_a_wall_turns_up_and_the_seam_wraps() {
        let w = world();
        let mut c = Currents::new(w.size());
        c.add(195, 40, 40, 0); // the block 192..200: its right edge is the wall at x 200
        c.step(&w, solid, 8);
        assert!(c.at(195, 40).vy < 0, "turned upward: {:?}", c.at(195, 40));
        c.add(-3, 40, 5, 0); // x = -3 is x = 253 round the seam
        assert_eq!(c.at(253, 40).vx, 5);
    }

    /// Two copies given the same writes stay identical (whole numbers, fixed order).
    #[test]
    fn the_same_writes_give_the_same_currents() {
        let w = world();
        let (mut a, mut b) = (Currents::new(w.size()), Currents::new(w.size()));
        for t in 0..300i64 {
            if t % 7 == 0 {
                a.add(t * 13 % 256, t % 128, 9, -3);
                b.add(t * 13 % 256, t % 128, 9, -3);
            }
            a.step(&w, solid, 12);
            b.step(&w, solid, 12);
            assert_eq!(a.iter_blocks(), b.iter_blocks());
        }
    }
}
