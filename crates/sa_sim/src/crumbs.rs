//! Crumbs (idea I-0059, decided in Q-0016: A1 settle as loose pixels, C1 built in M3).
//!
//! 1. **Finding strays** ([`loosen_strays`]): after mining removes pixels, each solid pixel next to a removed one is
//!    the start of a small search (a "flood fill") over the solid pixels it touches. If the search finds at most
//!    `crumb_max_px` pixels and nothing else to hold on to, that island is cut loose: its pixels get the LOOSE flag
//!    and fall like sand. The search stops as soon as it passes the limit, so it costs a few dozen pixel reads.
//!    Touching means sharing a side; with `crumb_diagonal_holds` on, a shared corner also counts. Anything
//!    touching bedrock is anchored and never cut loose.
//! 2. **Falling** happens in motion.rs, in the pixel grid like sand (not as free-flying particles: for pixels that
//!    just drop it looks the same and costs far less; flying particles wait for explosions and the M4 crumble).
//! 3. **Packing or fading** ([`crumb_pass`], every `crumb_check_ticks`): in each chunk holding crumbs, each 8×8 block
//!    cell is checked. Crumbs that have landed are counted per material: landed means the column under the crumb
//!    reaches still ground through nothing but crumbs and sand (outside review WS-02: a crumb resting on a falling
//!    crumb, a player's head or a falling piece hasn't landed, so nothing is firmed in mid-air). If one
//!    material has at least `pack_px` of 64, and no player is in the cell, the cell packs: its landed crumbs are
//!    firmed where they lie (no longer loose; Hearty, Q-0019). The old rule, `pack_fills_cell` (⚠ makes pixels),
//!    also fills the cell's air and water with the material.
//!    Otherwise each landed crumb fades with a small chance, chosen so that crumbs last `crumb_fade_s` on average.
//!    Only materials with `crumbs_fade` fade (sand is meant to be loose, and is never marked LOOSE anyway).
//!    **Only mining crumbs fade** (M4 slice 3, `only_mining_crumbs_fade`, on by default): step 1 marks the crumbs it
//!    makes in the simulation's `fades` set, the bit moves with the crumb as it falls, and only marked crumbs can
//!    fade. Rubble from a piece settling back into pixels, debris particles that landed, crumbs a piece crushed and
//!    poured crumbs are never marked: they only pack. WHY: they are the world's own rock, and nothing may be lost.
//! 4. **Mining crumbs** (background walls part B, plan G-0039): with `mining.drops_crumbs` on, EVERY mined pixel stays
//!    where it was cut as a marked crumb (`sa_server` `edit.rs`). A cell holding marked crumbs packs only after it has
//!    stayed ready for the server's pack wait ([`pack_wait_over`], `Sim::set_mining_crumb_rules`), and while
//!    collection is on marked crumbs never fade: they wait to be packed or collected (assumption A-bg2). A loose crumb
//!    never holds a stray island up ([`holds`]).

use crate::{Obstacle, PixelMask, Sim, SimTuning};
use sa_world::{
    BLOCK_PX, Behaviour, CHUNK_PX, ID_MASK, LOOSE, Material, MaterialTable, World, is_loose,
    noise::hash01,
};
use std::collections::{BTreeSet, VecDeque};

/// Salt for the "does this crumb fade now?" dice, so it doesn't line up with other random choices.
const FADE_SALT: u64 = 0xc0ff_ee00;

/// See the file header, step 1. Returns the chunks that changed.
pub(crate) fn loosen_strays(
    sim: &mut Sim,
    world: &mut World,
    table: &MaterialTable,
    t: &SimTuning,
    removed: &[(i64, i64)],
) -> BTreeSet<(i64, i64)> {
    let mut changed = BTreeSet::new();
    if !t.crumbs || t.crumb_max_px == 0 {
        return changed;
    }
    for &(x, y) in removed {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(island) = small_island(world, t, x + dx, y + dy) else {
                    continue;
                };
                for (ix, iy) in island {
                    let cell = world.get_cell(ix, iy);
                    // Only solid, normally-still materials need the flag (sand already falls by itself).
                    let m = Material::from_u8(cell);
                    let still = table.kind(cell) == Behaviour::Static;
                    if m.is_breakable() && still && !is_loose(cell) {
                        world.set_cell(ix, iy, cell | LOOSE);
                        sim.wake_around(ix, iy);
                        changed.insert(world.chunk_of(ix, iy));
                        if let Some(i) = sim.index_of_pixel(ix, iy) {
                            sim.crumb_chunks.insert(i);
                        }
                        sim.fades.insert(ix, iy); // a mining crumb: it may fade (M4 slice 3, see step 3)
                    }
                }
            }
        }
    }
    changed
}

/// If (x, y) is solid and part of an island of at most `crumb_max_px` solid pixels (touching no bedrock), return
/// the island's pixels. Otherwise None.
fn small_island(world: &World, t: &SimTuning, x: i64, y: i64) -> Option<Vec<(i64, i64)>> {
    if !holds(world, x, y) {
        return None;
    }
    let width = world.size().width_px();
    let key = |x: i64, y: i64| (x.rem_euclid(width), y);
    let mut seen = BTreeSet::from([key(x, y)]);
    let mut queue = VecDeque::from([(x, y)]);
    let mut island = Vec::new();
    let sides: &[(i64, i64)] = if t.crumb_diagonal_holds {
        &[
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ]
    } else {
        &[(1, 0), (-1, 0), (0, 1), (0, -1)]
    };
    while let Some((px, py)) = queue.pop_front() {
        if !world.get(px, py).is_breakable() {
            return None; // touches bedrock: anchored
        }
        island.push((px, py));
        if island.len() > t.crumb_max_px {
            return None; // too big to be a crumb (M4's support rule handles big pieces)
        }
        for (dx, dy) in sides {
            let (nx, ny) = (px + dx, py + dy);
            if holds(world, nx, ny) && seen.insert(key(nx, ny)) {
                queue.push_back((nx, ny));
            }
        }
    }
    Some(island)
}

/// Can pixel (x, y) hold its neighbours up: is it solid and NOT a loose crumb? WHY not a crumb (G-0039 part B):
/// every mined pixel now stays where it was cut as a loose crumb, and a crumb holds nothing up (it falls like sand);
/// counted as solid it would join the stray island next to it and make it too big to fall, leaving it hanging in the
/// air once the crumbs fell away.
fn holds(world: &World, x: i64, y: i64) -> bool {
    let c = world.get_cell(x, y);
    Material::from_u8(c).is_solid() && !is_loose(c)
}

/// See the file header, step 3. Returns the chunks that changed.
pub(crate) fn crumb_pass(
    sim: &mut Sim,
    world: &mut World,
    table: &MaterialTable,
    t: &SimTuning,
    obstacles: &[Obstacle],
    tick: u64,
) -> BTreeSet<(i64, i64)> {
    let mut changed = BTreeSet::new();
    drop_stale_fade_marks(sim, world);
    // Chance per check that a landed crumb fades, so that on average it lasts crumb_fade_s seconds.
    let check_s = t.crumb_check_ticks.max(1) as f64 / 60.0;
    let fade_chance = if t.crumb_fade_s > 0.0 {
        (check_s / t.crumb_fade_s).min(1.0)
    } else {
        0.0 // 0 = never fade
    };
    let width = world.size().width_px();
    let list: Vec<usize> = sim.crumb_chunks.iter().copied().collect();
    for i in list {
        let (cx, cy) = sim.coords(i);
        let mut any_left = false;
        for by in 0..CHUNK_PX / BLOCK_PX {
            for bx in 0..CHUNK_PX / BLOCK_PX {
                let (x0, y0) = (cx * CHUNK_PX + bx * BLOCK_PX, cy * CHUNK_PX + by * BLOCK_PX);
                let cell = BlockCell { x0, y0 };
                let ground = Ground {
                    world,
                    table,
                    pieces: &sim.pieces,
                    obstacles,
                };
                let landed = cell.landed_crumbs(&ground, &mut any_left);
                if landed.is_empty() {
                    sim.pack_waits.remove(&(x0, y0)); // nothing landed here now: no wait carries over
                    continue;
                }
                let player_inside = obstacles
                    .iter()
                    .any(|o| o.overlaps(x0, y0, x0 + BLOCK_PX, y0 + BLOCK_PX, width));
                match most_common(&landed) {
                    (id, n) if n >= t.pack_px && !player_inside => {
                        // Mining crumbs (G-0039 part B): a cell holding them waits a while before it packs.
                        if !pack_wait_over(sim, (x0, y0), &landed, tick) {
                            continue;
                        }
                        if t.pack_fills_cell {
                            cell.pack(world, table, id, sim, &mut changed)
                        } else {
                            firm(world, &landed, sim, &mut changed)
                        }
                    }
                    _ => {
                        sim.pack_waits.remove(&(x0, y0)); // not ready (any more): a wait starts again later
                        fade(
                            world,
                            table,
                            &landed,
                            fade_chance,
                            tick,
                            t,
                            sim,
                            &mut changed,
                        )
                    }
                }
            }
        }
        if !any_left {
            sim.crumb_chunks.remove(&i);
            forget_waits_in(sim, (cx, cy));
        }
    }
    changed
}

/// Mining crumbs (background walls part B, plan G-0039 step 10; Hearty: "if enough crumbs land in the same area, they
/// settle after a while"). May the block cell at `at` (top-left pixel), ready to pack now, pack? Cells without a
/// mining crumb, or with `pack_after_ticks` 0, pack at once (the old rule, so rubble packs as before). A cell with
/// mining crumbs packs only once it has stayed ready for `pack_after_ticks`. WHY wait: every mined pixel now stays
/// where it was cut as a crumb, so a block being mined is a cell full of landed crumbs: packing at once would firm it
/// again under the player's cursor, and a block mined at arm's length would set before the player could walk over
/// and collect it.
fn pack_wait_over(sim: &mut Sim, at: (i64, i64), landed: &[(i64, i64, u8)], tick: u64) -> bool {
    let mining = landed.iter().any(|&(x, y, _)| sim.fades.contains(x, y));
    if sim.pack_after_ticks == 0 || !mining {
        sim.pack_waits.remove(&at);
        return true;
    }
    let since = *sim.pack_waits.entry(at).or_insert(tick);
    if tick.saturating_sub(since) >= sim.pack_after_ticks {
        sim.pack_waits.remove(&at);
        return true;
    }
    false
}

/// Forget the pack waits of chunk (cx, cy): it holds no crumb any more.
fn forget_waits_in(sim: &mut Sim, (cx, cy): (i64, i64)) {
    if sim.pack_waits.is_empty() {
        return;
    }
    let width = sim.chunks_x * CHUNK_PX;
    sim.pack_waits.retain(|&(x, y), _| {
        (
            x.rem_euclid(width).div_euclid(CHUNK_PX),
            y.div_euclid(CHUNK_PX),
        ) != (cx, cy)
    });
}

/// Drop every "may fade" mark on a pixel that isn't loose any more (outside review WS-03, rule 1: a mark only ever
/// sits on a crumb). Catches every writer that didn't call `Sim::pixel_written`, and stale marks in old saves.
/// Costs one look per marked crumb, every crumb pass.
fn drop_stale_fade_marks(sim: &mut Sim, world: &World) {
    if sim.fades.is_empty() {
        return;
    }
    for (x, y) in sim.fades.pixels() {
        if !is_loose(world.get_cell(x, y)) {
            sim.fades.remove(x, y);
        }
    }
}

/// One 8×8 block cell of the grid (top-left pixel).
struct BlockCell {
    x0: i64,
    y0: i64,
}

/// What a crumb can come to rest on, for "has it landed?" (outside review WS-02).
struct Ground<'a> {
    world: &'a World,
    table: &'a MaterialTable,
    /// Falling pieces' pixels this tick: solid to sand, but they move, so never ground.
    pieces: &'a PixelMask,
    /// Players' boxes: crumbs rest on heads, but heads move, so never ground.
    obstacles: &'a [Obstacle],
}

impl Ground<'_> {
    /// Has the crumb at (x, y) landed? Walk down its column from the pixel below: still ground (rock, or sand that is
    /// held or fixed) means yes; another crumb or loose sand means look further down; air, water, a falling piece or
    /// a player's box means no: temporary support never counts.
    ///
    /// WHY walk instead of looking one pixel down (outside review WS-02): a crumb counted as solid ground, so a clump
    /// of crumbs that was falling, or resting on a head or a piece, was firmed into rock in mid-air.
    /// WHY give up after a chunk's height (64 px) of crumbs and sand and say yes: a loose column that deep is resting
    /// on something, and crumbs on a deep dune then pack and fade as they always did; it also bounds the cost.
    fn under_is_ground(&self, x: i64, y: i64) -> bool {
        let width = self.world.size().width_px();
        for below in y + 1..=y + CHUNK_PX {
            let c = self.world.get_cell(x, below);
            let on_something_moving = self.pieces.contains(x, below)
                || self.obstacles.iter().any(|o| o.contains(x, below, width));
            if c == 0 || on_something_moving {
                return false;
            }
            match self.table.kind(c) {
                Behaviour::Static => return true,
                Behaviour::Powder => continue,
                Behaviour::Liquid => return false,
            }
        }
        true
    }
}

impl BlockCell {
    /// Every pixel of the cell.
    fn pixels(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        (0..BLOCK_PX).flat_map(move |dy| (0..BLOCK_PX).map(move |dx| (self.x0 + dx, self.y0 + dy)))
    }

    /// The crumbs in this cell that have landed (see [`Ground::under_is_ground`]), as (x, y, byte). Sets `any_left` if
    /// the cell holds any crumb at all (landed or still falling).
    fn landed_crumbs(&self, ground: &Ground, any_left: &mut bool) -> Vec<(i64, i64, u8)> {
        let mut out = Vec::new();
        for (x, y) in self.pixels() {
            let c = ground.world.get_cell(x, y);
            if is_loose(c) {
                *any_left = true;
                if ground.under_is_ground(x, y) {
                    out.push((x, y, c));
                }
            }
        }
        out
    }

    /// Fill the cell with a solid block of material `id`: crumbs, air and water become the material; anything
    /// solid and still that was already there stays. ⚠ Makes pixels: only with `pack_fills_cell` on (the M3 rule).
    fn pack(
        &self,
        world: &mut World,
        table: &MaterialTable,
        id: u8,
        sim: &mut Sim,
        changed: &mut BTreeSet<(i64, i64)>,
    ) {
        for (x, y) in self.pixels() {
            let c = world.get_cell(x, y);
            let replace = c == 0 || is_loose(c) || table.kind(c) == Behaviour::Liquid;
            if replace && world.set_cell(x, y, id) {
                // ⚠ this MAKES pixels (and may cover water): the ledger says so (Spike 1 M0).
                sim.ledger[(c & ID_MASK) as usize] -= 1;
                sim.ledger[(id & ID_MASK) as usize] += 1;
                sim.fades.remove(x, y);
                sim.wake_around(x, y);
                changed.insert(world.chunk_of(x, y));
            }
        }
    }
}

/// The material id with the most landed crumbs, and how many.
fn most_common(landed: &[(i64, i64, u8)]) -> (u8, usize) {
    let mut counts = [0usize; 64];
    for &(_, _, c) in landed {
        counts[(c & ID_MASK) as usize] += 1;
    }
    let (id, n) = counts
        .iter()
        .enumerate()
        .max_by_key(|(id, n)| (**n, std::cmp::Reverse(*id)))
        .unwrap_or((0, &0));
    (id as u8, *n)
}

/// Packing, the default way (Hearty, Q-0019; review V-0010, M1): every landed crumb in the cell is firmed where it
/// lies (its LOOSE flag cleared), whatever its material. Nothing is filled in, so no pixel is made or lost. WHY not
/// fill the cell: the old rule turned the cell's air and water into the material, a whole block out of 48 crumbs.
fn firm(
    world: &mut World,
    landed: &[(i64, i64, u8)],
    sim: &mut Sim,
    changed: &mut BTreeSet<(i64, i64)>,
) {
    for &(x, y, c) in landed {
        sim.fades.remove(x, y); // firm ground never fades
        if world.set_cell(x, y, c & !LOOSE) {
            sim.wake_around(x, y);
            changed.insert(world.chunk_of(x, y));
        }
    }
}

/// Each landed crumb of a fading material disappears with chance `chance`. With `only_mining_crumbs_fade` on (the
/// default, M4 slice 3), only crumbs that mining cut loose can (the `fades` set, see [`Sim`]): settle rubble and
/// landed debris particles are the world's own rock and must never vanish.
#[allow(clippy::too_many_arguments)]
fn fade(
    world: &mut World,
    table: &MaterialTable,
    landed: &[(i64, i64, u8)],
    chance: f64,
    tick: u64,
    t: &SimTuning,
    sim: &mut Sim,
    changed: &mut BTreeSet<(i64, i64)>,
) {
    for &(x, y, c) in landed {
        let mining = sim.fades.contains(x, y);
        let may_fade =
            (!t.only_mining_crumbs_fade || mining) && !(sim.keep_mining_crumbs && mining); // A-bg2 (G-0039 part B): kept while they can be collected
        if may_fade
            && table.get(Material::from_u8(c)).crumbs_fade
            && hash01(tick ^ FADE_SALT, x, y) < chance
        {
            world.set_cell(x, y, 0);
            sim.ledger[(c & ID_MASK) as usize] -= 1; // faded away on purpose: the server's ledger (Spike 1 M0)
            sim.fades.remove(x, y);
            sim.wake_around(x, y); // whatever rested on it may fall now
            changed.insert(world.chunk_of(x, y));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_world::{count, fill, floor_world};
    use crate::{Sim, SimTuning};
    use sa_world::{LOOSE, Material, MaterialTable, World, is_loose};

    const DIRT: u8 = Material::Dirt as u8;

    fn run(sim: &mut Sim, w: &mut World, t: &SimTuning, ticks: std::ops::Range<u64>) {
        let table = MaterialTable::builtin();
        for tick in ticks {
            sim.step(w, &table, t, &[], tick);
            if tick % t.crumb_check_ticks == 0 {
                sim.crumb_pass(w, &table, t, &[], tick);
            }
        }
    }

    #[test]
    fn a_tiny_island_left_by_mining_becomes_loose_and_falls() {
        let mut w = floor_world();
        fill(&mut w, 100, 100, 108, 108, DIRT); // a block hanging in the air…
        fill(&mut w, 108, 103, 110, 105, DIRT); // …with a 2×2 nub on its right side
        // Mine the block away (as edit.rs would), then tell the sim which pixels went.
        let removed: Vec<(i64, i64)> = (100..108)
            .flat_map(|y| (100..108).map(move |x| (x, y)))
            .collect();
        for &(x, y) in &removed {
            w.set(x, y, Material::Air);
        }
        let t = SimTuning::default();
        let mut sim = Sim::new(w.size());
        let changed = sim.loosen_strays(&mut w, &MaterialTable::builtin(), &t, &removed);
        assert!(!changed.is_empty());
        assert_eq!(
            count(&w, 108, 103, 110, 105, |c| c == DIRT | LOOSE),
            4,
            "the nub is loose"
        );
        run(&mut sim, &mut w, &t, 1..200);
        assert_eq!(
            count(&w, 0, 230, 256, 240, |c| c == DIRT | LOOSE),
            4,
            "and lies on the floor"
        );
    }

    #[test]
    fn islands_bigger_than_the_limit_or_on_bedrock_stay_put() {
        let mut w = floor_world();
        fill(&mut w, 50, 50, 55, 51, DIRT); // a 5-px island: one more than the limit
        fill(&mut w, 70, 239, 72, 240, DIRT); // 2 px resting on... stone floor (solid: part of the floor's island)
        w.set(30, 30, Material::Bedrock); // a dirt pixel stuck to a bedrock pixel: anchored
        w.set(31, 30, Material::Dirt);
        let t = SimTuning::default();
        let mut sim = Sim::new(w.size());
        let table = MaterialTable::builtin();
        sim.loosen_strays(&mut w, &table, &t, &[(49, 50), (69, 238), (32, 30)]);
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 0);
        // With the limit raised to 5, the 5-px island goes.
        let five = SimTuning {
            crumb_max_px: 5,
            ..t
        };
        sim.loosen_strays(&mut w, &table, &five, &[(49, 50)]);
        assert_eq!(count(&w, 50, 50, 55, 51, is_loose), 5);
    }

    #[test]
    fn diagonal_contact_holds_only_when_switched_on() {
        let base = || {
            let mut w = floor_world();
            fill(&mut w, 100, 100, 120, 120, DIRT); // a big lump
            w.set(120, 99, Material::Dirt); // one pixel touching its top-right corner diagonally
            w
        };
        let removed = [(121, 98)];
        let off = SimTuning::default();
        let mut w = base();
        Sim::new(w.size()).loosen_strays(&mut w, &MaterialTable::builtin(), &off, &removed);
        assert!(
            is_loose(w.get_cell(120, 99)),
            "corner contact doesn't hold by default"
        );
        let on = SimTuning {
            crumb_diagonal_holds: true,
            ..off
        };
        let mut w = base();
        Sim::new(w.size()).loosen_strays(&mut w, &MaterialTable::builtin(), &on, &removed);
        assert!(
            !is_loose(w.get_cell(120, 99)),
            "with the switch on, the corner holds it"
        );
    }

    #[test]
    fn enough_landed_crumbs_pack_into_a_solid_block() {
        let mut w = floor_world();
        // 56 loose dirt pixels resting on the floor inside block cell (13, 29) = pixels 104..112 × 232..240.
        fill(&mut w, 104, 233, 112, 240, DIRT | LOOSE);
        // The old (M3) rule, now a setting: the cell's air becomes dirt too.
        let t = SimTuning {
            pack_fills_cell: true,
            ..SimTuning::default()
        };
        let mut sim = Sim::new(w.size());
        // The crumbs were placed by hand, so tell the sim which chunk holds them.
        sim.crumb_chunks
            .insert(sim.index_of_pixel(104, 233).unwrap());
        let table = MaterialTable::builtin();
        sim.crumb_pass(&mut w, &table, &t, &[], 30);
        assert_eq!(
            count(&w, 104, 232, 112, 240, |c| c == DIRT),
            64,
            "a solid dirt block"
        );
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 0);
    }

    /// V-0010 M1 (Q-0019): packing used to fill the cell's air AND water with the material, so every pack made
    /// pixels (stone +5 on seed 1). By default it now firms the crumbs where they lie and fills nothing.
    #[test]
    fn packing_firms_crumbs_where_they_lie_and_makes_no_pixels() {
        let mut w = floor_world();
        // Block cell 104..112 × 232..240: 48 crumbs in the bottom six rows, 8 water above them, 8 air on top.
        fill(&mut w, 104, 234, 112, 240, DIRT | LOOSE);
        fill(&mut w, 104, 233, 112, 234, Material::Water as u8);
        let totals = |w: &World| {
            let mut n = [0usize; 64];
            for y in 0..256 {
                for x in 0..256 {
                    n[(w.get_cell(x, y) & sa_world::ID_MASK) as usize] += 1;
                }
            }
            n
        };
        let before = totals(&w);
        let t = SimTuning::default();
        let mut sim = Sim::new(w.size());
        sim.crumb_chunks
            .insert(sim.index_of_pixel(104, 234).unwrap());
        sim.crumb_pass(&mut w, &MaterialTable::builtin(), &t, &[], 30);
        assert_eq!(totals(&w), before, "nothing made or lost");
        assert_eq!(count(&w, 104, 234, 112, 240, |c| c == DIRT), 48, "firm");
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 0);
    }

    #[test]
    fn a_player_in_the_cell_stops_packing() {
        let mut w = floor_world();
        fill(&mut w, 104, 233, 112, 240, DIRT | LOOSE);
        let t = SimTuning {
            crumb_fade_s: 0.0,
            ..SimTuning::default()
        };
        let mut sim = Sim::new(w.size());
        sim.crumb_chunks
            .insert(sim.index_of_pixel(104, 233).unwrap());
        let me = crate::Obstacle {
            id: 0,
            x: 108,
            y: 210,
            w: 10,
            h: 22 + 1,
        };
        sim.crumb_pass(&mut w, &MaterialTable::builtin(), &t, &[me], 30);
        assert_eq!(count(&w, 104, 232, 112, 240, |c| c == DIRT | LOOSE), 56);
    }

    #[test]
    fn landed_crumbs_fade_and_a_fade_time_of_zero_keeps_them() {
        let scatter = |w: &mut World| {
            for x in (20..240).step_by(10) {
                w.set_cell(x, 239, DIRT | LOOSE); // 22 lone crumbs on the floor
            }
        };
        let short = SimTuning {
            crumb_fade_s: 1.0,
            only_mining_crumbs_fade: false, // these crumbs are placed by hand, not mined: the M3 rule fades them
            ..SimTuning::default()
        };
        let mut w = floor_world();
        scatter(&mut w);
        let mut sim = Sim::new(w.size());
        sim.crumb_chunks.extend((0..4).map(|cx| 3 * 4 + cx));
        run(&mut sim, &mut w, &short, 1..601); // 10 s = 10 average lifetimes
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 0, "all faded");
        assert_eq!(sim.crumb_chunk_count(), 0, "and the chunks are forgotten");

        let never = SimTuning {
            crumb_fade_s: 0.0,
            ..SimTuning::default()
        };
        let mut w = floor_world();
        scatter(&mut w);
        let mut sim = Sim::new(w.size());
        sim.crumb_chunks.extend((0..4).map(|cx| 3 * 4 + cx));
        run(&mut sim, &mut w, &never, 1..601);
        assert_eq!(count(&w, 0, 0, 256, 256, is_loose), 22, "0 = never fade");
    }

    #[test]
    fn crumbs_of_a_material_that_does_not_fade_stay() {
        let mut w = floor_world();
        let gravel = Material::Gravel as u8 | LOOSE; // gravel: crumbs_fade = false in the built-in table
        w.set_cell(100, 239, gravel);
        let t = SimTuning {
            crumb_fade_s: 0.5,
            ..SimTuning::default()
        };
        let mut sim = Sim::new(w.size());
        sim.crumb_chunks
            .insert(sim.index_of_pixel(100, 239).unwrap());
        run(&mut sim, &mut w, &t, 1..301);
        assert_eq!(w.get_cell(100, 239), gravel);
    }

    /// M4 slice 3 (G-0015): rubble from a piece settling back into pixels must never fade (only crumbs from mining
    /// do). Mining crumbs fall from a mined ledge and fade; the same number of rubble crumbs scattered on the floor
    /// (as the server leaves them, through `add_crumb`) are all still there 10 average lifetimes later.
    #[test]
    fn rubble_never_fades_but_mining_crumbs_do() {
        let mut w = floor_world();
        let t = SimTuning {
            crumb_fade_s: 1.0,
            ..SimTuning::default()
        };
        assert!(t.only_mining_crumbs_fade, "on by default");
        let table = MaterialTable::builtin();
        let mut sim = Sim::new(w.size());
        // Mining: a 2 × 2 nub hangs off a block that is mined away.
        fill(&mut w, 100, 100, 108, 108, DIRT);
        fill(&mut w, 108, 103, 110, 105, DIRT);
        let removed: Vec<(i64, i64)> = (100..108)
            .flat_map(|y| (100..108).map(move |x| (x, y)))
            .collect();
        for &(x, y) in &removed {
            w.set(x, y, Material::Air);
        }
        sim.loosen_strays(&mut w, &table, &t, &removed);
        assert_eq!(sim.fading_crumbs(), 4, "the nub's 4 crumbs may fade");
        // Rubble: 10 lone stone crumbs on the floor, far from the nub.
        let stone = Material::Stone as u8 | LOOSE;
        for x in (150..250).step_by(10) {
            w.set_cell(x, 239, stone);
            sim.add_crumb(x, 239);
        }
        run(&mut sim, &mut w, &t, 1..601);
        assert_eq!(
            count(&w, 0, 0, 256, 240, |c| c == DIRT | LOOSE),
            0,
            "the mining crumbs fell (the bit went with them) and faded"
        );
        assert_eq!(
            count(&w, 0, 0, 256, 240, |c| c == stone),
            10,
            "every rubble crumb is still there"
        );
        // The M3 rule (switch off): rubble fades too.
        let old = SimTuning {
            only_mining_crumbs_fade: false,
            ..t
        };
        run(&mut sim, &mut w, &old, 601..1201);
        assert_eq!(count(&w, 0, 0, 256, 240, |c| c == stone), 0);
    }

    /// G-0039 part B (Hearty: "they settle after a while"): a cell of landed MINING crumbs waits `pack_after_ticks`
    /// before it packs; the same crumbs unmarked (rubble) pack at the first pass, as before.
    #[test]
    fn mining_crumbs_wait_before_packing_and_rubble_does_not() {
        let table = MaterialTable::builtin();
        let t = SimTuning::default();
        let heap = |marked: bool| {
            let mut w = floor_world();
            fill(&mut w, 104, 233, 112, 240, DIRT | LOOSE); // 56 landed crumbs in cell 104..112 × 232..240
            let mut sim = Sim::new(w.size());
            sim.set_mining_crumb_rules(120, true);
            for y in 233..240 {
                for x in 104..112 {
                    sim.set_may_fade(x, y, marked);
                }
            }
            sim.crumb_chunks
                .insert(sim.index_of_pixel(104, 233).unwrap());
            (w, sim)
        };
        let (mut w, mut sim) = heap(true);
        let loose = |w: &World| count(w, 104, 232, 112, 240, is_loose);
        sim.crumb_pass(&mut w, &table, &t, &[], 30);
        assert_eq!(loose(&w), 56, "ready, but it waits");
        assert_eq!(sim.pack_waits(), vec![(104, 232, 30)]);
        sim.crumb_pass(&mut w, &table, &t, &[], 120);
        assert_eq!(loose(&w), 56, "still waiting after 90 ticks");
        sim.crumb_pass(&mut w, &table, &t, &[], 150);
        assert_eq!(loose(&w), 0, "packed once 120 ticks had passed");
        assert!(sim.pack_waits().is_empty());
        let (mut w, mut sim) = heap(false);
        sim.crumb_pass(&mut w, &table, &t, &[], 30);
        assert_eq!(loose(&w), 0, "rubble packs at once");
    }

    /// A-bg2 (G-0039 part B): while collection is on, mining crumbs never fade; with it off they fade as before.
    #[test]
    fn kept_mining_crumbs_never_fade() {
        let table = MaterialTable::builtin();
        let scatter = |w: &mut World, sim: &mut Sim| {
            for x in (20..240).step_by(10) {
                w.set_cell(x, 239, DIRT | LOOSE);
                sim.set_may_fade(x, 239, true);
            }
            sim.crumb_chunks.extend((0..4).map(|cx| 3 * 4 + cx));
        };
        for (keep, left) in [(true, 22), (false, 0)] {
            let t = SimTuning {
                crumb_fade_s: 1.0,
                ..SimTuning::default()
            };
            let mut w = floor_world();
            let mut sim = Sim::new(w.size());
            sim.set_mining_crumb_rules(0, keep);
            scatter(&mut w, &mut sim);
            for tick in (30..601).step_by(30) {
                sim.crumb_pass(&mut w, &table, &t, &[], tick);
            }
            assert_eq!(count(&w, 0, 0, 256, 256, is_loose), left, "keep {keep}");
        }
    }

    /// G-0039 part B: a loose crumb holds nothing up, so a stray pixel beside freshly cut crumbs still falls.
    #[test]
    fn a_stray_beside_crumbs_still_falls() {
        let mut w = floor_world();
        fill(&mut w, 100, 100, 108, 108, DIRT | LOOSE); // a mined block: every pixel a crumb where it was cut
        w.set_cell(108, 104, DIRT); // one firm pixel left on its right side
        let t = SimTuning::default();
        let mut sim = Sim::new(w.size());
        sim.loosen_strays(&mut w, &MaterialTable::builtin(), &t, &[(107, 104)]);
        assert!(is_loose(w.get_cell(108, 104)), "the stray falls too");
    }
}
