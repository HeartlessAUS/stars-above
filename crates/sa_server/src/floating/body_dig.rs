//! # Digging any body: crumbs, a body dug to nothing, a body cut into parts (plan G-0045 "one kind of body", slice 4)
//!
//! **What it's for.** Since slice 4 a player can dig into ANY body that isn't Lost (`crumble/caps.rs`): a ship, a
//! raft, a crate, a chunk falling off a cliff or floating in the sea. `floating/dig.rs` picks the pixels (in the
//! body's own block grid) and cuts them out; this file does what happens around the cut:
//!
//! ```text
//!   dig.rs cut_body: the dug pixels leave the body (ledger −1 each, as a tool's)
//!     ├─ crumbs (bodies.dig_crumbs = crumbs, as the ground; and mining.drops_crumbs on):
//!     │     each dug pixel drops a LOOSE crumb in the world where it was cut (ledger +1 back: nothing made or lost),
//!     │     or, if that cell is taken, in the nearest free cell up to 2 px away; none free: the pixel is gone, as before
//!     │     (counted). The crumbs near you rumble while you dig, as on the ground (`rumble.rs`).
//!     ├─ the body still has pixels: count its separate parts (pixels touching at an edge or corner). Two or more:
//!     │     counted (`ShipDigStats::split_cuts`, `parts_max`). It stays ONE body: splitting is Spike 4's
//!     │     "ship breaking" (plan G-0045 open question 4).
//!     └─ the body is dug down to nothing (its piece is removed by the crumble layer):
//!           its room water is poured into the world where it lay (nothing lost: `WaterTotal` exact), its rooms and
//!           water records go, guests forget its rooms, and anyone standing aboard it is handed back to the planet
//!           at once (`floating/aboard_bodies.rs`).
//! ```
//!
//! WHY crumbs: Hearty's mining crumbs (G-0039 part B, I-0155: "foreground and background mining drops crumbs for every
//! pixel") were built for the ground; a body you dig should give the same crumbs back, or digging a raft would be a
//! way to make pixels vanish. WHY a crumb only where it fits (no pushing): a dug pixel's cell was the body's a moment
//! ago, so it is nearly always free; when the body is turned, two dug pixels can land on one world cell, and the ring
//! search takes the second one.
//!
//! WHY the body isn't split into separate bodies: plan G-0045's rule for parts (each part asked what it is afresh,
//! the part with the seat keeping the ship's id, rooms carried from the parent's map) waits for Spike 4; this slice
//! only reports how often a dig leaves a body in parts, so that decision is made with numbers.
//!
//! With `bodies.model: today` nothing here changes the game: no body but a ship can be dug, a dug pixel is gone, and a
//! ship dug to nothing goes the old way (`floating/rooms.rs` `forget_gone_ships_rooms`).

use crate::Server;
use crate::bodies_tuning::{BodyModel, DigCrumbs};
use crate::piece::{Bitmap, Pose};
use crate::player::aboard::RoomWaterCells;
use crate::ship::to_world;
use sa_world::{ID_MASK, LOOSE, Material};
use std::collections::BTreeSet;

/// One dug pixel: (x, y) in the body's picture and the byte it held.
pub(crate) type DugPixel = (i64, i64, u8);

/// How far (px, each way) a crumb or a drop of poured water may go from its own cell when that cell is taken. Not a
/// setting: it only resolves two picture pixels landing on one world cell when a body is turned.
const SEARCH_PX: i64 = 2;

/// Where a body's picture lay when it was cut: its pose and size, to turn picture pixels into world cells.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placement {
    pose: Pose,
    w: i64,
    h: i64,
}

impl Placement {
    /// The placement of `bitmap` at `pose`.
    pub(crate) fn of(pose: Pose, bitmap: &Bitmap) -> Placement {
        Placement {
            pose,
            w: bitmap.w,
            h: bitmap.h,
        }
    }

    /// The world cell picture pixel (x, y) lies in (x not wrapped: the world and the mask wrap it).
    pub(super) fn world_cell(&self, (x, y): (i64, i64)) -> (i64, i64) {
        let local = (
            x as f64 + 0.5 - self.w as f64 / 2.0,
            y as f64 + 0.5 - self.h as f64 / 2.0,
        );
        let (wx, wy) = to_world(self.pose, local);
        (wx.floor() as i64, wy.floor() as i64)
    }

    /// Room cargo (`aboard_cargo.rs`): the picture pixel lying on world cell (x, y) of a planet `width` px wide, or
    /// None when none does exactly (outside the picture, or a turned picture where no pixel's middle maps back to this
    /// cell). WHY checked both ways: at an angle two pixels can share a cell; only the one that maps back counts.
    pub(super) fn picture_pixel(&self, (x, y): (i64, i64), width: i64) -> Option<(i64, i64)> {
        let world = (x as f64 + 0.5, y as f64 + 0.5);
        let (u, v) = crate::ship::to_local(self.pose, world, width as f64);
        let p = (
            (u + self.w as f64 / 2.0).floor() as i64,
            (v + self.h as f64 / 2.0).floor() as i64,
        );
        let inside = (0..self.w).contains(&p.0) && (0..self.h).contains(&p.1);
        let (cx, cy) = self.world_cell(p);
        (inside && cx.rem_euclid(width) == x.rem_euclid(width) && cy == y).then_some(p)
    }
}

/// How many separate parts a body's picture is in: groups of pixels touching at an edge or a corner. 0 for an empty
/// picture. WHY corners count as touching: digging leaves ragged edges a pixel at a time, and a part joined only at a
/// corner is still held by Rapier's one body; counting it apart would report a "split" on most digs.
pub fn bitmap_parts(b: &Bitmap) -> usize {
    let mut seen = vec![false; (b.w * b.h).max(0) as usize];
    let mut parts = 0;
    let mut stack = Vec::new();
    for start in 0..seen.len() {
        if seen[start] || b.cells[start] == 0 {
            continue;
        }
        parts += 1;
        seen[start] = true;
        stack.push(start as i64);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % b.w, i / b.w);
            for (dx, dy) in NEIGHBOURS {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= b.w || ny >= b.h {
                    continue;
                }
                let n = (ny * b.w + nx) as usize;
                if !seen[n] && b.cells[n] != 0 {
                    seen[n] = true;
                    stack.push(n as i64);
                }
            }
        }
    }
    parts
}

/// The eight neighbours of a pixel (edges and corners).
const NEIGHBOURS: [(i64, i64); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

impl Server {
    /// Do pixels dug out of a body drop crumbs now? `bodies.dig_crumbs` (crumbs, as the ground) AND mining drops
    /// crumbs at all (`mining.drops_crumbs`, as for the ground). Never with `bodies.model: today`.
    pub(crate) fn dig_crumbs_on(&self) -> bool {
        self.tuning.mining.drops_crumbs
            && self.tuning.bodies.in_force().dig_crumbs == DigCrumbs::AsTheGround
    }

    /// Does a body dug down to nothing go the slice-4 way (water poured out, records gone, riders handed back at
    /// once)? Not with `bodies.model: today`, which keeps the old way exactly.
    pub(crate) fn clean_dig_away(&self) -> bool {
        self.tuning.bodies.model == BodyModel::ByShape
    }

    /// After a dig cut: each dug pixel drops a loose crumb where it was cut (see the file header). The cut's ledger
    /// already took each pixel off (a tool's −1); each crumb puts its pixel back (+1), so nothing is made or lost.
    pub(crate) fn drop_dig_crumbs(&mut self, at: Placement, dug: &[DugPixel]) {
        let mut taken = BTreeSet::new();
        let mut ledger = [0i64; sa_world::MATERIAL_IDS];
        let mut edits = crate::edit::Edits::default();
        for &(x, y, cell) in dug {
            let Some((cx, cy)) = self.free_cell_near(at.world_cell((x, y)), &taken) else {
                self.floating.dig_stats.crumbs_no_room += 1; // gone, as before slice 4
                continue;
            };
            let crumb = (cell & ID_MASK) | LOOSE;
            if !self.world.set_cell(cx, cy, crumb) {
                self.floating.dig_stats.crumbs_no_room += 1;
                continue;
            }
            taken.insert((cx, cy));
            ledger[(cell & ID_MASK) as usize] += 1;
            self.dirty.insert(self.world.chunk_of(cx, cy));
            edits.dropped.push((cx, cy));
        }
        self.floating.dig_stats.crumbs += edits.dropped.len() as u64;
        self.note_ledger(&ledger);
        self.note_dropped_crumbs(&edits); // mining crumbs: they fall, pack, can be collected (`collect.rs`)
    }

    /// After a cut that left body `id` with pixels: count its separate parts (see the file header).
    pub(crate) fn note_body_parts(&mut self, parts: usize) {
        if parts > 1 {
            let st = &mut self.floating.dig_stats;
            st.split_cuts += 1;
            st.parts_max = st.parts_max.max(parts as u64);
        }
    }

    /// Body `id` was dug down to nothing (its piece is gone): pour out the room water it held (`wet`: its wet room
    /// pixels, worked out before the cut; laid where it was, `at`), drop its room and water records, tell guests, and
    /// hand anyone aboard it back to the planet now (see the file header).
    pub(crate) fn body_dug_away(&mut self, id: u32, at: Placement, wet: Option<RoomWaterCells>) {
        self.floating.dig_stats.dug_away += 1;
        if let Some(wet) = &wet {
            self.pour_out_room_water(at, wet);
        }
        let laid = wet.map_or(0, |w| w.wet.iter().filter(|w| **w).count() as u64);
        self.export_unlaid_water(id, laid); // fix run 21: an over-full room's extra water isn't in `wet`
        // Room cargo slice 3 (plan G-0056): its grains go into the world where it lay too (`room_cargo/release.rs`).
        self.cargo_release_at(id, Some(at));
        self.floating.rooms.remove(&id);
        self.floating.water.remove(&id);
        self.room_ship_gone(id); // guests forget its rooms (`room_news.rs`)
        self.hand_back_from_gone_bodies(); // riders → the planet, same tick (`aboard_bodies.rs`)
    }

    /// Fix run 21: body `id` is going and `laid` pixels of its room water went into the world where they lay. A room that
    /// held more water than it had free pixels for (a crate or a player's dig can squeeze a full room) has some left that
    /// was laid out nowhere: it leaves on the ledger's exported line, counted, so `WaterTotal` stays exact. Call it
    /// before the body's water record goes.
    pub(super) fn export_unlaid_water(&mut self, id: u32, laid: u64) {
        let held: u64 = self.room_water(id).iter().map(|&c| c as u64).sum();
        let over = held.saturating_sub(laid);
        if over > 0 {
            self.floating.dig_stats.water_no_room += over;
            (self.conservation.exported).add(Material::Water as u8, -(over as i64));
        }
    }

    /// Write the wet room pixels `wet` of a body that has gone into the world where they lay (`at`): each one in its
    /// own cell or the nearest free one; a drop with nowhere to go leaves with the body (counted, and on the ledger as
    /// exported, as `forget_gone_ships_rooms` does), so `WaterTotal` stays exact either way.
    fn pour_out_room_water(&mut self, at: Placement, wet: &RoomWaterCells) {
        let mut taken = BTreeSet::new();
        let water = Material::Water as u8;
        let mut lost = 0i64;
        for y in 0..wet.h {
            for x in 0..wet.w {
                if !wet.at(x, y) {
                    continue;
                }
                let spot = self.free_cell_near(at.world_cell((x, y)), &taken);
                let Some((cx, cy)) = spot.filter(|&(cx, cy)| self.world.set_cell(cx, cy, water))
                else {
                    lost += 1;
                    continue;
                };
                taken.insert((cx, cy));
                self.sim.pixel_written(cx, cy, water);
                self.sim.wake_around(cx, cy);
                self.dirty.insert(self.world.chunk_of(cx, cy));
                self.held_changes.push((cx, cy));
            }
        }
        let st = &mut self.floating.dig_stats;
        st.water_poured += taken.len() as u64;
        st.water_no_room += lost as u64;
        if lost > 0 {
            self.conservation.exported.add(water, -lost);
        }
    }

    /// The nearest cell to `(x, y)` (itself first, then rings up to [`SEARCH_PX`] away, in a fixed order so every run
    /// picks the same) that is empty air in the world, not covered by any body or room, not inside a player's box and
    /// not in `taken`.
    pub(super) fn free_cell_near(
        &self,
        to: (i64, i64),
        taken: &BTreeSet<(i64, i64)>,
    ) -> Option<(i64, i64)> {
        self.cell_near(to, taken, Material::Air)
    }

    /// The same search for a cell holding world material `what` (air for [`Server::free_cell_near`]; fix run 21: water, for
    /// a grain of cargo that swaps with it, `room_cargo/release.rs`).
    pub(super) fn cell_near(
        &self,
        (x, y): (i64, i64),
        taken: &BTreeSet<(i64, i64)>,
        what: Material,
    ) -> Option<(i64, i64)> {
        let width = self.world.size().width_px();
        let places = self.crumble.places();
        let boxes: Vec<(i64, i64)> = (self.players.iter()).map(|p| p.world_box(places)).collect();
        let in_box = |cx: i64, cy: i64| {
            (boxes.iter()).any(|&(bx, by)| {
                (cx - bx).rem_euclid(width) < crate::PLAYER_W
                    && cy >= by
                    && cy < by + crate::PLAYER_H
            })
        };
        let mask = self.crumble.mask();
        for r in 0..=SEARCH_PX {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue; // only this ring
                    }
                    let (cx, cy) = ((x + dx).rem_euclid(width), y + dy);
                    let free = self.world.holds_row(cy)
                        && self.world.get_cell(cx, cy) == what as u8
                        && !mask.contains(cx, cy)
                        && !in_box(cx, cy)
                        && !taken.contains(&(cx, cy));
                    if free {
                        return Some((cx, cy));
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture from rows of text ('#' = a stone pixel, '.' = empty).
    fn picture(rows: &[&str]) -> Bitmap {
        let mut b = Bitmap::new(rows[0].len() as i64, rows.len() as i64);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                if c == '#' {
                    b.set(x as i64, y as i64, Material::Stone as u8);
                }
            }
        }
        b
    }

    /// Parts touch at an edge or a corner; a gap of one pixel splits them; an empty picture has none.
    #[test]
    fn parts_are_groups_touching_at_an_edge_or_corner() {
        assert_eq!(bitmap_parts(&picture(&["....", "...."])), 0);
        assert_eq!(bitmap_parts(&picture(&["####", "####"])), 1);
        assert_eq!(bitmap_parts(&picture(&["##.#", "##.#"])), 2, "a dug column");
        assert_eq!(
            bitmap_parts(&picture(&["#...", ".#..", "..#."])),
            1,
            "corners"
        );
        assert_eq!(bitmap_parts(&picture(&["#.#.#", ".....", "#.#.#"])), 6);
    }

    /// A server on the flat test world with a 4 × 2 block stone slab lying on the ground and player 0 standing on it
    /// (aboard it after the first ticks, by shape). Returns (server, slab id).
    fn slab_with_player() -> (Server, u32) {
        let mut s = Server::new(crate::tests::flat_world());
        let ground = (0..400)
            .find(|&y| s.world.get(200, y) != Material::Air)
            .unwrap();
        let b = picture(&["################################"; 16]);
        let t = s.tuning;
        let slab = (s.crumble).add_body(
            b,
            (184, ground - 16),
            crate::BodyKind::Debris,
            &s.materials,
            &t,
            &s.world,
        );
        s.add_player(0, 196.0, (ground - 16 - crate::PLAYER_H) as f64 - 0.5);
        (s, slab)
    }

    /// Every pixel of body `id`'s picture.
    fn all_pixels(s: &Server, id: u32) -> Vec<(i64, i64)> {
        let b = &s.pieces()[&id].bitmap;
        (0..b.h)
            .flat_map(|y| (0..b.w).map(move |x| (x, y)))
            .filter(|&(x, y)| b.get(x, y) != 0)
            .collect()
    }

    /// Slice 4: a slab you stand aboard, dug down to nothing in one cut, is gone at once and you are on the planet in
    /// that same tick (not left aboard a piece that doesn't exist); nothing made or lost.
    #[test]
    fn a_body_dug_to_nothing_is_removed_and_hands_its_rider_back() {
        let (mut s, slab) = slab_with_player();
        for _ in 0..5 {
            s.tick();
        }
        assert_eq!(s.player_place(0), Some(crate::place::Place::Ship(slab)));
        let every = all_pixels(&s, slab);
        s.cut_body(slab, &every, false);
        assert!(!s.pieces().contains_key(&slab), "the slab is gone");
        assert_eq!(s.player_place(0), Some(crate::place::Place::Planet));
        assert_eq!(s.ship_dig_stats().dug_away, 1);
        assert_eq!(s.aboard_stats().body_gone, 1);
        s.tick();
        let report = s.conservation();
        assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
    }

    /// Slice 4 (`BodyParts`): digging a whole column out of the slab's middle leaves it in two parts: counted, and it
    /// stays one body (splitting is Spike 4's).
    #[test]
    fn a_cut_through_a_body_is_counted_as_parts() {
        let (mut s, slab) = slab_with_player();
        s.tick();
        let column: Vec<(i64, i64)> = (0..16).flat_map(|y| (8..16).map(move |x| (x, y))).collect();
        s.cut_body(slab, &column, false);
        let st = s.ship_dig_stats();
        assert_eq!((st.split_cuts, st.parts_max), (1, 2));
        assert_eq!(bitmap_parts(&s.pieces()[&slab].bitmap), 2);
        assert!(s.pieces().contains_key(&slab), "still one body");
    }

    /// Slice 4: with crumbs (the default) every pixel a dig cuts out of a body is put back into the world as a loose
    /// crumb of its material (here near the slab: none left in the body's own cells' way), the ledger nets to 0 and
    /// the material totals add up. With "gone" the pixels leave through the ledger, as before.
    #[test]
    fn dug_pixels_become_crumbs_or_go_as_before() {
        for crumbs in [true, false] {
            let (mut s, slab) = slab_with_player();
            s.tick();
            let block: Vec<(i64, i64)> =
                (0..8).flat_map(|y| (24..32).map(move |x| (x, y))).collect();
            let loose_before = loose_stone(&s);
            s.cut_body(slab, &block, crumbs);
            let st = s.ship_dig_stats();
            let made = loose_stone(&s) - loose_before;
            if crumbs {
                assert_eq!(st.crumbs + st.crumbs_no_room, 64, "{st:?}");
                assert_eq!(made, st.crumbs as i64);
                assert!(st.crumbs >= 60, "nearly all find a cell: {st:?}");
            } else {
                assert_eq!((made, st.crumbs), (0, 0));
            }
            s.tick();
            let report = s.conservation();
            assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
        }
    }

    /// Slice 4 (pass criterion 7), fail-first: a player holding dig at a block of a debris slab (not a ship, no rooms)
    /// digs exactly that block out of it: 64 px, in the slab's own grid, counted as a body dig, and the totals add up.
    /// With `bodies.model: today` (only ships can be dug) the slab stays whole. Settling is off so the resting slab
    /// stays a body for the whole dig.
    #[test]
    fn a_player_digs_exactly_one_block_out_of_a_debris_slab() {
        for model in [BodyModel::ByShape, BodyModel::Today] {
            let (mut s, slab) = slab_with_player();
            s.tuning.bodies.model = model;
            s.tuning.particles.settle = false;
            s.tick();
            let before = s.pieces()[&slab].bitmap.count();
            let pose = s.pieces()[&slab].pose;
            // The slab's block (3, 1): its bottom-right block, 12 px right of and 4 px below its middle.
            let aim = (pose.x + 12.0, pose.y + 4.0);
            for _ in 0..200 {
                let input = sa_net::PlayerInput {
                    dig: true,
                    aim_x: aim.0,
                    aim_y: aim.1,
                    ..sa_net::PlayerInput::default()
                };
                s.handle(sa_net::ClientMsg::Input(0, input));
                s.tick();
            }
            let dug = before - s.pieces()[&slab].bitmap.count();
            let st = s.ship_dig_stats();
            if model == BodyModel::ByShape {
                assert_eq!((dug, st.body_px), (64, 64), "exactly one block: {st:?}");
                let b = &s.pieces()[&slab].bitmap;
                assert!(
                    (8..16).all(|y| (24..32).all(|x| b.get(x, y) == 0)),
                    "block (3, 1)"
                );
            } else {
                assert_eq!((dug, st.body_px), (0, 0), "today: only ships can be dug");
            }
            let report = s.conservation();
            assert!(
                report.mismatches.is_empty(),
                "{model:?}: {:?}",
                report.mismatches
            );
        }
    }

    /// Loose stone crumbs anywhere in the test world.
    fn loose_stone(s: &Server) -> i64 {
        let size = s.world.size();
        let mut n = 0;
        for y in 0..size.height_px() {
            for x in 0..size.width_px() {
                n += (s.world.get_cell(x, y) == Material::Stone as u8 | LOOSE) as i64;
            }
        }
        n
    }

    /// Slice 4: a ship holding room water, dug down to nothing, pours that water into the world where it lay (no
    /// room water left, every pixel poured or, with no free cell, exported), and the totals add up. With
    /// `bodies.model: today` the water leaves with the ship as before (exported a tick later, nothing poured).
    #[test]
    fn a_body_dug_away_pours_out_its_room_water() {
        for model in [BodyModel::ByShape, BodyModel::Today] {
            let mut s = Server::new(crate::tests::flat_world());
            s.tuning.bodies.model = model;
            let plan = crate::ShipPlan {
                top_left: (100, 40),
                with_crate: false,
                layout: Vec::new(),
            };
            let (id, _) = s.add_ship(&plan).unwrap();
            s.tick();
            s.fill_room(0, 2, 100);
            s.tick();
            let every = all_pixels(&s, id);
            s.cut_body(id, &every, false);
            s.tick();
            let st = s.ship_dig_stats();
            assert_eq!(s.room_water_total(), 0, "{model:?}");
            if model == BodyModel::ByShape {
                assert_eq!(st.water_poured + st.water_no_room, 100, "{st:?}");
                assert!(st.water_poured >= 90, "{st:?}");
            } else {
                assert_eq!(st.water_poured, 0, "today: the old way");
            }
            let report = s.conservation();
            assert!(
                report.mismatches.is_empty(),
                "{model:?}: {:?}",
                report.mismatches
            );
        }
    }
}
