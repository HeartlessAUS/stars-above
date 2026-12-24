//! Falling sand and water: one step over the awake chunks.
//!
//! For each awake chunk (bottom chunk row first), each pixel row from the bottom up, each pixel in the row
//! (left-to-right or right-to-left, alternating by tick and row):
//! - **Powder** (sand, gravel, loose crumbs): fall straight down through air (how far: [`Pass::fall_budget`]); else
//!   sink one pixel into a lighter liquid (swap); else slide one pixel diagonally down (random side first); else
//!   rest. A player's box counts as solid, so sand rests on your head.
//! - **Liquid** (water): fall straight down (the same budget); else one pixel diagonally down; else flow sideways.
//!   All of water's rules are in `motion/liquid.rs` (the water-lite boundary, G-0014).
//!
//! **Gravity (M3b):** each drop gets a fall budget per tick that follows the planet's gravity. On low-gravity
//! planets the budget is often 0: the drop then **waits** (it doesn't fall, sink or slide this tick) and keeps its
//! chunk awake, so it can't be left hanging in mid-air when the chunk goes to sleep. Water's sideways flow follows
//! gravity too (√g, water-lite G-0014; the details are in `motion/liquid.rs`). Gravity below
//! [`MIN_GRAVITY_G`] counts as that, so nothing waits for ever.
//!
//! **Players:** a player's box is solid to powder (and to water, with "push water" on). Something resting against a
//! box remembers its chunk for THAT player, and the chunk wakes when that player moves ([`Sim::player_moved`]).
//!
//! Every move swaps two pixel bytes (so material is never created or lost), marks the destination as "moved this
//! step" and wakes the chunks around both ends.

mod gap_cache;
mod liquid; // every water rule (the water-lite boundary, G-0014)
mod still_rows; // run 5b: skipping rows of water that can only stay put (same result, less time) // run 5b: the surface's gap look through cached "is it water?" bits (same result, less time)

use crate::{MIN_GRAVITY_G, Obstacle, Sim, SimTuning};
use sa_world::{Behaviour, CHUNK, CHUNK_PX, MaterialTable, World, is_loose, noise::hash01};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

/// How far down (px) [`Pass::falling_below`] looks through a column of powder for the air gap that shows it's still
/// falling. Only used on low-gravity planets, and only for a drop that would otherwise slide sideways; a falling clump
/// taller than this can still shed a few drops off its sides.
const FALLING_LOOK_PX: i64 = 16;

/// Run one step (see the file header). Returns the chunks that changed.
pub(crate) fn step(
    sim: &mut Sim,
    world: &mut World,
    table: &MaterialTable,
    t: &SimTuning,
    obstacles: &[Obstacle],
    tick: u64,
) -> BTreeSet<(i64, i64)> {
    let started = Instant::now();
    // This step's chunks: bottom row first, so things below move out of the way before things above fall. With a
    // simulation zone (Spike 1 M0, D2), far chunks that aren't due this tick are left out AND left awake: they wait
    // for their turn. Spike 1 bridge L1: sky chunks join, ordered by coordinates like the rest (sky rows after row 0,
    // going up), never by when they were stored (`sky.rs`).
    let awake: Vec<usize> = sim.awake_to_step(world);
    let (mut list, waiting): (Vec<usize>, Vec<usize>) =
        awake.into_iter().partition(|&i| sim.steps_now(i));
    list.sort_by_key(|&i| {
        let (cx, cy) = sim.coords(i);
        (-cy, cx)
    });
    let far_chunks = list.iter().filter(|&&i| sim.is_far(i)).count();
    for &i in &list {
        sim.set_awake(i, false); // asleep unless something moves in or next to it
    }
    let width = world.size().width_px();
    let mut pass = Pass {
        sim,
        world,
        table,
        t,
        obstacles,
        tick,
        width,
        changed: BTreeSet::new(),
        moved_px: 0,
        waters_aside: 0,
        current: 0,
        g: t.gravity_g.max(MIN_GRAVITY_G),
        liquid_rows: HashMap::new(),
        still_rows: 0,
        gap_rows: RefCell::new(None),
    };
    for &i in &list {
        pass.chunk(i);
    }
    let (changed, moved_px, still_rows) = (pass.changed, pass.moved_px, pass.still_rows);
    let water_aside = pass.waters_aside;
    // Spike 1 M2 (C1): a fall counter whose pixel isn't water any more (a player, a piece or a tool moved it) goes.
    if sim.water.speeds_up() {
        sim.falling.prune(world, table);
    }
    for i in std::mem::take(&mut sim.touched) {
        sim.moved[i] = [0; 64];
    }
    sim.sky.moved.clear(); // the sky's bits live only while its chunks step (`sky.rs`)
    sim.stats = crate::SimStats {
        active_chunks: list.len(),
        far_chunks,
        waiting_chunks: waiting.len(),
        moved_px,
        step_us: started.elapsed().as_micros() as u64,
        crumb_chunks: sim.crumb_chunks.len(),
        still_rows,
        water_aside,
    };
    changed
}

/// Everything one step needs, so the small functions below don't take eight arguments each.
struct Pass<'a> {
    sim: &'a mut Sim,
    world: &'a mut World,
    table: &'a MaterialTable,
    t: &'a SimTuning,
    obstacles: &'a [Obstacle],
    tick: u64,
    width: i64,
    changed: BTreeSet<(i64, i64)>,
    moved_px: usize,
    /// Fix run 15: water pixels a falling grain pushed aside this step (`SimStats::water_aside`).
    waters_aside: usize,
    /// The chunk being worked on (list index).
    current: usize,
    /// The gravity (g) things in that chunk fall at (see [`Pass::gravity`]), worked out once per chunk (Spike 1
    /// bridge L1: WHY cached: it's asked for every moving pixel, and the planet's hot path must stay as fast as before).
    g: f64,
    /// Per chunk (list index), one bit per pixel row: does that row hold any liquid? Filled in as water's row wakes
    /// ask (see `liquid.rs`), and forgotten after the step.
    liquid_rows: HashMap<usize, u64>,
    /// Run 5b: rows of still water skipped whole this step (`still_rows.rs`; `SimStats::still_rows`).
    still_rows: usize,
    /// Run 5b: the row the surface's gap look reads, as "is it water?" bits (`gap_cache.rs`). A RefCell because the
    /// look is asked from `&self` code; every write in the step keeps it true (`swap`).
    gap_rows: RefCell<Option<gap_cache::RowBits>>,
}

impl Pass<'_> {
    /// Simulate every pixel of one chunk, bottom row first.
    fn chunk(&mut self, i: usize) {
        self.current = i;
        self.g = (self.sim)
            .gravity_of(i, self.t.gravity_g)
            .max(MIN_GRAVITY_G);
        // WHY two ways to ask "moved?": a planet chunk reads its bits straight from the array, exactly as before the
        // sky (the hottest line in the simulation); a sky chunk asks `sky.rs` (Spike 1 bridge L1).
        let planet = i < self.sim.planet_chunks();
        let (cx, cy) = self.sim.coords(i);
        let (x0, y0) = (cx * CHUNK_PX, cy * CHUNK_PX);
        for ly in (0..CHUNK).rev() {
            // Most rows hold only still things (rock, air): a quick look at the raw bytes skips them.
            let row = &self.world.chunk_cells(cx, cy)[ly * CHUNK..(ly + 1) * CHUNK];
            if row.iter().all(|&c| self.table.kind(c) == Behaviour::Static) {
                continue;
            }
            // Run 5b (E-0016): a row of water that can only stay put is skipped whole (`motion/still_rows.rs`).
            if planet && self.row_stays_put(cx, cy, ly) {
                self.still_rows += 1;
                continue;
            }
            let left_to_right = (self.tick + ly as u64).is_multiple_of(2);
            for k in 0..CHUNK {
                let lx = if left_to_right { k } else { CHUNK - 1 - k };
                let moved = if planet {
                    self.sim.moved[i][ly] & (1 << lx) != 0
                } else {
                    self.sim.moved_at(i, lx, ly)
                };
                if moved {
                    continue; // already moved this step
                }
                let (x, y) = (x0 + lx as i64, y0 + ly as i64);
                let cell = self.world.get_cell(x, y);
                match self.table.kind(cell) {
                    Behaviour::Static => {}
                    Behaviour::Powder => self.powder(x, y, cell),
                    Behaviour::Liquid => self.liquid(x, y),
                }
            }
        }
    }

    /// Is a player's box covering pixel (x, y)?
    fn player_at(&self, x: i64, y: i64) -> bool {
        self.obstacles.iter().any(|o| o.contains(x, y, self.width))
    }

    /// Is (x, y) empty air? (A falling piece's footprint is never empty: sand and water treat it as solid, M4.)
    fn is_air(&self, x: i64, y: i64) -> bool {
        self.world.get_cell(x, y) == 0 && !self.sim.piece_at(x, y)
    }

    /// Can a powder move into (x, y)? Empty air with no player's box there.
    fn free_for_powder(&self, x: i64, y: i64) -> bool {
        self.is_air(x, y) && !self.player_at(x, y)
    }

    /// The gravity sand and water in the chunk being worked on fall at: the planet's `gravity_g` (or, in the sky,
    /// its row's own number: Spike 1 bridge L1, `sky.rs`), but never below [`MIN_GRAVITY_G`], so sand always falls
    /// and water always flows in the end (V-0007, finding 6).
    fn gravity(&self) -> f64 {
        self.g // set per chunk in `Pass::chunk`
    }

    /// Can a drop roll a fall budget of 0 on this planet (average budget under 1 px a step, e.g. the Moon)?
    fn low_gravity(&self) -> bool {
        (self.t.fall_px as f64 - 0.5) * self.gravity() < 1.0
    }

    /// Is the pixel under (x, y) a powder that's still in mid-air? Looks down through at most [`FALLING_LOOK_PX`]
    /// pixels of powder for free air: then that little column is falling, just not this step (on a low-gravity tick
    /// it rolled a 0), and whatever is on top of it should wait for it rather than slide off it.
    fn falling_below(&self, x: i64, y: i64) -> bool {
        for k in 1..=FALLING_LOOK_PX {
            let c = self.world.get_cell(x, y + k);
            if self.table.kind(c) != Behaviour::Powder {
                return k > 1 && self.free_for_powder(x, y + k);
            }
        }
        false
    }

    /// Can a powder of density `d` sink into (x, y)? Only into a lighter liquid, and not inside a player.
    fn sinks_into(&self, x: i64, y: i64, d: f32) -> bool {
        let c = self.world.get_cell(x, y);
        self.table.kind(c) == Behaviour::Liquid
            && self.table.density(c) < d
            && !self.player_at(x, y)
    }

    /// Which way to try first (−1 left, +1 right): random per pixel and tick, so piles grow evenly.
    fn first_side(&self, x: i64, y: i64) -> i64 {
        if hash01(self.tick, x, y) < 0.5 { -1 } else { 1 }
    }

    /// How many pixels the drop at (x, y) may fall this step: `(fall_px − ½) × gravity_g`, with the fraction rolled
    /// at random (so 3.5 becomes 3 or 4, half the time each; 0.56 on the Moon becomes 1 about half the time, else
    /// 0).
    ///
    /// WHY random: all drops falling exactly the same distance kept a falling stream in neat horizontal stripes
    /// (every pixel stayed on every other row), which looked like dashes floating in mid-air (M3). At 1 g this
    /// gives exactly the M3 behaviour (`fall_px` or one less), so old scripts and benchmarks are unchanged.
    fn fall_budget(&self, x: i64, y: i64) -> i64 {
        let mean = (self.t.fall_px as f64 - 0.5) * self.gravity();
        let roll = hash01(self.tick ^ 0xd209, x, y);
        ((mean + roll).floor() as i64).clamp(0, CHUNK_PX)
    }

    /// How far a pixel at (x, y) can fall straight down through air this step, at most `most` pixels.
    fn fall_room(&self, x: i64, y: i64, powder: bool, most: i64) -> i64 {
        let mut n = 0;
        while n < most {
            let free = if powder {
                self.free_for_powder(x, y + n + 1)
            } else {
                self.is_air(x, y + n + 1)
            };
            if !free {
                break;
            }
            n += 1;
        }
        n
    }

    /// One powder pixel: fall, sink, slide or rest (or, with a fall budget of 0, wait for a later tick).
    fn powder(&mut self, x: i64, y: i64, cell: u8) {
        let budget = self.fall_budget(x, y);
        let fall = self.fall_room(x, y, true, budget);
        if fall > 0 {
            self.swap(x, y, x, y + fall);
            return;
        }
        let d = self.table.density(cell);
        let waiting = budget == 0;
        if let Some((tx, ty)) = self.powder_move(x, y, d) {
            // On a low-gravity planet the drop under this one may still be falling (it rolled a 0 this step and
            // stayed put): then this one waits behind it. Without this, falling Moon sand slid sideways off the
            // drop below it in mid-air and spread out like dust (found by the moon-sand-falls-slower script). Only
            // checked where a 0 roll is possible, so Earth-gravity sand (and the sandstorm benchmark) is unchanged.
            if waiting || (self.low_gravity() && self.falling_below(x, y)) {
                self.sim.wake_around(x, y); // it can move, just not this tick: stay awake
            } else if self.t.powder_moves_water_aside
                && let Some(aside) = self.water_aside(x, y, tx, ty)
            {
                // Fix run 15 (E-0087, E-0091): the water goes beside, the grain into its place (two swaps: exact).
                self.swap(tx, ty, aside.0, aside.1);
                self.swap(x, y, tx, ty);
                self.waters_aside += 1;
            } else {
                self.swap(x, y, tx, ty);
            }
            return;
        }
        if waiting && self.free_for_powder(x, y + 1) {
            self.sim.wake_around(x, y); // falling, but not this tick
            return;
        }
        // Resting. If a player's box is what holds it up, remember the chunk for that player: it must wake when that
        // player moves.
        self.hold_for_players_in(x - 1, y + 1, x + 2, y + 2);
    }

    /// For each player whose box overlaps the rectangle x0..x1, y0..y1 (ends excluded): remember that this chunk has
    /// something resting against that player, so it wakes when that player moves ([`Sim::player_moved`]).
    fn hold_for_players_in(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) {
        let (obstacles, width, chunk) = (self.obstacles, self.width, self.current);
        for o in obstacles
            .iter()
            .filter(|o| o.overlaps(x0, y0, x1, y1, width))
        {
            self.sim
                .held_by_player
                .entry(o.id)
                .or_default()
                .insert(chunk);
        }
    }

    /// Where a powder pixel of density `d` at (x, y) can go if it can't fall straight down: sink into a lighter liquid
    /// below it, else slide diagonally down (random side first). None = it rests.
    fn powder_move(&self, x: i64, y: i64, d: f32) -> Option<(i64, i64)> {
        if self.sinks_into(x, y + 1, d) {
            return Some((x, y + 1));
        }
        let first = self.first_side(x, y);
        [first, -first]
            .into_iter()
            .find(|&dx| self.free_for_powder(x + dx, y + 1) || self.sinks_into(x + dx, y + 1, d))
            .map(|dx| (x + dx, y + 1))
    }

    /// Fix run 15 (E-0087, E-0091; Hearty: "continuously place gravel near body of water, water climbs gravel as it
    /// falls into water"). A grain at (x, y) is about to sink into the liquid pixel at (tx, ty) below it. A plain swap
    /// lifts that water into the grain's old cell, on TOP of the grain, and with grains pouring on the same spot the
    /// next one lands on it and lifts it again: a drop rode up the growing pile, a pixel per grain, to its peak far
    /// above the sea. Real water is pushed aside, not up through the grain:
    ///
    /// ```text
    ///   the grain comes from the air (no liquid right above it, and not a swimmer's dry box)?   (else: a swap)
    ///     a free pixel right beside the water (its row), or diagonally below it?  the water goes there
    ///     none (the surface of a pool: water both sides)                       a swap, as before
    /// ```
    /// The lifted pixel at a pool's surface is then a single drop on the grain; the next grain moves it aside and
    /// it runs back into the pool. Returns where the water goes (None = swap). `sim.powder_moves_water_aside` (on).
    fn water_aside(&self, x: i64, y: i64, tx: i64, ty: i64) -> Option<(i64, i64)> {
        if self.table.kind(self.world.get_cell(tx, ty)) != Behaviour::Liquid
            || self.table.kind(self.world.get_cell(x, y - 1)) == Behaviour::Liquid
            || self.player_at(x, y - 1)
        {
            // A slide into air, a grain already under water, or a grain at a swimmer's dry box: the "air" above it
            // is the body holding the water back, not open air, so it sinks as it would under water (a swap).
            return None;
        }
        let first = self.first_side(tx, ty);
        let spots = [(first, 0), (-first, 0), (first, 1), (-first, 1)];
        (spots.into_iter())
            .map(|(dx, dy)| (tx + dx, ty + dy))
            .find(|&(ax, ay)| (ax, ay) != (x, y) && self.free_for_liquid(ax, ay))
    }

    /// Swap two pixels' bytes (a move into air, or a sink through water), and do the bookkeeping.
    fn swap(&mut self, x: i64, y: i64, x2: i64, y2: i64) {
        let a = self.world.get_cell(x, y);
        let b = self.world.get_cell(x2, y2);
        self.world.set_cell(x, y, b);
        self.world.set_cell(x2, y2, a);
        self.gap_note_write(x, y, b); // run 5b: the gap look's cached row stays true (`gap_cache.rs`)
        self.gap_note_write(x2, y2, a);
        self.moved_px += 1;
        self.mark_moved(x2, y2);
        if b != 0 {
            self.mark_moved(x, y); // the water that was pushed up shouldn't move again this step
        }
        for (px, py, cell) in [(x, y, b), (x2, y2, a)] {
            self.sim.wake_around(px, py);
            self.changed.insert(self.world.chunk_of(px, py));
            if is_loose(cell)
                && let Some(i) = self.sim.index_of_pixel(px, py)
            {
                self.sim.crumb_chunks.insert(i);
            }
        }
        if is_loose(a) || is_loose(b) {
            self.carry_fade_bit(x, y, x2, y2);
        }
    }

    /// A crumb moved from (x, y) to (x2, y2) (or the other way round): its "may fade" bit (mining crumbs only, M4
    /// slice 3, see `crumbs.rs`) moves with it.
    fn carry_fade_bit(&mut self, x: i64, y: i64, x2: i64, y2: i64) {
        let fades = &mut self.sim.fades;
        let (here, there) = (fades.contains(x, y), fades.contains(x2, y2));
        if here == there {
            return;
        }
        for (px, py, on) in [(x, y, there), (x2, y2, here)] {
            if on {
                fades.insert(px, py);
            } else {
                fades.remove(px, py);
            }
        }
    }

    /// Remember that the pixel at (x, y) moved this step.
    fn mark_moved(&mut self, x: i64, y: i64) {
        if let Some(i) = self.sim.index_of_pixel(x, y) {
            let (lx, ly) = (
                x.rem_euclid(CHUNK_PX) as usize,
                y.rem_euclid(CHUNK_PX) as usize,
            );
            if i >= self.sim.planet_chunks() {
                return self.sim.mark_moved_at(i, lx, ly); // a sky chunk (Spike 1 bridge L1, `sky.rs`)
            }
            // A planet chunk: straight into its bits, as before the sky (the hot path).
            if self.sim.moved[i] == [0; 64] {
                self.sim.touched.push(i);
            }
            self.sim.moved[i][ly] |= 1 << lx;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_world::{count, fill, floor_world};
    use crate::{Obstacle, Sim, SimTuning};
    use sa_world::{FIXED, LOOSE, Material, MaterialTable, World, WorldSize, generate};

    const SAND: u8 = Material::Sand as u8;
    const WATER: u8 = Material::Water as u8;

    /// Wake everything in the world and step until nothing moves (or `max` steps). Returns the steps taken.
    fn settle(sim: &mut Sim, w: &mut World, obstacles: &[Obstacle], max: u64) -> u64 {
        let t = SimTuning::default();
        let table = MaterialTable::builtin();
        let s = w.size();
        sim.wake_rect(0, 0, s.width_px(), s.height_px());
        for tick in 1..=max {
            sim.step(w, &table, &t, obstacles, tick);
            if sim.active_count() == 0 {
                return tick;
            }
        }
        max
    }

    /// The y of the top pixel matching `f` in column x (or None).
    fn top(w: &World, x: i64, f: impl Fn(u8) -> bool) -> Option<i64> {
        (0..w.size().height_px()).find(|&y| f(w.get_cell(x, y)))
    }

    /// Fix run 15 (E-0090): a player standing on the floor beside a 4 px wide column of water (held in by a rock wall
    /// on its other side, 20 px deep: below their head) used to hold it back like a dam, air on their other side.
    /// With `water_past_players` on it flows through the box and out over the floor past them; the box stays dry and
    /// not one pixel of water is made or lost. Off: it stands against the box, as before fix run 15.
    #[test]
    fn water_flows_through_a_player_instead_of_standing_against_them() {
        let table = MaterialTable::builtin();
        let run = |past: bool| {
            let mut w = floor_world();
            let floor = (0..w.size().height_px())
                .find(|&y| w.get_cell(100, y) != 0)
                .unwrap();
            fill(&mut w, 110, floor - 20, 114, floor, WATER); // lower than the head: it can't spill over the top
            fill(&mut w, 114, floor - 60, 118, floor, Material::Stone as u8);
            let player = [Obstacle {
                id: 0,
                x: 100,
                y: floor - 22,
                w: 10,
                h: 22,
            }];
            let t = SimTuning {
                water_past_players: past,
                ..SimTuning::default()
            };
            let mut sim = Sim::new(w.size());
            let s = w.size();
            sim.wake_rect(0, 0, s.width_px(), s.height_px());
            for tick in 1..=600 {
                sim.step(&mut w, &table, &t, &player, tick);
            }
            let left = count(&w, 0, 0, 100, floor, |c| c == WATER);
            let inside = count(&w, 100, floor - 22, 110, floor, |c| c == WATER);
            let total = count(&w, 0, 0, s.width_px(), s.height_px(), |c| c == WATER);
            (left, inside, total)
        };
        let (left, inside, total) = run(true);
        assert!(left > 40, "most of the water flowed past: {left} px");
        assert_eq!((inside, total), (0, 80), "a dry box, nothing made or lost");
        let (left, _, total) = run(false);
        assert_eq!((left, total), (0, 80), "before fix run 15: held back");
    }

    /// Fix run 15 (E-0087, E-0091): ten 6 × 6 blocks of sand placed one after another high above a single drop of
    /// water on the floor, the way Hearty poured gravel. With `powder_moves_water_aside` on, a grain landing on the
    /// drop pushes it aside: it gets at most 3 px up the heap (measured 3: it can still squeeze up between a block's
    /// own grains). Off (before fix run 15), each grain swapped it up on top of itself and it rode 7 px up the heap.
    /// Nothing made or lost either way.
    #[test]
    fn a_drop_under_poured_blocks_of_sand_is_pushed_aside_not_up() {
        let table = MaterialTable::builtin();
        let run = |aside: bool| {
            let mut w = floor_world();
            let floor = (0..w.size().height_px())
                .find(|&y| w.get_cell(100, y) != 0)
                .unwrap();
            w.set_cell(100, floor - 1, WATER);
            let mut sim = Sim::new(w.size());
            let t = SimTuning {
                powder_moves_water_aside: aside,
                ..SimTuning::default()
            };
            let s = w.size();
            let mut highest = 0;
            for tick in 1..=600u64 {
                if tick % 20 == 1 && tick < 200 {
                    for x in 97..103 {
                        for y in floor - 66..floor - 60 {
                            w.set_cell(x, y, SAND); // another block placed high above the same spot
                            sim.pixel_written(x, y, SAND);
                        }
                    }
                }
                sim.wake_rect(0, 0, s.width_px(), s.height_px());
                sim.step(&mut w, &table, &t, &[], tick);
                let top = (0..s.height_px())
                    .find(|&y| (0..s.width_px()).any(|x| w.get_cell(x, y) == WATER))
                    .unwrap();
                highest = highest.max(floor - 1 - top);
            }
            let water = count(&w, 0, 0, s.width_px(), s.height_px(), |c| c == WATER);
            let sand = count(&w, 0, 0, s.width_px(), s.height_px(), |c| c == SAND);
            (highest, water, sand)
        };
        let (rise, water, sand) = run(true);
        assert_eq!((water, sand), (1, 360), "nothing made or lost");
        assert!(
            rise <= 3,
            "pushed aside: at most 3 px up (measured 3), not {rise}"
        );
        let (rise, water, sand) = run(false);
        assert_eq!((water, sand), (1, 360));
        assert!(
            rise >= 7,
            "before fix run 15 it rode up the heap: {rise} px (measured 7)"
        );
    }

    /// Spike 1 M0 (D2, I-0075): sand in a chunk FAR from every player steps only on the ticks the zone says it's due
    /// (and waits awake in between, so it never freezes half-way); sand near a player steps every tick. Both piles
    /// end settled and asleep, with every pixel kept, and the far one took fewer chunk steps on the way.
    #[test]
    fn far_chunks_step_only_when_due_and_still_settle() {
        let t = SimTuning::default();
        let table = MaterialTable::builtin();
        let mut w = floor_world(); // 4 × 4 chunks
        fill(&mut w, 8, 20, 24, 36, SAND); // near: chunk column 0, where the player is
        fill(&mut w, 136, 20, 152, 36, SAND); // far: chunk column 2, two chunks from the player
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 256, 256);
        let zone = |due| crate::Zone {
            centres: vec![(0, 0), (0, 3)], // two players, one above the other, in chunk column 0
            radius: 1,
            far_due: due,
        };
        let (mut near_steps, mut far_steps, mut waits) = (0, 0, 0);
        for tick in 1..=4000u64 {
            sim.set_zone(Some(zone(tick % 4 == 0)));
            let far_awake_before = sim.active_chunks().iter().any(|&(cx, _)| cx == 2);
            sim.step(&mut w, &table, &t, &[], tick);
            let far_awake_after = sim.active_chunks().iter().any(|&(cx, _)| cx == 2);
            if tick % 4 != 0 && far_awake_before {
                assert!(
                    far_awake_after,
                    "tick {tick}: a far chunk waiting its turn stays awake"
                );
                assert_eq!(sim.stats.far_chunks, 0, "tick {tick}: and didn't step");
                waits += 1;
            }
            near_steps += (sim.stats.active_chunks - sim.stats.far_chunks) as u64;
            far_steps += sim.stats.far_chunks as u64;
            if sim.active_count() == 0 {
                break;
            }
        }
        assert_eq!(
            sim.active_count(),
            0,
            "both piles settled and went to sleep"
        );
        assert!(waits > 0, "the far pile did wait");
        assert!(far_steps > 0 && near_steps > 0);
        assert_eq!(
            count(&w, 0, 0, 256, 256, |c| c == SAND),
            512,
            "every pixel kept"
        );
        assert_eq!(
            count(&w, 0, 0, 256, 200, |c| c == SAND),
            0,
            "the far pile fell too"
        );
    }

    /// Spike 1 M0 (D2): "asleep" far chunks (no due ticks at all) don't step until a player comes near, but stay
    /// awake, so they carry on the moment one does. Without a zone (`None`) every awake chunk steps, as in Spike 0.
    #[test]
    fn asleep_far_chunks_wait_for_a_player_then_carry_on() {
        let t = SimTuning::default();
        let table = MaterialTable::builtin();
        let mut w = floor_world();
        fill(&mut w, 136, 20, 152, 36, SAND);
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 256, 256);
        let away = crate::Zone {
            centres: vec![(0, 0), (0, 3)],
            radius: 1,
            far_due: false,
        };
        sim.set_zone(Some(away));
        for tick in 1..=200 {
            sim.step(&mut w, &table, &t, &[], tick);
        }
        assert_eq!(
            count(&w, 136, 20, 152, 36, |c| c == SAND),
            256,
            "nothing far moved"
        );
        assert!(
            sim.active_chunks().iter().any(|&(cx, _)| cx == 2),
            "but it's still awake"
        );
        sim.set_zone(None); // a player came back (or the zone is off)
        let steps = settle_awake(&mut sim, &mut w, 4000);
        assert!(steps < 4000, "then it settled");
        assert_eq!(count(&w, 0, 0, 256, 200, |c| c == SAND), 0);
    }

    /// Step the AWAKE chunks (without waking everything first) until nothing moves; the steps taken.
    fn settle_awake(sim: &mut Sim, w: &mut World, max: u64) -> u64 {
        let (t, table) = (SimTuning::default(), MaterialTable::builtin());
        for tick in 1..=max {
            sim.step(w, &table, &t, &[], tick);
            if sim.active_count() == 0 {
                return tick;
            }
        }
        max
    }

    #[test]
    fn a_sand_block_falls_and_rests_on_the_floor_without_losing_a_pixel() {
        let mut w = floor_world();
        fill(&mut w, 100, 20, 116, 36, SAND); // 16 × 16 = 256 px of sand, high in the sky
        let mut sim = Sim::new(w.size());
        let steps = settle(&mut sim, &mut w, &[], 2000);
        assert!(steps < 2000, "never settled");
        assert_eq!(
            count(&w, 0, 0, 256, 256, |c| c == SAND),
            256,
            "sand is conserved"
        );
        assert_eq!(
            count(&w, 0, 0, 256, 200, |c| c == SAND),
            0,
            "it all fell to the floor"
        );
        assert_eq!(sim.active_count(), 0, "a settled world sleeps");
    }

    #[test]
    fn sand_piles_into_a_slope_not_a_column() {
        let mut w = floor_world();
        fill(&mut w, 120, 40, 124, 200, SAND); // a 4-px wide, 160-px tall column
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &[], 3000);
        let heights: Vec<i64> = (60..200)
            .map(|x| 240 - top(&w, x, |c| c == SAND).unwrap_or(240))
            .collect();
        let tallest = *heights.iter().max().unwrap();
        assert!(tallest < 40, "a pile, not a tower: {tallest} px tall");
        for pair in heights.windows(2) {
            assert!(
                (pair[0] - pair[1]).abs() <= 1,
                "steeper than 45°: {heights:?}"
            );
        }
    }

    #[test]
    fn water_levels_out_in_a_basin() {
        let mut w = floor_world();
        let stone = Material::Stone as u8;
        fill(&mut w, 60, 180, 64, 240, stone); // left wall
        fill(&mut w, 180, 180, 184, 240, stone); // right wall: a basin 116 px wide
        fill(&mut w, 64, 100, 96, 164, WATER); // 32 × 64 px of water poured in at the left
        let mut sim = Sim::new(w.size());
        let steps = settle(&mut sim, &mut w, &[], 6000);
        assert!(steps < 6000, "water never settled");
        assert_eq!(
            count(&w, 0, 0, 256, 256, |c| c == WATER),
            2048,
            "water is conserved"
        );
        let tops: Vec<i64> = (64..180)
            .filter_map(|x| top(&w, x, |c| c == WATER))
            .collect();
        assert_eq!(tops.len(), 116, "water reaches every column of the basin");
        let (lo, hi) = (*tops.iter().min().unwrap(), *tops.iter().max().unwrap());
        assert!(
            hi - lo <= 1,
            "level to within a pixel: tops from {lo} to {hi}: {tops:?} steps {steps}"
        );
    }

    #[test]
    fn water_at_zero_gravity_still_levels_and_sleeps() {
        // V-0007 finding 6: at 0 g water never fell, flowed or slept. The simulation now treats anything below
        // 0.05 g as 0.05 g (the lowest the F5 slider goes), so it gets there in the end.
        let mut w = floor_world();
        let stone = Material::Stone as u8;
        fill(&mut w, 60, 200, 64, 240, stone);
        fill(&mut w, 180, 200, 184, 240, stone); // a basin 116 px wide
        fill(&mut w, 64, 190, 96, 230, WATER); // 1,280 px of water heaped at the left end
        let mut sim = Sim::new(w.size());
        sim.wake_rect(0, 0, 256, 256);
        let t = SimTuning {
            gravity_g: 0.0,
            ..SimTuning::default()
        };
        let table = MaterialTable::builtin();
        let mut slept = None;
        for tick in 1..=12_000 {
            sim.step(&mut w, &table, &t, &[], tick);
            if sim.active_count() == 0 {
                slept = Some(tick);
                break;
            }
        }
        assert!(slept.is_some(), "never went to sleep");
        assert_eq!(count(&w, 0, 0, 256, 256, |c| c == WATER), 1280);
        let tops: Vec<i64> = (64..180)
            .filter_map(|x| top(&w, x, |c| c == WATER))
            .collect();
        let (lo, hi) = (*tops.iter().min().unwrap(), *tops.iter().max().unwrap());
        assert!(
            hi - lo <= 1,
            "level: tops from {lo} to {hi} after {slept:?} steps"
        );
    }

    #[test]
    fn sand_sinks_through_water() {
        let mut w = floor_world();
        let stone = Material::Stone as u8;
        fill(&mut w, 100, 160, 104, 240, stone);
        fill(&mut w, 112, 160, 116, 240, stone); // an 8-px wide tube
        fill(&mut w, 104, 200, 112, 240, WATER); // water at the bottom
        fill(&mut w, 104, 180, 112, 188, SAND); // sand above it
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &[], 2000);
        assert_eq!(
            count(&w, 104, 232, 112, 240, |c| c == SAND),
            64,
            "sand at the bottom"
        );
        assert_eq!(
            count(&w, 104, 224, 112, 232, |c| c == WATER),
            64,
            "water on top of it"
        );
    }

    #[test]
    fn a_still_world_costs_nothing() {
        let size = WorldSize {
            chunks_x: 16,
            chunks_y: 8,
        };
        let mut w = generate(1, size);
        let before = w.fingerprint();
        let mut sim = Sim::new(size);
        let (table, t) = (MaterialTable::builtin(), SimTuning::default());
        for tick in 0..10 {
            assert!(sim.step(&mut w, &table, &t, &[], tick).is_empty());
        }
        assert_eq!(sim.stats.active_chunks, 0);
        assert_eq!(w.fingerprint(), before, "nothing woke, nothing moved");
        // Wake one chunk of solid ground: it's checked once, then sleeps again.
        sim.wake_rect(64 * 5 + 10, 64 * 6 + 10, 64 * 5 + 20, 64 * 6 + 20);
        sim.step(&mut w, &table, &t, &[], 11);
        sim.step(&mut w, &table, &t, &[], 12);
        sim.step(&mut w, &table, &t, &[], 13);
        assert_eq!(sim.active_count(), 0, "solid ground goes back to sleep");
    }

    #[test]
    fn sand_rests_on_a_player_and_falls_when_the_player_steps_away() {
        let mut w = floor_world();
        let player = [Obstacle {
            id: 0,
            x: 120,
            y: 218,
            w: 10,
            h: 22,
        }];
        fill(&mut w, 121, 150, 129, 158, SAND); // 64 px of sand right above the player's head
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &player, 2000);
        assert!(
            count(&w, 120, 200, 130, 218, |c| c == SAND) > 10,
            "sand rests on the player's head"
        );
        assert_eq!(
            count(&w, 120, 218, 130, 240, |c| c == SAND),
            0,
            "never inside the player"
        );
        // The player walks away: the chunk it held up wakes, and the sand falls.
        let gone = Obstacle {
            x: 160,
            ..player[0]
        };
        sim.player_moved(&w, player[0], gone, 8);
        let (table, t) = (MaterialTable::builtin(), SimTuning::default());
        for tick in 3000..3200 {
            sim.step(&mut w, &table, &t, &[], tick);
        }
        assert_eq!(
            count(&w, 120, 200, 130, 218, |c| c == SAND),
            0,
            "the sand fell"
        );
        assert_eq!(count(&w, 0, 0, 256, 256, |c| c == SAND), 64);
    }

    #[test]
    fn one_player_moving_only_wakes_what_rests_against_that_player() {
        // V-0007 finding 4: two players, each with sand resting on its head. Player 0 steps out from under its sand:
        // that sand's chunk wakes and it falls; player 7's sand (another chunk) stays asleep on their head.
        let mut w = floor_world();
        let a = Obstacle {
            id: 0,
            x: 40,
            y: 218,
            w: 10,
            h: 22,
        };
        let b = Obstacle { id: 7, x: 180, ..a };
        fill(&mut w, 41, 190, 49, 198, SAND);
        fill(&mut w, 181, 190, 189, 198, SAND);
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &[a, b], 2000);
        assert_eq!(sim.active_count(), 0);
        let a_moved = Obstacle { x: 10, ..a };
        sim.player_moved(&w, a, a_moved, 8);
        let awake = sim.active_chunks();
        assert!(awake.contains(&(0, 3)), "player 0's sand wakes: {awake:?}");
        assert!(
            !awake.contains(&(2, 3)),
            "player 7's sand doesn't: {awake:?}"
        );
        let (table, t) = (MaterialTable::builtin(), SimTuning::default());
        for tick in 3000..3300 {
            sim.step(&mut w, &table, &t, &[a_moved, b], tick);
        }
        assert_eq!(count(&w, 40, 200, 50, 218, |c| c == SAND), 0, "it fell");
        assert!(
            count(&w, 180, 200, 190, 218, |c| c == SAND) > 10,
            "player 7's sand still on their head"
        );
        assert_eq!(count(&w, 0, 0, 256, 256, |c| c == SAND), 128);
    }

    #[test]
    fn moving_a_box_full_of_water_deep_down_wakes_nothing() {
        // V-0007 finding 1: beyond the push reach, the water in your box has nowhere to go and stays. Walking along
        // the bottom then leaves water behind, never empty space, so there's nothing to flow in and nothing wakes.
        let mut w = floor_world();
        fill(&mut w, 0, 100, 256, 240, WATER); // wall to wall (the world wraps), 140 px deep
        let me = Obstacle {
            id: 0,
            x: 120,
            y: 218,
            w: 10,
            h: 22,
        };
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &[me], 100);
        assert_eq!(sim.active_count(), 0, "a full pool is still");
        let moved = Obstacle { x: 121, ..me };
        sim.player_moved(&w, me, moved, 8);
        assert_eq!(sim.active_count(), 0, "walking through it wakes nothing");
        // But a box with empty space in it (pushed dry) does wake the water round it when it moves.
        fill(&mut w, 120, 218, 130, 240, 0);
        settle(&mut sim, &mut w, &[me], 100);
        sim.player_moved(&w, me, moved, 8);
        assert!(
            sim.active_count() > 0,
            "the water can flow into the space it left"
        );
    }

    #[test]
    fn fixed_sand_stays_and_loose_dirt_falls() {
        let mut w = floor_world();
        fill(&mut w, 50, 50, 58, 58, SAND | FIXED);
        fill(&mut w, 150, 50, 152, 52, Material::Dirt as u8 | LOOSE);
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &[], 1000);
        assert_eq!(
            count(&w, 50, 50, 58, 58, |c| c == SAND | FIXED),
            64,
            "fixed sand didn't move"
        );
        assert_eq!(
            count(&w, 140, 230, 160, 240, |c| c
                == Material::Dirt as u8 | LOOSE),
            4,
            "the crumbs fell to the floor, still loose"
        );
    }

    /// The average y of the sand pixels in the world.
    fn mean_sand_y(w: &World) -> f64 {
        let (mut sum, mut n) = (0i64, 0i64);
        for y in 0..w.size().height_px() {
            for x in 0..w.size().width_px() {
                if w.get_cell(x, y) == SAND {
                    sum += y;
                    n += 1;
                }
            }
        }
        sum as f64 / n.max(1) as f64
    }

    /// Drop a row of 32 sand pixels from row 20 at gravity `g` for `steps` steps: how far (px) did they fall on
    /// average? (One row, so no pixel is held up by a slower one below it.)
    fn fall_at(g: f64, steps: u64) -> f64 {
        let mut w = floor_world();
        fill(&mut w, 100, 20, 132, 21, SAND);
        let start = mean_sand_y(&w);
        let mut sim = Sim::new(w.size());
        sim.wake_rect(100, 20, 132, 21);
        let t = SimTuning {
            gravity_g: g,
            ..SimTuning::default()
        };
        let table = MaterialTable::builtin();
        for tick in 1..=steps {
            sim.step(&mut w, &table, &t, &[], tick);
        }
        mean_sand_y(&w) - start
    }

    #[test]
    fn sand_falls_with_the_planets_gravity() {
        // (fall_px − ½) × g per step on average: 3.5 px at 1 g.
        let (moon, earth, heavy) = (fall_at(0.16, 20), fall_at(1.0, 20), fall_at(2.5, 20));
        assert!(
            (earth - 70.0).abs() < 2.0,
            "Earth: 3.5 px a step, 20 steps = 70, fell {earth:.1}"
        );
        assert!(
            (moon / earth - 0.16).abs() < 0.06,
            "Moon sand drifts down: {moon:.1} vs Earth {earth:.1}"
        );
        assert!(
            (heavy / earth - 2.5).abs() < 0.2,
            "heavy-planet sand slams: {heavy:.1} vs Earth {earth:.1}"
        );
    }

    #[test]
    fn moon_sand_falls_as_a_clump_instead_of_spreading_in_mid_air() {
        let mut w = floor_world();
        fill(&mut w, 100, 20, 108, 28, SAND); // an 8 × 8 block high above the floor (row 200)
        let mut sim = Sim::new(w.size());
        sim.wake_rect(100, 20, 108, 28);
        let t = SimTuning {
            gravity_g: 0.16,
            ..SimTuning::default()
        };
        let table = MaterialTable::builtin();
        for tick in 1..=40 {
            sim.step(&mut w, &table, &t, &[], tick);
        }
        assert!(mean_sand_y(&w) > 24.0 + 10.0, "it is falling");
        assert_eq!(
            count(&w, 100, 0, 108, 190, |c| c == SAND),
            64,
            "every pixel still in its own column (none slid off sideways)"
        );
    }

    #[test]
    fn moon_sand_still_lands_settles_and_sleeps_without_losing_any() {
        let mut w = floor_world();
        fill(&mut w, 100, 20, 116, 36, SAND);
        let mut sim = Sim::new(w.size());
        sim.wake_rect(100, 20, 116, 36);
        let t = SimTuning {
            gravity_g: 0.16,
            ..SimTuning::default()
        };
        let table = MaterialTable::builtin();
        let mut settled_at = None;
        for tick in 1..=6000 {
            sim.step(&mut w, &table, &t, &[], tick);
            if sim.active_count() == 0 {
                settled_at = Some(tick);
                break;
            }
        }
        assert!(settled_at.is_some(), "never settled (left hanging?)");
        assert_eq!(count(&w, 0, 0, 256, 256, |c| c == SAND), 256);
        assert_eq!(
            count(&w, 0, 0, 256, 200, |c| c == SAND),
            0,
            "nothing left hanging in mid-air"
        );
    }

    #[test]
    fn sand_falls_across_the_wrap_seam_without_losing_any() {
        let mut w = floor_world();
        let width = w.size().width_px();
        fill(&mut w, -4, 40, 4, 200, SAND); // straddles x = 0 (fill wraps the negative x)
        let mut sim = Sim::new(w.size());
        settle(&mut sim, &mut w, &[], 3000);
        assert_eq!(count(&w, 0, 0, width, 256, |c| c == SAND), 8 * 160);
        let left = count(&w, width - 40, 0, width, 256, |c| c == SAND);
        let right = count(&w, 0, 0, 40, 256, |c| c == SAND);
        assert!(
            left > 300 && right > 300,
            "the pile spreads both sides of the seam: {left} / {right}"
        );
    }
}
