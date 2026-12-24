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
//! room finder gave rooms when it was made (`floating/body_rooms.rs`) has rooms. `bodies.model: today` never runs the
//! finder, so it still gives exactly the old answers. **Slice 3** adds
//! walking aboard by size: with `bodies.aboard: big bodies`, any body at least `bodies.min_size_blocks` each way that
//! isn't frozen gets a frame to walk aboard in, moving or not ([`is_big_body`]); `floating/aboard_bodies.rs` hands a
//! player back to the planet the moment that body settles into blocks. **Slice 4** adds digging any body: with
//! `bodies.dig: every body`, any body that isn't Lost can be dug (`floating/dig.rs`; a body dug to nothing is removed
//! cleanly and a cut that leaves it in several parts is counted, `floating/body_dig.rs`).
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
    /// `big`: slice 3, the body is at least `bodies.min_size_blocks` each way and not frozen ([`is_big_body`]).
    /// `lost`: slice 4, the body is frozen as Lost above the world (nobody digs what has left the playing area).
    pub fn decide(
        made_as_ship: bool,
        found_rooms: bool,
        big: bool,
        lost: bool,
        t: &BodiesTuning,
    ) -> BodyCaps {
        let rules = t.in_force(); // `bodies.model: today` = "ships only" for each
        BodyCaps {
            rooms: rooms_answer(rules.rooms, made_as_ship, found_rooms),
            aboard: aboard_answer(rules.aboard, made_as_ship, big),
            dig: dig_answer(rules.dig, made_as_ship, lost),
        }
    }
}

/// Slice 3: is a body big enough to be walked aboard in its own frame? Its picture is at least `bodies.min_size_blocks`
/// blocks each way (held to the setting's 1-8 range, as the room finder's pre-check holds it), and it isn't frozen
/// (a Lost body, or one held by a safety net: nobody walks aboard something that can't move).
///
/// WHY size and not movement (plan G-0045, agent decision): a frame that appeared when a body started moving and
/// vanished when it stopped would hand a player standing on it back and forth every time it rocked to a halt. Size
/// changes only when the body is cut (a chip, a crush, a dig), so the answer stays put while you stand there.
pub fn is_big_body(w: i64, h: i64, frozen: bool, t: &BodiesTuning) -> bool {
    let min = t.min_size_blocks.clamp(1, 8) as i64 * sa_world::BLOCK_PX;
    !frozen && w >= min && h >= min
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

/// Is the body walked aboard in its own frame? Slice 3: with "big bodies", a ship (whatever its size, as before) or
/// any body big enough ([`is_big_body`]): a raft, a broken boat's half, a chunk sliding off a cliff.
fn aboard_answer(rule: AboardRule, made_as_ship: bool, big: bool) -> bool {
    match rule {
        AboardRule::BigBodies => made_as_ship || big,
        AboardRule::ShipsOnly => made_as_ship,
    }
}

/// Can the body be dug into? Slice 4: with "every body", a ship or ANY body that isn't Lost (a raft, a crate, a chunk
/// falling or floating, rubble's small bits too: you aim at it, you dig it, as you would the ground). Slice 2's
/// labelled deviation (bodies with rooms by shape) is inside this now. "Ships only": as before.
fn dig_answer(rule: DigRule, made_as_ship: bool, lost: bool) -> bool {
    match rule {
        DigRule::EveryBody => made_as_ship || !lost,
        DigRule::ShipsOnly => made_as_ship,
    }
}

impl Server {
    /// What body (piece) `id` may do now (see the file header).
    pub fn body_caps(&self, id: u32) -> BodyCaps {
        let found = self.has_found_rooms(id); // slice 2: rooms by shape (`floating/body_rooms.rs`)
        let big = self.is_big(id); // slice 3: walking aboard by size
        let lost = self.is_lost(id); // slice 4: digging any body that isn't Lost
        BodyCaps::decide(
            self.ships.made_as_ship(id),
            found,
            big,
            lost,
            &self.tuning.bodies,
        )
    }

    /// Slice 4: is body `id` frozen as Lost above the world? True for a gone piece too (nothing there to dig).
    fn is_lost(&self, id: u32) -> bool {
        (self.crumble.pieces().get(&id)).is_none_or(|p| p.kind() == crate::BodyKind::Lost)
    }

    /// Slice 3: is body `id` big enough to walk aboard ([`is_big_body`])? False for a gone piece.
    fn is_big(&self, id: u32) -> bool {
        self.crumble.pieces().get(&id).is_some_and(|p| {
            let frozen = p.is_frozen() || p.kind() == crate::BodyKind::Lost;
            is_big_body(p.bitmap.w, p.bitmap.h, frozen, &self.tuning.bodies)
        })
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

    /// Without rooms found by shape and with a small body, the rooms and walking-aboard answers are the slice-1 ones
    /// ("made as a ship") under every setting. With rooms found (slice 2): rooms whatever the rule (rooms only grow).
    /// With a big body (slice 3): walking aboard only with "big bodies" under "by shape". Digging (slice 4): a ship
    /// always; any other body that isn't Lost only with "every body" under "by shape"; a Lost body never.
    #[test]
    fn every_setting_gives_the_rule_for_each_capability() {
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
                        let digs = model == BodyModel::ByShape && dig == DigRule::EveryBody;
                        for ship in [true, false] {
                            let want = BodyCaps {
                                rooms: ship,
                                aboard: ship,
                                dig: ship || digs,
                            };
                            assert_eq!(
                                BodyCaps::decide(ship, false, false, false, &t),
                                want,
                                "{t:?} ship {ship}"
                            );
                        }
                        let found = BodyCaps::decide(false, true, false, false, &t);
                        assert_eq!(
                            found,
                            BodyCaps {
                                rooms: true,
                                aboard: false,
                                dig: digs,
                            },
                            "{t:?} found by shape"
                        );
                        let big = BodyCaps::decide(false, false, true, false, &t);
                        let walks = model == BodyModel::ByShape && aboard == AboardRule::BigBodies;
                        assert_eq!(
                            big,
                            BodyCaps {
                                rooms: false,
                                aboard: walks,
                                dig: digs,
                            },
                            "{t:?} big"
                        );
                        let lost = BodyCaps::decide(false, false, false, true, &t);
                        assert_eq!(lost, BodyCaps::default(), "{t:?} lost");
                    }
                }
            }
        }
    }

    /// Slice 3's size rule: at least `min_size_blocks` blocks (8 px each) each way, never when frozen, and the
    /// setting held to its 1-8 range.
    #[test]
    fn big_means_the_smallest_size_each_way_and_not_frozen() {
        let t = BodiesTuning::default(); // 2 blocks = 16 px
        assert!(is_big_body(16, 16, false, &t));
        assert!(!is_big_body(15, 40, false, &t), "too narrow");
        assert!(!is_big_body(40, 8, false, &t), "a plank one block thick");
        assert!(!is_big_body(64, 64, true, &t), "frozen");
        let one = BodiesTuning {
            min_size_blocks: 0, // below the row's range: held to 1
            ..t
        };
        assert!(
            is_big_body(8, 8, false, &one),
            "a loose crate (the ⚠ choice)"
        );
        let huge = BodiesTuning {
            min_size_blocks: 99, // above the range: held to 8
            ..t
        };
        assert!(is_big_body(64, 64, false, &huge) && !is_big_body(63, 64, false, &huge));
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

    /// A server with the tiny ship (and its crate) and three 2 × 2 block bodies: loose debris, a frozen (lost) body, and
    /// a body of the Ship KIND that wasn't made from a layout (only tests make those). Returns (server, ship, crate,
    /// the three bodies).
    fn ship_and_three_bodies(model: BodyModel) -> (Server, u32, u32, Vec<u32>) {
        let mut s = Server::new(crate::tests::flat_world());
        s.tuning.bodies.model = model;
        let plan = ShipPlan {
            top_left: (64, 40),
            with_crate: true,
            layout: Vec::new(),
        };
        let (ship, crate_id) = s.add_ship(&plan).unwrap();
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
        (s, ship, crate_id.expect("the tiny ship has a crate"), extra)
    }

    /// With `bodies.model: today`, the three lists are exactly the ships list (today's answer), whatever kind the
    /// other bodies are, and the frames to walk aboard are the ship's alone.
    #[test]
    fn today_the_lists_are_the_ships_list() {
        let (mut s, ship, _, extra) = ship_and_three_bodies(BodyModel::Today);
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

    /// Slice 3, by shape: the 2 × 2 block debris and the Ship-kind body get frames to walk aboard in as well as the
    /// ship; the frozen (lost) body and the 1 × 1 block crate don't. Rooms stay the ship's (solid bodies). Slice 4:
    /// every body but the Lost one can be dug (the crate too).
    #[test]
    fn by_shape_big_bodies_get_frames_and_small_or_frozen_ones_dont() {
        let (mut s, ship, crate_id, extra) = ship_and_three_bodies(BodyModel::ByShape);
        let (debris, lost, ship_kind) = (extra[0], extra[1], extra[2]);
        let c = &s.pieces()[&crate_id].bitmap;
        assert!(c.w < 16 || c.h < 16, "the tiny ship's crate is small");
        assert_eq!(s.walk_aboard_bodies(), vec![ship, debris, ship_kind]);
        assert!(!s.body_caps(lost).aboard && !s.body_caps(crate_id).aboard);
        assert_eq!(s.bodies_with_rooms(), vec![ship]);
        let mut every_but_lost = vec![ship, crate_id, debris, ship_kind];
        every_but_lost.sort_unstable();
        assert_eq!(s.diggable_bodies(), every_but_lost);
        s.tick();
        let frames: Vec<u32> = s.crumble.places().frames().map(|(id, _)| id).collect();
        assert_eq!(frames, vec![ship, debris, ship_kind], "moving or not");
    }
}
