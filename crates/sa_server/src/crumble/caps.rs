//! # What a body may do: its capabilities, decided in ONE place (plan G-0045 "one kind of body", slice 1)
//!
//! **What it's for.** Every falling piece, floating plank and ship is one Rapier body made of pixels. Beyond falling
//! and floating, a body may:
//!
//! ```text
//!   rooms   hold air and flood; list and sink; back walls to mine   (floating/rooms.rs, sinking.rs, background/ships.rs)
//!   aboard  be walked on in its own frame (no slipping as it moves)  (Crumble's walk-aboard set → place.rs frames)
//!   dig     be dug into on its own block grid                        (floating/dig.rs)
//! ```
//!
//! Before G-0045 each of those places asked "is it in the ships list?" on its own. Now they all ask
//! [`BodyCaps::decide`] (through [`Server::body_caps`] and the lists below), so a later slice can change WHICH bodies
//! may do each thing by editing one function: rooms for any enclosed body (slice 2), walking aboard any big body
//! (slice 3), digging any body (slice 4).
//!
//! **Slice 1 answered exactly as before:** every capability = "made as a ship" (in the server's ships list), whatever
//! the `bodies.*` settings say, so every harness fingerprint was unchanged. **Slice 2** adds rooms by shape: a body the
//! room finder gave rooms when it was made (`floating/body_rooms.rs`) has rooms, and (until slice 4 widens it) can
//! be dug. `bodies.model: today` never runs the finder, so it still gives exactly the old answers.
//!
//! **What stays elsewhere:** settling, chips and crushing still ask the body's kind (`crumble/kind.rs`; slice 2 sends
//! what chips and crushing take off a body with rooms through the rooms' dig rule, `floating/body_settle.rs`); flying,
//! seats, drag, heat and cargo stay "made as a ship" (`ship.rs`, idea I-0157).

use crate::Server;
use crate::bodies_tuning::{AboardRule, BodiesTuning, DigRule, RoomsRule};
use std::collections::BTreeSet;

/// What one body may do beyond falling and floating (see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyCaps {
    /// It has rooms that hold air and can flood (and list, sink, and have back walls to mine).
    pub rooms: bool,
    /// Players walk on it in its own frame.
    pub aboard: bool,
    /// Players can dig into it.
    pub dig: bool,
}

impl BodyCaps {
    /// THE rule: what a body may do, from what it is and the `bodies.*` settings. `made_as_ship`: it was made from a
    /// ship layout (a scenario's ship, or a saved one). `found_rooms`: the room finder gave it rooms by its shape when
    /// it was made (slice 2, `floating/body_rooms.rs`; never with `bodies.model: today`, which doesn't run it).
    pub fn decide(made_as_ship: bool, found_rooms: bool, t: &BodiesTuning) -> BodyCaps {
        let rules = t.in_force(); // `bodies.model: today` = "ships only" for each
        BodyCaps {
            rooms: rooms_answer(rules.rooms, made_as_ship, found_rooms),
            aboard: aboard_answer(rules.aboard, made_as_ship),
            dig: dig_answer(rules.dig, made_as_ship, found_rooms),
        }
    }
}

/// Does the body have rooms? Slice 2: a ship, or a body the room finder gave rooms by its shape. WHY both arms say
/// the same: the rule decides WHICH bodies the finder looks at (`floating/body_rooms.rs`: with "ships only" it looks
/// at none); rooms it already found stay when the setting is switched, because rooms only grow (G-0024 D1) and
/// their water has nowhere else to be.
fn rooms_answer(rule: RoomsRule, made_as_ship: bool, found_rooms: bool) -> bool {
    match rule {
        RoomsRule::AnyEnclosed | RoomsRule::ShipsOnly => made_as_ship || found_rooms,
    }
}

/// Is the body walked aboard in its own frame? Both arms agree until slice 3 adds the size test.
fn aboard_answer(rule: AboardRule, made_as_ship: bool) -> bool {
    match rule {
        AboardRule::BigBodies | AboardRule::ShipsOnly => made_as_ship,
    }
}

/// Can the body be dug into? Slice 2 (labelled deviation, plan G-0045): "every body" reaches the bodies with rooms
/// found by shape already, so Hearty can dig a hole in `raft-lab`'s raft and watch it flood; slice 4 widens it to
/// every body.
fn dig_answer(rule: DigRule, made_as_ship: bool, found_rooms: bool) -> bool {
    match rule {
        DigRule::EveryBody => made_as_ship || found_rooms,
        DigRule::ShipsOnly => made_as_ship,
    }
}

impl Server {
    /// What body (piece) `id` may do now (see the file header).
    pub fn body_caps(&self, id: u32) -> BodyCaps {
        let found = self.has_found_rooms(id); // slice 2: rooms by shape (`floating/body_rooms.rs`)
        BodyCaps::decide(self.ships.made_as_ship(id), found, &self.tuning.bodies)
    }

    /// Every body with rooms, in id order (room water totals, sinking, back walls, the flight log).
    pub fn bodies_with_rooms(&self) -> Vec<u32> {
        self.bodies_where(|c| c.rooms)
    }

    /// Every body players walk on in its own frame, in id order (its frame is measured every tick, `place.rs`).
    pub fn walk_aboard_bodies(&self) -> Vec<u32> {
        self.bodies_where(|c| c.aboard)
    }

    /// Every body players can dig into, in id order (the first one under the aim point is dug, `floating/dig.rs`).
    pub(crate) fn diggable_bodies(&self) -> Vec<u32> {
        self.bodies_where(|c| c.dig)
    }

    /// The bodies whose capabilities pass `want`, in id order. WHY the ships list's ids as well as the pieces': a
    /// ship whose piece has gone is still listed until the ship code forgets it, and the lists must stay exactly the
    /// ones the old `self.ships()` loops saw (the places that use an id look its piece up and skip a missing one).
    fn bodies_where(&self, want: fn(BodyCaps) -> bool) -> Vec<u32> {
        let ids: BTreeSet<u32> = (self.crumble.pieces().keys().copied())
            .chain(self.ships.ship_ids())
            .collect();
        ids.into_iter()
            .filter(|&id| want(self.body_caps(id)))
            .collect()
    }

    /// Tell the crumble layer which bodies get a frame to walk aboard in (before every physics step, and after a
    /// load before the frames are first measured).
    pub(crate) fn refresh_walk_aboard(&mut self) {
        let ids = self.walk_aboard_bodies().into_iter().collect();
        self.crumble.set_walk_aboard(ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies_tuning::{BodyModel, WetSettle};
    use crate::{BodyKind, ShipPlan};

    /// Without rooms found by shape, every combination of setting gives the slice-1 answers (each capability = "made
    /// as a ship"). With them (slice 2): rooms whatever the rule (rooms only grow), digging only with "every body",
    /// walking aboard unchanged (slice 3).
    #[test]
    fn every_setting_gives_todays_answers_until_rooms_are_found() {
        for model in [BodyModel::ByShape, BodyModel::Today] {
            for rooms in [RoomsRule::AnyEnclosed, RoomsRule::ShipsOnly] {
                for aboard in [AboardRule::BigBodies, AboardRule::ShipsOnly] {
                    for dig in [DigRule::EveryBody, DigRule::ShipsOnly] {
                        let t = BodiesTuning {
                            model,
                            rooms,
                            aboard,
                            dig,
                            ..BodiesTuning::default()
                        };
                        for ship in [true, false] {
                            let want = BodyCaps {
                                rooms: ship,
                                aboard: ship,
                                dig: ship,
                            };
                            assert_eq!(
                                BodyCaps::decide(ship, false, &t),
                                want,
                                "{t:?} ship {ship}"
                            );
                        }
                        let found = BodyCaps::decide(false, true, &t);
                        let digs = model == BodyModel::ByShape && dig == DigRule::EveryBody;
                        assert_eq!(
                            found,
                            BodyCaps {
                                rooms: true,
                                aboard: false,
                                dig: digs,
                            },
                            "{t:?} found by shape"
                        );
                    }
                }
            }
        }
    }

    /// `bodies.model: today` reads every choice as "ships only" without changing the choices themselves.
    #[test]
    fn today_overrides_without_changing_the_choices() {
        let chosen = BodiesTuning {
            model: BodyModel::Today,
            ..BodiesTuning::default()
        };
        let f = chosen.in_force();
        assert_eq!(
            (f.rooms, f.aboard, f.dig, f.wet_settle),
            (
                RoomsRule::ShipsOnly,
                AboardRule::ShipsOnly,
                DigRule::ShipsOnly,
                WetSettle::StayBody
            )
        );
        assert_eq!(chosen.rooms, RoomsRule::AnyEnclosed, "the choice is kept");
        let by_shape = BodiesTuning::default();
        assert_eq!(by_shape.in_force(), by_shape, "by shape: as chosen");
    }

    /// On a real server, the three lists are exactly the ships list (today's answer), whatever kind the other
    /// bodies are: a ship's crate, loose debris, a frozen (lost) body, and a body of the Ship KIND that wasn't made
    /// from a layout (only tests make those). And the frames to walk aboard are the ship's alone.
    #[test]
    fn the_lists_are_todays_ships_list() {
        let mut s = Server::new(crate::tests::flat_world());
        let plan = ShipPlan {
            top_left: (64, 40),
            with_crate: true,
            layout: Vec::new(),
        };
        let (ship, crate_id) = s.add_ship(&plan).unwrap();
        assert!(crate_id.is_some(), "the tiny ship has a crate");
        let mut extra = Vec::new();
        for (kind, x) in [
            (BodyKind::Debris, 300),
            (BodyKind::Lost, 400),
            (BodyKind::Ship, 500),
        ] {
            let mut b = crate::piece::Bitmap::new(16, 16);
            for y in 0..16 {
                for x in 0..16 {
                    b.set(x, y, sa_world::Material::Stone as u8);
                }
            }
            let t = s.tuning;
            extra.push((s.crumble).add_body(b, (x, 40), kind, &s.materials, &t, &s.world));
        }
        assert_eq!(s.pieces().len(), 5, "ship, crate and three more");
        let ships: Vec<u32> = s.ships().iter().map(|sh| sh.id).collect();
        assert_eq!(ships, vec![ship]);
        assert_eq!(s.bodies_with_rooms(), ships);
        assert_eq!(s.walk_aboard_bodies(), ships);
        assert_eq!(s.diggable_bodies(), ships);
        for _ in 0..3 {
            s.tick();
        }
        let frames: Vec<u32> = s.crumble.places().frames().map(|(id, _)| id).collect();
        assert_eq!(frames, ships, "only the ship has a frame to walk aboard in");
        for id in extra {
            assert_eq!(s.body_caps(id), BodyCaps::default(), "body {id}");
        }
    }
}
