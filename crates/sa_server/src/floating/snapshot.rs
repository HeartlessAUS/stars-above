//! # Ships' rooms and room water, out to a save and back (Spike 1 M3 slice F2, plan G-0024)
//!
//! **What it's for.** The server side of the save's `!floating` section (`sa_save` `floating.rs`): which ships go in
//! it, and how a load puts their rooms and room water back.
//!
//! ```text
//!   snapshot:  every ship with rooms ─► would an older build lose something?  (room water or flow in hand, or rooms
//!              that differ from what the picture alone gives: doorways, dug holes)
//!              yes ─► kinds + room map (run-length), water counts, lag roll, changed, carry ─► !floating
//!   restore:   (after `ships_from_save` found each ship's rooms from its picture)
//!              each saved ship ─► checked (a ship? same picture size? runs add up? water fits its room?)
//!                 ok ─► its rooms and room water replace the picture's; the mask and the guests' room map follow
//!                 not ok ─► a warning; the ship keeps the rooms its picture gives, with no room water
//! ```
//!
//! WHY "would an older build lose something" decides: the section is critical, so writing it makes the save
//! unreadable for builds before F2. A dry ship without doorways or holes doesn't need it (its picture gives its rooms
//! back exactly), and those saves stay readable everywhere, byte for byte as before.
//!
//! A ship that has ever had water flow (it has a room-water record, even at 0 pixels) is written too: its slosh lag
//! roll is part of what happens next, and a load must carry on exactly (`SameAsSaved`).

use super::room_water::ShipWater;
use super::rooms::ship_kinds;
use crate::Server;
use sa_save::{FloatingSection, ShipRoomsSave, from_runs, runs_of};
use sa_sim::rooms::{ShipRooms, Side};

/// A flooding side as the save writes it: 0 = the outside, n = room n.
fn side_to_save(s: Side) -> u16 {
    match s {
        Side::Outside => 0,
        Side::Room(r) => r,
    }
}

/// The other way round.
fn side_from_save(n: u16) -> Side {
    match n {
        0 => Side::Outside,
        r => Side::Room(r),
    }
}

impl Server {
    /// The save's `!floating` section: every ship whose rooms or room water an older build would lose (see the file
    /// header). Empty when there is none (then the section isn't written).
    pub(crate) fn floating_to_save(&self) -> FloatingSection {
        let ships = (self.floating.rooms.iter())
            .filter_map(|(&id, rooms)| self.ship_rooms_to_save(id, rooms))
            .collect();
        FloatingSection { ships }
    }

    /// One ship's part of the section, or None if nothing about it needs saving.
    fn ship_rooms_to_save(&self, id: u32, rooms: &ShipRooms) -> Option<ShipRoomsSave> {
        let water = self.floating.water.get(&id);
        // Ship tests S4: the roll its water and cargo lie under. A body that has one is saved, or its sand would lie
        // under the hull's own roll after a load. With the share at 0 only water has a roll, as before.
        let roll = self.floating.room_roll(id);
        if water.is_none() && roll.is_none() && self.rooms_match_picture(id, rooms) {
            return None;
        }
        let (w, h) = rooms.size();
        let water = water.cloned().unwrap_or_default();
        Some(ShipRoomsSave {
            id,
            w,
            h,
            kinds: runs_of(&rooms.kinds()),
            rooms: runs_of(rooms.room_map()),
            water: water.counts,
            lag_angle: roll.unwrap_or(0.0),
            changed: water.changed,
            carry: (water.carry.iter())
                .map(|(&(room, side), &px)| (room, side_to_save(side), px))
                .collect(),
            // Plan G-0045 slice 2: a body whose rooms were found by its shape (a raft) makes the section version 2.
            made_as_ship: self.ships.made_as_ship(id),
        })
    }

    /// Would body `id`'s rooms come back exactly from its picture alone (no doorways, no dug holes)? A ship's rooms are
    /// found from its picture as `floating/rooms.rs` does; plan G-0045 slice 2: another body's as the room finder does
    /// after a load (`floating/body_rooms.rs`: small pockets solid), so a pocket it refused (sand inside) is saved.
    fn rooms_match_picture(&self, id: u32, rooms: &ShipRooms) -> bool {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return true; // no piece: nothing to rebuild from, and nothing to save (it is forgotten next tick)
        };
        let kinds = if self.ships.made_as_ship(id) {
            ship_kinds(&piece.bitmap, &[])
        } else {
            let min = self.tuning.bodies.room_min_px.clamp(16, 512) as usize;
            super::body_rooms::body_kinds(&piece.bitmap, min)
        };
        let fresh = ShipRooms::build(piece.bitmap.w, piece.bitmap.h, &kinds);
        fresh.room_map() == rooms.room_map() && fresh.kinds() == rooms.kinds()
    }

    /// Put the saved rooms and room water back (after `ships_from_save`; see the file header). Anything that doesn't
    /// fit is left out with a warning, never half-loaded.
    pub(crate) fn floating_from_save(
        &mut self,
        save: &FloatingSection,
        warnings: &mut Vec<String>,
    ) {
        for sh in &save.ships {
            match self.ship_rooms_from_save(sh) {
                Ok(()) => {}
                Err(why) => warnings.push(format!(
                    "the save's rooms for ship {} were left out ({why}); it has the rooms its picture gives, dry",
                    sh.id
                )),
            }
        }
    }

    /// One saved body back, or why not. Plan G-0045 slice 2: an entry for a body that isn't a ship (`!floating` v2) is
    /// put back whether or not the room finder gave it rooms at this load (it had them: rooms only grow, and its
    /// water must not be lost); a ship's entry needs the ship and its rooms, as before.
    fn ship_rooms_from_save(&mut self, sh: &ShipRoomsSave) -> Result<(), String> {
        let piece = (self.crumble.pieces().get(&sh.id)).ok_or("no such ship in the save")?;
        let ship = self.ships.made_as_ship(sh.id);
        if sh.made_as_ship
            && (!self.body_caps(sh.id).rooms || !self.floating.rooms.contains_key(&sh.id))
        {
            return Err("that piece isn't a ship".into());
        }
        if !sh.made_as_ship && ship {
            return Err("the save says it isn't a ship, but it is one".into());
        }
        if (piece.bitmap.w, piece.bitmap.h) != (sh.w, sh.h) {
            return Err("its picture is a different size".into());
        }
        let n = (sh.w * sh.h) as usize;
        let kinds = from_runs(&sh.kinds, n).ok_or("its kinds don't add up")?;
        let map = from_runs(&sh.rooms, n).ok_or("its room map doesn't add up")?;
        let rooms = ShipRooms::from_saved(sh.w, sh.h, &kinds, &map).ok_or("its rooms don't fit")?;
        let fits = (sh.water.iter().enumerate())
            .all(|(i, &c)| c as usize <= rooms.cells(i as u16 + 1).len());
        if sh.water.len() > rooms.count() as usize || !fits {
            return Err("more water than its rooms hold".into());
        }
        self.floating.rooms.insert(sh.id, rooms);
        let water = ShipWater {
            counts: sh.water.clone(),
            changed: sh.changed,
            carry: (sh.carry.iter())
                .map(|&(room, side, px)| ((room, side_from_save(side)), px))
                .collect(),
            ..ShipWater::default()
        };
        // Ship tests S4: a dry ship gets no water record back, only the roll its sand (if any) lies under: a record
        // would make its openings follow a roll of 0 for a moment, where the saved game followed the hull's own. WHY
        // only with the share above 0: at 0 a load does exactly what it did before.
        let dry = water == ShipWater::default() && self.tuning.floating.thrust_share() > 0.0;
        self.floating.set_room_roll(sh.id, sh.lag_angle);
        if !dry {
            self.floating.water.insert(sh.id, water);
        }
        self.refresh_room_mask(sh.id);
        self.room_map_changed(sh.id); // guests are told the restored room map (`room_news.rs`)
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::ShipPlan;
    use sa_world::{Material, MaterialTable, World, WorldSize};

    /// The sides of flooding go out to the save and back unchanged.
    #[test]
    fn sides_round_trip() {
        for s in [Side::Outside, Side::Room(1), Side::Room(7)] {
            assert_eq!(side_from_save(side_to_save(s)), s);
        }
    }

    /// A small flat world: stone from row 200 down.
    fn flat() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 200..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        w
    }

    /// The M5 tiny ship on the flat world (two rooms, no doorways), after a tick.
    fn with_tiny_ship() -> (Server, u32) {
        let mut s = Server::new(flat());
        let plan = ShipPlan {
            top_left: (64, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        s.tick();
        (s, id)
    }

    /// A dry ship whose picture gives its rooms back writes no `!floating`: those saves stay readable by older builds.
    #[test]
    fn a_dry_ship_without_doorways_or_holes_writes_no_section() {
        let (mut s, _) = with_tiny_ship();
        assert!(s.snapshot(false).floating.is_empty());
    }

    /// Room water, a dug hole and flooding's state come back from a save exactly: the room map, the hull's kinds, the
    /// openings, every room's water, the lag roll and the part-pixels. Fail-first: before F2 the load found the rooms
    /// from the picture (the dug pixels outside any room) and forgot the water.
    #[test]
    fn room_water_and_a_dug_hole_come_back_from_a_save() {
        let (mut s, id) = with_tiny_ship();
        s.fill_room(0, 2, 100);
        s.open_hole(0, 6, 2); // the hold's right wall: the hold is breached now
        for _ in 0..5 {
            s.tick();
        }
        let save = s.snapshot(false);
        assert_eq!(save.floating.ships.len(), 1, "the ship is in the section");
        let bytes = save.to_bytes().unwrap();
        let (back, _) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
        let (loaded, warnings) = Server::restore(flat(), MaterialTable::builtin(), &back).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (a, b) = (s.ship_rooms(id).unwrap(), loaded.ship_rooms(id).unwrap());
        assert!(a.breached(2), "the hole opened the hold");
        assert_eq!(b.room_map(), a.room_map());
        assert_eq!(b.kinds(), a.kinds());
        assert_eq!(b.openings(), a.openings());
        assert_eq!(loaded.floating.water.get(&id), s.floating.water.get(&id));
        assert_eq!(loaded.room_water(id), s.room_water(id));
        assert_eq!(
            loaded.material_totals(),
            s.material_totals(),
            "room water counted"
        );
    }

    /// A damaged ship entry (its runs don't add up) is left out with a warning; the ship keeps its picture's rooms.
    #[test]
    fn a_damaged_entry_is_left_out_with_a_warning() {
        let (mut s, id) = with_tiny_ship();
        s.fill_room(0, 2, 50);
        let mut save = s.snapshot(false);
        save.floating.ships[0].rooms.push((0, 9));
        let (loaded, warnings) = Server::restore(flat(), MaterialTable::builtin(), &save).unwrap();
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("room map doesn't add up")),
            "{warnings:?}"
        );
        assert_eq!(loaded.ship_rooms(id).unwrap().count(), 2);
        assert!(loaded.room_water(id).iter().all(|&c| c == 0));
    }
}
