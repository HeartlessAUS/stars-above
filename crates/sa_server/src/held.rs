//! # Held generated sand: "fixed until disturbed" (Hearty's Q-0019 answer; I-0067 option 2)
//!
//! **What it's for.** The planet generator writes its sand pockets HELD (`sa_world::HELD`): the sand stays put
//! like rock, so a new world starts still (no cave sandfalls running for minutes after it loads; review V-0010, L6)
//! and caves keep their sand ceilings. Held sand is still sand: it digs, vacuums and counts as sand.
//!
//! **When it lets go.** A held pixel becomes plain sand (and falls) when a **change** happens within `disturb_px`
//! of it (in any direction, diagonals included: a square). A change is:
//! - a player's dig, place, pour or vacuum (collected in `Server::move_players_and_edit`);
//! - a piece breaking off, a piece's footprint covering held sand or pushing anything aside, or a piece being
//!   crushed out of a player's box (collected by `Crumble` in its `disturbed` list).
//!
//! Sand that falls does NOT count by default, so digging into a sand ceiling drops only the sand near the dig and
//! the cave keeps the rest. With `held_spreads` on (⚠), every pixel the simulation moves counts as a change too:
//! one dig can then bring a whole pocket down, pixel by pixel (the old cave sandfalls).
//!
//! **The switch.** `held_sand` off lets every held pixel in the world go at once (today's behaviour before Q-0019).
//!
//! **How "within `disturb_px`" is found.** One search outwards from all the changed pixels together, one ring of
//! pixels per step, at most `disturb_px` steps (each pixel looked at once, however many changes are near it). So a
//! piece breaking off (thousands of pixels) costs about its own area plus a `disturb_px` border, not thousands of
//! separate squares.

use crate::Server;
use sa_sim::{PixelMask, Sim};
use sa_world::{CHUNK_PX, HELD, World, is_held};
use std::collections::{BTreeSet, HashMap, VecDeque};

impl Server {
    /// End of the tick: let go of the held sand near every change this tick (players' edits, pieces). Does nothing
    /// while `held_sand` is off (then nothing is held any more).
    pub(crate) fn let_go_held_near_changes(&mut self) {
        let mut changes = std::mem::take(&mut self.held_changes);
        changes.extend(self.crumble.take_disturbed());
        if !self.tuning.held_sand || changes.is_empty() {
            return;
        }
        let reach = self.tuning.disturb_px;
        let_go_near(
            &mut self.world,
            &mut self.sim,
            &changes,
            reach,
            &mut self.dirty,
        );
    }

    /// The `held_sand` switch went off: every held pixel in the world becomes plain sand now.
    pub(crate) fn let_go_all_held(&mut self) {
        let_go_all(&mut self.world, &mut self.sim, &mut self.dirty);
    }
}

/// Let go of every held pixel within `reach` px (a square) of any pixel in `changes`: it becomes plain sand, the
/// simulation wakes round it and its chunk goes out to the clients. Returns how many pixels were let go.
///
/// WHY the look at chunks first: most changes happen nowhere near generated sand (test benches, the surface, a
/// piece breaking off in rock). A change whose chunk and 8 neighbours hold no held byte at all is dropped before
/// the search (`reach` is at most 64 px, one chunk), so that case costs one scan of a few chunks' bytes.
pub(crate) fn let_go_near(
    world: &mut World,
    sim: &mut Sim,
    changes: &[(i64, i64)],
    reach: i64,
    dirty: &mut BTreeSet<(i64, i64)>,
) -> usize {
    let height = world.size().height_px();
    let changes = changes_near_held(world, changes);
    let mut seen = PixelMask::new(world.size());
    let mut queue: VecDeque<(i64, i64, i64)> = VecDeque::new();
    for (x, y) in changes {
        if (0..height).contains(&y) && !seen.contains(x, y) {
            seen.insert(x, y);
            queue.push_back((x, y, 0));
        }
    }
    let mut let_go = 0;
    while let Some((x, y, steps)) = queue.pop_front() {
        if let_go_one(world, sim, x, y, dirty) {
            let_go += 1;
        }
        if steps >= reach {
            continue;
        }
        // WHY all 8 neighbours: one step diagonally counts as one pixel away, so `reach` steps cover a square.
        for (dx, dy) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let (nx, ny) = (x + dx, y + dy);
            if (0..height).contains(&ny) && !seen.contains(nx, ny) {
                seen.insert(nx, ny);
                queue.push_back((nx, ny, steps + 1));
            }
        }
    }
    let_go
}

/// The changes whose chunk, or a chunk next to it, holds any held sand (see [`let_go_near`]).
fn changes_near_held(world: &World, changes: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let size = world.size();
    let (cxs, cys) = (size.chunks_x as i64, size.chunks_y as i64);
    let mut holds: HashMap<(i64, i64), bool> = HashMap::new();
    let mut chunk_holds = |cx: i64, cy: i64| {
        if !(0..cys).contains(&cy) {
            return false;
        }
        let key = (cx.rem_euclid(cxs), cy);
        *holds
            .entry(key)
            .or_insert_with(|| world.chunk_cells(key.0, key.1).iter().any(|&c| is_held(c)))
    };
    changes
        .iter()
        .copied()
        .filter(|&(x, y)| {
            let (cx, cy) = (x.div_euclid(CHUNK_PX), y.div_euclid(CHUNK_PX));
            (-1..=1).any(|dy| (-1..=1).any(|dx| chunk_holds(cx + dx, cy + dy)))
        })
        .collect()
}

/// Let go of every held pixel in the world (the `held_sand` switch went off). Returns how many.
pub(crate) fn let_go_all(
    world: &mut World,
    sim: &mut Sim,
    dirty: &mut BTreeSet<(i64, i64)>,
) -> usize {
    let size = world.size();
    let mut let_go = 0;
    for cy in 0..size.chunks_y as i64 {
        for cx in 0..size.chunks_x as i64 {
            // Most chunks hold no sand at all: one quick look at the chunk's bytes first.
            if !world.chunk_cells(cx, cy).iter().any(|&c| is_held(c)) {
                continue;
            }
            for y in cy * CHUNK_PX..(cy + 1) * CHUNK_PX {
                for x in cx * CHUNK_PX..(cx + 1) * CHUNK_PX {
                    if let_go_one(world, sim, x, y, dirty) {
                        let_go += 1;
                    }
                }
            }
        }
    }
    let_go
}

/// If (x, y) is held sand, make it plain sand (clear both flag bits) and wake the simulation round it.
fn let_go_one(
    world: &mut World,
    sim: &mut Sim,
    x: i64,
    y: i64,
    dirty: &mut BTreeSet<(i64, i64)>,
) -> bool {
    let cell = world.get_cell(x, y);
    if !is_held(cell) {
        return false;
    }
    world.set_cell(x, y, cell & !HELD);
    sim.wake_around(x, y);
    dirty.insert(world.chunk_of(x, y));
    true
}

/// A copy of the bytes of the chunks the simulation is about to step (for `held_spreads`: which pixels moved).
pub(crate) struct Before {
    chunks: Vec<((i64, i64), Vec<u8>)>,
}

/// Copy the bytes of every chunk the simulation will look at this tick.
pub(crate) fn snapshot(world: &World, sim: &Sim) -> Before {
    Before {
        chunks: sim
            .active_chunks()
            .into_iter()
            .map(|(cx, cy)| ((cx, cy), world.chunk_cells(cx, cy).to_vec()))
            .collect(),
    }
}

/// Every pixel of those chunks whose byte is different now (what the simulation moved).
pub(crate) fn moved_since(world: &World, before: &Before) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for &((cx, cy), ref old) in &before.chunks {
        let now = world.chunk_cells(cx, cy);
        if now.len() != old.len() {
            continue; // an empty chunk got its first pixels or the other way round: not a sand move
        }
        for (i, (a, b)) in old.iter().zip(now).enumerate() {
            if a != b {
                let (lx, ly) = (i as i64 % CHUNK_PX, i as i64 / CHUNK_PX);
                out.push((cx * CHUNK_PX + lx, cy * CHUNK_PX + ly));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_net::{ClientMsg, DebugCmd, PlayerInput};
    use sa_world::{Material, generate};

    const HELD_SAND: u8 = Material::Sand as u8 | HELD;

    /// A cave under a held (generated) sand ceiling: dirt 200..208, held sand 208..240, air 240..300 over x 160..480,
    /// dirt floor from 300. Returns the world.
    fn cave_under_sand() -> World {
        let mut w = flat_world();
        for y in 208..300 {
            for x in 160..480 {
                w.set_cell(x, y, if y < 240 { HELD_SAND } else { 0 });
            }
        }
        w
    }

    /// Held sand pixels in x0..x1 × y0..y1.
    fn held_in(w: &World, x0: i64, y0: i64, x1: i64, y1: i64) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| is_held(w.get_cell(x, y)))
            .count()
    }

    /// Hearty's Q-0019 test: a player digs one block out of a generated sand ceiling from below. Only sand within
    /// `disturb_px` of what was dug lets go and falls; the rest of the ceiling holds, like rock.
    #[test]
    fn a_dig_under_a_generated_sand_ceiling_drops_only_the_sand_near_it() {
        let mut s = Server::new(cave_under_sand());
        s.add_player(0, 300.0, 278.0); // standing on the cave floor
        let before = held_in(s.world(), 160, 208, 480, 240);
        let dig = PlayerInput {
            dig: true,
            aim_x: 300.0, // the block cell x 296..304, y 232..240: the ceiling's bottom row, over the head
            aim_y: 236.0,
            ..Default::default()
        };
        s.handle(ClientMsg::Input(0, dig));
        for _ in 0..90 {
            s.tick();
        }
        s.handle(ClientMsg::Input(0, PlayerInput::default()));
        for _ in 0..300 {
            s.tick();
        }
        // The mined cell plus its 2 px of chips, plus disturb_px (8) all round: x 286..314, y 222..250.
        let (x0, y0, x1, y1) = (296 - 2 - 8, 232 - 2 - 8, 304 + 2 + 8, 240 + 2 + 8);
        let far = held_in(s.world(), 160, 208, 480, 240) - held_in(s.world(), x0, y0, x1, y1);
        let far_before = before - held_in(&cave_under_sand(), x0, y0, x1, y1);
        assert_eq!(far, far_before, "held sand farther away is all still held");
        let near_now = held_in(s.world(), x0, y0, x1, y1);
        assert!(
            near_now < held_in(&cave_under_sand(), x0, y0, x1, y1),
            "some let go near the dig"
        );
        let fallen = (240..300)
            .flat_map(|y| (160..480).map(move |x| (x, y)))
            .filter(|&(x, y)| s.world().get(x, y) == Material::Sand)
            .count();
        assert!(fallen > 0, "the let-go sand fell into the cave");
        assert!(
            fallen <= ((x1 - x0) * (y1 - y0)) as usize,
            "only the sand near the dig fell: {fallen}"
        );
    }

    /// Switched off (today's behaviour before Q-0019), the same ceiling all falls.
    #[test]
    fn switching_held_sand_off_lets_all_of_it_go() {
        let mut s = Server::new(cave_under_sand());
        s.handle(ClientMsg::Debug(DebugCmd::HeldSand(false)));
        assert_eq!(held_in(s.world(), 0, 0, 1024, 512), 0);
        for _ in 0..120 {
            s.tick();
        }
        assert!(held_in(s.world(), 160, 208, 480, 240) == 0);
        let in_cave = (240..300)
            .flat_map(|y| (160..480).map(move |x| (x, y)))
            .filter(|&(x, y)| s.world().get(x, y) == Material::Sand)
            .count();
        assert!(in_cave > 5000, "the ceiling fell: {in_cave} px in the cave");
    }

    /// Spike 1 bridge T2: the same switch through the settings table's `Set` lets the sand go too (the row's `after`
    /// effect fires as it did for the old command), and the two worlds stay identical tick for tick.
    #[test]
    fn switching_held_sand_off_through_set_does_the_same() {
        let mut old = Server::new(cave_under_sand());
        let mut new = Server::new(cave_under_sand());
        old.handle(ClientMsg::Debug(DebugCmd::HeldSand(false)));
        new.handle(ClientMsg::Debug(DebugCmd::Set {
            key: "held_sand".into(),
            value: sa_net::TuneValue::Bool(false),
        }));
        assert_eq!(held_in(new.world(), 0, 0, 1024, 512), 0, "all let go");
        for _ in 0..60 {
            old.tick();
            new.tick();
        }
        assert_eq!(old.world().fingerprint(), new.world().fingerprint());
    }

    /// With "loosening spreads with falling sand" on, sand falling past held sand lets it go too: one dig brings the
    /// whole ceiling down (the old cave sandfall, pixel by pixel).
    #[test]
    fn spreading_on_brings_the_whole_ceiling_down() {
        let mut s = Server::new(cave_under_sand());
        s.handle(ClientMsg::Debug(DebugCmd::HeldSpreads(true)));
        let mut changes = vec![(300, 239)];
        let mut dirty = BTreeSet::new();
        let_go_near(&mut s.world, &mut s.sim, &changes, 8, &mut dirty);
        changes.clear();
        for _ in 0..1200 {
            s.tick();
        }
        assert!(
            held_in(s.world(), 160, 208, 480, 240) < 200,
            "most of the ceiling came down: {} held",
            held_in(s.world(), 160, 208, 480, 240)
        );
    }

    /// The search covers a square of `reach` round each change, diagonals included, and nothing farther.
    #[test]
    fn let_go_near_covers_a_square_of_reach_round_the_changes() {
        let mut w = flat_world();
        for y in 100..140 {
            for x in 100..140 {
                w.set_cell(x, y, HELD_SAND);
            }
        }
        let mut sim = Sim::new(w.size());
        let mut dirty = BTreeSet::new();
        let n = let_go_near(&mut w, &mut sim, &[(120, 120)], 3, &mut dirty);
        assert_eq!(n, 49, "7 × 7");
        assert_eq!(held_in(&w, 117, 117, 124, 124), 0);
        assert_eq!(held_in(&w, 100, 100, 140, 140), 1600 - 49);
        assert_eq!(w.get_cell(117, 117), Material::Sand as u8, "plain sand now");
        assert!(!dirty.is_empty() && sim.active_count() > 0);
    }

    /// The generator holds its sand pockets, and nothing else (Q-0019).
    #[test]
    fn the_generator_writes_its_sand_held() {
        let w = generate(1, sa_world::WorldSize::SPIKE0);
        let (mut held, mut plain_sand, mut other_held) = (0, 0, 0);
        for cy in 0..w.size().chunks_y as i64 {
            for cx in 0..w.size().chunks_x as i64 {
                for &c in w.chunk_cells(cx, cy) {
                    match (Material::from_u8(c), is_held(c)) {
                        (Material::Sand, true) => held += 1,
                        (Material::Sand, false) => plain_sand += 1,
                        (_, true) => other_held += 1,
                        _ => {}
                    }
                }
            }
        }
        assert!(held > 10_000, "seed 1 has sand pockets: {held}");
        assert_eq!((plain_sand, other_held), (0, 0));
    }
}
