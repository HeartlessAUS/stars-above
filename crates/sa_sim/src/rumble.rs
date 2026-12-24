//! # Crumbs rumble while you mine (idea I-0162)
//!
//! **What it's for.** Hearty: "mining [is] hard to see sometimes because the amount of crumbles. solution:
//! crumbs are effected by mining, rumble randomly, move left and right a few pixels. allows crumbs to move abit more
//! freely, fall of edges". Every mined pixel stays where it was cut as a loose crumb (background walls part B), so
//! a cut used to look un-mined until the crumbs were collected. While a player mines, the loose crumbs near the
//! mining point get a small sideways nudge every few ticks: they shuffle, slide off ledges and out of the cut, and
//! the falling-sand step (`motion.rs`) lets them fall from there.
//!
//! ```text
//!   the server, every `crumbs.rumble_every_ticks` (4) ticks, with each mining player's aim point (a "spot")
//!        ▼
//!   every LOOSE crumb within `crumbs.rumble_radius_px` of a spot, top row first, left to right
//!        ▼  left or right? a dice roll from the world's seed, the tick and the crumb's pixel (never a clock)
//!   step 1 px at a time, up to `crumbs.rumble_px` (2), while the next pixel is air (not a player, not a piece)
//!        ▼
//!   the crumb moves (`World::move_cell`: nothing made or lost), its mining mark moves with it, and the chunks
//!   round both ends wake, so it falls if it now hangs over nothing
//! ```
//!
//! **Rules it keeps.** Deterministic (same world, same tick, same spots: same moves). Conservation exact: a crumb
//! only ever moves into AIR, never over water, sand or rock. It only runs while someone mines (the server passes
//! no spots otherwise), so chunks go back to sleep as soon as the crumbs come to rest. Sideways only, by design:
//! a pit dug straight down stays full of its crumbs until they are collected; a cut into a wall or a ledge opens.

use crate::{Obstacle, Sim};
use sa_world::{World, is_loose, noise::hash01, shortest_dx};
use std::collections::BTreeSet;

/// Salt for the rumble's left-or-right dice, so it doesn't line up with other random choices (fading, mining).
const RUMBLE_SALT: u64 = 0x7275_6d62_6c65; // "rumble"

/// How the rumble shakes this tick (from the server's `crumbs.rumble_*` settings).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RumbleRule {
    /// The furthest (px) one crumb moves sideways in one shake (`crumbs.rumble_px`; 0 = no rumble).
    pub step_px: i64,
    /// How far (px) from a mining point crumbs are shaken (`crumbs.rumble_radius_px`).
    pub radius_px: f64,
}

/// What one shake did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RumbleResult {
    /// Crumbs that moved.
    pub moved: u32,
    /// Pixels they moved, added up (a crumb moving 2 px counts 2).
    pub px: u32,
    /// Crumbs looked at (within the radius of a spot).
    pub looked: u32,
    /// Chunks that changed (to send to clients).
    pub changed: BTreeSet<(i64, i64)>,
    /// Both ends of every move (where a crumb was, where it is now), for whoever wants to know where crumbs moved
    /// (the tests; the server deliberately doesn't treat them as changes near held sand).
    pub ends: Vec<(i64, i64)>,
    /// Fix run 15 (E-0082): how far (px) the furthest crumb that moved was from the nearest mining point (its pixel's
    /// centre). The reach Hearty sees; never more than `radius_px`.
    pub far_px: f64,
}

/// How far (px) the centre of pixel (x, y) is from the nearest of `spots` (across the world's wrap).
fn nearest_spot_px(world: &World, spots: &[(f64, f64)], (x, y): (i64, i64)) -> f64 {
    let width = world.size().width_px() as f64;
    (spots.iter())
        .map(|&(sx, sy)| {
            let dx = shortest_dx(sx, x as f64 + 0.5, width);
            let dy = y as f64 + 0.5 - sy;
            (dx * dx + dy * dy).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

impl Sim {
    /// Shake the loose crumbs within `rule.radius_px` of each spot (mining points, world pixels) sideways once (see
    /// the file header). `obstacles` are the players' boxes (no crumb moves into one). Returns what moved.
    pub fn rumble(
        &mut self,
        world: &mut World,
        spots: &[(f64, f64)],
        rule: &RumbleRule,
        obstacles: &[Obstacle],
        tick: u64,
    ) -> RumbleResult {
        let mut out = RumbleResult::default();
        if spots.is_empty() || rule.step_px <= 0 || rule.radius_px <= 0.0 {
            return out;
        }
        let crumbs = self.crumbs_in_reach(world, spots, rule.radius_px);
        out.looked = crumbs.len() as u32;
        let seed = world.seed() ^ RUMBLE_SALT ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for (y, x) in crumbs {
            let dir = if hash01(seed, x, y) < 0.5 { -1 } else { 1 };
            let steps = self.free_steps(world, (x, y), dir, rule.step_px, obstacles);
            if steps > 0 {
                self.move_crumb(world, (x, y), (x + dir * steps, y), &mut out);
                out.moved += 1;
                out.px += steps as u32;
                out.far_px = out.far_px.max(nearest_spot_px(world, spots, (x, y))); // fix run 15 (E-0082)
            }
        }
        out
    }

    /// Every loose crumb within `radius` of any spot, as (y, x) with x wrapped into the world: in that order (top row
    /// first, then left to right) and each once, however many spots reach it. Skips spots with no crumb chunk near.
    fn crumbs_in_reach(
        &self,
        world: &World,
        spots: &[(f64, f64)],
        radius: f64,
    ) -> BTreeSet<(i64, i64)> {
        let width = world.size().width_px();
        let r = radius.ceil() as i64;
        let mut found = BTreeSet::new();
        for &(sx, sy) in spots {
            let (cx, cy) = (sx.floor() as i64, sy.floor() as i64);
            if !self.crumbs_near(cx - r, cy - r, cx + r + 1, cy + r + 1) {
                continue; // nothing loose round this spot: no pixel reads at all
            }
            for y in cy - r..=cy + r {
                for x in cx - r..=cx + r {
                    let dx = shortest_dx(sx, x as f64 + 0.5, width as f64);
                    let dy = y as f64 + 0.5 - sy;
                    if dx * dx + dy * dy <= radius * radius && is_loose(world.get_cell(x, y)) {
                        found.insert((y, x.rem_euclid(width)));
                    }
                }
            }
        }
        found
    }

    /// How many pixels (0 to `max`) the crumb at `from` can step towards `dir` (−1 left, +1 right): each pixel on the
    /// way must be air, outside every player's box and every falling piece.
    fn free_steps(
        &self,
        world: &World,
        (x, y): (i64, i64),
        dir: i64,
        max: i64,
        obstacles: &[Obstacle],
    ) -> i64 {
        let width = world.size().width_px();
        let mut steps = 0;
        for k in 1..=max {
            let tx = x + dir * k;
            let free = world.get_cell(tx, y) == 0
                && !self.pieces.contains(tx, y)
                && !obstacles.iter().any(|o| o.contains(tx, y, width));
            if !free {
                break;
            }
            steps = k;
        }
        steps
    }

    /// Move the crumb at `from` to `to` (air) and do the bookkeeping: its mining mark goes with it, the crumb pass
    /// keeps watching its chunk, and the chunks round both ends wake (it may fall now; so may whatever rested on it).
    fn move_crumb(
        &mut self,
        world: &mut World,
        from: (i64, i64),
        to: (i64, i64),
        out: &mut RumbleResult,
    ) {
        if !world.move_cell(from, to) {
            return; // can't happen (the way was checked), but a move never overwrites anything
        }
        if self.fades.contains(from.0, from.1) {
            self.fades.remove(from.0, from.1);
            self.fades.insert(to.0, to.1);
        }
        if let Some(i) = self.index_of_pixel(to.0, to.1) {
            self.crumb_chunks.insert(i);
        }
        for (x, y) in [from, to] {
            self.wake_around(x, y);
            out.changed.insert(world.chunk_of(x, y));
            out.ends.push((x, y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RumbleRule;
    use crate::test_world::{count, fill, floor_world};
    use crate::{Obstacle, Sim, SimTuning};
    use sa_world::{LOOSE, Material, MaterialTable, World, is_loose};

    const DIRT: u8 = Material::Dirt as u8;
    const RULE: RumbleRule = RumbleRule {
        step_px: 2,
        radius_px: 48.0,
    };

    /// Every material's total over the whole test world.
    fn totals(w: &World) -> [usize; 64] {
        let mut n = [0usize; 64];
        for y in 0..256 {
            for x in 0..256 {
                n[(w.get_cell(x, y) & sa_world::ID_MASK) as usize] += 1;
            }
        }
        n
    }

    /// A ledge of stone with a heap of 24 dirt crumbs lying on its right end (crumb chunks noted, as mining would).
    fn ledge() -> (World, Sim) {
        let mut w = floor_world();
        fill(&mut w, 60, 200, 120, 208, Material::Stone as u8); // a stone ledge 32 px above the floor
        fill(&mut w, 108, 198, 120, 200, DIRT | LOOSE); // 24 crumbs on its right end, 2 rows
        let mut sim = Sim::new(w.size());
        for x in 108..120 {
            for y in 198..200 {
                sim.pixel_written(x, y, DIRT | LOOSE);
                sim.set_may_fade(x, y, true);
            }
        }
        (w, sim)
    }

    /// Shake every 4 ticks round (114, 199) while `rumble_until`, stepping the sand every tick, for `ticks` ticks.
    fn play(w: &mut World, sim: &mut Sim, ticks: u64, rumble_until: u64) {
        let table = MaterialTable::builtin();
        let t = SimTuning::default();
        for tick in 1..=ticks {
            if tick <= rumble_until && tick % 4 == 0 {
                sim.rumble(w, &[(114.0, 199.0)], &RULE, &[], tick);
            }
            sim.step(w, &table, &t, &[], tick);
        }
    }

    /// I-0162: crumbs on a ledge shuffle off its edge and fall to the floor; nothing is made or lost; mining marks
    /// travel with the crumbs; once the shaking stops, everything comes to rest (every chunk asleep).
    #[test]
    fn crumbs_shaken_on_a_ledge_fall_off_its_edge_and_then_sleep() {
        let (mut w, mut sim) = ledge();
        let before = totals(&w);
        play(&mut w, &mut sim, 240, 180);
        let on_floor = count(&w, 0, 230, 256, 240, is_loose);
        assert!(
            on_floor >= 6,
            "crumbs slid off the ledge's end and fell: {on_floor}"
        );
        assert_eq!(totals(&w), before, "nothing made or lost");
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 24, "still 24 crumbs");
        let marked_crumbs = (0..256)
            .flat_map(|y| (0..256).map(move |x| (x, y)))
            .filter(|&(x, y)| is_loose(w.get_cell(x, y)) && sim.is_mining_crumb(x, y))
            .count();
        assert_eq!(marked_crumbs, 24, "every mining mark moved with its crumb");
        play(&mut w, &mut sim, 60, 0);
        assert_eq!(sim.active_count(), 0, "asleep once the shaking stopped");
    }

    /// Without any spot (nobody mining), nothing moves and nothing wakes.
    #[test]
    fn no_spot_no_rumble() {
        let (mut w, mut sim) = ledge();
        let r = sim.rumble(&mut w, &[], &RULE, &[], 4);
        assert_eq!((r.moved, r.looked), (0, 0));
        assert_eq!(sim.active_count(), 0);
        let off = RumbleRule { step_px: 0, ..RULE };
        assert_eq!(sim.rumble(&mut w, &[(114.0, 199.0)], &off, &[], 4).moved, 0);
    }

    /// The same world, tick and spots move the same crumbs the same way; another tick rolls other dice.
    #[test]
    fn the_rumble_repeats_exactly() {
        let run = |tick: u64| {
            let (mut w, mut sim) = ledge();
            let r = sim.rumble(&mut w, &[(114.0, 199.0)], &RULE, &[], tick);
            (
                r.ends,
                (0..256).map(|x| w.get_cell(x, 198)).collect::<Vec<u8>>(),
            )
        };
        assert_eq!(run(8), run(8));
        assert_ne!(run(8).0, run(12).0, "a different tick shakes differently");
    }

    /// Crumbs only move into air: one boxed in by rock, crumbs and water stays; one beside air moves at most
    /// `step_px`; nothing moves into a player's box; crumbs outside the radius are left alone.
    #[test]
    fn only_into_air_within_the_step_and_the_radius() {
        let mut w = floor_world();
        let water = Material::Water as u8;
        w.set_cell(100, 239, DIRT | LOOSE); // walled in: rock left, water right
        w.set_cell(99, 239, Material::Stone as u8);
        w.set_cell(101, 239, water);
        w.set_cell(30, 239, DIRT | LOOSE); // in reach, beside a player's box on both sides
        w.set_cell(200, 239, DIRT | LOOSE); // out of reach (spot at 60)
        let mut sim = Sim::new(w.size());
        for x in [100, 30, 200] {
            sim.pixel_written(x, 239, DIRT | LOOSE);
        }
        let boxed = [
            Obstacle {
                id: 0,
                x: 26,
                y: 220,
                w: 4,
                h: 20,
            },
            Obstacle {
                id: 1,
                x: 31,
                y: 220,
                w: 4,
                h: 20,
            },
        ];
        for tick in (4..400).step_by(4) {
            sim.rumble(
                &mut w,
                &[(60.0, 239.0)],
                &RumbleRule {
                    step_px: 2,
                    radius_px: 80.0,
                },
                &boxed,
                tick,
            );
        }
        assert!(is_loose(w.get_cell(100, 239)) && w.get_cell(101, 239) == water);
        assert!(is_loose(w.get_cell(30, 239)), "never into a player's box");
        assert!(is_loose(w.get_cell(200, 239)), "out of reach");
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 3);
    }

    /// Fix run 15 (E-0082): `far_px` is how far the furthest crumb that moved was from the mining point (12.0 px: a
    /// crumb at pixel (72, 239), centre 72.5, from a spot at (60.5, 239.5)); a crumb past the radius never moves.
    #[test]
    fn far_px_is_the_furthest_moved_crumb() {
        let mut w = floor_world();
        w.set_cell(72, 239, DIRT | LOOSE); // 12 px from the spot: in reach of 16
        w.set_cell(90, 239, DIRT | LOOSE); // 30 px: out of reach
        let mut sim = Sim::new(w.size());
        for x in [72, 90] {
            sim.pixel_written(x, 239, DIRT | LOOSE);
        }
        let rule = RumbleRule {
            step_px: 2,
            radius_px: 16.0,
        };
        let r = sim.rumble(&mut w, &[(60.5, 239.5)], &rule, &[], 4);
        assert_eq!((r.moved, r.far_px), (1, 12.0));
        assert!(is_loose(w.get_cell(90, 239)), "out of reach: never moved");
    }
}
