//! # Room cargo on the server: grains fall into a body's rooms and lie on their floors (plan G-0056, slice 1)
//!
//! **What it's for.** Issue E-0081 (Hearty: "crumbs cannot enter rooms"): a room is solid to the world's sand (its
//! pixels are in the pieces' mask), so crumbs dug out of a cabin's roof piled up on the roof and in the hole and never
//! dropped into the cabin. Hearty chose option A: grains that reach a room's opening fall in and become ROOM CARGO,
//! kept here in one [`CargoGrid`] per body (`sa_sim::cargo`: the ground's sand rules in the body's own frame).
//!
//! ```text
//!   floating_before_physics, after room_water_lag (one call: room_cargo_tick):
//!     bodies gone (driftmail, dug away, settled) ──► their cargo leaves with them (the ledger's exported line)
//!     for each body with rooms (cargo.model = rooms take grains; not weightless):
//!       (a) ENTRY: each opening pixel to the outside: the world cell STRAIGHT ABOVE its world cell holds a loose
//!           grain (Powder: sand, gravel, a LOOSE crumb), not under any body ──► the grain moves into that opening
//!           pixel (if free), at most cargo.enter_cap_px a tick a body. Its world cell becomes air, or (the swap) one
//!           pixel of the room's water if that no longer fits beside the grains: nothing made or lost.
//!       snap "down" (cargo.tip_deg) ──► step the grid (cargo.slide, cargo.sleep_ticks): awake grids only
//!   then update_room_spaces: the grains take their pixels, so room water lies only on the FREE cells
//!     (room pixels − bodies − cargo; `room_space.rs`) and flooding, pouring and the weight all follow
//!   (b) DIG: a body pixel dug from inside a room (its pixel joins the room) drops its crumb straight into the grid
//!       (`floating/dig.rs` cut_body ──► cargo_take_dug; cargo.dig_inside)
//! ```
//!
//! WHY entry is "straight above in the world": it works at any roll with one world read per opening pixel, needs
//! no change to the world's sand step, and a side opening's pixel never has a free world cell straight above it (the
//! room's own pixel is there), so only openings facing up-ish take grains. Slice 3 adds side entry as a pile slumps
//! (a grain resting diagonally above a side opening, `room_cargo/pour.rs`).
//!
//! **Conservation:** a grain is matter: `material_totals` counts every grid ([`Server::cargo_totals`]), the entry
//! moves a grain from the world into the grid (or swaps it with a room water pixel), the dig hook puts a dug pixel back
//! (+1 on the ledger, as a crumb does), `FillCargo` is a tool (ledger), a grain that pours out is written into one
//! world cell (or swaps with one water pixel), a body that goes puts its cargo back into the world (or, with nowhere
//! free, or by driftmail, through the exported line). `MaterialTotal` and `WaterTotal` stay exact.
//!
//! **Slices 2 and 3** live in their own files under `room_cargo/`: `weight.rs` (cargo weighs its body down),
//! `take.rs` (players collect, dig and vacuum it), `pour.rs` (players' boxes, pouring out, side entry, crossing between
//! rooms) and `release.rs` (a body or room that goes). Not yet: guests' windows (slice 4). Saves: brought forward from
//! slice 2 (`cargo_snapshot.rs`, the save's critical `!cargo` section). With `cargo.model: today` none of this runs
//! and every fingerprint is main's.

use super::body_dig::{DugPixel, Placement};
use crate::Server;
use sa_net::CargoGrain;
use sa_sim::cargo::{CargoGrid, StepRules};
use sa_sim::rooms::{Side, fill_cells};
use sa_world::{Behaviour, ID_MASK, LOOSE, MATERIAL_IDS, Material};
use std::collections::BTreeMap;
use std::time::Instant;

/// How often (ticks) every grid is checked for grains off room pixels (`CargoStats::misplaced`; the harness's
/// `CargoMisplaced` counts every tick itself).
const MISPLACED_EVERY: u64 = 60;

/// A loose grain that may come in: (room, opening pixel x, y in the picture, the grain's world cell, its byte).
type Waiting = (u16, i64, i64, (i64, i64), u8);

/// Room cargo's state (in `FloatingState`).
#[derive(Clone, Debug, Default)]
pub(crate) struct CargoState {
    /// Each body's cargo, by piece id (only bodies that hold or held grains).
    grids: BTreeMap<u32, CargoGrid>,
    /// (body, opening pixel x, y) ──► ticks in a row a loose grain has waited straight above that opening with the
    /// pixel inside free (the entry cap was used up): detector #19.
    waiting: BTreeMap<(u32, i64, i64), u32>,
    /// The cargo settings last tick (a change wakes every grid).
    last_tuning: Option<crate::cargo_tuning::CargoTuning>,
    pub(super) stats: CargoStats,
    // ---- Slices 2 and 3 (appended). ----
    /// Slice 2: each body's cargo weight as last worked out (`room_cargo/weight.rs`).
    loads: BTreeMap<u32, weight::CargoLoad>,
    /// Slice 2: the boxes (picture cells: x0, y0, x1, y1) of the players aboard each body holding cargo last tick: a
    /// box that moves wakes the body's cargo (grains may fall into the space it left).
    boxes: BTreeMap<u32, Vec<(i64, i64, i64, i64)>>,
    /// Slice 2 (`room_cargo/take.rs`): each player's dig budget into cargo (px at speed 1) and vacuum budget (px).
    scoops: BTreeMap<sa_net::PlayerId, f64>,
    vacuum: BTreeMap<sa_net::PlayerId, f64>,
    /// Slice 3 (`room_cargo/release.rs`): where each body holding cargo lay last tick, so a body that goes pours its
    /// cargo into the world where it was.
    last_at: BTreeMap<u32, Placement>,
    /// Slice 3: bodies whose cargo fell asleep with grains the world refused at an opening (its cell was taken); they
    /// are woken every `sleep_ticks` ticks, since the world there may have made room.
    refused: std::collections::BTreeSet<u32>,
}

/// Room cargo's numbers (the harness, the flight log, F9 reports). Counts "since the start" add up over the run;
/// the others are this tick's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CargoStats {
    /// Grains in every body's rooms now, and the bodies holding any.
    pub total_px: u64,
    pub bodies: u32,
    /// Since the start: grains that fell in through openings, pixels dug inside rooms that became cargo, grains put
    /// in by `FillCargo`, and grains that left with a body that went (exported).
    pub entered: u64,
    pub dug_in: u64,
    pub filled: u64,
    pub left_with_body: u64,
    /// Since the start: world crumbs the aboard crumb push moved out of a player's body into a free room pixel
    /// (`aboard_cargo.rs`; inside a cabin there is no air near).
    pub pushed_in: u64,
    /// Since the start: room water pixels swapped out into the world cell a grain left (the room was full), and room
    /// water `FillCargo` pushed out (through the ledger).
    pub water_swapped: u64,
    pub water_pushed_out: u64,
    /// Since the start: grid steps (a step = one awake body's grid worked out once).
    pub steps: u64,
    /// This tick: grids stepped, grains moved, grains that fell in, opening pixels read, grids awake.
    pub steps_tick: u32,
    pub moved_tick: u32,
    pub entered_tick: u32,
    pub reads_tick: u32,
    pub awake: u32,
    /// Grains on a pixel that isn't a room pixel (checked every 60 ticks): should always be 0.
    pub misplaced: u32,
    /// Detector #19: the longest any loose grain has waited straight above an open opening (ticks, now).
    pub waiting_ticks: u32,
    /// This tick's cost, µs (entry + step).
    pub us: u64,
    // ---- Slices 2 and 3 (appended). ----
    /// Since the start (slice 2): grains players collected, dug (scooped) and vacuumed out of rooms.
    pub collected: u64,
    pub scooped: u64,
    pub vacuumed: u64,
    /// Since the start (slice 3): grains that poured out through openings into world air, and those that swapped
    /// with world water (below the waterline: the water joined the room); grains that slid in through side openings;
    /// grains that moved from one room into another.
    pub poured_out: u64,
    pub poured_into_water: u64,
    pub side_entered: u64,
    pub between_rooms: u64,
    /// Since the start (slice 3): grains a body that went (dug away, settled, a room dissolved) put back into the
    /// world, and grains with nowhere free to go (exported, counted). Driftmail's are in `left_with_body`.
    pub released: u64,
    pub released_no_room: u64,
    /// This tick (slice 3): grains that left through openings.
    pub out_tick: u32,
    // ---- Fix run 21 (appended). ----
    /// Since the start: room water pixels a grain crossing into a full room swapped places with (they went to the
    /// room it left), and grains a body that went put into world water (that water pixel rose to the water's top).
    pub crossing_swaps: u64,
    pub released_into_water: u64,
    /// This tick (detector #25): room water that doesn't fit beside the grains in its room, px over every body (always
    /// 0 unless a path forgets to swap), and what doesn't fit because a loose body moved into a full room (kept and
    /// counted, drawn nowhere until the body moves out). Worked out with the room space (`room_space.rs`).
    pub over_full_px: u32,
    pub over_full_body_px: u32,
}

/// One body's cargo for a window or the harness: its picture size, every pixel's byte (0 = empty), the grains per
/// room (index = room id − 1), awake?, and a version that changes with every move (the window's redraw key).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BodyCargo {
    pub w: i64,
    pub h: i64,
    pub cells: Vec<u8>,
    pub per_room: Vec<u32>,
    pub awake: bool,
    pub version: u64,
    /// Slice 2: how much it weighs its body down now, kg (0 with `cargo.weight` off).
    pub kg: f64,
}

impl super::FloatingState {
    /// Body `id`'s cargo grid, if it holds any grains (None: no grid, or an empty one, so room space is exactly as
    /// before room cargo).
    pub(crate) fn cargo_grid(&self, id: u32) -> Option<&CargoGrid> {
        self.cargo.grids.get(&id).filter(|g| g.count() > 0)
    }

    /// Body `id`'s grains per room (index = room id − 1; empty: no cargo or no rooms).
    pub(crate) fn cargo_per_room(&self, id: u32) -> Vec<u32> {
        match (self.cargo_grid(id), self.rooms.get(&id)) {
            (Some(g), Some(r)) => g.per_room(r.room_map(), r.count()),
            _ => Vec::new(),
        }
    }

    /// Body `id`'s rooms changed shape (a dig, a chip): its grains may have somewhere new to go, so its cargo wakes.
    pub(crate) fn wake_cargo(&mut self, id: u32) {
        if let Some(g) = self.cargo.grids.get_mut(&id) {
            g.wake();
        }
    }

    /// Every body's cargo grid, in id order (`cargo_snapshot.rs`: the save).
    pub(crate) fn cargo_grids(&self) -> impl Iterator<Item = (&u32, &CargoGrid)> {
        self.cargo.grids.iter()
    }

    /// A body's grid back from a save (`cargo_snapshot.rs`). Fix run 21: one that was asleep gets one look at the next
    /// `cargo.sleep_ticks` tick, as grains the world refused at an opening do. WHY: the save doesn't say which sleeping
    /// grids were held up by a blocked hole; without a look their sand hung there for ever once the hole cleared. A
    /// look at one that wasn't held up moves nothing (an asleep grid is one a step wouldn't change) and isn't repeated.
    pub(crate) fn put_cargo_grid(&mut self, id: u32, grid: CargoGrid) {
        if grid.count() > 0 {
            if !grid.is_awake() {
                self.cargo.refused.insert(id);
            }
            self.cargo.grids.insert(id, grid);
        }
    }

    /// The cargo settings in force now count as seen (a load: no wake-up at the next tick).
    pub(crate) fn cargo_settings_seen(&mut self, t: crate::cargo_tuning::CargoTuning) {
        self.cargo.last_tuning = Some(t);
    }

    /// `aboard_cargo.rs`: the crumbs a player's push booked into ship `id`'s rooms go into its grid (their world
    /// cells are already air). Each was booked on an empty room pixel, so each fits: nothing is made or lost.
    pub(crate) fn take_pushed_cargo(&mut self, id: u32, grains: &[(i64, i64, u8)]) {
        if grains.is_empty() {
            return;
        }
        let Some(rooms) = self.rooms.get(&id) else {
            return;
        };
        let (w, h) = rooms.size();
        let grid = (self.cargo.grids.entry(id)).or_insert_with(|| CargoGrid::new(w, h));
        for &(x, y, cell) in grains {
            let put = grid.put(x, y, cell);
            debug_assert!(put, "a booked room pixel was taken");
        }
        grid.wake();
        self.cargo.stats.pushed_in += grains.len() as u64;
    }
}

impl CargoState {
    /// The bodies holding a grain now (`room_down.rs`: each has a roll its contents lie under).
    pub(super) fn holders(&self) -> std::collections::BTreeSet<u32> {
        (self.grids.iter())
            .filter(|(_, g)| g.count() > 0)
            .map(|(id, _)| *id)
            .collect()
    }
}

/// The world cell byte `FillCargo`'s `grain` puts in.
fn grain_cell(grain: CargoGrain) -> u8 {
    match grain {
        CargoGrain::Sand => Material::Sand as u8,
        CargoGrain::Gravel => Material::Gravel as u8,
        CargoGrain::DirtCrumbs => Material::Dirt as u8 | LOOSE,
        CargoGrain::StoneCrumbs => Material::Stone as u8 | LOOSE,
    }
}

impl Server {
    /// Before physics, after `room_water_lag` and before room space and flooding (see the file header): bodies gone
    /// take their cargo; then, with cargo on, each body's entry and step.
    pub(crate) fn room_cargo_tick(&mut self) {
        let started = Instant::now();
        self.cargo_forget_gone();
        let t = self.tuning.cargo;
        let st = &mut self.floating.cargo.stats;
        (st.steps_tick, st.moved_tick, st.entered_tick, st.reads_tick) = (0, 0, 0, 0);
        st.out_tick = 0;
        if self.floating.cargo.last_tuning != Some(t) {
            // A setting changed (the tip angle, sliding…): every grid works its grains out again.
            self.floating
                .cargo
                .grids
                .values_mut()
                .for_each(CargoGrid::wake);
            self.floating.cargo.last_tuning = Some(t);
        }
        self.cargo_wake_refused(); // slice 3 (`room_cargo/release.rs`)
        let mut waiting = BTreeMap::new();
        if t.on() && self.tuning.floating.rooms_on() {
            let ids: Vec<u32> = self.floating.rooms.keys().copied().collect();
            for id in ids {
                self.cargo_body(id, &mut waiting);
            }
        }
        self.floating.cargo.waiting = waiting;
        self.cargo_remember_places(); // slice 3 (`room_cargo/release.rs`)
        self.cargo_count_now();
        self.floating.cargo.stats.us = started.elapsed().as_micros() as u64;
    }

    /// One body's entry and step (see the file header). Weightless (under `floating.room_water_min_g`): nothing
    /// enters and nothing moves; the cargo turns with the hull, as room water does.
    fn cargo_body(&mut self, id: u32, waiting: &mut BTreeMap<(u32, i64, i64), u32>) {
        let Some(pose) = self.crumble.pieces().get(&id).map(|p| p.pose) else {
            return;
        };
        let felt = self.felt_in(id, pose);
        if felt.weightless {
            return;
        }
        self.cargo_enter(id, waiting);
        let t = self.tuning.cargo;
        let rules = StepRules {
            fall_mean: (self.tuning.sim.fall_px as f64 - 0.5)
                * self
                    .tuning
                    .gravity_here(pose.x, pose.y)
                    .g
                    .max(sa_sim::MIN_GRAVITY_G),
            slide: t.slide,
            tick: self.tick_count(),
            sleep_ticks: t.sleep_ticks,
        };
        // Slices 2 and 3 (`room_cargo/pour.rs`): players' boxes, openings to the world and crossings between rooms.
        let round = self.cargo_round_matters(id);
        // Ship tests S4: the direction of the pull the grains feel, thrust included (nothing pushes: the hull's own roll, as
        // before). WHY not the room water's roll: that trails the pull by the slosh lag, the time water takes to run
        // across a hold. Dry sand slides as soon as it is tipped too far; with the lag, a 3 g brake was over before any
        // sand moved.
        let roll = pose.angle + felt.lean.unwrap_or(0.0);
        let (Some(grid), Some(rooms)) = (
            self.floating.cargo.grids.get_mut(&id),
            self.floating.rooms.get(&id),
        ) else {
            return;
        };
        grid.snap_down(roll, t.tip_deg);
        if round {
            self.cargo_step_round(id, &rules);
            return;
        }
        let r = grid.step(rooms.room_map(), &rules);
        let st = &mut self.floating.cargo.stats;
        st.steps += r.stepped as u64;
        st.steps_tick += r.stepped;
        st.moved_tick += r.moved;
    }

    /// (a) Grains straight above body `id`'s openings to the outside move in (see the file header).
    fn cargo_enter(&mut self, id: u32, waiting: &mut BTreeMap<(u32, i64, i64), u32>) {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let at = Placement::of(piece.pose, &piece.bitmap);
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return;
        };
        let (w, h) = rooms.size();
        let cap = self.tuning.cargo.enter_cap_px;
        let width = self.world.size().width_px();
        // The grains that may come in: opening pixels to the outside, each with the world cell straight above it.
        let mut found: Vec<Waiting> = Vec::new();
        let mut side: Vec<Waiting> = Vec::new();
        let side_on = self.tuning.cargo.moves_through_openings(); // slice 3 (c): side entry
        let mut reads = 0;
        let mask = self.crumble.mask();
        for op in rooms.openings().iter().filter(|o| o.to == Side::Outside) {
            reads += 1;
            let (cx, cy) = at.world_cell((op.x, op.y));
            let (ax, ay) = ((cx).rem_euclid(width), cy - 1);
            if side_on {
                side.extend(self.side_grains(op, (cx, cy), &mask));
            }
            if !self.world.holds_row(ay) || mask.contains(ax, ay) {
                continue;
            }
            let cell = self.world.get_cell(ax, ay);
            if self.materials.kind(cell) == Behaviour::Powder {
                found.push((op.room, op.x, op.y, (ax, ay), cell));
            }
        }
        self.floating.cargo.stats.reads_tick += reads;
        if found.is_empty() && side.is_empty() {
            return;
        }
        let boxes = self.boxes_aboard(id); // slice 2: a player's box is solid to grains
        let in_box = |x: i64, y: i64| {
            (boxes.iter()).any(|&(x0, y0, x1, y1)| (x0..x1).contains(&x) && (y0..y1).contains(&y))
        };
        let mut grid =
            (self.floating.cargo.grids.remove(&id)).unwrap_or_else(|| CargoGrid::new(w, h));
        let mut taken = 0u32;
        let straight = found.len();
        for (k, (room, x, y, (ax, ay), cell)) in found.into_iter().chain(side).enumerate() {
            if grid.get(x, y) != 0 || in_box(x, y) || self.world.get_cell(ax, ay) != cell {
                continue; // the pixel inside is taken (the room is full there), or the grain already went
            }
            if taken >= cap {
                if k >= straight {
                    continue; // a side grain just waits (detector #19 watches the straight-above ones)
                }
                // Detector #19: a grain waits above an open opening only because of the cap.
                let n = self
                    .floating
                    .cargo
                    .waiting
                    .get(&(id, x, y))
                    .copied()
                    .unwrap_or(0);
                waiting.insert((id, x, y), n + 1);
                continue;
            }
            grid.put(x, y, cell);
            taken += 1;
            self.floating.cargo.stats.side_entered += (k >= straight) as u64;
            let left = self.cargo_swap_cell(id, room, &grid);
            self.cargo_write_world(ax, ay, left);
        }
        let st = &mut self.floating.cargo.stats;
        st.entered += taken as u64;
        st.entered_tick += taken;
        if grid.count() > 0 {
            self.floating.cargo.grids.insert(id, grid);
        }
    }

    /// What the world cell a grain just left becomes: air, or (the swap) one pixel of room `room`'s water when its
    /// water no longer fits in the room's free pixels beside the grains (and any bodies in it). WHY: grains sink and
    /// push water up; a room full of sand holds no water. Nothing is made or lost either way.
    fn cargo_swap_cell(&mut self, id: u32, room: u16, grid: &CargoGrid) -> u8 {
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return Material::Air as u8;
        };
        let cells = rooms.cells(room);
        let grains = cells.iter().filter(|&&(x, y)| grid.get(x, y) != 0).count() as u32;
        let bodies = (self.floating.space.get(&id))
            .and_then(|s| s.bodies_px.get(room as usize - 1).copied())
            .unwrap_or(0);
        let fits = (cells.len() as u32).saturating_sub(grains + bodies);
        let Some(w) = self.floating.water.get_mut(&id) else {
            return Material::Air as u8;
        };
        match w.counts.get_mut(room as usize - 1) {
            Some(c) if *c > fits => {
                *c -= 1;
                w.changed = true;
                self.floating.cargo.stats.water_swapped += 1;
                Material::Water as u8
            }
            _ => Material::Air as u8,
        }
    }

    /// Write `cell` into world cell (x, y), telling the simulation (a crumb's fade mark goes: cargo never fades) and
    /// waking the chunks round it.
    fn cargo_write_world(&mut self, x: i64, y: i64, cell: u8) {
        if self.world.set_cell(x, y, cell) {
            self.sim.pixel_written(x, y, cell);
            self.sim.wake_around(x, y);
            self.dirty.insert(self.world.chunk_of(x, y));
        }
    }

    /// (b) After a dig cut of body `id` (its rooms already took the cut): each dug pixel that is now a room pixel drops
    /// its crumb straight into the grid there (+1 on the ledger, as a crumb does: the cut took it off). Returns the dug
    /// pixels left for the world's crumbs (`drop_dig_crumbs`). With `cargo.dig_inside: as before` (or cargo off):
    /// all of them, as before.
    pub(crate) fn cargo_take_dug(&mut self, id: u32, dug: &[DugPixel]) -> Vec<DugPixel> {
        if let Some(g) = self.floating.cargo.grids.get_mut(&id) {
            g.wake(); // the rooms changed shape: the grains may have somewhere new to go
        }
        let Some(rooms) = (self.tuning.cargo.dig_into_room())
            .then(|| self.floating.rooms.get(&id))
            .flatten()
        else {
            return dug.to_vec();
        };
        let (w, h) = rooms.size();
        let inside: Vec<bool> = dug
            .iter()
            .map(|&(x, y, _)| rooms.room_at(x, y) > 0)
            .collect();
        if !inside.contains(&true) {
            return dug.to_vec();
        }
        let mut grid =
            (self.floating.cargo.grids.remove(&id)).unwrap_or_else(|| CargoGrid::new(w, h));
        let mut ledger = [0i64; MATERIAL_IDS];
        let mut rest = Vec::new();
        for (&(x, y, cell), &into) in dug.iter().zip(&inside) {
            if into && grid.put(x, y, (cell & ID_MASK) | LOOSE) {
                ledger[(cell & ID_MASK) as usize] += 1;
                self.floating.cargo.stats.dug_in += 1;
            } else {
                rest.push((x, y, cell));
            }
        }
        self.note_ledger(&ledger);
        if grid.count() > 0 {
            self.floating.cargo.grids.insert(id, grid);
        }
        rest
    }

    /// The `FillCargo` tool (see `sa_net::FloatingCmd::FillCargo`): `px` grains of `grain` into room `room` of the
    /// scenario's ship number `ship`, in the room's deepest free pixels along its cargo's down (a tool: the ledger).
    /// Room water that no longer fits beside them is taken out through the ledger too (counted).
    pub(crate) fn fill_cargo(&mut self, ship: u32, room: u32, grain: CargoGrain, px: u32) {
        if !self.tuning.cargo.on() {
            // WHY refused: with `cargo.model: today` no cargo is ever stepped or drawn, so grains put in would hang.
            eprintln!("FillCargo: room cargo is off (cargo.model: today)");
            return;
        }
        let Some(id) = self.nth_ship(ship) else {
            eprintln!("FillCargo: no ship number {ship}");
            return;
        };
        let Some(rooms) = self.floating.rooms.get(&id) else {
            eprintln!("FillCargo: ship {ship} has no rooms");
            return;
        };
        let r = room as u16;
        if r == 0 || r > rooms.count() {
            eprintln!("FillCargo: ship {ship} has no room {room}");
            return;
        }
        let (w, h) = rooms.size();
        // The room's free pixels now: no body on them (`room_space.rs`) and no grain.
        let free: Vec<(i64, i64)> = match self.room_space_of(id) {
            Some(s) => s.free[r as usize - 1].clone(),
            None => rooms.cells(r).to_vec(),
        };
        // Slice 2: never into a player's box (it is solid to grains; room water still fills round them).
        let room_free = free.len();
        let boxes = self.boxes_aboard(id);
        let free: Vec<(i64, i64)> = (free.into_iter())
            .filter(|&(x, y)| {
                !(boxes.iter())
                    .any(|&(x0, y0, x1, y1)| (x0..x1).contains(&x) && (y0..y1).contains(&y))
            })
            .collect();
        let mut grid =
            (self.floating.cargo.grids.remove(&id)).unwrap_or_else(|| CargoGrid::new(w, h));
        let (dx, dy) = grid.down();
        let spots = fill_cells(&free, px, ((dx * 256) as i32, (dy * 256) as i32));
        let cell = grain_cell(grain);
        let mut put = 0i64;
        for (x, y) in spots {
            put += grid.put(x, y, cell) as i64;
        }
        let mut ledger = [0i64; MATERIAL_IDS];
        ledger[(cell & ID_MASK) as usize] += put;
        // Room water that no longer fits beside the grains (free pixels less the ones just filled) goes out.
        let fits = (room_free as u32).saturating_sub(put as u32);
        if let Some(c) = (self.floating.water.get_mut(&id)).and_then(|w| {
            w.changed = true;
            w.counts.get_mut(r as usize - 1)
        }) && *c > fits
        {
            let out = *c - fits;
            *c = fits;
            ledger[Material::Water as usize] -= out as i64;
            self.floating.cargo.stats.water_pushed_out += out as u64;
        }
        self.note_ledger(&ledger);
        self.floating.cargo.stats.filled += put as u64;
        self.floating.cargo.grids.insert(id, grid);
        self.cargo_count_now();
    }

    /// Bodies that have gone (dug down to nothing, settled into blocks), or lost their rooms: their cargo goes back
    /// into the world where they lay (slice 3, `room_cargo/release.rs`; with `cargo.pours_out` = never: the ledger's
    /// exported line, as slice 1). Driftmail exports a ship's cargo with it (`space/driftmail.rs`).
    fn cargo_forget_gone(&mut self) {
        let gone: Vec<u32> = (self.floating.cargo.grids.keys().copied())
            .filter(|id| {
                !self.crumble.pieces().contains_key(id) || !self.floating.rooms.contains_key(id)
            })
            .collect();
        for id in gone {
            self.cargo_release_body(id);
        }
        self.floating
            .cargo
            .waiting
            .retain(|(id, _, _), _| self.floating.cargo.grids.contains_key(id));
    }

    /// The numbers that describe the cargo now (total, bodies, awake, waiting, misplaced every 60 ticks).
    fn cargo_count_now(&mut self) {
        let c = &self.floating.cargo;
        let total = c.grids.values().map(|g| g.count() as u64).sum();
        let bodies = c.grids.values().filter(|g| g.count() > 0).count() as u32;
        let awake = c
            .grids
            .values()
            .filter(|g| g.is_awake() && g.count() > 0)
            .count() as u32;
        let waiting = c.waiting.values().copied().max().unwrap_or(0);
        let misplaced = self
            .tick_count()
            .is_multiple_of(MISPLACED_EVERY)
            .then(|| self.cargo_misplaced());
        let st = &mut self.floating.cargo.stats;
        (st.total_px, st.bodies, st.awake, st.waiting_ticks) = (total, bodies, awake, waiting);
        if let Some(m) = misplaced {
            st.misplaced = m;
        }
    }

    /// Grains on a pixel that isn't a room pixel now, over every body (a grid whose body has no rooms: all of its
    /// grains). Should always be 0 (`CargoMisplaced`).
    pub fn cargo_misplaced(&self) -> u32 {
        (self.floating.cargo.grids.iter())
            .map(|(id, g)| match self.floating.rooms.get(id) {
                Some(r) => g.misplaced(r.room_map()),
                None => g.count(),
            })
            .sum()
    }

    /// Every body's cargo added to `out` by material (`material_totals`: cargo is matter).
    pub(crate) fn cargo_totals(&self, out: &mut [u64; 64]) {
        for g in self.floating.cargo.grids.values() {
            g.add_totals(out);
        }
    }

    /// A short number for every grain's place (the fingerprint mixes it in; 0 = no cargo anywhere, nothing mixed,
    /// so a run with no cargo keeps its old fingerprint).
    pub(crate) fn cargo_hash(&self) -> u64 {
        let mut h = 0u64;
        for (id, g) in self
            .floating
            .cargo
            .grids
            .iter()
            .filter(|(_, g)| g.count() > 0)
        {
            h = (h ^ (*id as u64).wrapping_add(g.hash())).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// Room cargo's numbers (the harness, the flight log, reports).
    pub fn cargo_stats(&self) -> CargoStats {
        self.floating.cargo.stats
    }

    /// Body `id`'s cargo (None: it holds none).
    pub fn body_cargo(&self, id: u32) -> Option<BodyCargo> {
        let g = self.floating.cargo_grid(id)?;
        let (w, h) = g.size();
        Some(BodyCargo {
            w,
            h,
            cells: g.cells().to_vec(),
            per_room: self.floating.cargo_per_room(id),
            awake: g.is_awake(),
            version: g.version(),
            kg: self.cargo_kg(id),
        })
    }

    /// A number that changes whenever body `id`'s grains move (0: it holds none), without copying the grid.
    pub fn cargo_version(&self, id: u32) -> u64 {
        self.floating.cargo_grid(id).map_or(0, CargoGrid::version)
    }

    /// The bodies holding cargo now, in id order.
    pub fn cargo_bodies(&self) -> Vec<u32> {
        (self.floating.cargo.grids.iter())
            .filter(|(_, g)| g.count() > 0)
            .map(|(id, _)| *id)
            .collect()
    }
}

#[cfg(test)]
mod tests;
// Slices 2 and 3 (plan G-0056), each in its own file.
mod pour; // slice 3: grains leave through openings, slide in through side openings, move between rooms
mod release; // slice 3: a body that goes, or a room that dissolves, puts its cargo back into the world
mod take; // slice 2: players collect, dig and vacuum cargo
mod weight; // slice 2: cargo weighs its body down
