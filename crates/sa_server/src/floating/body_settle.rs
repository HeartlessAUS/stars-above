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
//! ```
//!
//! WHY settle with the water by default: a sunk debris body full of water would otherwise hold one of the
//! `max_pieces` slots for ever (plan G-0045 risks: "permanent bodies fill the piece limit").
//!
//! With `bodies.model: today` no body but a ship has rooms, and ships neither chip, crush nor settle, so none of this
//! runs: exactly the game before G-0045.

use crate::Server;
use crate::bodies_tuning::WetSettle;
use std::collections::{BTreeMap, BTreeSet};

impl Server {
    /// After the physics step (`lib.rs` tick): what chips and crushing took off bodies with rooms goes through the
    /// rooms' dig rule (see the file header).
    pub(crate) fn rooms_follow_cuts(&mut self) {
        for (id, cut) in self.crumble.take_room_cuts() {
            let Some(rooms) = self.floating.rooms.get_mut(&id) else {
                continue;
            };
            rooms.dig_keeping_outside(&cut, self.tuning.floating.dug_holes_stay_outside);
            self.floating.float_stats.rooms.cut_px += cut.len() as u64;
            self.dissolve_wall_less_rooms(id); // fix run 10a's rule, as for a dug hole (`floating/dig.rs`)
            self.refresh_room_mask(id);
            self.room_map_changed(id); // guests get the new room map (`room_news.rs`)
        }
    }

    /// Before settling (`lib.rs` tick): tell the crumble layer which resting bodies hold room water, and whether they
    /// settle with it or stay bodies (`bodies.wet_settle`, see the file header). Ships never settle, so only bodies
    /// whose rooms were found by shape are listed.
    pub(crate) fn prepare_wet_settle(&mut self) {
        let mode = self.tuning.bodies.in_force().wet_settle;
        let mut wet = BTreeMap::new();
        let mut keep = BTreeSet::new();
        for (&id, water) in &self.floating.water {
            if self.ships.made_as_ship(id) || water.counts.iter().all(|&c| c == 0) {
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

    /// After settling: a body that settled with its room water has written it into the world (or thrown it as
    /// drops), so its rooms and water records go now, in the same tick (`WaterTotal` stays exact), and the guests
    /// forget its rooms.
    pub(crate) fn after_wet_settle(&mut self) {
        for (id, px) in self.crumble.take_wet_settled() {
            self.floating.rooms.remove(&id);
            self.floating.water.remove(&id);
            self.room_ship_gone(id); // guests forget its rooms (`room_news.rs`)
            let st = &mut self.floating.float_stats.rooms;
            st.wet_settled += 1;
            st.wet_settled_px += px;
        }
    }
}
