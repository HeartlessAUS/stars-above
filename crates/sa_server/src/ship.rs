//! # Ships: get in with E, fly with keys or the mouse, get out with E (M5, plan G-0019)
//!
//! **What it's for.** Hearty's M5: "a small block-built ship with one thruster that you get into with E and fly;
//! a crate tumbles in its hold". Controls (Q-0018): "Both, picked in settings, keys by default (W thrust, A/D tilt;
//! or ship faces the mouse); E to get in/out".
//!
//! **A ship is a falling piece that never settles** (body kind `Ship`, `crumble/kind.rs`; M4 slice 3), built from a
//! picture of letters (`ship/layout.rs`) and put into the world by `crumble/bodies.rs`. So everything pieces already
//! do, a ship does:
//! Rapier moves it, sand and water flow round it, you can stand on it, it crosses the wrap seam, saves keep it, and
//! clients are sent it as piece poses. The crate is the same, one block of planks loose in the hold. This file adds
//! only what is new: boarding and leaving, the rider, and the pushes that fly it.
//!
//! ```text
//!  each tick (Server::tick):
//!   1. ships_interact      E pressed (not held) ─► walking, a free seat within board_reach? ─► RIDING:
//!                          your box leaves the world (taken out of the player list, so sand, water, pieces and
//!                          physics no longer meet it) ─► riding, E again ─► room by the seat, aboard (a cabin with a
//!                          doorway, `ship/exit_aboard.rs`), or room beside the ship? ─► walking again
//!   2. (players move and dig; riders don't)
//!   3. ships_drive         rider's keys ─► thrust: push along the ship's own "up", at the thruster
//!                                          tilt:   turn left / right            (keys)
//!                                          or turn the "up" towards the pointer (mouse)
//!                          spin damping on every ship; continuous collision on every crate
//!   4. (the physics step: crumble.step)
//!   5. ships_after_physics a crate thrown out of its hold goes back (a safety net, `ship/crates.rs`); each
//!                          rider's box moves to the seat, wherever the ship is now (so cameras follow it)
//! ```
//!
//! **Not in Spike 0** (G-0019 "Not now"): walking about inside a moving ship, building ships, fuel and damage, more
//! thrusters, space flight. **The flame is cosmetic**: clients draw it from `PlayerState::flame`; it's never particles.
//! WHY the exhaust doesn't disturb held sand (Hearty's Q-0019 "fixed until disturbed"): in Spike 0 the exhaust isn't
//! a thing in the world at all, only a picture, so it can't let generated sand go. The hull itself does, like any
//! piece, when its footprint presses into held sand.
//!
//! Files: this one (boarding, leaving, flying), `ship/layout.rs` (letters → picture, seat, thruster),
//! `ship/crates.rs` (the loose crates and their safety net), `ship/tuning.rs` (the F5 Ship tab's numbers),
//! `ship/snapshot.rs` (the save's `ships` section), `ship/landing_assist.rs` (flight track: weak landing helpers).

mod crates;
mod exit_aboard; // fix run 1 (E-0001): getting out of a seat onto the ship's own deck
mod landing_assist; // flight track (G-0027 D): weak landing helpers, a test setting (off by default)
mod layout;
mod snapshot;
mod tuning;

pub(crate) use crates::in_picture; // fix run 17: room space asks which room pixels a body covers
pub use crates::{Crate, in_hollow};
pub use layout::{TINY_SHIP, crate_bitmap, read_layout};
pub use tuning::ShipTuning;

use crate::physics::Drive;
use crate::piece::Pose;
use crate::place::{Place, transfer};
use crate::player::{PLAYER_H, PLAYER_W, Player, box_blocked, box_in_piece};
use crate::{BodyCaps, BodyKind, Piece, Server, obstacle_of};
use sa_net::{PlayerId, PlayerInput, PlayerState, ShipControls};
use sa_world::{BLOCK_PX, shortest_dx};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

/// How far (px) a spot beside the ship may be lifted to find room for a player getting out: a block and a half, so
/// a ship resting on a slope or on rubble still lets you out onto the ground beside it. Not a setting: it's how far
/// "beside" reaches, not a feel number.
const EXIT_LIFT_PX: i64 = 12;

/// How to make one ship (a scenario's `ships` entry, turned into world pixels by the session).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShipPlan {
    /// The world pixel where the ship's picture's top-left goes.
    pub top_left: (i64, i64),
    /// Put a loose crate in the hold (at the layout's C).
    pub with_crate: bool,
    /// The ship's letters (see `ship/layout.rs`); empty = the built-in [`TINY_SHIP`].
    pub layout: Vec<String>,
}

/// One ship: its piece id, and where its seat and thruster are in its own frame (px from the centre of its picture,
/// y down; turned with the ship).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ship {
    pub id: u32,
    pub seat: (f64, f64),
    pub thruster: (f64, f64),
    /// Spike 1 M3 run 5a (E1): has it a seat and a thruster? A boat has neither: nobody can board it (no seat to
    /// reach) or drive it. Without one, its spot above is the picture's centre.
    pub has_seat: bool,
    pub has_thruster: bool,
}

impl Ship {
    /// Run 5a (E1): a ship brought back from a save's `ships` section (which keeps only the two spots: its frozen v1
    /// shape). A missing seat or thruster was written as the picture's centre, (0, 0), which no real seat ever is
    /// (a seat box's middle is 6 px into its block across, the centre's x a multiple of 4) and a real thruster only
    /// is with a T whose bottom edge's middle is the picture's exact centre: so (0, 0) reads back as "none".
    pub(crate) fn from_save(id: u32, seat: (f64, f64), thruster: (f64, f64)) -> Ship {
        Ship {
            id,
            seat,
            thruster,
            has_seat: seat != (0.0, 0.0),
            has_thruster: thruster != (0.0, 0.0),
        }
    }
}

/// A player riding a ship: their whole player (out of the world while riding) and which ship.
#[derive(Clone, Debug)]
struct Rider {
    ship: u32,
    player: Player,
    /// The thruster fired this tick (clients draw the flame).
    thrusting: bool,
}

/// Numbers for the F5 Ship tab and the harness.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShipStats {
    /// Ships and crates now; players riding now.
    pub ships: usize,
    pub crates: usize,
    pub riders: usize,
    /// Times someone got in, got out, and pressed E to get out with no room beside the ship.
    pub boarded: u64,
    pub left: u64,
    pub exits_refused: u64,
    /// Times a crate thrown out through the hull was put back in its hold (`ship/crates.rs`: a safety net that
    /// should never fire in ordinary flying).
    pub crates_put_back: u64,
    /// Fix run 17 (E-0095): times a crate fell out of its ship through an opening and was let go (`ship/crates.rs`).
    pub crates_let_go: u64,
    /// Fix run 7 (E-0030): the server tick of the last refused exit (no room to get out), so the flight HUD can say
    /// so for a moment (0 = never).
    pub refused_at_tick: u64,
}

/// Every ship, every crate and every rider (see the file header).
#[derive(Clone, Debug, Default)]
pub struct Ships {
    ships: BTreeMap<u32, Ship>,
    crates: BTreeMap<u32, Crate>,
    riders: BTreeMap<PlayerId, Rider>,
    /// Each player's interact key last tick: E acts when it goes down, not for as long as it's held.
    interact_held: BTreeMap<PlayerId, bool>,
    pub stats: ShipStats,
    /// Fix run 17 (E-0095, `ship/crates.rs`): crates that fell out of their ship through an opening (loose crates
    /// now: the safety net leaves them alone and they no longer ride with the ship), and each crate's middle in its
    /// ship's frame when last seen inside (where the net walks from to tell a hole from the hull).
    crates_left: BTreeSet<u32>,
    crate_last: BTreeMap<u32, (f64, f64)>,
}

impl Ships {
    /// Plan G-0045: was piece `id` made as a ship (from a layout, or a saved one)? One of the facts
    /// `crumble/caps.rs` decides a body's capabilities from.
    pub(crate) fn made_as_ship(&self, id: u32) -> bool {
        self.ships.contains_key(&id)
    }

    /// Plan G-0045: every ship's piece id, in id order (`crumble/caps.rs` lists bodies from these and the pieces).
    pub(crate) fn ship_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.ships.keys().copied()
    }

    /// The ship player `id` is riding, if any.
    pub fn riding(&self, id: PlayerId) -> Option<u32> {
        self.riders.get(&id).map(|r| r.ship)
    }

    /// Who rides ship `ship`, if anyone.
    fn rider_of(&self, ship: u32) -> Option<PlayerId> {
        self.riders
            .iter()
            .find(|(_, r)| r.ship == ship)
            .map(|(&id, _)| id)
    }

    /// Spike 1 M1: the ship the F5 Space actions and the lap count are about: the first one someone rides (in
    /// player order), else the first ship.
    pub(crate) fn flown(&self) -> Option<u32> {
        (self.riders.values().map(|r| r.ship).next()).or_else(|| self.ships.keys().next().copied())
    }

    /// Spike 1 M1: the loose crates whose hold is in ship `ship`. Fix run 17: not those that fell out through an
    /// opening (they no longer share its air drag or ride with it).
    pub(crate) fn crates_of(&self, ship: u32) -> Vec<u32> {
        (self.crates.values())
            .filter(|c| c.ship == ship && !self.crates_left.contains(&c.id))
            .map(|c| c.id)
            .collect()
    }

    /// Spike 1 M1 run 2 (driftmail): piece `id` has left the world. If it was a ship, it's no longer one (its crates
    /// stop belonging to a hold: nothing can put them back into a ship that's gone); if a crate, it's no longer one.
    /// Nobody rides it (only pieces nobody rides become driftmail).
    pub(crate) fn forget_piece(&mut self, id: u32) {
        self.ships.remove(&id);
        self.crates.retain(|&c, k| c != id && k.ship != id);
        self.crates_left.retain(|c| self.crates.contains_key(c));
        self.crate_last.retain(|c, _| self.crates.contains_key(c));
        self.stats.ships = self.ships.len();
        self.stats.crates = self.crates.len();
    }

    /// Forget player `id` entirely (they left the game, or are being added afresh). True if they were riding.
    pub(crate) fn forget_player(&mut self, id: PlayerId) -> bool {
        let was = self.riders.remove(&id).is_some();
        self.interact_held.remove(&id);
        self.stats.riders = self.riders.len();
        was
    }

    /// The riders' players (for a save: they're saved like everyone else).
    pub(crate) fn rider_players(&self) -> impl Iterator<Item = &Player> {
        self.riders.values().map(|r| &r.player)
    }

    /// What each rider looks like to clients: where the seat is, which ship, and the flame if the thruster fired.
    fn rider_states(&self) -> impl Iterator<Item = PlayerState> + '_ {
        self.riders.values().map(|r| PlayerState {
            riding: Some(r.ship),
            flame: (self.ships.get(&r.ship))
                .filter(|_| r.thrusting)
                .map(|s| (s.thruster.0 as f32, s.thruster.1 as f32)),
            ..r.player.state()
        })
    }

    /// The nearest ship with nobody in it whose seat is within `reach` px of `centre` (world pixels).
    fn seat_near(
        &self,
        centre: (f64, f64),
        pieces: &BTreeMap<u32, Piece>,
        reach: f64,
        width: f64,
    ) -> Option<u32> {
        let mut best: Option<(f64, u32)> = None;
        for s in self.ships.values() {
            let Some(p) = pieces.get(&s.id) else {
                continue;
            };
            if self.rider_of(s.id).is_some() || !s.has_seat {
                continue; // taken, or (run 5a) a boat with no seat
            }
            let seat = to_world(p.pose, s.seat);
            let d = shortest_dx(centre.0, seat.0, width).hypot(seat.1 - centre.1);
            if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, s.id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Every ship and crate, with the weight their news gets in a guest's send queue (M7 outbox).
    pub(crate) fn net_boost(&self, weight: f64) -> BTreeMap<u32, f64> {
        (self.ships.keys().chain(self.crates.keys()))
            .map(|&id| (id, weight))
            .collect()
    }
}

impl Server {
    /// Make a ship from `plan` (and a crate in its hold if asked), level and still, and return the ship's and the
    /// crate's piece ids. The scenario's ships are made this way when a world starts (`sa_client` session); a loaded
    /// save brings its ships back from the save instead. Only a broken layout fails (the error says why).
    pub fn add_ship(&mut self, plan: &ShipPlan) -> Result<(u32, Option<u32>), String> {
        let shape = read_layout(&plan.layout)?;
        let (w, h) = (shape.bitmap.w as f64, shape.bitmap.h as f64);
        let picture = shape.bitmap.clone(); // Spike 1 M3 (D1): for its rooms, below
        let id = self.crumble.add_body(
            shape.bitmap,
            plan.top_left,
            BodyKind::Ship,
            &self.materials,
            &self.tuning,
            &self.world,
        );
        // Plan G-0045 (`crumble/caps.rs`): a body made as a ship gets rooms (slice 1: always, as before).
        if BodyCaps::decide(true, false, false, false, &self.tuning.bodies).rooms {
            self.register_rooms(id, &picture, &shape.doors); // Spike 1 M3 (D1): `floating/rooms.rs`
        }
        self.ships.ships.insert(
            id,
            Ship {
                id,
                seat: shape.seat,
                thruster: shape.thruster,
                has_seat: shape.has_seat,
                has_thruster: shape.has_thruster,
            },
        );
        let mut crate_id = None;
        if let (true, Some((cx, cy))) = (plan.with_crate, shape.crate_cell) {
            let at = (plan.top_left.0 + cx, plan.top_left.1 + cy);
            let c = (self.crumble).add_body(
                crate_bitmap(),
                at,
                BodyKind::Crate,
                &self.materials,
                &self.tuning,
                &self.world,
            );
            // Where it starts in the hold: the middle of its cell, in the ship's own frame.
            let half = BLOCK_PX as f64 / 2.0;
            let home = (cx as f64 + half - w / 2.0, cy as f64 + half - h / 2.0);
            self.ships.crates.insert(
                c,
                Crate {
                    id: c,
                    ship: id,
                    home,
                },
            );
            crate_id = Some(c);
        }
        self.ships.stats.ships = self.ships.ships.len();
        self.ships.stats.crates = self.ships.crates.len();
        Ok((id, crate_id))
    }

    /// Every ship (ids, seats, thrusters), in id order.
    pub fn ships(&self) -> Vec<Ship> {
        self.ships.ships.values().copied().collect()
    }

    /// The piece ids of the loose crates.
    pub fn crates(&self) -> Vec<u32> {
        self.ships.crates.keys().copied().collect()
    }

    /// The ships' numbers (F5 Ship tab, harness reports).
    pub fn ship_stats(&self) -> ShipStats {
        self.ships.stats
    }

    /// Spike 1 M1 run 2 (driftmail): piece `id` left the world; if it was a ship or a crate, forget it as one.
    pub(crate) fn ships_forget_piece(&mut self, id: u32) {
        self.ships.forget_piece(id);
    }

    /// The ship player `id` is riding (its piece id), or None while walking.
    pub fn riding(&self, id: PlayerId) -> Option<u32> {
        self.ships.riding(id)
    }

    /// Is continuous collision on for piece `id`? (Tests, harness: the crate's should be.)
    pub fn piece_ccd(&self, id: u32) -> bool {
        self.crumble.ccd_on(id)
    }

    /// Every player's state, riders included (they're out of the player list while riding). Walking players say
    /// whether a ship's seat is within reach (`can_board`), riders which ship and whether its flame shows.
    pub(crate) fn player_states(&self) -> Vec<PlayerState> {
        let width = self.world.size().width_px() as f64;
        let reach = self.tuning.ship.board_reach;
        let pieces = self.crumble.pieces();
        let places = self.crumble.places();
        let walking = self.players.iter().map(|p| PlayerState {
            can_board: (self.ships).seat_near(p.world_centre(places), pieces, reach, width),
            ..p.world_state(places)
        });
        walking.chain(self.ships.rider_states()).collect()
    }

    /// Step 1 of the tick (see the file header): E pressed gets a player in or out. Players are taken in id order,
    /// so two players pressing E by the same seat always resolve the same way (the lower id gets in).
    pub(crate) fn ships_interact(&mut self) {
        let mut ids: Vec<PlayerId> = self.inputs.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let pressed = self.inputs.get(&id).is_some_and(|i| i.interact);
            let was = self
                .ships
                .interact_held
                .insert(id, pressed)
                .unwrap_or(false);
            if !pressed || was {
                continue;
            }
            if self.ships.riders.contains_key(&id) {
                self.leave_ship(id);
            } else {
                self.board_ship(id);
            }
        }
    }

    /// Player `id` gets into the nearest free ship whose seat is within reach, if there is one.
    fn board_ship(&mut self, id: PlayerId) {
        let Some(i) = self.players.iter().position(|p| p.id == id) else {
            return;
        };
        let width = self.world.size().width_px() as f64;
        let reach = self.tuning.ship.board_reach;
        let centre = self.players[i].world_centre(self.crumble.places());
        let Some(ship) = (self.ships).seat_near(centre, self.crumble.pieces(), reach, width) else {
            return;
        };
        let mut player = self.players.remove(i);
        // The box leaves the world: sand or water resting against it may move now.
        let spread = self.tuning.sim.water_spread.max(1);
        self.sim
            .wake_round(&[obstacle_of(&player, self.crumble.places())], spread);
        // Fix run 1 (E-0001): a rider is always on the planet (world pixels): the seat writes world pixels into
        // their box every tick (`ships_place_riders`). A player who walked into the cabin was still "aboard" (the
        // ship's own frame), so E out read those world pixels as ship-frame numbers and threw them ~3,700 px.
        transfer(&mut player, Place::Planet, self.crumble.places());
        player.extra_accel = (0.0, 0.0); // the deck's pull stays with the deck
        self.ships.riders.insert(
            id,
            Rider {
                ship,
                player,
                thrusting: false,
            },
        );
        self.ships.stats.boarded += 1;
        self.ships.stats.riders = self.ships.riders.len();
        self.ships_place_riders(); // in the seat at once
    }

    /// Rider `id` gets out: standing up by the seat, aboard the ship, when its room opens to the outside (fix run 1,
    /// `ship/exit_aboard.rs`); otherwise beside the ship, if there's room there (never inside rock or a piece, the hull
    /// included); otherwise they stay in.
    fn leave_ship(&mut self, id: PlayerId) {
        let Some(r) = self.ships.riders.get(&id) else {
            return;
        };
        let ship = r.ship;
        let found = (self.ships.ships.get(&ship)).zip(self.crumble.pieces().get(&ship));
        let aboard = found.and_then(|(s, p)| self.exit_aboard(s, p));
        let beside = match aboard {
            Some(_) => None,
            None => found.and_then(|(s, p)| self.exit_spot(s, p)),
        };
        if aboard.is_none() && beside.is_none() {
            self.ships.stats.exits_refused += 1;
            self.ships.stats.refused_at_tick = self.tick;
            if let Some(p) = self.crumble.pieces().get(&ship)
                && !self.tuning.can_leave_at(p.pose.y)
            {
                self.space.stats.exit_refused += 1; // Spike 1 M1 (C6): above the edge of space
            }
            return;
        }
        let Some(mut r) = self.ships.riders.remove(&id) else {
            return;
        };
        match (aboard, beside) {
            (Some(spot), _) => exit_aboard::stand_up_aboard(&mut r.player, ship, spot),
            (None, Some((x, y))) => {
                r.player.place = Place::Planet; // world pixels, as a rider's always are
                r.player.x = x.rem_euclid(self.world.size().width_px() as f64);
                r.player.y = y;
            }
            (None, None) => {} // ruled out above
        }
        r.player.on_ground = false;
        self.players.push(r.player);
        self.ships.stats.left += 1;
        self.ships.stats.riders = self.ships.riders.len();
    }

    /// Where a rider getting out of ship `s` (piece `p`) can stand: the top-left of a free player box beside the ship
    /// on the seat's side, else on the other side, else on its roof (in the ship's own frame, so it works tilted too),
    /// each lifted up to [`EXIT_LIFT_PX`] if the ground there is higher. None if all are blocked.
    fn exit_spot(&self, s: &Ship, p: &Piece) -> Option<(f64, f64)> {
        let (w, h) = (p.bitmap.w as f64, p.bitmap.h as f64);
        let (hw, hh) = (PLAYER_W as f64 / 2.0, PLAYER_H as f64 / 2.0);
        let side = if s.seat.0 <= 0.0 { -1.0 } else { 1.0 };
        let candidates = [
            (side * (w / 2.0 + hw + 1.0), s.seat.1),
            (-side * (w / 2.0 + hw + 1.0), s.seat.1),
            (s.seat.0, -h / 2.0 - hh - 1.0),
        ];
        let mask = self.crumble.mask();
        let height = self.world.size().height_px() as f64;
        for c in candidates {
            let (cx, cy) = to_world(p.pose, c);
            for lift in 0..=EXIT_LIFT_PX {
                let (x, y) = ((cx - hw).round(), (cy - hh).round() - lift as f64);
                // Spike 1 M1 (C6): anywhere below the edge of space (you fall to the ground), not only inside the
                // world (`space.exit_rule`; `Tuning::can_leave_at`).
                let inside = self.tuning.can_leave_at(y) && y + PLAYER_H as f64 <= height;
                if inside && !box_blocked(&self.world, x, y) && !box_in_piece(&mask, x, y) {
                    return Some((x, y));
                }
            }
        }
        self.nearest_exit_near_seat(s, p, &mask)
    }

    /// Fix run 7 (E-0030): when none of `exit_spot`'s three spots is free (a ship landed in a sand pile, tilted), the
    /// nearest free spot for a player box round the seat, level with it or ABOVE it (world up) and to either side,
    /// within `floating.aboard.exit_search_px` px; never below the seat. None: no room, so the rider stays seated
    /// (counted in `exits_refused`, and the flight HUD says so).
    ///
    /// WHY never below: Hearty's E-0030 sent the player 237 px from the seat, down into the ground under the ship;
    /// getting out should never move you far, and never down through what the ship is resting on.
    fn nearest_exit_near_seat(
        &self,
        s: &Ship,
        p: &Piece,
        mask: &sa_sim::PixelMask,
    ) -> Option<(f64, f64)> {
        let reach = self.tuning.floating.aboard.exit_search_px.max(0);
        let (hw, hh) = (PLAYER_W as f64 / 2.0, PLAYER_H as f64 / 2.0);
        let (cx, cy) = to_world(p.pose, s.seat);
        let (x0, y0) = ((cx - hw).round(), (cy - hh).round());
        let height = self.world.size().height_px() as f64;
        let mut spots: Vec<(i64, i64)> = (-reach..=0)
            .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
            .filter(|&(dx, dy)| dx * dx + dy * dy <= reach * reach)
            .collect();
        // Nearest first; then the higher; then the left (a fixed order, so every run picks the same spot).
        spots.sort_by_key(|&(dx, dy)| (dx * dx + dy * dy, dy, dx));
        spots.into_iter().find_map(|(dx, dy)| {
            let (x, y) = (x0 + dx as f64, y0 + dy as f64);
            let inside = self.tuning.can_leave_at(y) && y + PLAYER_H as f64 <= height;
            (inside && !box_blocked(&self.world, x, y) && !box_in_piece(mask, x, y))
                .then_some((x, y))
        })
    }

    /// Step 3 of the tick (see the file header): every ship's push and turn for the coming physics step, spin damping
    /// on every ship, continuous collision on every crate.
    pub(crate) fn ships_drive(&mut self) {
        let t = self.tuning.ship;
        let width = self.world.size().width_px() as f64;
        let mut drives = Vec::new();
        for s in self.ships.ships.values() {
            let Some(p) = self.crumble.pieces().get(&s.id) else {
                continue;
            };
            let rider = self.ships.rider_of(s.id);
            let input = rider.and_then(|r| self.inputs.get(&r)).copied();
            // Spike 1 M1 (A4): thrust × the ship's weight on this planet (or at 1 g), less above the edge of space.
            let weight = self.tuning.thrust_weight_px(p.pose.y);
            let (drive, thrusting) = drive_for(s, p, input, &t, weight, width);
            // Flight track (G-0027 D): the landing helpers (off by default: nothing, at no cost).
            let assist = self.landing_assist(p, rider.is_some());
            drives.push((s.id, rider, drive, thrusting, assist));
        }
        for (id, rider, drive, thrusting, assist) in drives {
            self.crumble.drive(id, drive);
            if assist != landing_assist::Assist::default() {
                self.crumble.assist(id, assist.lift, assist.turn);
            }
            self.crumble.set_spin_damping(id, t.spin_damping);
            if let Some((who, r)) = rider.and_then(|r| Some((r, self.ships.riders.get_mut(&r)?))) {
                r.thrusting = thrusting;
                if thrusting {
                    self.crumble.touch_body(id, who, crate::How::Steered); // HS-0 (`crumble/authors.rs`)
                }
            }
        }
        let crates: Vec<u32> = self.ships.crates.keys().copied().collect();
        for c in crates {
            self.crumble.set_ccd(c, t.crate_ccd);
        }
        // Spike 1 M1 (B3): a ridden ship meets a ceiling at the lost-above line instead of freezing there; run 2: so
        // does the crate in its hold (it's going wherever the ship goes, not off as driftmail).
        let mut ridden: BTreeSet<u32> = self.ships.riders.values().map(|r| r.ship).collect();
        let held: Vec<u32> = (ridden.iter())
            .flat_map(|&s| self.ships.crates_of(s))
            .collect();
        ridden.extend(held);
        self.crumble.set_ridden(ridden);
        // Run 2 (C2): which pieces are ships, for "air drag on ships only"; run 3: with their crates (slowed with them).
        let groups = (self.ships.ships.keys())
            .map(|&s| (s, self.ships.crates_of(s)))
            .collect();
        self.crumble.set_drag_groups(groups);
        self.refresh_walk_aboard(); // plan G-0045: the bodies with a frame to walk aboard in (`crumble/caps.rs`)
    }

    /// Step 5 of the tick (see the file header): every rider's box to their ship's seat, moving with the ship. A
    /// rider whose ship has gone (nothing removes ships today) is put back in the world where they are.
    pub(crate) fn ships_place_riders(&mut self) {
        let width = self.world.size().width_px() as f64;
        let (hw, hh) = (PLAYER_W as f64 / 2.0, PLAYER_H as f64 / 2.0);
        let mut orphans = Vec::new();
        for (&id, r) in self.ships.riders.iter_mut() {
            let (Some(s), Some(p)) = (
                self.ships.ships.get(&r.ship),
                self.crumble.pieces().get(&r.ship),
            ) else {
                orphans.push(id);
                continue;
            };
            let (cx, cy) = to_world(p.pose, s.seat);
            let (vx, vy, _) = p.velocity();
            r.player.x = (cx - hw).rem_euclid(width);
            r.player.y = cy - hh;
            (r.player.vx, r.player.vy, r.player.on_ground) = (vx, vy, false);
        }
        for id in orphans {
            if let Some(mut r) = self.ships.riders.remove(&id) {
                r.player.unstick(&self.world);
                self.players.push(r.player);
            }
        }
        self.ships.stats.riders = self.ships.riders.len();
    }

    /// Step 5 of the tick (see the file header), after the physics step: a crate thrown out of its hold goes back
    /// (`ship/crates.rs`), then every rider moves to their seat.
    pub(crate) fn ships_after_physics(&mut self) {
        self.ships_keep_crates();
        self.ships_place_riders();
    }
}

/// What a ship's rider asks of it this tick: the push and turn (see the file header), and whether the thruster
/// fired. No rider (or no input yet): nothing, so last tick's push stops. `weight` is what the thrust number
/// multiplies (px/s²): the ship's weight on this planet (Spike 1 M1, `Tuning::thrust_weight_px`).
fn drive_for(
    s: &Ship,
    p: &Piece,
    input: Option<PlayerInput>,
    t: &ShipTuning,
    weight: f64,
    width: f64,
) -> (Drive, bool) {
    let Some(input) = input.filter(|_| s.has_thruster) else {
        return (Drive::default(), false); // no rider, or (run 5a) nothing to drive it with
    };
    let pose = p.pose;
    // The ship's own "up" in the world (y down): straight up (0, −1) turned clockwise by the ship's angle.
    let up = (pose.angle.sin(), -pose.angle.cos());
    let thrusting = input.thrust && t.thrust > 0.0;
    let push = if thrusting {
        let a = t.thrust * weight; // a multiple of the ship's weight, as an acceleration
        (up.0 * a, up.1 * a)
    } else {
        (0.0, 0.0)
    };
    let turn = match input.ship_controls {
        ShipControls::Keys => input.tilt.signum() as f64 * t.tilt,
        ShipControls::Mouse => {
            let (_, _, spin) = p.velocity();
            aim_turn(pose, spin, (input.aim_x, input.aim_y), t, width)
        }
    };
    let drive = Drive {
        push,
        at: to_world(pose, s.thruster),
        turn,
    };
    (drive, thrusting)
}

/// Mouse steering: the turn (radians/s², clockwise) that swings the ship's "up" towards the pointer at `aim`.
///
/// WHY a spring with a damper (a "PD controller"): turning at full strength until the ship faces the pointer would
/// overshoot and wobble. Instead the turn grows with how far off the ship is (the spring: `aim_strength` × the angle
/// off) and shrinks with how fast it is already turning (the damper: 2 × √`aim_strength` × the spin, the amount that
/// makes a spring arrive without swinging past, "critically damped"). The ship's own spin damping comes on top, so
/// it's a little over-damped: it arrives a touch slower but never swings past, even after a big swing where the turn
/// was capped (tried: with only the critical amount in total it swung ~9° past a 45° aim). Capped at the tilt keys'
/// strength, so the mouse is never a stronger pilot than the keys.
fn aim_turn(pose: Pose, spin: f64, aim: (f64, f64), t: &ShipTuning, width: f64) -> f64 {
    let dx = shortest_dx(pose.x, aim.0, width);
    let dy = aim.1 - pose.y;
    if dx.hypot(dy) < 1.0 {
        return 0.0; // the pointer is on the ship's middle: no way to face
    }
    // The angle whose "up" (sin a, −cos a) points along (dx, dy): a = atan2(dx, −dy).
    let want = dx.atan2(-dy);
    let off = wrap_angle(want - pose.angle);
    let k = t.aim_strength.max(0.0);
    (k * off - 2.0 * k.sqrt() * spin).clamp(-t.tilt, t.tilt)
}

/// An angle wrapped into −π..π (the short way round).
fn wrap_angle(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

/// A point in a piece's own frame (px from the centre of its picture, y down) → world pixels, with the piece at
/// `pose` (turned clockwise by its angle, as the client draws it). x isn't wrapped. Public since Spike 1 M3 (B4): a
/// client draws a player aboard on its own copy of the ship with it.
pub fn to_world(pose: Pose, (u, v): (f64, f64)) -> (f64, f64) {
    let (s, c) = pose.angle.sin_cos();
    (pose.x + u * c - v * s, pose.y + u * s + v * c)
}

/// A world pixel → the piece's own frame (the reverse of [`to_world`]), measured the short way round the planet.
pub fn to_local(pose: Pose, (x, y): (f64, f64), width: f64) -> (f64, f64) {
    let (dx, dy) = (shortest_dx(pose.x, x, width), y - pose.y);
    let (s, c) = pose.angle.sin_cos();
    (dx * c + dy * s, -dx * s + dy * c)
}

#[cfg(test)]
mod tests;
// fix-crate-jam: hard, tilted landings keep the crate in the hold (`physics/cargo.rs`).
#[cfg(test)]
mod landing_tests;
