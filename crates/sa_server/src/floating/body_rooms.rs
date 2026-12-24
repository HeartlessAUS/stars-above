//! # Rooms by shape: any enclosed body gets rooms (plan G-0045 "one kind of body", slice 2)
//!
//! **What it's for.** Before plan G-0045 only things made as ships had rooms (air spaces that keep the sea out, flood
//! through holes, make a boat list and sink). Hearty asked why ships and falling pieces are different systems; now a
//! raft of planks, half a broken boat, or a hollow chunk of rock gets rooms too, decided by its SHAPE when it is made.
//! From there everything is the ship code's: the room mask (`crumble/rooms_mask.rs`), buoyancy, flooding, room water,
//! the guests' room news, sinking and its hold-up, back walls (all keyed on "has a rooms record").
//!
//! ```text
//!   a body is made (break-off, a scenario piece, a setting switched on)            ── each tick, before buoyancy ──
//!     ──► pre-check (microseconds): not a ship, not lost, at least bodies.min_size_blocks each way, picture no
//!         bigger than bodies.rooms_max_area_px, and a POCKET (empty pixels the picture's edge can't reach) of at
//!         least bodies.room_min_px?          no ──► no rooms (it is checked once: rooms are decided when it is made)
//!     ──► yes: queued, in piece-id order
//!     ──► at most bodies.room_builds_per_tick a tick: ShipRooms::build (0.05-2 ms: why there is a queue)
//!            with the MATTER-INSIDE rule, pocket by pocket, looking at the world where the pocket is now:
//!              only air         ──► a room
//!              water (and air)  ──► a room; that water becomes its room water (world → room, WaterTotal exact)
//!              sand, gravel, crumbs, rock, another body ──► not a room (counted as refused; room water is water only)
//!            pockets smaller than room_min_px are solid to the room finder (rubble's air bubbles aren't rooms)
//! ```
//!
//! **After a load** ([`Server::find_rooms_after_load`]): every body is "made" again, so its rooms are found at once
//! (no queue), from its picture, and a pocket that holds sand, rock or another body is left as no room (the world isn't
//! touched while loading; a pocket over world water stays a room with that water where it was, slice 5). The save's
//! `!floating` section then puts back anything the picture can't say (dug holes, room
//! water; `floating/snapshot.rs`).
//!
//! **`bodies.rooms: ships only`, or `bodies.model: today`**: nothing here runs, so only ships get rooms, exactly as
//! before G-0045 (`--body-model today` proves every older script's fingerprint is unchanged). Rooms already found
//! stay when the setting is switched (rooms only grow, G-0024 D1); switching back on checks every body not yet
//! checked.

use crate::BodyKind;
use crate::Server;
use crate::bodies_tuning::{BodiesTuning, RoomsRule};
use crate::piece::{Bitmap, Pose, footprint};
use sa_sim::rooms::{EMPTY, HULL, ShipRooms};
use sa_world::{BLOCK_PX, ID_MASK, Material};
use std::collections::BTreeSet;
use std::time::Instant;

/// The room finder's numbers (F5 Floating, the flight log, the harness's `RoomPrechecks`, `RoomBuilds`,
/// `RoomsRefused`): counts since the start (they repeat exactly run to run), the queue now, and the time (µs; timing
/// only, never gated).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoomFinderStats {
    /// Bodies pre-checked, and how many of them had a pocket big enough (queued).
    pub prechecks: u64,
    pub queued_total: u64,
    /// Room builds done (each one `ShipRooms::build`), and how many gave a body at least one room.
    pub builds: u64,
    pub bodies_given_rooms: u64,
    /// Pockets left as no room because something other than air and water was inside (or more water than fits).
    pub refused: u64,
    /// World water pixels that became room water when a room was found round them.
    pub water_in_px: u64,
    /// Bodies waiting in the queue now, and the most there have been.
    pub queued: usize,
    pub max_queued: usize,
    /// Builds this tick, and the most in one tick (never more than `bodies.room_builds_per_tick`).
    pub tick_builds: u32,
    pub max_tick_builds: u32,
    /// Bodies that settled into blocks with room water, and the water pixels they wrote into the world (or threw as
    /// drops where it couldn't go), `floating/body_settle.rs`.
    pub wet_settled: u64,
    pub wet_settled_px: u64,
    /// Body pixels that chips and crushing took off bodies with rooms, sent through the rooms' dig rule.
    pub cut_px: u64,
    /// This tick's room-finding time and the slowest so far (µs).
    pub us: u64,
    pub max_us: u64,
    /// Spike 1 M4 slice 2b: bodies a closed room keeps from settling now (`bodies.rooms_stay_body`), and the last one
    /// that settled all the same (detector #39; None is right).
    pub kept: u32,
    pub closed_settled: Option<u32>,
}

/// What the room finder keeps between ticks. Not saved: a load finds every body's rooms again at once.
#[derive(Clone, Debug, Default)]
pub(crate) struct RoomFinder {
    /// Bodies already pre-checked (each body is looked at once, when it is made).
    checked: BTreeSet<u32>,
    /// Bodies waiting for their rooms to be found, in piece-id order.
    queue: BTreeSet<u32>,
}

/// A pocket holding water: its first pixel (which room it became) and the world water pixels inside it.
type WetPocket = ((i64, i64), Vec<(i64, i64)>);

/// What a pocket holds in the world right now.
enum Inside {
    /// Only air.
    Empty,
    /// Water (world pixels) and air: it becomes room water.
    Water(Vec<(i64, i64)>),
    /// Anything else (sand, gravel, crumbs, rock, another body): not a room.
    Matter,
}

/// The empty pixels of picture `b` that its edge can't reach, grouped into pockets (four neighbours, as the rooms'
/// region engine joins them), each pocket's pixels row by row, pockets in the order of their first pixel.
pub(crate) fn pockets(b: &Bitmap) -> Vec<Vec<(i64, i64)>> {
    let (w, h) = (b.w, b.h);
    let mut seen = vec![false; (w * h).max(0) as usize];
    let empty = |x: i64, y: i64| (0..w).contains(&x) && (0..h).contains(&y) && b.get(x, y) == 0;
    // 1. Everything the edge reaches is outside.
    let mut stack: Vec<(i64, i64)> = (0..w)
        .flat_map(|x| [(x, 0), (x, h - 1)])
        .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]))
        .filter(|&(x, y)| empty(x, y))
        .collect();
    flood(&mut stack, &mut seen, w, &empty);
    // 2. Every empty pixel left over is in a pocket.
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if empty(x, y) && !seen[(y * w + x) as usize] {
                let mut stack = vec![(x, y)];
                let mut pocket = flood(&mut stack, &mut seen, w, &empty);
                pocket.sort_by_key(|&(px, py)| (py, px));
                out.push(pocket);
            }
        }
    }
    out
}

/// Flood from `stack` over pixels `empty` says yes to and `seen` doesn't have yet; returns the pixels reached.
fn flood(
    stack: &mut Vec<(i64, i64)>,
    seen: &mut [bool],
    w: i64,
    empty: &impl Fn(i64, i64) -> bool,
) -> Vec<(i64, i64)> {
    let mut reached = Vec::new();
    for &(x, y) in stack.iter() {
        seen[(y * w + x) as usize] = true;
    }
    while let Some((x, y)) = stack.pop() {
        reached.push((x, y));
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (nx, ny) = (x + dx, y + dy);
            if empty(nx, ny) && !seen[(ny * w + nx) as usize] {
                seen[(ny * w + nx) as usize] = true;
                stack.push((nx, ny));
            }
        }
    }
    reached
}

/// The kinds a body that isn't a ship has its rooms found from: hull where the picture has a pixel AND in every
/// pocket smaller than `min_px` (an air bubble isn't a room), empty elsewhere. A ship's are `floating/rooms.rs`
/// `ship_kinds` (doorways too, no size rule).
pub(crate) fn body_kinds(b: &Bitmap, min_px: usize) -> Vec<u8> {
    let mut kinds: Vec<u8> = (b.cells.iter())
        .map(|&c| if c != 0 { HULL } else { EMPTY })
        .collect();
    for pocket in pockets(b).iter().filter(|p| p.len() < min_px) {
        for &(x, y) in pocket {
            kinds[(y * b.w + x) as usize] = HULL;
        }
    }
    kinds
}

/// The size rules of the pre-check for a `w` × `h` px picture: at least `min_size_blocks` each way, at most
/// `rooms_max_area_px` in all (setting ranges held to the rows' limits).
fn size_fits(w: i64, h: i64, rules: &BodiesTuning) -> bool {
    let min = rules.min_size_blocks.clamp(1, 8) as i64 * BLOCK_PX;
    let max_area = rules.rooms_max_area_px.clamp(2_000, 65_536) as i64;
    w >= min && h >= min && w * h <= max_area
}

/// The smallest pocket that is a room (px), held to the setting's range.
fn min_pocket(rules: &BodiesTuning) -> usize {
    rules.room_min_px.clamp(16, 512) as usize
}

impl Server {
    /// Before buoyancy, every tick (see the file header): pre-check the bodies made since last tick and find the rooms
    /// of at most `bodies.room_builds_per_tick` queued ones. Does nothing with `bodies.rooms: ships only` (or
    /// `bodies.model: today`) or with Spike 0's floating.
    pub(crate) fn find_body_rooms(&mut self) {
        let started = Instant::now();
        let rules = self.tuning.bodies.in_force();
        self.floating.float_stats.rooms.tick_builds = 0;
        if rules.rooms != RoomsRule::AnyEnclosed || !self.tuning.floating.rooms_on() {
            return;
        }
        self.precheck_new_bodies(&rules);
        let per_tick = rules.room_builds_per_tick.clamp(1, 8);
        let mut built = 0;
        while built < per_tick {
            let Some(id) = self.floating.finder.queue.pop_first() else {
                break;
            };
            built += 1;
            self.build_body_rooms(id, &rules, false);
        }
        let st = &mut self.floating.float_stats.rooms;
        st.tick_builds = built;
        st.max_tick_builds = st.max_tick_builds.max(built);
        st.queued = self.floating.finder.queue.len();
        st.max_queued = st.max_queued.max(st.queued);
        st.us = started.elapsed().as_micros() as u64;
        st.max_us = st.max_us.max(st.us);
    }

    /// Pre-check every body not checked yet (a new one, or every body after the setting was switched on), and queue
    /// those with a pocket big enough. Gone bodies are forgotten.
    fn precheck_new_bodies(&mut self, rules: &BodiesTuning) {
        let pieces = self.crumble.pieces();
        let finder = &mut self.floating.finder;
        finder.checked.retain(|id| pieces.contains_key(id));
        finder.queue.retain(|id| pieces.contains_key(id));
        let new: Vec<u32> = (pieces.keys().copied())
            .filter(|id| !finder.checked.contains(id))
            .collect();
        for id in new {
            self.floating.finder.checked.insert(id);
            self.floating.float_stats.rooms.prechecks += 1;
            if self.room_candidate(id, rules) {
                self.floating.finder.queue.insert(id);
                self.floating.float_stats.rooms.queued_total += 1;
            }
        }
    }

    /// The pre-check (see the file header): could body `id` have rooms by its shape?
    fn room_candidate(&self, id: u32, rules: &BodiesTuning) -> bool {
        if self.ships.made_as_ship(id) || self.floating.rooms.contains_key(&id) {
            return false; // a ship's rooms come from its layout (`floating/rooms.rs`); found ones only grow
        }
        let Some(p) = self.crumble.pieces().get(&id) else {
            return false;
        };
        if p.kind() == BodyKind::Lost || p.is_frozen() || !size_fits(p.bitmap.w, p.bitmap.h, rules)
        {
            return false;
        }
        let min = min_pocket(rules);
        pockets(&p.bitmap).iter().any(|k| k.len() >= min)
    }

    /// Find body `id`'s rooms now (see the file header). `at_load`: the world isn't touched; a pocket holding sand,
    /// rock or another body is left as no room, and a pocket over world water is a room with that water left where
    /// it is (slice 5: the hidden water under a floating body's rooms). Returns true if it got at least one room.
    fn build_body_rooms(&mut self, id: u32, rules: &BodiesTuning, at_load: bool) -> bool {
        if !self.room_candidate(id, rules) {
            return false; // changed while it waited (chipped, settled, lost)
        }
        let p = &self.crumble.pieces()[&id];
        let (bitmap, pose) = (p.bitmap.clone(), p.pose);
        let min = min_pocket(rules);
        let mut kinds = body_kinds(&bitmap, min);
        let mut water: Vec<WetPocket> = Vec::new();
        for pocket in pockets(&bitmap).into_iter().filter(|k| k.len() >= min) {
            match self.pocket_inside(&bitmap, pose, &pocket) {
                Inside::Empty => {}
                Inside::Water(px) if !at_load && px.len() <= pocket.len() => {
                    water.push((pocket[0], px));
                }
                // Plan G-0045 slice 5 (found by `save-load-raft-flooding`): after a load, a pocket over world water is
                // still a room, and that water stays where it is. WHY: below the waterline a floating body's room
                // pixels lie over world water that the pieces' mask hides (the rooms' mask keeps it from moving), and
                // a save writes those world cells as they are. Refusing such a pocket at load (as before) took every
                // dry raft's rooms away after a load (measured: raft-lab, 3 pockets refused, 0 bodies with rooms), so
                // it floated lower and flooded differently. Keeping it gives back exactly the world as saved: the
                // same rooms over the same hidden water, nothing taken in, WaterTotal unchanged.
                Inside::Water(_) if at_load => {}
                _ => {
                    for &(x, y) in &pocket {
                        kinds[(y * bitmap.w + x) as usize] = HULL;
                    }
                    self.floating.float_stats.rooms.refused += 1;
                }
            }
        }
        let rooms = ShipRooms::build(bitmap.w, bitmap.h, &kinds);
        self.floating.float_stats.rooms.builds += 1;
        if rooms.count() == 0 {
            return false; // every pocket was refused
        }
        let count = rooms.count() as usize;
        let into: Vec<(u16, Vec<(i64, i64)>)> = (water.into_iter())
            .map(|(first, px)| (rooms.room_at(first.0, first.1), px))
            .collect();
        self.floating.rooms.insert(id, rooms);
        self.floating.float_stats.rooms.bodies_given_rooms += 1;
        for (room, px) in into.into_iter().filter(|(r, _)| *r > 0) {
            self.take_in_water(id, room, &px, count, pose.angle);
        }
        self.refresh_room_mask(id);
        self.room_map_changed(id); // guests are told the room map (`room_news.rs`)
        true
    }

    /// What the pocket `pocket` (pixels of `bitmap`, the body at `pose`) holds in the world now.
    fn pocket_inside(&self, bitmap: &Bitmap, pose: Pose, pocket: &[(i64, i64)]) -> Inside {
        let mut cells = Bitmap::new(bitmap.w, bitmap.h);
        for &(x, y) in pocket {
            cells.set(x, y, 1);
        }
        let mask = self.crumble.mask();
        let mut water = Vec::new();
        for (x, y) in footprint(&cells, pose) {
            if mask.contains(x, y) {
                return Inside::Matter; // another body (or its rooms) is in there
            }
            match self.world.get_cell(x, y) {
                0 => {}
                c if c & ID_MASK == Material::Water as u8 => water.push((x, y)),
                _ => return Inside::Matter,
            }
        }
        if water.is_empty() {
            Inside::Empty
        } else {
            Inside::Water(water)
        }
    }

    /// The matter-inside rule's water: world pixels `px` (inside room `room` of body `id`, which has `rooms` rooms)
    /// leave the world and become that room's water, so `WaterTotal` stays exact. It lies under the body's own roll
    /// (`angle`) at once.
    fn take_in_water(&mut self, id: u32, room: u16, px: &[(i64, i64)], rooms: usize, angle: f64) {
        for &(x, y) in px {
            self.write_pixel(x, y, Material::Air);
        }
        if (self.floating.water.get(&id)).is_none_or(|w| w.counts.is_empty()) {
            self.floating.first_water_roll(id, angle);
        }
        let w = self.floating.water.entry(id).or_default();
        w.counts.resize(rooms.max(w.counts.len()), 0);
        w.counts[room as usize - 1] += px.len() as u32;
        w.changed = true;
        self.floating.float_stats.rooms.water_in_px += px.len() as u64;
    }

    /// After a load (`save.rs`, between the ships and `!floating`): every body is made again, so find each one's rooms
    /// at once (see the file header). Does nothing with `bodies.rooms: ships only`.
    pub(crate) fn find_rooms_after_load(&mut self) {
        let rules = self.tuning.bodies.in_force();
        if rules.rooms != RoomsRule::AnyEnclosed || !self.tuning.floating.rooms_on() {
            return;
        }
        let ids: Vec<u32> = self.crumble.pieces().keys().copied().collect();
        for id in ids {
            self.floating.finder.checked.insert(id);
            self.floating.float_stats.rooms.prechecks += 1;
            if self.room_candidate(id, &rules) {
                self.build_body_rooms(id, &rules, true);
            }
        }
    }

    /// The room finder's numbers (see [`RoomFinderStats`]).
    pub fn room_finder_stats(&self) -> RoomFinderStats {
        self.floating.float_stats.rooms
    }

    /// Did the room finder (not a ship's layout) give body `id` its rooms? `crumble/caps.rs` reads it.
    pub(crate) fn has_found_rooms(&self, id: u32) -> bool {
        !self.ships.made_as_ship(id) && self.floating.rooms.contains_key(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture from rows of text: `#` = a pixel, `.` = empty.
    fn picture(rows: &[&str]) -> Bitmap {
        let mut b = Bitmap::new(rows[0].len() as i64, rows.len() as i64);
        for (y, r) in rows.iter().enumerate() {
            for (x, c) in r.chars().enumerate() {
                if c == '#' {
                    b.set(x as i64, y as i64, 1);
                }
            }
        }
        b
    }

    /// Pockets are the empty pixels the edge can't reach, four neighbours apart: a corner gap (diagonal) doesn't let
    /// the outside in, a gap in a side does.
    #[test]
    fn pockets_are_what_the_edge_cant_reach() {
        let b = picture(&["#####", "#..##", "#..#.", "#####"]);
        assert_eq!(pockets(&b), vec![vec![(1, 1), (2, 1), (1, 2), (2, 2)]]);
        let open = picture(&["#####", "#...#", "#....", "#####"]);
        assert!(pockets(&open).is_empty(), "a gap in the side: no pocket");
        let diag = picture(&["####.", "#..#.", "#..##", "#####"]);
        assert_eq!(pockets(&diag).len(), 1, "a diagonal gap doesn't open it");
        let two = picture(&["#######", "#.#...#", "#######"]);
        assert_eq!(
            pockets(&two).iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1, 3]
        );
    }

    /// Small pockets are solid to the room finder; the rooms found from `body_kinds` are exactly the big pockets.
    #[test]
    fn small_pockets_are_solid_and_big_ones_become_the_rooms() {
        let b = picture(&["#######", "#.#...#", "#.#...#", "#######"]);
        let kinds = body_kinds(&b, 4);
        assert_eq!(
            kinds[(b.w + 1) as usize],
            HULL,
            "the 2-pixel pocket is solid"
        );
        let rooms = ShipRooms::build(b.w, b.h, &kinds);
        assert_eq!(rooms.count(), 1);
        assert_eq!(rooms.cells(1).len(), 6);
        assert_eq!(ShipRooms::build(b.w, b.h, &body_kinds(&b, 1)).count(), 2);
    }

    /// The size rules: 2 × 2 blocks at the least, the area cap at the most.
    #[test]
    fn the_size_rules_follow_the_settings() {
        let t = BodiesTuning::default();
        assert!(size_fits(16, 16, &t) && !size_fits(8, 16, &t) && !size_fits(16, 8, &t));
        assert!(size_fits(96, 32, &t), "the raft");
        assert!(!size_fits(128, 128, &t), "16,384 px is over the 12,000 cap");
        let one = BodiesTuning {
            min_size_blocks: 1,
            ..t
        };
        assert!(size_fits(8, 8, &one));
    }

    /// A flat test server with `n` hollow planks rafts (`RAFT`, two rooms each) side by side in the air (not ticked).
    fn rafts(n: usize) -> (Server, Vec<u32>) {
        let mut s = Server::new(crate::tests::flat_world());
        let raft = vec!["RAFT".to_string()];
        let ids = (0..n as i64)
            .map(|i| s.add_loose_layout(&raft, (64 + i * 128, 40)).unwrap())
            .collect();
        (s, ids)
    }

    /// A raft that isn't a ship gets its two rooms by its shape on its first tick, can be dug (slice 2's dig rule)
    /// and, since slice 3, is walked aboard (it is bigger than 2 x 2 blocks). With `bodies.model: today` it gets none:
    /// exactly the old game.
    #[test]
    fn a_raft_gets_rooms_by_its_shape_and_today_gives_none() {
        let (mut s, ids) = rafts(1);
        s.tick();
        let caps = s.body_caps(ids[0]);
        assert!(caps.rooms && caps.dig && caps.aboard, "{caps:?}");
        assert_eq!(s.ship_rooms(ids[0]).unwrap().count(), 2);
        assert_eq!(s.bodies_with_rooms(), ids);
        let (mut today, ids) = rafts(1);
        today.tuning.bodies.model = crate::bodies_tuning::BodyModel::Today;
        today.tick();
        assert_eq!(today.body_caps(ids[0]), crate::BodyCaps::default());
        assert!(today.bodies_with_rooms().is_empty());
        assert_eq!(
            today.room_finder_stats(),
            RoomFinderStats::default(),
            "the finder never ran"
        );
    }

    /// Three rafts made at once: the queue finds one raft's rooms a tick (`bodies.room_builds_per_tick` = 1), in id
    /// order, and all three have rooms after three ticks.
    #[test]
    fn the_queue_finds_one_body_a_tick() {
        let (mut s, ids) = rafts(3);
        s.tick();
        let st = s.room_finder_stats();
        assert_eq!(
            (st.prechecks, st.queued_total, st.builds, st.queued),
            (3, 3, 1, 2)
        );
        assert_eq!(s.bodies_with_rooms(), vec![ids[0]]);
        s.tick();
        s.tick();
        let st = s.room_finder_stats();
        assert_eq!(
            (st.builds, st.max_tick_builds, st.queued, st.max_queued),
            (3, 1, 0, 2)
        );
        assert_eq!(s.bodies_with_rooms(), ids);
    }

    /// The matter-inside rule: a pocket with sand in it isn't a room; a pocket with water in it is, and that water
    /// leaves the world and becomes its room water in the same tick (the water total, world + rooms, is unchanged).
    #[test]
    fn sand_inside_refuses_a_room_and_water_inside_becomes_room_water() {
        let (mut s, ids) = rafts(1);
        // The raft's picture is at (64, 40): its left room is picture px 8..40 × 8..24, its right room 48..80.
        for x in 72..80 {
            s.write_pixel(x, 60, Material::Water); // 8 px of water in the left room
            s.write_pixel(x + 48, 60, Material::Sand); // 8 px of sand in the right room
        }
        let before = s.material_totals();
        s.tick();
        let rooms = s.ship_rooms(ids[0]).unwrap();
        assert_eq!(rooms.count(), 1, "only the wet room is a room");
        assert_eq!(s.room_water(ids[0]), vec![8]);
        let st = s.room_finder_stats();
        assert_eq!((st.refused, st.water_in_px), (1, 8));
        assert_eq!(
            s.material_totals()[1..],
            before[1..],
            "world + room water: nothing made or lost (air isn't counted: it's where nothing is)"
        );
    }

    /// Plan G-0045 slice 2: a raft's rooms and room water come back from a save (written as `!floating` version 2,
    /// because the raft isn't a ship); a save holding only ships still writes version 1.
    #[test]
    fn a_rafts_room_water_comes_back_from_a_save() {
        let (mut s, ids) = rafts(1);
        s.tick();
        s.fill_room(super::super::actions::LOOSE_FROM, 1, 40);
        s.tick();
        let save = s.snapshot(false);
        assert_eq!(save.floating.ships.len(), 1);
        assert!(!save.floating.ships[0].made_as_ship && save.floating.needs_v2());
        let bytes = save.to_bytes().unwrap();
        let (back, _) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
        let world = crate::tests::flat_world();
        let (loaded, warnings) =
            Server::restore(world, sa_world::MaterialTable::builtin(), &back).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(loaded.room_water(ids[0]), s.room_water(ids[0]));
        assert_eq!(
            loaded.ship_rooms(ids[0]).unwrap().room_map(),
            s.ship_rooms(ids[0]).unwrap().room_map()
        );
        assert_eq!(loaded.material_totals(), s.material_totals());
    }

    /// Plan G-0045 slice 5 (found by `save-load-raft-flooding`): a DRY raft whose room pixels lie over world water
    /// (as a floating raft's do below the waterline: the rooms' mask hides that water) keeps its rooms after a save
    /// and load, and the hidden water stays world water where it was. Before the fix the load's matter-inside rule
    /// refused every such pocket, so the raft came back with no rooms at all.
    #[test]
    fn a_dry_raft_over_hidden_water_keeps_its_rooms_after_a_load() {
        let (mut s, ids) = rafts(1);
        s.tick();
        assert_eq!(s.ship_rooms(ids[0]).unwrap().count(), 2);
        // World water under the left room (picture px 8..40 × 8..24, the raft at (64, 40)), as below a waterline.
        for x in 72..80 {
            s.write_pixel(x, 60, Material::Water);
        }
        let save = s.snapshot(false);
        assert!(
            save.floating.ships.is_empty(),
            "dry and as its picture says: no !floating entry"
        );
        let bytes = save.to_bytes().unwrap();
        let (back, _) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
        let (loaded, warnings) = Server::restore(
            crate::tests::flat_world(),
            sa_world::MaterialTable::builtin(),
            &back,
        )
        .unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(loaded.bodies_with_rooms(), ids, "the raft still has rooms");
        assert_eq!(
            loaded.ship_rooms(ids[0]).unwrap().room_map(),
            s.ship_rooms(ids[0]).unwrap().room_map()
        );
        assert!(
            loaded.room_water(ids[0]).iter().all(|&n| n == 0),
            "nothing taken in"
        );
        assert_eq!(loaded.room_finder_stats().refused, 0);
        assert_eq!(loaded.material_totals(), s.material_totals());
    }
}
