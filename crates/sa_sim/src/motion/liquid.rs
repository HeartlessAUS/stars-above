//! **Water**: every rule for how a liquid pixel moves. The water-lite boundary (plan G-0014, decision D-0017).
//!
//! Nothing outside this file decides how water moves (the player's side of water, how deep a body is and pushing
//! water aside, is in `sa_server/src/water.rs`). So when full water arrives (Spike 1, idea I-0062) it replaces this
//! file and that one, instead of being threaded through the whole simulation.
//!
//! One water pixel, each step ([`Pass::liquid`]): fall (the same gravity-scaled budget as sand), else slide one pixel
//! diagonally down, else flow sideways toward a lower spot (details on the function). Every move is a swap, so water
//! is never made or lost.
//!
//! **Water-lite** (G-0014) added three things; the first two are settings, so the old water can be compared:
//! - **Players block water** (`water_displace`, on): water can't flow into a player's box. The server pushes out any
//!   water a player walks into (`sa_server/src/water.rs`), so the pool rises round them. Water resting right beside
//!   a player remembers its chunk for that player, which wakes (just round them) when that player moves, so it
//!   flows back in (like sand on your head).
//! - **Flow follows gravity** (`water_follows_gravity`, on): how far water flows sideways per step, and how far and
//!   how often the surface "gap jump" goes, scale with √g (see [`Pass::flow_factor`]). Exactly the old speeds at
//!   1 g; slower, floatier water on the Moon; quicker sideways flow on heavy planets.
//! - **A falling column waits for itself** (always on): on low-gravity planets a drop whose column below is still
//!   falling waits instead of flowing sideways off it in mid-air. Without this, Moon water spread like dust as it
//!   fell and spilled over basin walls (found by the moon-water-levels-slower script; the same fix sand got in M3b).
//!
//! **Keeping it cheap** (review V-0007): water moving right beside a player doesn't wake the pool 128 px along its
//! row, a row wake only wakes chunks that hold water on those rows, the look down for a falling column only happens
//! when a pixel is about to move sideways, and water deep inside a pool (water above it, nowhere free next to it) is
//! skipped quickly. A swimmer in a big pool costs about half what it did; on the Moon about a sixth.
//!
//! A drop that could move but isn't allowed to this step keeps its chunk awake, so a pool never falls asleep
//! half-levelled.

use super::Pass;
use sa_world::{Behaviour, CHUNK_PX, noise::hash01};

/// How far down (px) [`Pass::liquid_falling_below`] looks through water for the free space that shows the column is
/// still falling. A whole chunk, not sand's 16 px: sand only sheds a few grains off a tall falling clump, but water
/// under pressure flows sideways every step, and a 48 px tall lump falling on the Moon spilled 51 px of water over a
/// basin wall (moon-water-levels-slower script). Only used on low-gravity planets, by water that's about to slide or
/// flow sideways (never by water that's resting: review V-0007, finding 2).
const LIQUID_FALLING_LOOK_PX: i64 = CHUNK_PX;

/// Spike 1 M2 (E): water flowing sideways raises its current-map block toward this many units (×4 px/s = 60 px/s:
/// one pixel a step, how fast pixel water flows).
const FLOW_UNITS: i64 = 15;

impl Pass<'_> {
    /// Water moved from (x, y): wake the chunks within `water_search_px` along the row too. Water there may have been
    /// waiting for exactly this spot to open up (a surface pixel looks that far for a lower place to flow to).
    ///
    /// Two exceptions (review V-0007, finding 1). WHY: a moving swimmer makes water move beside them every tick, and
    /// each of those moves woke 128 px either side, so a big pool never slept while anyone swam.
    /// - Right next to a player (with "push water" on), the swap's own wake (the chunks round both ends) is enough.
    ///   Water that flows on away from the player gets the full row wake again as soon as it leaves their side.
    /// - Only chunks with water on these rows are woken: nothing else looks along a row for a spot (sand only looks
    ///   at the pixels right next to it). So the air and rock past a pool's walls stay asleep.
    fn wake_along_row(&mut self, x: i64, y: i64) {
        if self.t.water_displace && self.near_player(x, y) {
            return;
        }
        let r = self.t.water_search_px.max(self.t.water_spread);
        // The same chunks [`Sim::wake_rect`] would wake for x - r ..= x + r, rows y - 1 ..= y + 1 (plus 1 px round).
        let (x0, x1, y0, y1) = (x - r - 1, x + r + 1, y - 2, y + 2);
        let (cy0, cy1) = (y0.div_euclid(CHUNK_PX), y1.div_euclid(CHUNK_PX));
        // Spike 1 bridge L1: sky rows too (water spilled on a platform in orbit flows along it).
        for cy in cy0.max(-sa_world::SKY_ROWS)..=cy1.min(self.sim.chunks_y - 1) {
            for cx in x0.div_euclid(CHUNK_PX)..=x1.div_euclid(CHUNK_PX) {
                let Some(i) = self.sim.chunk_key(cx, cy) else {
                    continue;
                };
                if !self.sim.is_awake(i) && self.liquid_on_rows(i, cx, cy, y0, y1) {
                    self.sim.set_awake(i, true);
                }
            }
        }
    }

    /// Does chunk `i` (at cx, cy) hold any liquid on world rows y0..=y1? Each chunk's rows are looked at once per
    /// step and remembered in [`Pass::liquid_rows`]: a falling lump asks about the same dry chunks for every pixel.
    /// (Water that moves into a chunk later in the step wakes it anyway, so the remembered answer is good enough.)
    fn liquid_on_rows(&mut self, i: usize, cx: i64, cy: i64, y0: i64, y1: i64) -> bool {
        let rows = match self.liquid_rows.get(&i) {
            Some(&rows) => rows,
            None => {
                let cells = self.world.chunk_cells(cx, cy);
                let mut rows = 0u64;
                for (ly, row) in cells.chunks(CHUNK_PX as usize).enumerate() {
                    if row.iter().any(|&c| self.table.kind(c) == Behaviour::Liquid) {
                        rows |= 1 << ly;
                    }
                }
                self.liquid_rows.insert(i, rows);
                rows
            }
        };
        let top = cy * CHUNK_PX;
        let (ly0, ly1) = ((y0 - top).max(0), (y1 - top).min(CHUNK_PX - 1));
        (ly0..=ly1).any(|ly| rows & (1 << ly) != 0)
    }

    /// How close (px) to a player's box water counts as "beside the player": as far as water flows sideways in one
    /// step (`water_spread`, at least 1), so water this close can reach the space a moving box leaves in one step.
    pub(super) fn beside_player_px(&self) -> i64 {
        self.t.water_spread.max(1)
    }

    /// Is a player's box within [`Pass::beside_player_px`] of (x, y), in any direction?
    fn near_player(&self, x: i64, y: i64) -> bool {
        let r = self.beside_player_px();
        self.obstacles
            .iter()
            .any(|o| o.overlaps(x - r, y - r, x + r + 1, y + r + 1, self.width))
    }

    /// Can water move into (x, y)? Empty air, and (with "push water" on) not inside a player's box.
    pub(super) fn free_for_liquid(&self, x: i64, y: i64) -> bool {
        self.is_air(x, y) && !(self.t.water_displace && self.player_at(x, y))
    }

    /// How fast water flows on this planet compared with Earth: √g with "water follows gravity" on, else 1. Never
    /// below √0.05 ≈ 0.22 (see [`Pass::gravity`]), so a pool always levels and sleeps in the end, even at "0 g".
    ///
    /// WHY the square root: in real shallow water, waves and flows travel at √(g × depth), so on the Moon (0.16 g)
    /// water moves at 0.4 × Earth speed, not 0.16 ×. Scaling by g itself was tried first: a Moon pool then took
    /// about 35 s to settle, which looked broken rather than floaty.
    fn flow_factor(&self) -> f64 {
        if self.t.water_follows_gravity {
            self.gravity().sqrt()
        } else {
            1.0
        }
    }

    /// How far water may flow sideways this step: `water_spread` × [`Pass::flow_factor`], with the fraction rolled
    /// at random per pixel and step (like [`Pass::fall_budget`]) so the average is exact. On the Moon 8 × 0.4 =
    /// 3.2 px: 3 px most steps, 4 px some. At 1 g it's exactly `water_spread`, so Earth water is unchanged.
    fn spread_budget(&self, x: i64, y: i64) -> i64 {
        let spread = self.t.water_spread.max(0);
        if !self.t.water_follows_gravity {
            return spread;
        }
        let mean = spread as f64 * self.flow_factor();
        let roll = hash01(self.tick ^ 0x5e1d, x, y);
        ((mean + roll).floor() as i64).clamp(0, CHUNK_PX)
    }

    /// Does a surface pixel take a "gap jump" this step? Always at 1 g or more (or with "water follows gravity"
    /// off); below 1 g with a chance of [`Pass::flow_factor`] (0.4 on the Moon).
    fn gap_jump_now(&self, x: i64, y: i64) -> bool {
        hash01(self.tick ^ 0x9a7e, x, y) < self.flow_factor()
    }

    /// How far along the row below a surface pixel looks for a lower spot (the "gap jump"): `water_search_px`, times
    /// [`Pass::flow_factor`] below 1 g, so a Moon pool's surface flows in shorter hops (51 px instead of 128) and
    /// levels like a slow wave instead of all at once. At least 2 px, so it always levels in the end.
    fn gap_range(&self) -> i64 {
        let full = self.t.water_search_px.max(0);
        let f = self.flow_factor().min(1.0);
        ((full as f64 * f).round() as i64).clamp(2.min(full), full)
    }

    /// Low gravity only: is the water under (x, y) a column that's still falling? Looks down through at most
    /// [`LIQUID_FALLING_LOOK_PX`] pixels of water for free space (that column rolled a 0 this step and stays put for
    /// now). A drop resting on it should wait for it, not flow sideways off it in mid-air.
    fn liquid_falling_below(&self, x: i64, y: i64) -> bool {
        for k in 1..=LIQUID_FALLING_LOOK_PX {
            let c = self.world.get_cell(x, y + k);
            if self.table.kind(c) != Behaviour::Liquid {
                return k > 1 && self.free_for_liquid(x, y + k);
            }
        }
        false
    }

    /// Is a player's box right beside water at (x, y) (its row and the rows next to it, within
    /// [`Pass::beside_player_px`])? Then this chunk is remembered for that player, and woken when that player moves.
    fn hold_if_beside_player(&mut self, x: i64, y: i64) {
        let r = self.beside_player_px();
        self.hold_for_players_in(x - r, y - 1, x + r + 1, y + 2);
    }

    /// One water pixel: fall, slide diagonally, or flow sideways.
    ///
    /// Flowing sideways (each way, random side first):
    /// 1. Look along the row (through free space only), up to `water_search_px`, for a **drop** (free space below,
    ///    so the water can fall further). If there is one, move toward it, at most the spread budget this step.
    /// 2. A **surface** pixel (nothing above it) also looks along the row just below it, through the water it rests
    ///    on, for a **gap**: air there means a spot at least 2 px lower than this surface. It moves straight into the
    ///    gap, as if the pool's surface flowed. Without this, a sloping pool only levels one pixel per "terrace" per
    ///    tick (measured on a 116-px basin: about 14 s to level without it, under 2 s with it).
    /// 3. A pixel **under pressure** (more water directly above it) moves as far as the spread budget allows.
    ///
    /// Otherwise it stays put: that's what lets a pool settle (and sleep) instead of jiggling for ever. The
    /// surface ends level to within a pixel, as long as any lower spot is within `water_search_px`.
    pub(super) fn liquid(&mut self, x: i64, y: i64) {
        if self.surges(x, y) {
            self.swap(x, y, x, y - 1); // a strong upward current lifts the surface 1 px; it falls back next tick
            self.sim.wake_around(x, y);
            return;
        }
        let budget = self.water_fall_budget(x, y);
        let fall = self.liquid_fall_room(x, y, budget);
        if fall > 0 {
            self.swap(x, y, x, y + fall);
            self.note_water_fall(x, y, fall, budget);
            self.wake_along_row(x, y);
            return;
        }
        if self.waits_on_falling_water(x, y) {
            self.sim.wake_around(x, y); // a falling lump falls together (Spike 1 M2, C1)
            return;
        }
        if budget == 0 && self.free_for_liquid(x, y + 1) {
            self.sim.wake_around(x, y); // falling, but not this tick (low gravity): its fall counter stays
            return;
        }
        self.drop_fall_counter(x, y); // it can't fall: it has landed (or never fell)
        let pressure = self.table.kind(self.world.get_cell(x, y - 1)) == Behaviour::Liquid;
        // Quick way out for the inside of a pool: water under more water, with no free space below, diagonally below
        // or beside it, can't move this step (the rules below would all say "stay"). Most water in a pool is like
        // this, so this keeps an awake pool cheap. (It can still be resting against a player: remember that.)
        let free_near = [(-1, 1), (0, 1), (1, 1), (-1, 0), (1, 0)]
            .iter()
            .any(|&(dx, dy)| self.free_for_liquid(x + dx, y + dy));
        if pressure && !free_near {
            if self.t.water_displace {
                self.hold_if_beside_player(x, y);
            }
            return;
        }
        let first = self.liquid_first_side(x, y);
        let (target, waiting) = self.liquid_target(x, y, first, pressure);
        if let Some((tx, ty)) = target {
            // On a low-gravity planet the water under this pixel may be a column that's still falling (it rolled a
            // 0 this step): then wait for it instead of sliding or flowing off it in mid-air. WHY only now: this
            // used to look up to 64 px down for EVERY resting pixel EVERY step, before checking whether it could
            // move at all, which doubled the cost of a Moon pool (review V-0007, finding 2). Sand does the same.
            if self.low_gravity() && self.liquid_falling_below(x, y) {
                self.sim.wake_around(x, y);
            } else {
                self.swap(x, y, tx, ty);
                if ty == y {
                    self.note_flow(x, y, (tx - x).signum()); // Spike 1 E: sideways flow feeds the current map
                }
                self.wake_along_row(x, y);
            }
            return;
        }
        if waiting {
            self.sim.wake_around(x, y);
        }
        // Fix run 15 (E-0090): stopped by a player's box? It may flow through it (`past_player`).
        if self.t.water_displace
            && self.t.water_past_players
            && let Some((tx, ty)) = self.past_player(x, y, first, pressure)
        {
            self.swap(x, y, tx, ty);
            self.wake_along_row(x, y);
            self.sim.wake_around(tx, ty);
            return;
        }
        // Resting against a player: remember the chunk for that player, so it wakes when they move and the water
        // flows into the space they left.
        if self.t.water_displace {
            self.hold_if_beside_player(x, y);
        }
    }

    /// Where the water pixel at (x, y) would go this step if it doesn't fall straight down (see [`Pass::liquid`]):
    /// diagonally down, else toward a drop along its row, else a surface gap jump (no water above it) or as far
    /// as the spread budget allows (`pressure`: water above it). `first` is the side to try first. Also returns
    /// "waiting": it could move, just not this step (low gravity), so its chunk must stay awake. Changes nothing.
    fn liquid_target(
        &self,
        x: i64,
        y: i64,
        first: i64,
        pressure: bool,
    ) -> (Option<(i64, i64)>, bool) {
        for dx in [first, -first] {
            if self.free_for_liquid(x + dx, y + 1) {
                return (Some((x + dx, y + 1)), false);
            }
        }
        let spread = self.spread_budget(x, y);
        let mut waiting = false;
        for dx in [first, -first] {
            let (reach, drop) = self.look_sideways(x, y, dx, spread);
            if drop && reach > 0 {
                return (Some((x + dx * reach, y)), false);
            }
            waiting |= drop; // a drop to head for, but a spread budget of 0 this step
        }
        if !pressure {
            for dx in [first, -first] {
                if let Some(gx) = self.gap_below(x, y, dx) {
                    if self.gap_jump_now(x, y) {
                        return (Some((gx, y + 1)), false);
                    }
                    waiting = true;
                    break;
                }
            }
        } else {
            for dx in [first, -first] {
                let (reach, _) = self.look_sideways(x, y, dx, spread);
                if reach > 0 {
                    return (Some((x + dx * reach, y)), false);
                }
                waiting |= self.free_for_liquid(x + dx, y);
            }
        }
        (None, waiting)
    }

    /// How far water at (x, y) can fall straight down through free space this step, at most `most` pixels.
    fn liquid_fall_room(&self, x: i64, y: i64, most: i64) -> i64 {
        (0..most)
            .take_while(|n| self.free_for_liquid(x, y + n + 1))
            .count() as i64
    }

    // ---- Spike 1 M2, C1: falling water speeds up (the side table is `sa_sim/src/water/falling.rs`) ----

    /// The drop at (x, y)'s fall budget this step: Spike 0's ([`Pass::fall_budget`]) exactly, unless falling speeds
    /// up (Spike 1) and the drop has been falling, when it grows with the ticks fallen (up to the top speed).
    fn water_fall_budget(&self, x: i64, y: i64) -> i64 {
        let base = self.fall_budget(x, y);
        let r = &self.sim.water;
        if !r.speeds_up() {
            return base;
        }
        let accel = (r.fall_accel_q8 * crate::water::gravity_q10(self.gravity())) >> 10;
        let top = r.fall_top_q8;
        let falling = &self.sim.falling;
        falling.budget(x, y, self.width, base, self.tick, (accel, top))
    }

    /// The drop at (x, y) fell `fall` px of its `budget` (Spike 1 only): its fall counter moves with it, grows if it
    /// fell the whole way, is kept if falling water stopped it, else is dropped (it landed).
    fn note_water_fall(&mut self, x: i64, y: i64, fall: i64, budget: i64) {
        if !self.sim.water.speeds_up() {
            return;
        }
        let w = self.width;
        let stopped_by_falling = fall < budget && self.sim.falling.ticks_at(x, y + fall + 1, w) > 0;
        (self.sim.falling).fell(x, y, w, fall, budget, stopped_by_falling);
    }

    /// Spike 1 only: a falling drop (it has a counter) sitting on water that is itself falling RIGHT NOW (it has a
    /// counter AND free space under it) waits for it this step rather than sliding or flowing off it in mid-air, so a
    /// falling lump falls together.
    /// WHY "free space under it" too: a counter can outlive the fall by a step (the drop under hasn't been looked at
    /// yet this step). Waiting on those made a swimmer's pool wake 34% more (big-pool-swim's surface swim); a drop
    /// resting on water that can't fall any more has landed, so it gets on with flowing.
    fn waits_on_falling_water(&self, x: i64, y: i64) -> bool {
        let falling = &self.sim.falling;
        self.sim.water.speeds_up()
            && !falling.is_empty()
            && falling.ticks_at(x, y, self.width) > 0
            && falling.ticks_at(x, y + 1, self.width) > 0
            && self.free_for_liquid(x, y + 2)
    }

    /// The drop at (x, y) didn't fall: forget its fall counter (it landed, or it slides and flows from here).
    fn drop_fall_counter(&mut self, x: i64, y: i64) {
        if self.sim.water.speeds_up() {
            let w = self.width;
            self.sim.falling.stopped(x, y, w);
        }
    }

    // ---- Spike 1 M2, slice E: the current map (`sa_sim/src/water/currents.rs`) ----

    /// Which way the water at (x, y) tries first: the current's way when its block's sideways current is at least
    /// `current_steer` units, else the usual coin toss (Spike 0's rule exactly when the map is off).
    fn liquid_first_side(&self, x: i64, y: i64) -> i64 {
        let r = &self.sim.water;
        if r.currents_on() && !self.sim.currents.is_empty() {
            let vx = self.sim.currents.at(x, y).vx as i64;
            if vx.abs() >= r.current_steer.max(1) {
                return vx.signum();
            }
        }
        self.first_side(x, y)
    }

    /// The water at (x, y) flowed one step sideways (`dx` = ±1): its block is raised toward ±15 units (60 px/s: one
    /// pixel a step, how fast pixel water flows). Not near a player (`beside_player_px`): the water a swimmer pushes
    /// aside flows round them every tick, and a current written there steered it the same way round every time, so a
    /// treading swimmer's sides filled unevenly and they bobbed 6 px (`treading_water_holds_still_with_the_head_out`).
    /// (A 1 px gap was tried so a rush could carry a player: it carried them under 1 px anyway, `slosh-push`.)
    fn note_flow(&mut self, x: i64, y: i64, dx: i64) {
        if self.sim.water.currents_on() && !self.near_player(x, y) {
            self.sim.currents.raise_toward(x, y, dx * FLOW_UNITS, 0);
        }
    }

    /// Does the surface water pixel at (x, y) rise 1 px this step? Only with the current map on, at a surface (air
    /// free right above it) whose block's upward current is at least `surge_units`: the surge a current makes where
    /// it turns up at a wall. It falls back the next step like any lifted drop.
    fn surges(&self, x: i64, y: i64) -> bool {
        let r = &self.sim.water;
        r.currents_on()
            && !self.sim.currents.is_empty()
            && -(self.sim.currents.at(x, y).vy as i64) >= r.surge_units.max(1)
            && self.free_for_liquid(x, y - 1)
            && self.table.kind(self.world.get_cell(x, y + 1)) == Behaviour::Liquid
    }

    /// Fix run 15 (E-0090, Hearty: "player can hold back water if on ship"): with "push water" on, a player's box is
    /// solid to water, so a player standing beside water held it back like a wall (a column up to their head on a
    /// raft, air on their other side). In 2D water can't flow round a body, so it flows THROUGH it: the water pixel
    /// at (x, y), right against a box on side `dx`, moves to the first pixel past the box on the same row when
    ///
    /// ```text
    ///   that pixel is free (air, not another box, not a piece), and the water would flow there anyway:
    ///     free space under it (a drop: the water falls on down the far side), or
    ///     water pressing on this pixel from above (`pressure`: a pool levelling out across the box)
    /// ```
    /// The box itself stays dry (it's one swap, from one side to the other: nothing made or lost). A box with water
    /// on both sides, or a wall past it, changes nothing: a swimmer in the sea is untouched. `first` = the side to
    /// try first (the same coin toss as the rest of the flow). Changes nothing; None = it stays.
    fn past_player(&self, x: i64, y: i64, first: i64, pressure: bool) -> Option<(i64, i64)> {
        for dx in [first, -first] {
            if !self.is_air(x + dx, y) || !self.player_at(x + dx, y) {
                continue; // not a player's box beside it on this side
            }
            // Across the box (or boxes side by side): at most two bodies' width, so a crowd isn't a long tunnel.
            let widest = self.obstacles.iter().map(|o| o.w).max().unwrap_or(0);
            let across = (1..=2 * widest + 1).find(|&s| !self.player_at(x + dx * s, y))?;
            let tx = x + dx * across;
            let flows = self.free_for_liquid(tx, y + 1) || pressure;
            let clear = (1..across).all(|s| self.is_air(x + dx * s, y)); // a dry box: only air inside it
            if self.free_for_liquid(tx, y) && flows && clear {
                return Some((tx, y));
            }
        }
        None
    }

    /// A surface water pixel at (x, y) looking along the row BELOW it (y + 1), through liquid, in direction `dx`:
    /// the x of the first free cell there within `water_search_px` (a lower spot on the pool's surface), if any.
    /// A player's box ends the search like a wall (with "push water" on).
    fn gap_below(&self, x: i64, y: i64, dx: i64) -> Option<i64> {
        let range = self.gap_range();
        // Run 5b (E-0016): the same answer from cached bits, without walking up to 128 pixels (`gap_cache.rs`).
        if let Some(answer) = self.gap_cached(x, y + 1, dx, range) {
            return answer;
        }
        for s in 1..=range {
            let nx = x + dx * s;
            if self.free_for_liquid(nx, y + 1) {
                return Some(nx);
            }
            let c = self.world.get_cell(nx, y + 1);
            if self.table.kind(c) != Behaviour::Liquid {
                return None; // the water body ends (a wall, the foot of a step, or a player)
            }
        }
        None
    }

    /// Water at (x, y) looking along its row in direction `dx`: how far it can move this step (0..=`spread`,
    /// through free space) and whether there's a drop (free space below) within `water_search_px`.
    fn look_sideways(&self, x: i64, y: i64, dx: i64, spread: i64) -> (i64, bool) {
        let search = self.t.water_search_px.max(spread);
        let mut reach = 0;
        for s in 1..=search {
            let nx = x + dx * s;
            if !self.free_for_liquid(nx, y) {
                return (reach, false);
            }
            if s <= spread {
                reach = s;
            }
            if self.free_for_liquid(nx, y + 1) {
                return (reach, true); // a drop: head for it
            }
        }
        (reach, false)
    }
}
