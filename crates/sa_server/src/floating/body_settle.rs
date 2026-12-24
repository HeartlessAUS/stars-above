//! # Bodies with rooms losing pixels or settling (plan G-0045 "one kind of body", slice 2)
//!
//! **What it's for.** Once any body can have rooms (`floating/body_rooms.rs`), two things that only ever happened to
//! debris now happen to bodies with rooms, and each needs the rooms kept right:
//!
//! ```text
//!   chips (a hard landing) and crushing (a trapped player) take pixels off a body   (`crumble/chips.rs`, `crush.rs`)
//!     ──► if it has rooms: the pixels go through the rooms' DIG RULE, as a dug hole does (`floating/dig.rs`): a pixel
//!         beside a room joins it (the room opens there and floods), rooms only grow, wall-less dry rooms go
//!   a resting body holding room water settles into blocks                           (`crumble/settle.rs`)
//!     bodies.wet_settle = settle with its water (default): its room water is written into the world where it lay,
//!         inside the settled blocks (nothing lost: WaterTotal exact); then its rooms and water records go
//!     ⚠ stay a body while wet: it doesn't settle while it holds room water (a sunk wreck keeps a piece slot)
//!   a resting body with a CLOSED ROOM: air inside, no hole to the outside         (Spike 1 M4 slice 2b)
//!     bodies.rooms_stay_body (default on): it stays a body, so a raft washed ashore stays a raft, and what rests on it
//!         isn't turned into rubble (as on a ship's deck, `crumble/settle.rs`). It counts as a permanent piece
//!         (`crumble/budget.rs`), so a beach full of rafts doesn't stop collapses.
//!     Holed in every room, or its closed rooms full to the top: it settles as above.
//! ```
//!
//! WHY closed rooms and not "someone built it": that needs the maker's number on every body (the hosted server's
//! list). Until then a flat raft settles, and a chunk of cave with a dry pocket stays a body.
//!
//! WHY settle with the water by default: a sunk debris body full of water would otherwise hold one of the
//! `max_pieces` slots for ever (plan G-0045 risks: "permanent bodies fill the piece limit").
//!
//! With `bodies.model: today` no body but a ship has rooms, and ships neither chip, crush nor settle, so none of this
//! runs: exactly the game before G-0045.

use crate::Server;
use crate::bodies_tuning::WetSettle;
use crate::shear::SettledAt;
use std::collections::{BTreeMap, BTreeSet};

impl Server {
    /// Slice 2b: does body `id` (not a ship) have a closed room: one no hole joins to the outside, with air left in it?
    pub(crate) fn has_closed_room(&self, id: u32) -> bool {
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return false;
        };
        let water = self.floating.water.get(&id);
        let holds = |room: u16| {
            water
                .and_then(|w| w.counts.get(room as usize - 1))
                .copied()
                .unwrap_or(0) as usize
        };
        !self.ships.made_as_ship(id)
            && (1..=rooms.count())
                .any(|room| !rooms.breached(room) && holds(room) < rooms.cells(room).len())
    }

    /// Slice 2b: the bodies that stay bodies because of a closed room (none with the setting off).
    pub(crate) fn kept_by_rooms(&self) -> BTreeSet<u32> {
        if !self.tuning.bodies.in_force().rooms_stay_body {
            return BTreeSet::new();
        }
        (self.floating.rooms.keys().copied())
            .filter(|&id| self.has_closed_room(id))
            .collect()
    }

    /// After the physics step (`lib.rs` tick): what chips and crushing took off bodies with rooms goes through the
    /// rooms' dig rule (see the file header).
    pub(crate) fn rooms_follow_cuts(&mut self) {
        for (id, cut) in self.crumble.take_room_cuts() {
            let Some(rooms) = self.floating.rooms.get_mut(&id) else {
                continue;
            };
            rooms.dig_keeping_outside(&cut, self.tuning.floating.dug_holes_stay_outside);
            self.floating.float_stats.rooms.cut_px += cut.len() as u64;
            self.floating.wake_cargo(id); // plan G-0056: its grains may have somewhere new to go
            self.dissolve_wall_less_rooms(id); // fix run 10a's rule, as for a dug hole (`floating/dig.rs`)
            self.refresh_room_mask(id);
            self.release_misplaced_cargo(id); // plan G-0056 slice 3: a dissolved room's grains go into the world
            self.room_map_changed(id); // guests get the new room map (`room_news.rs`)
        }
    }

    /// Before settling (`lib.rs` tick): tell the crumble layer which resting bodies hold room water, and whether they
    /// settle with it or stay bodies (`bodies.wet_settle`, see the file header). Ships never settle, so only bodies
    /// whose rooms were found by shape are listed.
    pub(crate) fn prepare_wet_settle(&mut self) {
        let mode = self.tuning.bodies.in_force().wet_settle;
        let mut wet = BTreeMap::new();
        let mut keep = self.kept_by_rooms(); // slice 2b
        self.floating.float_stats.rooms.kept = keep.len() as u32;
        for (&id, water) in &self.floating.water {
            if keep.contains(&id)
                || self.ships.made_as_ship(id)
                || water.counts.iter().all(|&c| c == 0)
            {
                continue;
            }
            match mode {
                WetSettle::StayBody => {
                    keep.insert(id);
                }
                WetSettle::WithWater => {
                    if let Some(cells) = self.floating.room_water_cells(id) {
                        let picture: Vec<(i64, i64)> = (0..cells.h)
                            .flat_map(|y| (0..cells.w).map(move |x| (x, y)))
                            .filter(|&(x, y)| cells.wet[(y * cells.w + x) as usize])
                            .collect();
                        wet.insert(id, picture);
                    }
                }
            }
        }
        self.crumble.set_wet(wet, keep);
    }

    /// After settling, the same tick: the cargo of every body that settled (`settled`: which, and where to) goes into the
    /// world with it (fix run 21, `room_cargo/release.rs` `cargo_settle`; before, a dry body's waited for the next tick,
    /// and both went where the body lay before it slid onto the block grid). Then a body that settled with its room water
    /// has written it into the world (or thrown it as drops), so its rooms and water records go now (`WaterTotal` stays
    /// exact), and the guests forget its rooms. (A dry body's rooms go at the next tick, `forget_gone_ships_rooms`.)
    pub(crate) fn after_settle(&mut self, settled: &[SettledAt]) {
        for went in settled {
            // Detector #39 (slice 2b): asked again here, of what really settled.
            if self.tuning.bodies.in_force().rooms_stay_body && self.has_closed_room(went.id) {
                self.floating.float_stats.rooms.closed_settled = Some(went.id);
            }
            self.cargo_settle(went);
        }
        for (id, px) in self.crumble.take_wet_settled() {
            self.export_unlaid_water(id, px); // fix run 21: an over-full room's extra water wasn't laid out
            self.floating.rooms.remove(&id);
            self.floating.water.remove(&id);
            self.room_ship_gone(id); // guests forget its rooms (`room_news.rs`)
            let st = &mut self.floating.float_stats.rooms;
            st.wet_settled += 1;
            st.wet_settled_px += px;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::floating::actions::LOOSE_FROM;
    use sa_world::Material;

    /// `layout` lying on the flat ground, its rooms found. Returns (server, its id).
    fn lying(layout: &str) -> (Server, u32) {
        let mut s = Server::new(crate::tests::flat_world());
        let id = (s.add_loose_layout(&[layout.to_string()], (64, 168))).unwrap();
        s.tick();
        (s, id)
    }

    /// Is `id` still a body after 10 s?
    fn stays(s: &mut Server, id: u32) -> bool {
        for _ in 0..600 {
            s.tick();
        }
        s.pieces().contains_key(&id)
    }

    /// Slice 2b: a raft with a closed room stays a raft on dry land, also with one of its two rooms holed; with both
    /// holed, both full to the top, or the setting off, it turns into blocks as before. Detector #39 stays quiet.
    #[test]
    fn a_raft_with_a_closed_room_stays_a_raft() {
        let (mut s, id) = lying("RAFT");
        assert!(stays(&mut s, id), "ashore");
        assert_eq!(s.floating.float_stats.rooms.kept, 1);
        s.open_hole(LOOSE_FROM, 0, 1); // its left side
        assert!(stays(&mut s, id), "one room left closed");
        s.open_hole(LOOSE_FROM, 11, 1);
        assert!(!stays(&mut s, id), "no closed room left");

        let (mut s, id) = lying("RAFT");
        for room in [1, 2] {
            s.fill_room(LOOSE_FROM, room, 512);
        }
        assert!(!stays(&mut s, id), "full of water: nothing but ballast");

        let (mut s, id) = lying("RAFT");
        s.tuning.bodies.rooms_stay_body = false;
        assert!(!stays(&mut s, id), "switched off");
        assert_eq!(s.floating.float_stats.rooms.closed_settled, None);
    }

    /// What rests on a raft ashore stays whole, as on a ship: it settled on it, held by no ground, it would be rubble.
    /// And the raft counts as a permanent piece.
    #[test]
    fn a_block_on_a_raft_ashore_is_not_rubble() {
        let (mut s, id) = lying("RAFT");
        let top = s.pieces()[&id].bounds().1;
        let rock = s.add_rock((96, top - 8), 16, 8, Material::Stone as u8);
        assert!(stays(&mut s, rock));
        assert_eq!(s.crumble.stats.rubble_px, 0);
        assert_eq!(s.permanent_pieces(), 1);
    }
}
