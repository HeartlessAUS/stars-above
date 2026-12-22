//! # Each ship's rooms, kept by the server (Spike 1 M3, D1; plan G-0024)
//!
//! **What it's for.** When a ship is made (a scenario, a template, a save), its rooms are found once from its picture
//! and its doorways (`sa_sim::rooms::ShipRooms`: the region engine's second Rule) and kept here by ship id. They
//! feed: the pieces' mask (`crumble/rooms_mask.rs`: water keeps out of holds), buoyancy (`floating/buoyancy.rs`: a
//! ship pushes aside the water of its hull AND its rooms), and room water (D3, `floating/room_water.rs`).
//!
//! ```text
//!   ship picture (non-zero = hull) + doorway blocks (layout letter D) ──► kinds: HULL · EMPTY · DOOR per pixel
//!        ──► ShipRooms::build ──► kept in FloatingState.rooms[ship id]
//!                             └─► its room pixels as a picture ──► Crumble::set_room_cells (the mask)
//! ```
//!
//! A ship loaded from a save gets its rooms found again from its picture; then (Spike 1 M3 F2) the save's
//! `!floating` section, when it has one, puts back its rooms exactly as they were (doorways, dug holes) with their
//! water (`floating/snapshot.rs`). A ship the section leaves out (dry, no doorways or holes) loads exactly from its
//! picture.

use crate::Server;
use crate::piece::Bitmap;
use sa_sim::rooms::{DOOR, EMPTY, HULL, ShipRooms};
use sa_world::BLOCK_PX;

/// The kinds `ShipRooms` reads (row by row): hull where the picture has a pixel, a doorway in each doorway block
/// (top-left corners, ship px), empty elsewhere.
pub(crate) fn ship_kinds(bitmap: &Bitmap, doors: &[(i64, i64)]) -> Vec<u8> {
    let mut kinds: Vec<u8> = (bitmap.cells.iter())
        .map(|&c| if c != 0 { HULL } else { EMPTY })
        .collect();
    for &(dx, dy) in doors {
        for y in dy..dy + BLOCK_PX {
            for x in dx..dx + BLOCK_PX {
                if (0..bitmap.w).contains(&x) && (0..bitmap.h).contains(&y) {
                    kinds[(y * bitmap.w + x) as usize] = DOOR;
                }
            }
        }
    }
    kinds
}

impl Server {
    /// Find ship `id`'s rooms from its picture and doorways and keep them (see the file header).
    pub(crate) fn register_rooms(&mut self, id: u32, bitmap: &Bitmap, doors: &[(i64, i64)]) {
        let rooms = ShipRooms::build(bitmap.w, bitmap.h, &ship_kinds(bitmap, doors));
        self.floating.rooms.insert(id, rooms);
        self.refresh_room_mask(id);
        self.room_map_changed(id); // run 4 (D6): guests are told the room map (`room_news.rs`)
    }

    /// Put ship `id`'s room pixels (as its rooms say now) into the pieces' mask: when it's made, and (run 4) after a
    /// hole joins a room.
    pub(crate) fn refresh_room_mask(&mut self, id: u32) {
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return;
        };
        let (w, h) = rooms.size();
        let mut cells = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                if rooms.room_at(x, y) > 0 {
                    cells.set(x, y, 1);
                }
            }
        }
        self.crumble.set_room_cells(id, cells);
    }

    /// Run 4 (wrap-up finding 5): ships that have left the world (driftmail, or a body cut down to nothing) take
    /// their rooms and room water with them. The water goes in the ledger as exported with the ship, so the world's
    /// water total still adds up (`WaterTotal`). Returns the water pixels that went. Called every tick before
    /// flooding (cheap: a look-up per ship with rooms).
    pub(crate) fn forget_gone_ships_rooms(&mut self) -> u64 {
        let gone: Vec<u32> = (self.floating.rooms.keys())
            .chain(self.floating.water.keys())
            .copied()
            .filter(|id| !self.crumble.pieces().contains_key(id))
            .collect();
        let mut water = 0u64;
        for id in gone {
            self.floating.rooms.remove(&id);
            if let Some(w) = self.floating.water.remove(&id) {
                let n: u64 = w.counts.iter().map(|&c| c as u64).sum();
                self.conservation
                    .exported
                    .add(sa_world::Material::Water as u8, -(n as i64));
                water += n;
            }
            self.room_ship_gone(id); // D6: guests forget its rooms (`room_news.rs`)
        }
        water
    }

    /// Ship `id`'s rooms (None: not a ship).
    pub fn ship_rooms(&self, id: u32) -> Option<&ShipRooms> {
        self.floating.rooms.get(&id)
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::ship::ShipPlan;
    use sa_world::{Material, World, WorldSize};

    /// The tiny ship made on a flat floor gets its two rooms of 384 px, and they are in the pieces' mask (Spike 1):
    /// the middle of its hold is masked although no hull pixel is there. Fail-first: before D2 the hold's middle wasn't
    /// in the mask, so a block could be placed there.
    #[test]
    fn a_new_ship_keeps_its_rooms_and_they_are_in_the_mask() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        for y in 200..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut s = Server::new(w);
        let plan = ShipPlan {
            top_left: (64, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        let rooms = s.ship_rooms(id).unwrap();
        assert_eq!(rooms.count(), 2);
        assert_eq!((rooms.cells(1).len(), rooms.cells(2).len()), (384, 384));
        // The hold: blocks 4..6 across, 1..4 down (`ship-pad`'s picture): its middle at ship px (40, 20).
        assert!(
            s.crumble.mask().contains(64 + 40, 160 + 20),
            "the hold is in the mask"
        );
    }

    /// Run 4 (wrap-up finding 5): a ship that leaves the world (here taken out as driftmail does) takes its rooms
    /// and room water with it: on the next tick no room water is left, the 100 pixels are on the ledger's exported
    /// line, and the water balance is still 0. Fail-first: before run 4 the 100 pixels stayed in a room record with no
    /// ship, still counted as the world's water.
    #[test]
    fn a_ship_that_leaves_takes_its_room_water() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        for y in 200..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut s = Server::new(w);
        let plan = ShipPlan {
            top_left: (64, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        s.tick();
        s.fill_room(0, 2, 100);
        s.tick();
        assert_eq!(s.room_water(id), vec![0, 100]);
        assert_eq!(s.water_balance(), 0);
        s.crumble.take_piece(id);
        s.ships_forget_piece(id);
        s.tick();
        assert!(s.room_water(id).is_empty() && s.ship_rooms(id).is_none());
        assert_eq!(s.room_water_total(), 0);
        assert_eq!(s.conservation.exported.0[Material::Water as usize], -100);
        assert_eq!(s.water_balance(), 0, "nothing made or lost");
        assert_eq!(s.flood_stats().left_with_ship, 100);
    }
}
