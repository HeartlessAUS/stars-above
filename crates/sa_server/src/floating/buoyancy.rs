//! # Floating, the server's side: which pieces water holds up, and how much (Spike 1 M3, C3–C4; plan G-0024)
//!
//! **What it's for.** Once a tick, before the physics step (`floating_before_physics`, one call in `lib.rs`
//! `tick()`), every piece that can float (`BodyKind::floats`: not one frozen by a safety net) is looked at:
//!
//! ```text
//!   the waterline beside it (floating/waterline.rs) ── none ──► dry: no plan, nothing changes
//!        │ some
//!        ▼
//!   its displacing pixels (every pixel of its picture), each placed in the world at the piece's exact pose:
//!        under-water share of each = how far its centre is below the waterline there, 0–1 (a pixel half under: ½)
//!   ──► FloatPlan: the water they push aside (kg), where (their middle), the share under, the drag rate, wake?
//!        ──► the physics' force pass adds buoyancy and water drag (physics/float.rs)
//!   afloat = touching water AND no bottom pixel resting on rock, sand or another piece ──► it may not settle into
//!   blocks (C4; `floating.settle_afloat` ⚠ lets it)
//! ```
//!
//! WHY the exact pose, not the footprint's whole pixels: buoyancy that only changes when the body crosses a pixel
//! row has no resting point (too little push one row up, too much one row down), so a floating plank would chatter
//! up and down a pixel for ever, pushing water about and keeping chunks awake. Worked from the exact pose it changes
//! smoothly, and the plank comes to rest at the depth where its weight and the water's push are equal.
//!
//! WHY "the water one of its pixels pushes aside" comes from its own mass (mass ÷ average density ÷ pixels): Rapier's
//! mass for a one-material piece is its collider's area (pulled in 1 cm at its outline) × its density, a few percent
//! under its pixels' count for a small piece. Measuring the water with the same yardstick makes Archimedes exact: a
//! piece of density d floats with d × 100% of itself under, whatever its size.
//!
//! Spike 0 (`floating.model`) or buoyancy off: no plans and nothing afloat, so the game runs as before M3.

use super::waterline::{WaterView, Waterline, waterline_beside};
use crate::Server;
use crate::physics::FloatPlan;
use crate::piece::{Bitmap, Pose};
use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::PixelMask;
use sa_sim::water::liquid_lut;
use sa_world::{Behaviour, MaterialTable, World};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// The water drag's calibrated rate (per second, at full submersion, × `floating.water_drag`): a 2 × 2 planks block
/// dropped 40 px into still water stops bobbing (under 1 px/s) within 3 s (C3, measured by `float-crate`).
pub const WATER_DRAG_PER_S: f64 = 10.0;

/// What the floating step found for one piece this tick (F3, the harness's `Submerged` check).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloatInfo {
    /// Its displacing pixels under the waterline (fractions added up) and all of them.
    pub under: f64,
    pub total: u32,
    /// The waterline's highest reading beside it (px, y down).
    pub waterline: f64,
    /// Touching water with nothing solid under it (C4: it may not settle into blocks).
    pub afloat: bool,
    /// Gravity everywhere S1 (detector #15): the water its whole outline (hull and rooms) would push aside, kg, × the
    /// arcade push ([`crate::FloatingTuning::push_factor`]; 1 with the real model). Its mass ÷ this is the share it
    /// should float with under water (`floating/depth_watch.rs`).
    pub full_kg: f64,
}

impl FloatInfo {
    /// The share of it under water, percent.
    pub fn submerged_pct(&self) -> f64 {
        100.0 * self.under / self.total.max(1) as f64
    }
}

/// The floating step's work numbers (F3, harness): pieces touching water now, how many of them are afloat, wakes
/// because a waterline moved (since the start), and the last tick's time (µs). Fix run 8: water pixels standing on
/// floating ships' decks at the start of the tick (`floating/deck_water.rs`; flight log, `DeckWaterPeak`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloatingStats {
    pub in_water: usize,
    pub afloat: usize,
    pub woken: u64,
    pub us: u64,
    pub deck_water_px: u64,
    /// Fix run 9: the tallest water standing above the sea right beside any floating body (px;
    /// `floating/beside_ceiling.rs`; the flight log notes towers and plateaus). Fix run 10a: also thin pillars of
    /// still water over or round floating bodies and round players (E-0051, E-0065).
    pub water_above_sea_px: u64,
    /// Fix run 10a (E-0058): the most whole turns any floating piece has made in one direction lately (its net turn,
    /// fading over about 10 s, ÷ a full turn; `watch_turns`). A boat rocking on waves stays near 0; a block spinning
    /// like a windmill climbs past 1 (the flight log and detector #12).
    pub spin_turns: f64,
    /// Gravity everywhere S1 (detector #15): the floating body that rests furthest from the depth its weight says,
    /// once it has been still `floating.depth_watch_still_s` (`floating/depth_watch.rs`; all 0: none).
    pub depth: super::depth_watch::DepthOff,
    /// Plan G-0045 slice 2: the room finder's numbers (`floating/body_rooms.rs`).
    pub rooms: super::body_rooms::RoomFinderStats,
    /// Fix run 16 (E-0089): the same as `water_above_sea_px`, but only water that STANDS on the sea (wet all the way
    /// down to it): a drop or a pour falling beside a body doesn't count. Detector #12 (a tower warning) reads this
    /// (`floating/beside_ceiling.rs` `AboveSea`).
    pub water_standing_above_sea_px: u64,
    /// Fix run 17 (E-0097): water columns beside floating bodies read DRY since the start because their water was
    /// falling (a stream, a column a ship flies through; `floating.falling_water_lifts` off). The flight log counts it.
    pub falling_dry_columns: u64,
}

/// One piece's floating plan and what the harness and settling are told about it.
struct Found {
    plan: FloatPlan,
    info: FloatInfo,
}

impl Server {
    /// Before the physics step (see the file header): every floating piece's plan for the force pass, and which
    /// pieces are afloat for settling.
    pub(crate) fn floating_before_physics(&mut self) {
        let started = Instant::now();
        // Plan G-0045 slice 2: new bodies get their rooms by shape first, so buoyancy sees them this tick. Slice 5:
        // `Server::tick` calls `find_body_rooms` just before this, on its own lap (`TickPart::Rooms`).
        let mut plans = BTreeMap::new();
        let mut infos = BTreeMap::new();
        if self.tuning.floating.buoyancy_on() {
            for id in self.floating_candidates() {
                if let Some(f) = self.float_piece(id) {
                    plans.insert(id, f.plan);
                    infos.insert(id, f.info);
                }
            }
        }
        // Gravity everywhere S1: a gravity or model change wakes sleeping floaters (`floating/gravity_change.rs`).
        self.wake_floaters_on_gravity_change(&mut plans);
        let woken = plans.values().filter(|p| p.wake).count() as u64;
        let gone = self.forget_gone_ships_rooms(); // run 4 (finding 5): a gone ship takes its rooms and water
        self.floating.flood.stats.left_with_ship += gone;
        self.room_water_lag(); // D3: the room water's lagged roll, the short way round (`floating/room_water.rs`)
        self.room_cargo_tick(); // plan G-0056: grains into rooms through openings, and their sand step (`room_cargo.rs`)
        self.update_room_spaces(); // fix run 17 (E-0096): room pixels free of loose bodies (`floating/room_space.rs`)
        self.flood_rooms(); // run 4 (D4): water in and out through openings (`floating/flooding.rs`)
        self.room_water_floats(&mut plans); // fix run 17 (E-0096): bodies in room water (`floating/room_space.rs`)
        self.room_water_loads(&mut plans); // D3: room water's weight (`floating/room_water.rs`)
        self.cargo_loads(&mut plans); // plan G-0056 slice 2: cargo's weight joins it (`room_cargo/weight.rs`)
        self.add_test_push(&mut plans); // ship tests S4: a script's steady push on a ship (`floating/room_down.rs`)
        self.hold_up_unsinkable(&mut plans); // run 5a (E2): with sinking off, at most 90% under (`floating/sinking.rs`)
        self.wind_loads(&mut plans, &infos); // Spike 1 M4 slice 2: the wind on every body, afloat or not (`wind/bodies.rs`)
        let afloat: BTreeSet<u32> = (infos.iter())
            .filter(|(_, i)| i.afloat)
            .map(|(id, _)| *id)
            .collect();
        let st = &mut self.floating.float_stats;
        (st.in_water, st.afloat) = (infos.len(), afloat.len());
        st.woken += woken;
        self.floating.last_waterline = (infos.iter()).map(|(id, i)| (*id, i.waterline)).collect();
        self.floating.bodies = infos;
        // Gravity everywhere S1 (detector #15): any body at rest at the wrong depth for its weight (watching only).
        self.floating.float_stats.depth = self.watch_depths(&plans);
        self.crumble.set_float_plans(plans);
        let no_settle = if self.tuning.floating.settle_afloat {
            BTreeSet::new()
        } else {
            afloat
        };
        self.crumble.set_afloat(no_settle);
        // Fix run 8 (E-0041): the water these bodies push aside goes out beside them (`crumble/beside.rs`).
        let beside = (self.floating.bodies.keys().copied())
            .filter(|_| self.tuning.floating.water_out_beside)
            .collect();
        self.crumble.set_water_beside(beside);
        // Fix run 9 (E-0047/E-0051): never above the sea round them (`floating/beside_ceiling.rs`).
        let ceilings = self.beside_ceilings();
        self.crumble.set_beside_ceilings(ceilings);
        self.floating.float_stats.deck_water_px = self.deck_water_px(); // fix run 8 (`floating/deck_water.rs`)
        let above = self.water_above_sea_px(); // fix run 9; fix run 16: read two ways
        self.floating.float_stats.water_above_sea_px = above.reach;
        self.floating.float_stats.water_standing_above_sea_px = above.standing;
        // Fix run 17 (E-0097): falling columns read dry since the start (`waterline.rs`).
        self.floating.float_stats.falling_dry_columns = self.floating.falling_dry.get();
        self.floating.float_stats.spin_turns = self.watch_turns(); // fix run 10a (E-0058)
        self.floating.float_stats.us = started.elapsed().as_micros() as u64;
    }

    /// Fix run 10a (E-0058): every floating piece's net turn lately (see [`FloatingStats::spin_turns`]), and the most
    /// whole turns any of them has made. Watching only: nothing here changes the game.
    ///
    /// ```text
    ///   each tick: net = net × 0.9983 + (angle now − angle last tick, the short way round)
    ///   a steady spin of w rad/s settles at net ≈ 10 × w  (so 0.63 rad/s, a turn every 10 s, reads 1 turn)
    /// ```
    ///
    /// Fix run 11 (E-0070, E-0071): a tick's turn isn't added while a player touches the piece, nor for
    /// `floating.spin_watch_hands_off_s` after (it still fades). Hearty jumping on and swimming against the small
    /// planks block rolled it a whole turn in two seconds: a fair tumble, which the watch reported as a windmill.
    fn watch_turns(&mut self) -> f64 {
        let tau = std::f64::consts::TAU;
        let hands_off =
            (self.tuning.floating.spin_watch_hands_off_s.max(0.0) * 60.0).round() as u32;
        let boxes = self.player_world_boxes();
        let width = self.world.size().width_px();
        let mut turns = BTreeMap::new();
        let mut most: f64 = 0.0;
        for id in self.floating.bodies.keys() {
            let Some(p) = self.crumble.pieces().get(id) else {
                continue;
            };
            let angle = p.pose.angle;
            let (last, net, quiet) =
                (self.floating.turns.get(id).copied()).unwrap_or((angle, 0.0, u32::MAX));
            let touched = boxes.iter().any(|&b| touches(p.bounds(), b, width));
            let quiet = if touched { 0 } else { quiet.saturating_add(1) };
            let step = (angle - last + std::f64::consts::PI).rem_euclid(tau) - std::f64::consts::PI;
            let net = watch_step(net, step, hands_off == 0 || quiet > hands_off);
            most = most.max(net.abs() / tau);
            turns.insert(*id, (angle, net, quiet));
        }
        self.floating.turns = turns;
        most
    }

    /// Fix run 11: every player's box in world pixels (top-left), for the spin watch (and S1's depth watch).
    pub(super) fn player_world_boxes(&self) -> Vec<(i64, i64)> {
        let places = self.crumble.places();
        self.players.iter().map(|p| p.world_box(places)).collect()
    }

    /// The pieces water can hold up: every piece but those frozen by a safety net (`BodyKind::floats`).
    fn floating_candidates(&self) -> Vec<u32> {
        (self.crumble.pieces().values())
            .filter(|p| p.kind().floats() && !p.is_frozen())
            .map(|p| p.id)
            .collect()
    }

    /// One piece's plan (None: it doesn't touch water, or has no body).
    fn float_piece(&self, id: u32) -> Option<Found> {
        let piece = self.crumble.pieces().get(&id)?;
        let mass = self.crumble.physics()?.piece_motion(id)?.mass;
        let lut = liquid_lut(&self.materials);
        let mask = self.crumble.mask();
        let view = WaterView {
            world: &self.world,
            liquid: &lut,
            mask: &mask,
            bodies: self.water.bodies.as_ref(),
            springs: Some(&self.water.waves.springs),
            // Fix run 17 (E-0097): falling water beside a body (a column it flies through) holds nothing up and
            // drags nothing; ⚠ `floating.falling_water_lifts` on = before fix run 17.
            falling: (!self.tuning.floating.falling_water_lifts).then(|| self.sim.falling()),
            falling_dry: Some(&self.floating.falling_dry), // fix run 17: the flight log's counter
        };
        let wl = waterline_beside(&view, piece.bounds());
        if !wl.touches_water() {
            return None; // dry: no plan
        }
        let top = wl.top()?;
        // D1/C3: a ship pushes aside the water of its hull AND its rooms (the air in its holds floats it).
        let rooms = (self.crumble.room_cells(id)).filter(|_| self.tuning.floating.rooms_on());
        let (under, centre, total) = under_water(&piece.bitmap, rooms, piece.pose, &wl);
        let kg_per_px = water_kg_per_px(&self.materials, &piece.bitmap, mass);
        let moved =
            (self.floating.last_waterline.get(&id)).is_none_or(|&was| (top - was).abs() >= 1.0);
        // Plan G-0045 slice 2: a body doesn't rest on its OWN rooms (a dug hole that joined a room sits under a wall
        // pixel, and the mask holds room pixels): without this a holed raft "rests on ground" in open water and
        // settles. Fix run 20: ships too, however they got their rooms. They never settle, but a boat holed through
        // its floor read "resting" all the way down, so the depth watch (`depth_watch.rs`) skipped it, and the piece
        // limit (`crumble/budget.rs`) and the F5 afloat count missed it (script `holed-boat-afloat-until-seabed`).
        let own: &[(i64, i64)] = self.crumble.room_footprint(id).unwrap_or_default();
        let afloat = !on_solid_ground(
            &piece.footprint,
            &self.world,
            &self.materials,
            &mask,
            own,
            self.tuning.floating.powder_ground_px, // fix run 16 (E-0088)
        );
        // Gravity everywhere S1 (G-0049): the arcade model's push (exactly 1 with the real model, and at 1 g), and the
        // water drag × √g where the body is (exactly 1 at 1 g, or with the setting off: before S1).
        let f = &self.tuning.floating;
        let push = f.push_factor(self.tuning.planet_g);
        let here = self.tuning.gravity_here(piece.pose.x, piece.pose.y);
        let drag_factor = f.drag_factor(&here);
        let plan = FloatPlan {
            displaced_kg: under * kg_per_px * push,
            centre,
            share: under / total.max(1) as f64,
            drag_per_s: WATER_DRAG_PER_S * f.water_drag * drag_factor,
            // Fix run 14 (E-0076): it falls asleep at speeds × the same √g (see `FloatPlan::sleep_scale`).
            sleep_scale: drag_factor,
            // I-0161 run 2 S3: above the meet speed it pays for the water it hits instead (`meet.rs`).
            drag_top: if f.meets_water() {
                (self.tuning).water_meet_speed_at(piece.pose.x, piece.pose.y)
            } else {
                0.0
            },
            wake: moved,
            // Fix run 10a (E-0058): on sloping water the push turns a small body as if square to the surface.
            slope: if piece.bounds().2 - piece.bounds().0 <= self.tuning.floating.slope_buoyancy_px
            {
                wl.slope()
            } else {
                0.0
            },
            ..FloatPlan::default()
        };
        let info = FloatInfo {
            under,
            total,
            waterline: top,
            afloat,
            full_kg: total as f64 * kg_per_px * push,
        };
        Some(Found { plan, info })
    }

    /// What the floating step found for piece `id` this tick (None: it isn't touching water).
    pub fn float_info(&self, id: u32) -> Option<FloatInfo> {
        self.floating.bodies.get(&id).copied()
    }

    /// The floating step's work numbers.
    pub fn floating_stats(&self) -> FloatingStats {
        self.floating.float_stats
    }
}

/// A bitmap's non-empty pixels placed in the world at `pose` (their centres; x as the footprint has it). See
/// `piece.rs` `footprint` for the turn: a bitmap offset (u, v) from its centre lands at
/// (x + u cos − v sin, y + u sin + v cos). (Since the M3 close-out only the test's [`under_water_old`] uses it.)
#[cfg(test)]
fn placed_pixels(bitmap: &Bitmap, pose: Pose) -> impl Iterator<Item = (f64, f64)> + '_ {
    let (s, c) = pose.angle.sin_cos();
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    (bitmap.cells.iter().enumerate())
        .filter(|(_, cell)| **cell != 0)
        .map(move |(i, _)| {
            let u = (i as i64 % bitmap.w) as f64 + 0.5 - hw;
            let v = (i as i64 / bitmap.w) as f64 + 0.5 - hh;
            (pose.x + u * c - v * s, pose.y + u * s + v * c)
        })
}

/// How much of the bitmap at `pose` (and of a ship's `rooms`, the same size) is under the waterline: the pixels'
/// under-water shares added up (each 0–1: its centre's depth below the waterline + ½, clamped), the middle of what's
/// under (world px), and the pixel count.
///
/// M3 close-out (P1 speed, "same answers, less time"; ~80 µs of every harbour tick for a boat's ~6,000 pixels):
/// - the pixels are walked row by row, so each one's column and row are counted, not divided out of its index;
/// - a whole row that lies at least 2 px above the lowest the waterline can be (the lower of its two sides) is only
///   counted: every pixel in it would add a share of exactly 0, and adding 0 never changes a sum.
///
/// Same pixels in the same order, same arithmetic for every pixel that counts, so the same numbers to the last bit
/// (`the_faster_under_water_gives_the_old_numbers` compares it with [`under_water_old`]).
fn under_water(
    bitmap: &Bitmap,
    rooms: Option<&Bitmap>,
    pose: Pose,
    wl: &Waterline,
) -> (f64, (f64, f64), u32) {
    // The waterline under the body lies between its two sides' readings, so no surface is higher (smaller y) than
    // the higher one. (No water at all: every pixel's share would be skipped anyway.)
    let highest_surface = [wl.left, wl.right]
        .iter()
        .flatten()
        .map(|s| s.y)
        .fold(f64::INFINITY, f64::min);
    let (s, c) = pose.angle.sin_cos();
    let line = wl.sampler(); // the same answers as `wl.y_at`, without re-working the line for every pixel
    let (mut under, mut sx, mut sy, mut total) = (0.0, 0.0, 0.0, 0u32);
    for b in std::iter::once(bitmap).chain(rooms) {
        let (hw, hh) = (b.w as f64 / 2.0, b.h as f64 / 2.0);
        // The row's lowest point is at one of its two ends (a straight row, turned).
        let (u_first, u_last) = (0.5 - hw, (b.w - 1) as f64 + 0.5 - hw);
        let lowest_end = (u_first * s).max(u_last * s);
        for (row, cells) in b.cells.chunks(b.w.max(1) as usize).enumerate() {
            let v = row as f64 + 0.5 - hh;
            // WHY a 2 px margin: the bound is worked out a little differently from each pixel's y, so it may round
            // differently in the last bits; 2 px is far more than that, so a skipped row is surely all above water.
            if pose.y + v * c + lowest_end + 0.5 < highest_surface - 2.0 {
                total += cells.iter().filter(|&&k| k != 0).count() as u32;
                continue;
            }
            for (col, _) in cells.iter().enumerate().filter(|(_, k)| **k != 0) {
                let u = col as f64 + 0.5 - hw;
                let (x, y) = (pose.x + u * c - v * s, pose.y + u * s + v * c);
                total += 1;
                let Some(surface) = line.at(x) else {
                    continue;
                };
                let f = (y + 0.5 - surface).clamp(0.0, 1.0);
                (under, sx, sy) = (under + f, sx + f * x, sy + f * y);
            }
        }
    }
    let centre = if under > 0.0 {
        (sx / under, sy / under)
    } else {
        (pose.x, pose.y)
    };
    (under, centre, total)
}

/// [`under_water`] as it was before the M3 close-out (every pixel, one index at a time), kept for the test.
#[cfg(test)]
fn under_water_old(
    bitmap: &Bitmap,
    rooms: Option<&Bitmap>,
    pose: Pose,
    wl: &Waterline,
) -> (f64, (f64, f64), u32) {
    let (mut under, mut sx, mut sy, mut total) = (0.0, 0.0, 0.0, 0u32);
    let room_px = rooms.into_iter().flat_map(|r| placed_pixels(r, pose));
    for (x, y) in placed_pixels(bitmap, pose).chain(room_px) {
        total += 1;
        let Some(surface) = wl.y_at(x) else {
            continue;
        };
        let f = (y + 0.5 - surface).clamp(0.0, 1.0);
        (under, sx, sy) = (under + f, sx + f * x, sy + f * y);
    }
    let centre = if under > 0.0 {
        (sx / under, sy / under)
    } else {
        (pose.x, pose.y)
    };
    (under, centre, total)
}

/// The mass of water one of the bitmap's pixels pushes aside, kg: the body's own mass ÷ its average density ÷ its
/// pixel count (see the file header's WHY), × water's own density (run 4, finding 6: from the materials table, 1.0 as
/// shipped, so nothing changes until a mod changes water). Fix run 17: room water's push on bodies uses it too.
pub(super) fn water_kg_per_px(table: &MaterialTable, bitmap: &Bitmap, mass: f64) -> f64 {
    let (sum, n) = (bitmap.cells.iter())
        .filter(|&&c| c != 0)
        .fold((0.0f64, 0u32), |(s, n), &c| {
            (s + table.density(c) as f64, n + 1)
        });
    if n == 0 || sum <= 0.0 {
        return 0.0;
    }
    mass / (sum / n as f64) / n as f64 * super::room_water::water_density(table)
}

/// C4: does some bottom pixel of the footprint rest on something solid (rock, sand or another piece; not water or
/// air)? A column's bottom pixel is its lowest footprint pixel. Plan G-0045 slice 2: `own_rooms` (world pixels of the
/// body's own rooms; empty for a body with none) count as part of the body, so it never rests on them.
/// Fix run 16 (E-0088): loose powder (sand, crumbs) holds a body up only if it rests on something within
/// `powder_reach` px (`floating.powder_ground_px`; see [`holds_up`]).
fn on_solid_ground(
    footprint: &[(i64, i64)],
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    own_rooms: &[(i64, i64)],
    powder_reach: i64,
) -> bool {
    // M3 close-out (P1 speed, "same answer, less time"): the lowest pixel of each column is kept in a plain list
    // indexed by column (from the leftmost one) instead of an ordered map: a boat's footprint and rooms are ~6,000
    // pixels, and the map's look-up for each was ~80 µs of every harbour tick. The same columns and the same lowest
    // rows are tested, and "any column rests on something" doesn't depend on the order they're tested in.
    // `the_column_list_gives_the_ordered_maps_answers` compares it with the old version below.
    let all = || footprint.iter().chain(own_rooms);
    let Some(left) = all().map(|&(x, _)| x).min() else {
        return false;
    };
    let right = all().map(|&(x, _)| x).max().unwrap_or(left);
    if right - left > MAX_COLUMN_LIST {
        // WHY: a body's columns are next to each other, so this never happens in play; if it ever did (pixels
        // wrapped round the planet), the list would be huge, and the old map gives the same answer.
        return on_solid_ground_by_map(footprint, world, table, mask, own_rooms, powder_reach);
    }
    let mut lowest: Vec<Option<i64>> = vec![None; (right - left + 1) as usize];
    for &(x, y) in all() {
        let e = &mut lowest[(x - left) as usize];
        *e = Some(e.map_or(y, |was| was.max(y)));
    }
    (left..=right)
        .zip(lowest)
        .any(|(x, low)| low.is_some_and(|y| holds_up(world, table, mask, (x, y + 1), powder_reach)))
}

/// Fix run 16 (E-0088): does the pixel at (x, y), right under a body's column, hold the body up? Another piece or
/// anything static (rock, dirt, held sand) does; water and air don't. Loose powder (sand, crumbs) does only if,
/// down its column, it rests on something that isn't water or air within `powder_reach` px (a heap deeper than that
/// counts as ground). `powder_reach` 0: any powder holds it up (before fix run 16).
///
/// WHY: crumbs dug out of a raft float on the water inside and under it (crate crumbs are lighter than water). One
/// floating crumb under one column made the raft "rest on ground" in deep water, so it settled into blocks there,
/// which nothing held: 3,558 px of rubble, the raft "exploded into stable sand" (Hearty's report E-0088).
fn holds_up(
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    (x, y): (i64, i64),
    powder_reach: i64,
) -> bool {
    let rests = |c: u8| c != 0 && table.kind(c) != Behaviour::Liquid;
    let below = world.get_cell(x, y);
    if mask.contains(x, y) || (rests(below) && table.kind(below) != Behaviour::Powder) {
        return true;
    }
    if !rests(below) {
        return false; // water or air
    }
    if powder_reach <= 0 {
        return true;
    }
    for d in 1..=powder_reach {
        let c = world.get_cell(x, y + d);
        if mask.contains(x, y + d) || (rests(c) && table.kind(c) != Behaviour::Powder) {
            return true; // the powder rests on rock or a piece
        }
        if !rests(c) {
            return false; // the powder floats on water, or hangs over air
        }
    }
    true // a heap deeper than the reach: ground
}

/// The widest body (px) [`on_solid_ground`] keeps a column list for (far wider than any ship).
const MAX_COLUMN_LIST: i64 = 4096;

/// The ordered-map version of [`on_solid_ground`] (plan G-0045 slice 2): the fallback for an impossibly wide body,
/// and what the test compares the faster one with.
fn on_solid_ground_by_map(
    footprint: &[(i64, i64)],
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    own_rooms: &[(i64, i64)],
    powder_reach: i64,
) -> bool {
    let mut lowest: BTreeMap<i64, i64> = BTreeMap::new();
    for &(x, y) in footprint.iter().chain(own_rooms) {
        let e = lowest.entry(x).or_insert(y);
        *e = (*e).max(y);
    }
    (lowest.iter()).any(|(&x, &y)| holds_up(world, table, mask, (x, y + 1), powder_reach))
}

/// Fix run 10a (E-0058): how fast the spin watch forgets a turn (about 10 s at 60 ticks a second).
const TURN_FADE: f64 = 1.0 - 1.0 / 600.0;

/// One tick of the spin watch for one piece (see `watch_turns`): last tick's net turn faded, plus this tick's `step`
/// (radians) when it `counts` (fix run 11: not while a player is touching it).
fn watch_step(net: f64, step: f64, counts: bool) -> f64 {
    net * TURN_FADE + if counts { step } else { 0.0 }
}

/// Fix run 11: does a player box with its top-left at `player` (world px) touch a piece within `bounds` (x0, y0, x1,
/// y1; world px, x1/y1 one past the end), with a 2 px margin? Across the wrap seam too (`width` px round).
pub(super) fn touches(bounds: (i64, i64, i64, i64), player: (i64, i64), width: i64) -> bool {
    const MARGIN: i64 = 2; // a box resting on (or pressing against) a piece is a pixel or two off its bounds
    let (x0, y0, x1, y1) = bounds;
    let (px, py) = player;
    let rows = py < y1 + MARGIN && py + PLAYER_H > y0 - MARGIN;
    // Columns: the player's left edge from the piece's left edge less the box and margin, the short way round.
    let span = (x1 - x0) + PLAYER_W + 2 * MARGIN;
    let off = (px - (x0 - PLAYER_W - MARGIN)).rem_euclid(width.max(1));
    rows && off < span
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FloatingTuning;
    use crate::floating::waterline::Side;

    fn block(w: i64, h: i64, cell: u8) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                b.set(x, y, cell);
            }
        }
        b
    }

    /// Fix run 10a (E-0058, the windmill): a 16 × 16 planks block (density 0.7) under a waterline 4.5 px higher on
    /// the left than on the right, 19 px apart (what the harbour's planks block read while it spun), started tilted
    /// 17°. With the push straight up (slope 0 in the plan: before fix run 10a) it never rests and turns round and
    /// round; with the slope in the plan it falls asleep within 10 s. Also on 2 and 8 px slopes and level water.
    #[test]
    fn a_small_block_on_sloping_water_comes_to_rest() {
        let ride = |slope_px: f64, with_slope: bool| -> (bool, f64) {
            let mut p = one_planks_block();
            let b = block(16, 16, sa_world::Material::Crate as u8);
            let kg = water_kg_per_px(
                &MaterialTable::builtin(),
                &b,
                p.piece_motion(1).unwrap().mass,
            );
            let wl = Waterline {
                left: Some(Side {
                    x: 90,
                    y: 100.0 - slope_px,
                }),
                right: Some(Side { x: 109, y: 100.0 }),
            };
            let (mut turned, mut last) = (0.0, 0.3);
            for _ in 0..600 {
                let (pose, _) = p.piece_pose(1).unwrap();
                turned += (pose.angle - last).abs();
                last = pose.angle;
                let (under, centre, total) = under_water(&b, None, pose, &wl);
                let plan = FloatPlan {
                    displaced_kg: under * kg,
                    centre,
                    share: under / total as f64,
                    drag_per_s: WATER_DRAG_PER_S,
                    slope: if with_slope { wl.slope() } else { 0.0 },
                    ..FloatPlan::default()
                };
                p.set_float_plans(BTreeMap::from([(1, plan)]));
                p.step(1.0 / 60.0, 900.0);
            }
            (p.piece_pose(1).unwrap().1, turned)
        };
        let (asleep, turned) = ride(4.5, false);
        assert!(
            !asleep && turned > 6.0,
            "fail-first: straight up, it spins ({turned:.1} rad in 10 s, asleep {asleep})"
        );
        for slope in [0.0, 2.0, 4.5, 8.0] {
            let (asleep, turned) = ride(slope, true);
            assert!(
                asleep,
                "slope {slope}: asleep after 10 s ({turned:.1} rad turned)"
            );
            assert!(turned < 2.0, "slope {slope}: turned {turned:.1} rad");
        }
    }

    /// A 16 × 16 planks block (density 0.7, as `crumble.rs` scales it) tilted 0.3 rad at (100, 100) in an empty sky.
    fn one_planks_block() -> crate::physics::Physics {
        use sa_world::{Material, WorldSize};
        let t = MaterialTable::builtin();
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 8,
        };
        let w = World::new_filled(size, 0, Material::Air);
        let mut p = crate::physics::Physics::new(&w, &t, 32);
        let pose = Pose {
            x: 100.0,
            y: 100.0,
            angle: 0.3,
        };
        p.add_piece(
            1,
            &block(16, 16, Material::Crate as u8),
            pose,
            32,
            0.7 * 4.0,
        );
        p
    }

    /// A level 16 × 16 body whose bottom is 5.5 px under a flat waterline: 5.5 rows × 16 under, centred 2.75 px
    /// above its bottom; tilted 90° it's the same (a square).
    #[test]
    fn the_under_water_share_follows_the_exact_pose() {
        let b = block(16, 16, sa_world::Material::Crate as u8);
        let wl = Waterline {
            left: Some(Side { x: 80, y: 100.0 }),
            right: Some(Side { x: 120, y: 100.0 }),
        };
        let pose = Pose {
            x: 100.0,
            y: 97.5, // bottom at 105.5
            angle: 0.0,
        };
        let (under, centre, total) = under_water(&b, None, pose, &wl);
        assert_eq!(total, 256);
        assert!((under - 5.5 * 16.0).abs() < 1e-9, "{under}");
        assert!((centre.1 - (105.5 - 2.75)).abs() < 0.1, "{centre:?}");
        let turned = Pose {
            angle: std::f64::consts::FRAC_PI_2,
            ..pose
        };
        let (u2, _, _) = under_water(&b, None, turned, &wl);
        assert!((u2 - under).abs() < 1e-6, "{u2}");
    }

    /// One material: the water a pixel pushes aside is exactly mass ÷ density ÷ pixels.
    #[test]
    fn the_water_per_pixel_uses_the_bodys_own_mass() {
        let t = MaterialTable::builtin();
        let b = block(16, 16, sa_world::Material::Crate as u8);
        let got = water_kg_per_px(&t, &b, 0.7 * 4.0);
        assert!((got - 4.0 / 256.0).abs() < 1e-6, "{got}");
    }

    /// Fix run 11 (E-0070, E-0071): the spin watch. A piece left alone turning 0.63 rad/s (a turn every 10 s) climbs
    /// past detector #13's 1 turn within a minute, as fix run 10a built it (a windmill is still seen); the same turning
    /// while a player touches it (they roll it) counts nothing, and a turn counted before fades.
    #[test]
    fn the_spin_watch_counts_only_turning_nobody_is_touching() {
        let step = 0.63 / 60.0;
        let mut alone = 0.0;
        let mut rolled = 0.0;
        for _ in 0..3600 {
            alone = watch_step(alone, step, true);
            rolled = watch_step(rolled, step, false);
        }
        let turn = std::f64::consts::TAU;
        assert!(alone / turn > 1.0, "alone: {:.2} turns", alone / turn);
        assert_eq!(rolled, 0.0, "rolled by a player: nothing");
        let mut fading = turn;
        for _ in 0..600 {
            fading = watch_step(fading, 0.5, false);
        }
        assert!(fading < 0.4 * turn, "{fading}");
    }

    /// Fix run 11: a player box touching a piece's bounds (within 2 px, any side, across the wrap seam) counts as
    /// touching it; 3 px away doesn't.
    #[test]
    fn a_player_box_touches_a_piece_within_two_px() {
        let piece = (100, 50, 116, 66); // a 16 × 16 block
        let w = 1000;
        assert!(touches(piece, (104, 50 - PLAYER_H), w), "standing on it");
        assert!(
            touches(piece, (100 - PLAYER_W - 2, 55), w),
            "2 px to its left"
        );
        assert!(
            !touches(piece, (100 - PLAYER_W - 3, 55), w),
            "3 px to its left"
        );
        assert!(touches(piece, (117, 55), w), "beside its right");
        assert!(!touches(piece, (119, 55), w), "3 px to its right");
        assert!(!touches(piece, (104, 69), w), "3 px below");
        let seam = (995, 50, 1011, 66); // a block across the seam
        assert!(touches(seam, (5, 55), w), "across the seam");
    }

    /// M3 close-out (P1 speed): the column-list `on_solid_ground` gives the ordered map's answer for blobs of pixels
    /// all over a messy world (ground, water, sand, other pieces' pixels below them), with and without own rooms, and
    /// across the planet's wrap seam (x unwrapped, as footprints are). Both answers come out true and false often.
    #[test]
    fn the_column_list_gives_the_ordered_maps_answers() {
        use sa_world::Material;
        let t = MaterialTable::builtin();
        let mut w = crate::tests::flat_world();
        let width = w.size().width_px();
        let mut mask = PixelMask::new(w.size());
        let mut s: u64 = 99;
        let mut next = |m: u64| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) % m
        };
        for x in 0..width {
            if next(3) == 0 {
                w.set(x, 40 + next(80) as i64, Material::Water);
            }
            if next(5) == 0 {
                w.set(x, 40 + next(80) as i64, Material::Sand);
            }
            if next(7) == 0 {
                mask.insert(x, 40 + next(80) as i64);
            }
        }
        let (mut yes, mut no) = (0, 0);
        for _ in 0..400 {
            let (x0, y0) = (next(width as u64 + 40) as i64 - 20, 30 + next(100) as i64);
            let (bw, bh) = (1 + next(40) as i64, 1 + next(20) as i64);
            let blob: Vec<(i64, i64)> = (0..bh)
                .flat_map(|dy| (0..bw).map(move |dx| (x0 + dx, y0 + dy)))
                .filter(|&(x, y)| (x * 7 + y * 3) % 5 != 0) // ragged: some columns' lowest pixel is higher
                .collect();
            let rooms: Vec<(i64, i64)> = (0..bw).map(|dx| (x0 + dx, y0 + bh)).collect();
            for own in [&[][..], &rooms[..]] {
                // Fix run 16: both with powder counted as before (reach 0) and with the default reach.
                for reach in [0, FloatingTuning::default().powder_ground_px] {
                    let new = on_solid_ground(&blob, &w, &t, &mask, own, reach);
                    assert_eq!(
                        new,
                        on_solid_ground_by_map(&blob, &w, &t, &mask, own, reach),
                        "blob at ({x0}, {y0})"
                    );
                    if new { yes += 1 } else { no += 1 }
                }
            }
        }
        assert!(
            yes > 50 && no > 50,
            "both answers tested ({yes} yes, {no} no)"
        );
        assert!(
            !on_solid_ground(&[], &w, &t, &mask, &[], 0),
            "no pixels: not resting"
        );
    }

    /// Fix run 16 (E-0088; fail-first: before, every case here rested): a raft whose columns stand over water rests
    /// on a crumb only if that crumb rests on something within `floating.powder_ground_px`. A crumb floating on the
    /// water, or one hanging over air, holds nothing up; a crumb on the sea floor, a sand heap deeper than the reach,
    /// rock and another piece do. With the reach at 0 every crumb holds it up, as before.
    #[test]
    fn a_crumb_floating_on_the_water_does_not_hold_a_raft_up() {
        use sa_world::{LOOSE, Material};
        let t = MaterialTable::builtin();
        let mut w = crate::tests::flat_world(); // ground from row 200
        for y in 100..200 {
            for x in 0..600 {
                w.set(x, y, Material::Water); // a sea 100 px deep
            }
        }
        let mask = PixelMask::new(w.size());
        let crate_crumb = Material::Crate as u8 | LOOSE;
        let reach = FloatingTuning::default().powder_ground_px;
        // A raft 20 px wide, its bottom row at 99; one crumb under one column, floating on the water.
        let raft = |x0: i64| -> Vec<(i64, i64)> {
            (0..4)
                .flat_map(|dy| (x0..x0 + 20).map(move |x| (x, 96 + dy)))
                .collect()
        };
        w.set_cell(10, 100, crate_crumb);
        assert!(
            !on_solid_ground(&raft(0), &w, &t, &mask, &[], reach),
            "a floating crumb"
        );
        assert!(
            on_solid_ground(&raft(0), &w, &t, &mask, &[], 0),
            "reach 0: as before"
        );
        // A crumb on a stack of crumbs down to the sea floor (a heap): ground.
        for y in 100..200 {
            w.set_cell(110, y, crate_crumb);
        }
        assert!(
            on_solid_ground(&raft(100), &w, &t, &mask, &[], reach),
            "a heap on the floor"
        );
        // The same crumb with rock 3 px under it, or another piece's pixel: ground.
        w.set_cell(210, 100, crate_crumb);
        w.set_cell(210, 101, crate_crumb);
        w.set(210, 102, Material::Stone);
        assert!(
            on_solid_ground(&raft(200), &w, &t, &mask, &[], reach),
            "crumbs on rock"
        );
        let mut piece = PixelMask::new(w.size());
        piece.insert(310, 100);
        assert!(
            on_solid_ground(&raft(300), &w, &t, &piece, &[], reach),
            "another piece"
        );
        // A crumb hanging in the air under a raft above dry ground (rows 100..200 at x 400.. are dry here).
        for y in 100..200 {
            for x in 400..440 {
                w.set(x, y, Material::Air);
            }
        }
        w.set_cell(410, 100, crate_crumb);
        assert!(
            !on_solid_ground(&raft(400), &w, &t, &mask, &[], reach),
            "a crumb over air"
        );
    }

    /// M3 close-out (P1 speed): the faster `under_water` gives the old version's numbers bit for bit, for ragged
    /// bitmaps (with and without rooms) at many poses under waterlines that are flat, sloping, one-sided, far above
    /// and far below them.
    #[test]
    fn the_faster_under_water_gives_the_old_numbers() {
        let side = |x: i64, y: f64| Some(Side { x, y });
        let lines = [
            Waterline {
                left: side(900, 60.0),
                right: side(1100, 60.0),
            },
            Waterline {
                left: side(900, 40.25),
                right: side(1100, 77.5),
            },
            Waterline {
                left: side(950, 90.0),
                right: side(1060, 31.0),
            },
            Waterline {
                left: side(900, 55.0),
                right: None,
            },
            Waterline {
                left: None,
                right: side(1100, 66.6),
            },
            Waterline {
                left: side(900, -500.0),
                right: side(1100, -480.0),
            },
            Waterline {
                left: side(900, 900.0),
                right: side(1100, 900.0),
            },
        ];
        let mut checked = 0;
        for (w, h) in [(1, 1), (16, 16), (37, 11), (150, 64)] {
            let mut b = block(w, h, sa_world::Material::Crate as u8);
            for (i, c) in b.cells.iter_mut().enumerate() {
                if (i * 7 + i / 3) % 5 == 0 {
                    *c = 0; // holes, so the empty-pixel filter matters
                }
            }
            let mut rooms = block(w, h, 0);
            for (i, c) in rooms.cells.iter_mut().enumerate() {
                if i % 3 == 0 {
                    *c = 1;
                }
            }
            for angle in [0.0, 0.3, -1.2, 1.57, 3.0, -2.5] {
                for y in [20.0, 58.5, 61.25, 75.0, 120.0] {
                    let pose = Pose {
                        x: 1000.25,
                        y,
                        angle,
                    };
                    for wl in &lines {
                        for r in [None, Some(&rooms)] {
                            let (new, old) = (
                                under_water(&b, r, pose, wl),
                                under_water_old(&b, r, pose, wl),
                            );
                            let bits = |(u, (cx, cy), t): (f64, (f64, f64), u32)| {
                                (u.to_bits(), cx.to_bits(), cy.to_bits(), t)
                            };
                            assert_eq!(bits(new), bits(old), "{w} x {h} at {pose:?} under {wl:?}");
                            checked += (new.0 > 0.0) as u32;
                        }
                    }
                }
            }
        }
        assert!(
            checked > 200,
            "many cases had something under water ({checked})"
        );
    }
}
