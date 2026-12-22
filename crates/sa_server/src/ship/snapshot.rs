//! # Ships in a save, out and back (M5 with M6)
//!
//! **What it's for.** The ship's and crate's pixels, poses and bodies are saved with every other piece (`pieces`
//! section). This file writes down and reads back the rest (`sa_save` section `ships`): which pieces are ships (with
//! their seat and thruster spots), which are crates (and whose hold they ride in), who is riding which ship, who
//! was holding E and whose thruster was firing.
//!
//! ```text
//!  snapshot: ships, crates, riders, interact_held, thrusting ──► ShipsSection   (riders' own records: `players`)
//!  restore:  ShipsSection ──► ships and crates whose piece came back ──► each rider's player moves from the player
//!            list into the seat (out of the world again); a ship or rider that didn't come back is a warning
//! ```

use super::{Crate, Rider, Ship};
use crate::{BodyKind, Server};
use sa_save::{CrateSave, ShipSave, ShipsSection};

impl Server {
    /// The `ships` section of a save (see the file header).
    pub(crate) fn ships_to_save(&self) -> ShipsSection {
        let s = &self.ships;
        ShipsSection {
            ships: (s.ships.values())
                .map(|sh| ShipSave {
                    id: sh.id,
                    seat: sh.seat,
                    thruster: sh.thruster,
                })
                .collect(),
            crates: (s.crates.values())
                .map(|c| CrateSave {
                    id: c.id,
                    ship: c.ship,
                    home: c.home,
                })
                .collect(),
            riders: s.riders.iter().map(|(&p, r)| (p, r.ship)).collect(),
            interact_held: s.interact_held.iter().map(|(&p, &h)| (p, h)).collect(),
            thrusting: (s.riders.iter())
                .filter(|(_, r)| r.thrusting)
                .map(|(&p, _)| p)
                .collect(),
        }
    }

    /// Bring the ships back from a save's `ships` section, after its players and pieces are back. Riders are taken
    /// out of the player list again and put in their seats. Anything that doesn't fit (a ship whose piece is
    /// missing, a rider with no player record) is skipped with a warning; the rest loads.
    pub(crate) fn ships_from_save(&mut self, save: &ShipsSection, warnings: &mut Vec<String>) {
        for sh in &save.ships {
            if self.crumble.pieces().contains_key(&sh.id) {
                let ship = Ship::from_save(sh.id, sh.seat, sh.thruster); // run 5a (E1): a boat has no seat
                self.ships.ships.insert(sh.id, ship);
                // Spike 1 M3 A4: the pieces section only said "kept body"; this names it (`crumble/kind.rs`).
                self.crumble.set_kind(sh.id, BodyKind::Ship);
                // Spike 1 M3 (D1): its rooms, found again from its picture (`floating/rooms.rs`), if it has rooms
                // (plan G-0045, `crumble/caps.rs`; slice 1: every ship does, as before).
                if self.body_caps(sh.id).rooms {
                    let picture = self.crumble.pieces()[&sh.id].bitmap.clone();
                    self.register_rooms(sh.id, &picture, &[]);
                }
            } else {
                warnings.push(format!(
                    "the save's ship {} has no piece; it was left out",
                    sh.id
                ));
            }
        }
        for c in &save.crates {
            if self.crumble.pieces().contains_key(&c.id) && self.ships.ships.contains_key(&c.ship) {
                let (id, ship, home) = (c.id, c.ship, c.home);
                self.ships.crates.insert(id, Crate { id, ship, home });
                self.crumble.set_kind(id, BodyKind::Crate); // Spike 1 M3 A4, as for ships above
            }
        }
        for &(id, ship) in &save.riders {
            let i = self.players.iter().position(|p| p.id == id);
            let (Some(i), true) = (i, self.ships.ships.contains_key(&ship)) else {
                warnings.push(format!(
                    "player {id} was riding ship {ship}, which didn't load"
                ));
                continue;
            };
            let rider = Rider {
                ship,
                player: self.players.remove(i),
                thrusting: save.thrusting.contains(&id),
            };
            self.ships.riders.insert(id, rider);
        }
        self.ships.interact_held = save.interact_held.iter().copied().collect();
        let st = &mut self.ships.stats;
        (st.ships, st.crates) = (self.ships.ships.len(), self.ships.crates.len());
        st.riders = self.ships.riders.len();
    }
}
