//! # The leveller: a body of water finds one level (Spike 1 M2, part B2; plan G-0023)
//!
//! **What it's for.** Spike 0's water moves pixel by pixel, so the two arms of a U-bend never level: each arm's water
//! only sees its own surface. Here a body of water (`bodies.rs`) whose surfaces are more than `level_tolerance_px`
//! apart (its highest surface against the level its lowest open spot would join) moves a few pixels across each tick,
//! the way pressure would push water up the low arm:
//!
//! ```text
//!     highest surface ▓▓▓▓            take a few pixels from the top surface row ...
//!                     ▓▓▓▓      ░░░░  ... and put them into the lowest open spot (air on or beside the low surface)
//!                     ▓▓▓▓▓▓▓▓▓▓▓▓▓▓   pixels a tick = speed × √(height difference × g), at least 1,
//!                                      at most `level_max_per_body` a body and `level_max_per_tick` in all
//! ```
//!
//! **Rules that keep it honest:**
//! - Every move is `World::move_cell` (the source becomes air, the target must be air), so water is never made or
//!   lost and the conservation ledger needs nothing.
//! - An open spot inside a player's box or a falling piece's footprint never counts (both move every tick, so they're
//!   checked now, not stored). A body whose only low spots are inside someone's box does no work until they move.
//! - A body whose regions may be stale (a chunk of it, or next to it, still waits for a rescan) waits too.
//! - A body levels on a tick when either end of the move is in a chunk the simulation steps this tick (M0's zone: far
//!   bodies level at the far-chunk rate).
//! - E-0099: a far body that was due on its far tick but had to wait (stale numbers: on a far tick the whole sea moves
//!   at once, more chunks than the rescan cap) levels on the first later tick its numbers are fresh (`Sim::level_owed`).
//!   Before, both rules fell on the same ticks and a moving sea far from every player never levelled.
//! - Both ends wake the pixel simulation and join the tick's changed chunks (so clients see the move).
//! - Whole numbers only: the rate is an integer square root, the choice of pixels a hash of the tick, so runs repeat.
//!
//! **Which pixels:** takes come from the top surface row of the body's highest region, starting at a point that moves
//! with the tick (so one spot isn't dug out); puts go into the low surface row's open spots nearest its middle.
//!
//! **B0's look experiment** (script `u-bend-rates`, agent window, 22 px gap): slow closed it to 4 px in 2 s and 2 px
//! by 4 s, medium to 4 px in 1 s and 2 px by 2 s, fast in under 0.5 s. No rate made pixels pop away from the two
//! surfaces; slow leaves a combed (every-few-pixels notched) top row while it works, fast looks like a jump rather
//! than a flow. Medium (1 × √(Δh × g)) stays the default; slow 0.5 × and fast 3 × keep their numbers.

use super::{Bodies, WaterRules, isqrt};
use crate::regions::Key;
use crate::{Obstacle, Sim};
use sa_world::{CHUNK_PX, World, noise::hash01};
use std::collections::BTreeSet;

/// What one levelling tick did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelReport {
    /// Pixels moved.
    pub moved: usize,
    /// Bodies that moved at least one pixel.
    pub bodies_moving: usize,
    /// Bodies that wanted to level but whose only ends were inside or beside a player's box or in a piece.
    pub blocked: usize,
    /// Chunks that changed (both ends of every move).
    pub changed: BTreeSet<(i64, i64)>,
}

/// Everything one levelling tick reads, so the small functions below don't take eight arguments each.
struct Ctx<'a> {
    bodies: &'a Bodies,
    rules: &'a WaterRules,
    obstacles: &'a [Obstacle],
    gravity_q10: i64,
    tick: u64,
    width: i64,
}

/// Run the leveller once over every body (see the file header). `gravity_q10` = the planet's g × 1,024.
pub fn level(
    sim: &mut Sim,
    world: &mut World,
    bodies: &Bodies,
    rules: &WaterRules,
    gravity_q10: i64,
    obstacles: &[Obstacle],
    tick: u64,
) -> LevelReport {
    let mut report = LevelReport::default();
    if !rules.levels() {
        return report;
    }
    let width = world.size().width_px();
    let cx = Ctx {
        bodies,
        rules,
        obstacles,
        gravity_q10,
        tick,
        width,
    };
    let waiting = bodies.waiting_bodies();
    // E-0099: a far chunk's debt is decided afresh whenever it steps (see `Sim::level_owed`).
    let owed_before = std::mem::take(&mut sim.level_owed);
    sim.level_owed = owed_before
        .into_iter()
        .filter(|&i| !sim.steps_now(i))
        .collect();
    let mut left = rules.level_max_per_tick.max(0) as usize;
    for (id, info) in bodies.infos() {
        if left == 0 {
            break;
        }
        if !info.total.open() {
            continue;
        }
        let ends = cx.end_chunks(sim, info);
        let now = ends.iter().flatten().any(|&i| sim.steps_now(i));
        if waiting.contains(id) {
            if now {
                // E-0099: due now but its numbers are stale: owe it a level on the first tick they're fresh.
                sim.level_owed.extend(ends.iter().flatten());
            }
            continue;
        }
        let owed = ends.iter().flatten().any(|i| sim.level_owed.contains(i));
        for i in ends.iter().flatten() {
            sim.level_owed.remove(i); // fresh now: the debt (if any) is paid by this look
        }
        let Some(rate) = cx.rate(info.total.top_y, info.total.low_y) else {
            continue;
        };
        if !now && !owed {
            continue;
        }
        let rate = rate.min(left);
        let takes = cx.take_spots(world, info, rate);
        let mut puts = cx.put_spots(world, sim, *id, info, rate);
        if puts.is_empty() {
            puts = cx.put_spots_higher(world, sim, info, rate);
        }
        if puts.is_empty() || takes.is_empty() {
            report.blocked += 1;
            continue;
        }
        let n = move_pixels(sim, world, &takes, &puts, &mut report.changed);
        if n > 0 {
            report.bodies_moving += 1;
            report.moved += n;
            left -= n;
        }
    }
    report
}

/// Move `takes[i]` to `puts[i]` for as many pairs as there are; wake both ends. Returns how many moved.
///
/// Both ends are told to the simulation with [`Sim::pixel_written`] (merge with the outside review's WS-03 fix): a
/// leveller move jumps across the body with `World::move_cell`, which doesn't carry a "may fade" mark the way the
/// pixel step's own swaps do, so by that fix's rule it counts as a write from outside the pixel step. Marks belong on
/// crumbs, not water, so this only drops a stale one (at the emptied spot it would otherwise pass to the next crumb
/// that lands there); it never changes which pixels move.
fn move_pixels(
    sim: &mut Sim,
    world: &mut World,
    takes: &[(i64, i64)],
    puts: &[(i64, i64)],
    changed: &mut BTreeSet<(i64, i64)>,
) -> usize {
    let mut n = 0;
    for (&from, &to) in takes.iter().zip(puts) {
        if world.move_cell(from, to) {
            n += 1;
            for (x, y) in [from, to] {
                sim.pixel_written(x, y, world.get_cell(x, y));
                sim.wake_around(x, y);
                changed.insert(world.chunk_of(x, y));
            }
        }
    }
    n
}

impl Ctx<'_> {
    /// How many pixels this body moves this tick, or None if it's level (or sealed, or has no surface).
    fn rate(&self, top_y: i64, low_y: i64) -> Option<usize> {
        if top_y == i64::MAX || low_y == i64::MIN {
            return None;
        }
        // The water an open spot would join stands 1 px under it, so the surfaces' gap is (open spot + 1) − top.
        // WHY the +1: comparing the top surface with the open spot itself let surfaces stay tolerance + 1 apart (the
        // tanks script found 3 px with tolerance 2). Moves always go DOWN (top_y ≤ low_y), so this never ping-pongs.
        let diff = low_y + 1 - top_y;
        if diff <= self.rules.level_tolerance_px {
            return None;
        }
        let root = isqrt((diff * self.gravity_q10) >> 10);
        let rate = (self.rules.level_speed_q8 * root) >> 8;
        Some(rate.clamp(1, self.rules.level_max_per_body.max(1)) as usize)
    }

    /// The chunks (keys, as [`Sim::steps_now`] takes them) of this body's two ends: its top region's surface spot and
    /// its low region's open spot. None for an end outside the world.
    fn end_chunks(&self, sim: &Sim, info: &super::Body) -> [Option<usize>; 2] {
        let low_at = self.bodies.region(info.total.low_key).summary.low_at;
        let top_at = self.bodies.region(info.total.top_key).summary.top_at;
        [top_at, low_at].map(|(x, y)| sim.index_of_pixel(x, y))
    }

    /// Is row y on a player's own rows (their box's rows, `level_keep_away_px` above and below it), anywhere on the
    /// planet? [`Ctx::put_spots_higher`] skips those rows. WHY: the water a swimmer pushes aside piles up and dips on
    /// their own rows; levelling those rows from afar refought the push (big-pool-swim cost +27% chunk steps with it).
    /// Rows clear above or below every swimmer level as usual, which is what unblocks the low arm's real surface.
    fn on_a_players_rows(&self, y: i64) -> bool {
        let m = self.rules.level_keep_away_px.max(0);
        self.obstacles
            .iter()
            .any(|o| y >= o.y - m && y < o.y + o.h + m)
    }

    /// Is (x, y) inside a player's box or within `level_keep_away_px` of one? (See [`WaterRules::level_keep_away_px`].)
    fn near_a_player(&self, x: i64, y: i64) -> bool {
        let m = self.rules.level_keep_away_px.max(0);
        self.obstacles
            .iter()
            .any(|o| o.overlaps(x - m, y - m, x + m + 1, y + m + 1, self.width))
    }

    /// Up to `rate` water pixels on the top surface row of the body's highest region (water now, air above now, not
    /// beside a player), taken in order from a start point that moves with the tick.
    fn take_spots(&self, world: &World, info: &super::Body, rate: usize) -> Vec<(i64, i64)> {
        let key = info.total.top_key;
        let y = info.total.top_y;
        let (cx, _) = self.bodies.chunk_of(key);
        let x0 = cx * CHUNK_PX;
        let found: Vec<(i64, i64)> = (x0..x0 + CHUNK_PX)
            .filter(|&x| self.bodies.region_at(x, y) == Some(key))
            .filter(|&x| {
                self.bodies.is_liquid(world.get_cell(x, y)) && world.get_cell(x, y - 1) == 0
            })
            .filter(|&x| !self.near_a_player(x, y))
            .map(|x| (x, y))
            .collect();
        if found.is_empty() {
            return found;
        }
        // WHY a moving start: taking from the same end every tick would dig a dip there.
        let start = (hash01(self.tick ^ 0x1e7e1, key as i64, y) * found.len() as f64) as usize;
        let n = rate.min(found.len());
        (0..n).map(|k| found[(start + k) % found.len()]).collect()
    }

    /// Up to `rate` open spots on the body's lowest open row: air (not in a piece, not in or beside a player's box)
    /// sitting on the body's water or beside it, within a chunk either side of the region's example spot, nearest
    /// the row's middle first.
    fn put_spots(
        &self,
        world: &World,
        sim: &Sim,
        id: u32,
        info: &super::Body,
        rate: usize,
    ) -> Vec<(i64, i64)> {
        let y = info.total.low_y;
        let (ax, _) = self.bodies.region(info.total.low_key).summary.low_at;
        let in_body = |x: i64, y: i64| self.bodies.body_at(x, y) == Some(id);
        let mut found: Vec<i64> = (ax - CHUNK_PX..=ax + CHUNK_PX)
            .filter(|&x| world.get_cell(x, y) == 0)
            .filter(|&x| in_body(x, y + 1) || in_body(x - 1, y) || in_body(x + 1, y))
            .filter(|&x| !sim.piece_at(x, y) && !self.near_a_player(x, y))
            .collect();
        if found.is_empty() {
            return Vec::new();
        }
        let mid = (found[0] + found[found.len() - 1]) / 2;
        found.sort_by_key(|&x| ((x - mid).abs(), x));
        found.truncate(rate);
        found.into_iter().map(|x| (x, y)).collect()
    }

    /// Run 1's open issue 2: the body's lowest open row is all inside or beside a player's box (a swimmer at the
    /// bottom of the low arm keeps an air pocket round them, and that pocket IS the lowest open spot), so
    /// [`Ctx::put_spots`] found nothing. Use the next open row up instead: the lowest row, in any of the body's
    /// regions, that holds an open spot away from players and pieces and is still more than the tolerance under the
    /// highest surface. Returns up to `rate` spots on that row (nearest its middle first), or none.
    ///
    /// Cost: only bodies that were blocked come here; it tries the [`FALLBACK_REGIONS`] regions with the deepest open
    /// spots, and in each only the rows its `open_rows` bits name (deepest first), stopping at the first row with a
    /// spot. A swimmer resting at the bottom of a level pool still finds nothing (every open row under the surface is
    /// their own pocket), so they still cost no levelling work.
    fn put_spots_higher(
        &self,
        world: &World,
        sim: &Sim,
        info: &super::Body,
        rate: usize,
    ) -> Vec<(i64, i64)> {
        // A row must stay deeper than this to be worth levelling into (the same test as `rate`).
        let shallowest = info.total.top_y + self.rules.level_tolerance_px;
        let mut regions: Vec<(i64, Key)> = (info.regions.iter())
            .map(|&k| (self.bodies.region(k).summary.low_y, k))
            .filter(|&(low, _)| low >= shallowest)
            .collect();
        regions.sort_unstable_by(|a, b| b.cmp(a)); // deepest open spot first (ties: larger key first, fixed)
        regions.truncate(FALLBACK_REGIONS);
        let mut best: Option<(i64, Vec<i64>)> = None;
        for (_, key) in regions {
            let floor = best.as_ref().map_or(shallowest, |(y, _)| *y + 1); // must beat what's found
            if let Some(found) = self.lowest_free_row(world, sim, key, floor) {
                best = Some(found);
            }
        }
        let Some((y, mut xs)) = best else {
            return Vec::new();
        };
        // The rate the caller worked out was for the pocket; this row is shallower, so it gets its own (smaller) one.
        let rate = rate.min(self.rate(info.total.top_y, y).unwrap_or(1));
        let mid = (xs[0] + xs[xs.len() - 1]) / 2;
        xs.sort_by_key(|&x| ((x - mid).abs(), x));
        xs.truncate(rate);
        xs.into_iter().map(|x| (x, y)).collect()
    }

    /// In region `key`, the deepest row at or below `floor` (y ≥ floor) holding open spots of this region that are
    /// free (air, not in a piece, not near a player): that row and the spots' x. Only rows named in the region's
    /// `open_rows` are looked at, deepest first.
    fn lowest_free_row(
        &self,
        world: &World,
        sim: &Sim,
        key: Key,
        floor: i64,
    ) -> Option<(i64, Vec<i64>)> {
        let (cx, cy) = self.bodies.chunk_of(key);
        let rows = self.bodies.region(key).summary.open_rows;
        let (x0, y0) = (cx * CHUNK_PX, cy * CHUNK_PX);
        let ours = |x: i64, y: i64| self.bodies.region_at(x, y) == Some(key);
        for bit in (0..=CHUNK_PX).rev() {
            let y = y0 - 1 + bit;
            if y < floor {
                break;
            }
            if rows & (1u128 << bit) == 0 || self.on_a_players_rows(y) {
                continue;
            }
            let xs: Vec<i64> = (x0 - 1..=x0 + CHUNK_PX)
                .filter(|&x| world.get_cell(x, y) == 0)
                .filter(|&x| ours(x, y + 1) || ours(x - 1, y) || ours(x + 1, y))
                .filter(|&x| !sim.piece_at(x, y) && !self.near_a_player(x, y))
                .collect();
            if !xs.is_empty() {
                return Some((y, xs));
            }
        }
        None
    }
}

/// How many of a blocked body's regions [`Ctx::put_spots_higher`] tries (those with the deepest open spots). A
/// swimmer's pocket spans at most two or three regions; 8 leaves room for the real low surface beside them while
/// keeping a blocked body's cost bounded every tick.
const FALLBACK_REGIONS: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimTuning;
    use crate::test_world::{count, fill};
    use proptest::prelude::*;
    use sa_world::{Material, MaterialTable, WorldSize};

    const WATER: u8 = Material::Water as u8;
    const STONE: u8 = Material::Stone as u8;

    /// The full Spike 1 loop the server runs each tick: bodies catch up, the leveller moves, the pixels step.
    /// Returns the pixels the leveller moved in all.
    fn run(
        w: &mut World,
        sim: &mut Sim,
        bodies: &mut Bodies,
        obstacles: &[Obstacle],
        ticks: u64,
    ) -> usize {
        let table = MaterialTable::builtin();
        let rules = WaterRules::spike1();
        let mut moved = 0;
        for tick in 1..=ticks {
            bodies.note_changes(w, tick);
            bodies.rescan(w, rules.rescans_per_tick, tick);
            moved += level(sim, w, bodies, &rules, 1024, obstacles, tick).moved;
            sim.step(w, &table, &SimTuning::default(), obstacles, tick);
        }
        moved
    }

    fn water_in(w: &World, x0: i64, x1: i64) -> Option<i64> {
        (0..w.size().height_px()).find(|&y| (x0..x1).any(|x| w.get_cell(x, y) == WATER))
    }

    /// A U-bend in a 4 × 2 chunk world: arms at x 40..50 and 150..160 (x offset `ox`), joined by a tunnel at the
    /// bottom; the left arm full to y 30, the right arm's water at y 100. Returns the world.
    fn u_bend(ox: i64) -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Stone,
        );
        fill(&mut w, ox + 40, 10, ox + 50, 120, 0);
        fill(&mut w, ox + 150, 10, ox + 160, 120, 0);
        fill(&mut w, ox + 50, 110, ox + 150, 120, WATER);
        fill(&mut w, ox + 40, 30, ox + 50, 120, WATER);
        fill(&mut w, ox + 150, 100, ox + 160, 120, WATER);
        w
    }

    fn levels_u_bend(ox: i64) {
        let mut w = u_bend(ox);
        let start = count(&w, ox, 0, ox + 256, 128, |c| c == WATER);
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 512, 128);
        let mut bodies = Bodies::water(&w, &MaterialTable::builtin());
        let moved = run(&mut w, &mut sim, &mut bodies, &[], 600);
        let (l, r) = (
            water_in(&w, ox + 40, ox + 50).unwrap(),
            water_in(&w, ox + 150, ox + 160).unwrap(),
        );
        assert!((l - r).abs() <= 2, "levelled: left {l}, right {r}");
        assert!(moved > 0);
        assert_eq!(
            count(&w, ox, 0, ox + 256, 128, |c| c == WATER),
            start,
            "nothing made or lost"
        );
    }

    #[test]
    fn a_u_bend_levels() {
        levels_u_bend(0);
    }

    #[test]
    fn a_u_bend_across_the_seam_levels() {
        levels_u_bend(-100); // the left arm sits at x 196..206 of the 256-px strip, the tunnel crosses x = 0
    }

    /// E-0099 (fail-first): a U-bend FAR from the only player (zone centred 16 chunks away, far chunks every 4th tick)
    /// whose chunk changes on every far tick by more than the rescan budget can take that tick (emulated: a stone pixel
    /// in its chunk flips to dirt and back on each far tick, and that tick's rescan has no budget left, as when the
    /// whole harbour sea moves at once: 24 rescanned, 7 still waiting). Its numbers are stale on exactly the ticks its
    /// ends step, and fresh only on ticks they don't, so before the fix it never levelled (0 px in 600 ticks). Now it
    /// levels a tick late, at the far rate. `near` is the control: the same U-bend with the player beside it.
    fn far_u_bend_moved(near: bool) -> (usize, i64) {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 32,
                chunks_y: 2,
            },
            0,
            Material::Stone,
        );
        fill(&mut w, 40, 10, 50, 120, 0);
        fill(&mut w, 150, 10, 160, 120, 0);
        fill(&mut w, 50, 110, 150, 120, WATER);
        fill(&mut w, 40, 30, 50, 120, WATER);
        fill(&mut w, 150, 100, 160, 120, WATER);
        let start = count(&w, 0, 0, 256, 128, |c| c == WATER);
        let table = MaterialTable::builtin();
        let rules = WaterRules::spike1();
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 256, 128);
        let mut bodies = Bodies::water(&w, &table);
        let centre = if near { (1, 1) } else { (16, 1) };
        let mut moved = 0;
        for tick in 1..=600u64 {
            let far_due = tick.is_multiple_of(4);
            sim.set_zone(Some(crate::Zone {
                centres: vec![centre],
                radius: 2,
                far_due,
            }));
            sim.step(&mut w, &table, &SimTuning::default(), &[], tick);
            if far_due {
                let flip = if w.get_cell(60, 60) == STONE {
                    Material::Dirt
                } else {
                    Material::Stone
                };
                w.set(60, 60, flip); // the far tick's change in the body's chunk (not water: the body is the same)
            }
            bodies.note_changes(&w, tick);
            let cap = if far_due { 0 } else { rules.rescans_per_tick };
            bodies.rescan(&w, cap, tick);
            moved += level(&mut sim, &mut w, &bodies, &rules, 1024, &[], tick).moved;
        }
        assert_eq!(
            count(&w, 0, 0, 256, 128, |c| c == WATER),
            start,
            "nothing made or lost"
        );
        let gap = water_in(&w, 150, 160).unwrap() - water_in(&w, 40, 50).unwrap();
        (moved, gap)
    }

    #[test]
    fn a_far_u_bend_whose_rescans_wait_on_far_ticks_still_levels() {
        let (moved_near, gap_near) = far_u_bend_moved(true);
        assert!(
            moved_near > 0 && gap_near <= 2,
            "near: {moved_near} px moved, arms {gap_near} px apart"
        );
        let (moved, gap) = far_u_bend_moved(false);
        assert!(
            moved > 0,
            "far: the leveller moved {moved} px in 600 ticks (arms {gap} px apart)"
        );
        assert!(
            gap <= 2,
            "far: the arms end {gap} px apart ({moved} px moved)"
        );
    }

    /// Three tanks of different widths joined at the bottom, only the first filled: all end within 2 px.
    #[test]
    fn three_tanks_level() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Stone,
        );
        for (x0, x1) in [(20, 40), (80, 90), (140, 180)] {
            fill(&mut w, x0, 10, x1, 120, 0);
        }
        fill(&mut w, 20, 112, 180, 120, WATER);
        fill(&mut w, 20, 30, 40, 112, WATER);
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 512, 128);
        let mut bodies = Bodies::water(&w, &MaterialTable::builtin());
        run(&mut w, &mut sim, &mut bodies, &[], 900);
        let tops: Vec<i64> = [(20, 40), (80, 90), (140, 180)]
            .iter()
            .map(|&(a, b)| water_in(&w, a, b).unwrap())
            .collect();
        let spread = tops.iter().max().unwrap() - tops.iter().min().unwrap();
        assert!(spread <= 2, "tanks at {tops:?}");
    }

    /// A full, sealed tank has no open spot: the leveller never touches it.
    #[test]
    fn a_full_sealed_tank_never_moves() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 2,
            },
            0,
            Material::Stone,
        );
        fill(&mut w, 20, 20, 60, 80, WATER);
        let mut sim = Sim::new(w.size());
        let mut bodies = Bodies::water(&w, &MaterialTable::builtin());
        assert_eq!(run(&mut w, &mut sim, &mut bodies, &[], 60), 0);
    }

    /// A player standing in the low arm (their box is the only low spot left): nothing is put inside the box.
    #[test]
    fn nothing_is_put_inside_a_players_box() {
        let mut w = u_bend(0);
        // The right arm's open water is covered by a player's box exactly (10 px wide, 20 px tall above y 100).
        let player = Obstacle {
            id: 1,
            x: 150,
            y: 80,
            w: 10,
            h: 20,
        };
        let mut sim = Sim::new(w.size());
        let mut bodies = Bodies::water(&w, &MaterialTable::builtin());
        let mut report = LevelReport::default();
        for tick in 1..=30 {
            bodies.note_changes(&w, tick);
            bodies.rescan(&w, 24, tick);
            let r = level(
                &mut sim,
                &mut w,
                &bodies,
                &WaterRules::spike1(),
                1024,
                &[player],
                tick,
            );
            report.moved += r.moved;
            report.blocked += r.blocked;
        }
        assert_eq!(
            count(&w, 150, 80, 160, 100, |c| c == WATER),
            0,
            "the box stays dry"
        );
        assert_eq!(report.moved, 0, "0 px moved while the player stands still");
        assert!(report.blocked > 0);
    }

    /// Run 1's open issue 2: a swimmer resting at the BOTTOM of the low arm keeps an air pocket round them, and that
    /// pocket is the body's lowest open spot. The leveller used to give up (blocked every tick, the arms 50 px apart
    /// for ever); now it levels into the arm's real surface above them, and still never into the pocket.
    #[test]
    fn a_swimmer_at_the_bottom_of_the_low_arm_doesnt_stall_levelling() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Stone,
        );
        fill(&mut w, 40, 10, 50, 120, 0); // left arm
        fill(&mut w, 140, 10, 180, 120, 0); // right arm, 40 px wide
        fill(&mut w, 50, 110, 140, 120, WATER); // the tunnel
        fill(&mut w, 40, 30, 50, 120, WATER); // left arm full to y 30
        fill(&mut w, 140, 80, 180, 120, WATER); // right arm's water at y 80
        let player = Obstacle {
            id: 1,
            x: 155,
            y: 96,
            w: 10,
            h: 20,
        };
        fill(&mut w, 155, 96, 165, 116, 0); // the swimmer's pocket, deep in the right arm
        let start = count(&w, 0, 0, 256, 128, |c| c == WATER);
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 256, 128);
        let mut bodies = Bodies::water(&w, &MaterialTable::builtin());
        let moved = run(&mut w, &mut sim, &mut bodies, &[player], 900);
        let (l, r) = (
            water_in(&w, 40, 50).unwrap(),
            water_in(&w, 140, 180).unwrap(),
        );
        assert!(moved > 0, "the leveller worked");
        assert!((l - r).abs() <= 2, "levelled: left {l}, right {r}");
        assert_eq!(
            count(&w, 155, 96, 165, 116, |c| c == WATER),
            0,
            "the pocket stays dry"
        );
        assert_eq!(
            count(&w, 0, 0, 256, 128, |c| c == WATER),
            start,
            "nothing made or lost"
        );
    }

    /// Spike 0's rules (the default) never level.
    #[test]
    fn spike_0_rules_do_nothing() {
        let mut w = u_bend(0);
        let mut sim = Sim::new(w.size());
        let bodies = Bodies::water(&w, &MaterialTable::builtin());
        let r = level(
            &mut sim,
            &mut w,
            &bodies,
            &WaterRules::default(),
            1024,
            &[],
            1,
        );
        assert_eq!(r, LevelReport::default());
    }

    /// A lump of water falling through the air rests on nothing: the leveller doesn't spread it sideways in mid-air
    /// (it did, and on the Moon the lump spilled over a basin wall: `moon-water-levels-slower`).
    #[test]
    fn a_lump_in_mid_air_is_left_alone() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        fill(&mut w, 20, 10, 52, 58, WATER); // 32 × 48 px of water, air all round
        let mut sim = Sim::new(w.size());
        let bodies = Bodies::water(&w, &MaterialTable::builtin());
        let body = bodies.infos().values().next().unwrap().total;
        assert!(!body.rests && !body.open());
        let r = level(
            &mut sim,
            &mut w,
            &bodies,
            &WaterRules::spike1(),
            1024,
            &[],
            1,
        );
        assert_eq!(r.moved, 0);
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// Random basins (stone walls and water columns in a small wrapping world), a random player's box and random
        /// levelling ticks: the water count never changes and nothing is ever written into the box or a piece.
        #[test]
        fn levelling_keeps_water_and_stays_out_of_boxes(
            walls in prop::collection::vec((0i64..256, 10i64..110, 1i64..6), 1..8),
            waters in prop::collection::vec((0i64..256, 10i64..110, 1i64..20, 1i64..60), 1..8),
            px in 0i64..250, py in 20i64..100,
        ) {
            let mut w = World::new_filled(WorldSize { chunks_x: 4, chunks_y: 2 }, 0, Material::Air);
            fill(&mut w, 0, 120, 256, 128, STONE);
            for (x, y, wd) in walls { fill(&mut w, x, y, x + wd, 120, STONE); }
            for (x, y, wd, h) in waters { fill(&mut w, x, y, x + wd, (y + h).min(120), WATER); }
            let player = Obstacle { id: 1, x: px, y: py, w: 6, h: 10 };
            fill(&mut w, px, py, px + 6, py + 10, 0); // the box starts empty, as the server keeps it
            let mut pieces = crate::PixelMask::new(w.size());
            for x in 100..110 { pieces.insert(x, 60); }
            fill(&mut w, 100, 60, 110, 61, 0); // a piece's pixels aren't in the grid while it falls
            let mut sim = Sim::new(w.size());
            sim.set_pieces(std::sync::Arc::new(pieces));
            let start = count(&w, 0, 0, 256, 128, |c| c == WATER);
            let mut bodies = Bodies::water(&w, &MaterialTable::builtin());
            for tick in 1..=40 {
                bodies.note_changes(&w, tick);
                bodies.rescan(&w, 24, tick);
                level(&mut sim, &mut w, &bodies, &WaterRules::spike1(), 1024, &[player], tick);
                prop_assert_eq!(count(&w, 0, 0, 256, 128, |c| c == WATER), start);
                prop_assert_eq!(count(&w, px, py, px + 6, py + 10, |c| c == WATER), 0);
                prop_assert_eq!(count(&w, 100, 60, 110, 61, |c| c == WATER), 0);
            }
        }
    }
}
