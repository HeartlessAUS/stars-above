//! **Places** (Spike 1 M3 A3; outside review F-04, GP-05 steps 2–3): where a walking player is. On the **planet**
//! (world pixels, as always) or **aboard a ship** (the ship's own pixels: measured from the middle of its picture,
//! along its own axes, so walking on a ship that slides, tilts or rolls is walking on still ground).
//!
//! ```text
//!   Crumble::step (Rapier moved the pieces)
//!        │
//!        ▼
//!   Places::update ── one Frame per ship: pose, speed, spin, and how fast those changed (accelerations)
//!        │
//!        ├──► Player::world_pos / world_box / world_state ── everything outside the controller sees a player in
//!        │                                                  WORLD pixels, wherever they are (edit, water, pieces,
//!        │                                                  particles, PlayerState for the clients)
//!        └──► transfer(player, to, places) ── the one way a player changes place: same spot, same speed in the world
//! ```
//!
//! Slice A only builds this: every player stays on the planet (`Place::Planet`), so nothing behaves differently.
//! Slice B puts players aboard (and uses the accelerations, which a player standing on a speeding-up ship feels).
//!
//! WHY a player keeps its numbers in its place's frame (not always world pixels): the controller then never has to
//! know the ship moved, and the box stays lined up with the deck it stands on (spike 004: 0.000 px/s of slip with
//! the ship's frame, 300 px/s without).
//!
//! WHY the positions here are the box's FEET (the middle of its bottom edge, not its top-left corner like
//! `Player::x`): turning a box round its corner would swing it about; turning it round its feet keeps it in place
//! AND keeps the feet on the deck. The world sees a player aboard as an upright box standing on the world spot of
//! their feet (slice B; slice A used the box's middle, which on a deck rolled 20° put the world feet 3.8 px along the
//! deck from the real ones).

use crate::Piece;
use crate::piece::Pose;
use crate::player::{PLAYER_H, PLAYER_W, Player};
use crate::ship::{to_local, to_world};
use std::collections::BTreeMap;

/// Where a walking player is: on the planet, or aboard the ship that is piece `id`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// On the planet: `Player::x`/`y` are world pixels (x wrapped into the planet strip).
    #[default]
    Planet,
    /// Aboard the ship that is piece `id`: `Player::x`/`y` are in the ship's own pixels (see the file header).
    Ship(u32),
}

/// A ship's path bending round the planet by less than this (px/s², a thousandth of Earth's pull) counts as straight: a
/// ship under about 36 px/s, so a boat bobbing in a harbour. See [`Frame::felt_push`].
const BEND_MIN_PX_S2: f64 = 1.0;

/// How one ship is moving this tick, everything a player aboard needs to be turned into world terms and back.
/// Speeds in px/s, spins in radians/s (clockwise on screen, like the pose's angle), y DOWN as everywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// Where the ship's picture's middle is and how far it has turned.
    pub pose: Pose,
    /// How fast its middle moves.
    pub velocity: (f64, f64),
    /// How fast it turns.
    pub spin: f64,
    /// How fast `velocity` changed over the last tick (px/s²), whatever changed it.
    pub acceleration: (f64, f64),
    /// THE push that everything aboard feels (px/s²): `acceleration` less the part that only bends the ship's path round
    /// the planet (`Physics::path_bend_dv`), because what's aboard is bent along with it. What they feel in all is the
    /// planet's pull less this: in a steady orbit nothing, so everything floats; standing on the ground, the whole pull.
    /// Room water, cargo and players aboard all read this one number, never `acceleration`.
    ///
    /// WHY apart: a ship going fast round a planet is lifted by its speed and loses ground speed as it climbs. Counted as
    /// pushes, those made the water in a ship at 270 px/s on a moon lie 7° off flat, and water in orbit lie on the floor.
    pub felt_push: (f64, f64),
    /// How fast `spin` changed over the last tick (radians/s²).
    pub spin_acceleration: f64,
}

impl Frame {
    /// This tick's frame for a ship at `pose` moving at `velocity` and `spin`; its accelerations are the change since
    /// `old` (last tick's frame) over `dt` s. No old frame (a ship new this tick) or no time: no acceleration. `bend`:
    /// how much of that change only bent its path round the planet (px/s; [`Frame::felt_push`]).
    pub fn measured(
        pose: Pose,
        velocity: (f64, f64),
        spin: f64,
        old: Option<&Frame>,
        bend: (f64, f64),
        dt: f64,
    ) -> Frame {
        let mut f = Frame {
            pose,
            velocity,
            spin,
            ..Frame::default()
        };
        if let Some(old) = old.filter(|_| dt > 0.0) {
            f.acceleration = (
                (velocity.0 - old.velocity.0) / dt,
                (velocity.1 - old.velocity.1) / dt,
            );
            // WHY the whole change below `BEND_MIN_PX_S2`: nothing slow should come out a digit different.
            let bent = (bend.0 / dt, bend.1 / dt);
            f.felt_push = f.acceleration;
            if bent.0.hypot(bent.1) >= BEND_MIN_PX_S2 {
                f.felt_push = (f.acceleration.0 - bent.0, f.acceleration.1 - bent.1);
            }
            f.spin_acceleration = (spin - old.spin) / dt;
        }
        f
    }

    /// A point in the ship's own pixels → world pixels (x not wrapped).
    pub fn to_world(self, local: (f64, f64)) -> (f64, f64) {
        to_world(self.pose, local)
    }

    /// A world pixel → the ship's own pixels, measured the short way round a planet `width` px wide.
    pub fn to_local(self, world: (f64, f64), width: f64) -> (f64, f64) {
        to_local(self.pose, world, width)
    }

    /// The world speed of something at `at` (ship's pixels) moving at `v` across the deck (ship's pixels per s):
    /// the ship's own speed, plus how its spin swings that spot round, plus `v` turned into world axes.
    ///
    /// WHY "spin × r" is (−spin·r.y, spin·r.x): with y down, a point at world offset r from the middle, turned by a
    /// small angle da clockwise, moves by da·(−r.y, r.x) (the derivative of `ship::to_world`'s turn).
    pub fn velocity_to_world(&self, at: (f64, f64), v: (f64, f64)) -> (f64, f64) {
        let r = self.turn(at);
        let swing = (-self.spin * r.1, self.spin * r.0);
        let across = self.turn(v);
        (
            self.velocity.0 + swing.0 + across.0,
            self.velocity.1 + swing.1 + across.1,
        )
    }

    /// The reverse of [`Frame::velocity_to_world`]: a world speed `v` of something at `at` (ship's pixels) → its
    /// speed across the deck (ship's pixels per s).
    pub fn velocity_to_local(&self, at: (f64, f64), v: (f64, f64)) -> (f64, f64) {
        let r = self.turn(at);
        let swing = (-self.spin * r.1, self.spin * r.0);
        self.turn_back((
            v.0 - self.velocity.0 - swing.0,
            v.1 - self.velocity.1 - swing.1,
        ))
    }

    /// Ship axes → world axes (a direction, not a point: no move).
    fn turn(&self, (u, v): (f64, f64)) -> (f64, f64) {
        let (s, c) = self.pose.angle.sin_cos();
        (u * c - v * s, u * s + v * c)
    }

    /// World axes → ship axes (a direction).
    fn turn_back(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (s, c) = self.pose.angle.sin_cos();
        (x * c + y * s, -x * s + y * c)
    }
}

/// Every ship's [`Frame`] this tick, and the planet's width (for the wrap). Built by [`Places::update`] after each
/// physics step; read by everything that needs a player in world pixels.
#[derive(Clone, Debug)]
pub struct Places {
    frames: BTreeMap<u32, Frame>,
    width: f64,
}

impl Places {
    /// No ships yet, on a planet `width` px round.
    pub fn new(width: f64) -> Places {
        Places {
            frames: BTreeMap::new(),
            width,
        }
    }

    /// The planet's width in px (the wrap).
    pub fn width(&self) -> f64 {
        self.width
    }

    /// Ship `id`'s frame this tick, if it's still a ship.
    pub fn frame(&self, id: u32) -> Option<&Frame> {
        self.frames.get(&id)
    }

    /// Every ship's frame this tick, by piece id (Spike 1 M3 B3: who can be boarded).
    pub(crate) fn frames(&self) -> impl Iterator<Item = (u32, &Frame)> {
        self.frames.iter().map(|(id, f)| (*id, f))
    }

    /// New frames after a physics step `dt` s long, for every piece `is_place` says can be stood aboard (ships).
    /// Accelerations are the change since last tick's frame (zero for a ship new this tick); `bend` is each one's change
    /// of speed that only bent its path ([`Frame::felt_push`]). Ships that are gone lose their frame.
    pub fn update(
        &mut self,
        pieces: &BTreeMap<u32, Piece>,
        is_place: impl Fn(&Piece) -> bool,
        bend: impl Fn(u32) -> (f64, f64),
        dt: f64,
    ) {
        let mut next = BTreeMap::new();
        for (&id, p) in pieces.iter().filter(|(_, p)| is_place(p)) {
            let (vx, vy, spin) = p.velocity();
            let old = self.frames.get(&id);
            next.insert(
                id,
                Frame::measured(p.pose, (vx, vy), spin, old, bend(id), dt),
            );
        }
        self.frames = next;
    }

    /// Set one ship's frame directly (tests; slice B: a ship that has just gone, to move its players off it).
    pub(crate) fn set_frame(&mut self, id: u32, frame: Frame) {
        self.frames.insert(id, frame);
    }

    /// A point and a speed in `place`'s terms → world pixels and px/s (x wrapped). A ship that has no frame (gone)
    /// leaves them as they are: the safest guess, and slice B moves players off a ship before it goes.
    pub fn motion_to_world(
        &self,
        place: Place,
        at: (f64, f64),
        v: (f64, f64),
    ) -> ((f64, f64), (f64, f64)) {
        match place {
            Place::Planet => (at, v),
            Place::Ship(id) => match self.frames.get(&id) {
                Some(f) => {
                    let (x, y) = f.to_world(at);
                    ((x.rem_euclid(self.width), y), f.velocity_to_world(at, v))
                }
                None => (at, v),
            },
        }
    }

    /// The reverse of [`Places::motion_to_world`]: world pixels and px/s → `place`'s terms.
    pub fn motion_from_world(
        &self,
        place: Place,
        at: (f64, f64),
        v: (f64, f64),
    ) -> ((f64, f64), (f64, f64)) {
        match place {
            Place::Planet => ((at.0.rem_euclid(self.width), at.1), v),
            Place::Ship(id) => match self.frames.get(&id) {
                Some(f) => {
                    let local = f.to_local(at, self.width);
                    (local, f.velocity_to_local(local, v))
                }
                None => (at, v),
            },
        }
    }
}

/// The feet of a player's box (the middle of its bottom edge), from its top-left corner: the point a player aboard
/// is carried between frames by (see the file header).
fn feet((x, y): (f64, f64)) -> (f64, f64) {
    (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64)
}

/// The top-left corner of a player's box, from its feet.
fn corner((x, y): (f64, f64)) -> (f64, f64) {
    (x - PLAYER_W as f64 / 2.0, y - PLAYER_H as f64)
}

/// Move player `p` to place `to`, keeping its spot and its speed in the world: the ONE way a player changes place
/// (slice B: stepping onto a deck, stepping off it, a ship breaking up under you). Nothing happens if it's already
/// there. Its feet are what's carried over (see the file header).
pub fn transfer(p: &mut Player, to: Place, places: &Places) {
    if p.place == to {
        return;
    }
    let (at, v) = places.motion_to_world(p.place, feet((p.x, p.y)), (p.vx, p.vy));
    let (at, v) = places.motion_from_world(to, at, v);
    (p.x, p.y) = corner(at);
    (p.vx, p.vy) = v;
    p.place = to;
}

impl Player {
    /// Where the box's top-left corner is in WORLD pixels (x wrapped), wherever the player is. On the planet that's
    /// exactly `(x, y)` (not worked out, so not even the last bit changes). Aboard: an upright box standing on the
    /// world spot of the feet.
    pub fn world_pos(&self, places: &Places) -> (f64, f64) {
        match self.place {
            Place::Planet => (self.x, self.y),
            Place::Ship(_) => {
                let (at, _) =
                    places.motion_to_world(self.place, feet((self.x, self.y)), (0.0, 0.0));
                corner(at)
            }
        }
    }

    /// The box's top-left world pixel (what collisions, water, pieces and particles use). On the planet: `pixel()`.
    pub fn world_box(&self, places: &Places) -> (i64, i64) {
        let (x, y) = self.world_pos(places);
        (x.floor() as i64, y.floor() as i64)
    }

    /// The box's middle in world pixels (reach, boarding).
    pub fn world_centre(&self, places: &Places) -> (f64, f64) {
        let (x, y) = self.world_pos(places);
        (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64 / 2.0)
    }

    /// What clients are told about this player: [`Player::state`] in world pixels and world speed (of the feet). On
    /// the planet it's `state()` exactly.
    pub fn world_state(&self, places: &Places) -> sa_net::PlayerState {
        let s = self.state();
        if self.place == Place::Planet {
            return s;
        }
        let (at, v) =
            places.motion_to_world(self.place, feet((self.x, self.y)), (self.vx, self.vy));
        let (x, y) = corner(at);
        // Slice B (B4): the ship and the feet in its frame, so other windows draw us on THEIR copy of its deck.
        let aboard = match self.place {
            Place::Ship(id) => {
                let (u, v) = feet((self.x, self.y));
                Some((id, u as f32, v as f32))
            }
            Place::Planet => None,
        };
        sa_net::PlayerState {
            x,
            y,
            vx: v.0,
            vy: v.1,
            aboard,
            ..s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f64 = 4096.0;

    /// A ship moving and spinning, turned by `deg` degrees, with its middle at x (near the seam in some tests).
    fn ship_at(x: f64, deg: f64) -> Frame {
        Frame {
            pose: Pose {
                x,
                y: 400.0,
                angle: deg.to_radians(),
            },
            velocity: (120.0, -35.0),
            spin: 0.7,
            ..Frame::default()
        }
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> f64 {
        let dx = (a.0 - b.0).rem_euclid(WIDTH);
        dx.min(WIDTH - dx).max((a.1 - b.1).abs())
    }

    /// Slice B: a player aboard is seen in the world with their FEET where they stand on the deck, however far the
    /// ship has rolled: the upright world box's bottom-middle is the ship-frame feet, turned into the world. (With
    /// the box's middle as the anchor, a ±20° roll moved the world feet 2 × 11 sin 20° = 7.5 px along the deck while
    /// the player stood still: walk-on-moving-ship read that as slip.)
    #[test]
    fn aboard_the_world_sees_the_feet_on_the_deck() {
        for deg in [0.0, 20.0, -20.0, 179.0] {
            let mut places = Places::new(WIDTH);
            let f = ship_at(1000.0, deg);
            places.set_frame(7, f);
            let mut p = Player::new(0, -5.0, -42.0); // feet at (0, −20): on the tiny ship's roof
            p.place = Place::Ship(7);
            let deck = f.to_world((0.0, -20.0));
            let (x, y) = p.world_pos(&places);
            let seen = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64);
            assert!(
                close(seen, deck) < 1e-9,
                "{deg}°: feet {seen:?} vs deck {deck:?}"
            );
            let s = p.world_state(&places);
            let seen = (s.x + PLAYER_W as f64 / 2.0, s.y + PLAYER_H as f64);
            assert!(close(seen, deck) < 1e-9, "{deg}°: state feet {seen:?}");
            assert_eq!(s.aboard, Some((7, 0.0, -20.0)));
        }
    }

    /// Planet → ship → planet gives back the same spot and speed, at 0°, ±20° and 179°, and across the seam (the ship
    /// just left of x = 0, the player just right of it, and the other way round).
    #[test]
    fn transfer_round_trips() {
        for deg in [0.0, 20.0, -20.0, 179.0] {
            for (ship_x, player_x) in [(1000.0, 1030.0), (WIDTH - 10.0, 15.0), (12.0, WIDTH - 40.0)]
            {
                let mut places = Places::new(WIDTH);
                places.set_frame(7, ship_at(ship_x, deg));
                let mut p = Player::new(0, player_x, 380.0);
                (p.vx, p.vy) = (210.0, -95.0);
                let before = ((p.x, p.y), (p.vx, p.vy));
                transfer(&mut p, Place::Ship(7), &places);
                assert_eq!(p.place, Place::Ship(7));
                // Aboard, the box is near the ship's middle (it was 30-ish px away), not a planet away.
                assert!(
                    p.x.abs() < 100.0 && p.y.abs() < 100.0,
                    "{deg}° local {:?}",
                    (p.x, p.y)
                );
                // ... and the world still sees it where it was.
                assert!(
                    close(p.world_pos(&places), before.0) < 1e-6,
                    "{deg}° world_pos"
                );
                transfer(&mut p, Place::Planet, &places);
                assert_eq!(p.place, Place::Planet);
                assert!(
                    close((p.x, p.y), before.0) < 1e-6,
                    "{deg}° {ship_x}: {:?}",
                    (p.x, p.y)
                );
                let dv = (p.vx - before.1.0).abs().max((p.vy - before.1.1).abs());
                assert!(dv < 1e-6, "{deg}° {ship_x}: speed off by {dv}");
            }
        }
    }

    /// A player standing still on the deck moves exactly as that spot of the deck does: its world speed matches the
    /// deck spot's move over a very short time, worked out from the poses alone (the spin's swing included).
    /// (The round trip alone can't catch a mistake made the same way in both directions; this can.)
    #[test]
    fn standing_on_a_spinning_ship_moves_with_its_deck() {
        for deg in [0.0, 20.0, -20.0, 179.0] {
            let f = ship_at(1000.0, deg);
            let spot = (-30.0, -18.0);
            let v = f.velocity_to_world(spot, (0.0, 0.0));
            let dt = 1e-6;
            let later = Frame {
                pose: Pose {
                    x: f.pose.x + f.velocity.0 * dt,
                    y: f.pose.y + f.velocity.1 * dt,
                    angle: f.pose.angle + f.spin * dt,
                },
                ..f
            };
            let (a, b) = (f.to_world(spot), later.to_world(spot));
            let moved = ((b.0 - a.0) / dt, (b.1 - a.1) / dt);
            assert!(close(v, moved) < 1e-3, "{deg}°: {v:?} vs {moved:?}");
            // And going back gives zero speed across the deck.
            let back = f.velocity_to_local(spot, v);
            assert!(back.0.abs().max(back.1.abs()) < 1e-9, "{deg}°: {back:?}");
        }
    }

    /// On the planet, the world view of a player is its own numbers exactly (no arithmetic), so slice A changes
    /// nothing a script can see.
    #[test]
    fn on_the_planet_the_world_view_is_the_player_itself() {
        let places = Places::new(WIDTH);
        let mut p = Player::new(3, 123.456, 78.9);
        (p.vx, p.vy) = (-0.0, 12.5);
        assert_eq!(p.world_pos(&places), (123.456, 78.9));
        assert_eq!(p.world_box(&places), p.pixel());
        let (s, w) = (p.state(), p.world_state(&places));
        assert_eq!((s.x, s.y, s.vx, s.vy), (w.x, w.y, w.vx, w.vy));
        assert!(w.vx.is_sign_negative(), "even −0.0 stays −0.0");
    }

    /// A ship's frame gets its acceleration from the change in speed and spin since last tick's frame; a ship new this
    /// tick has none.
    #[test]
    fn a_frame_measures_how_fast_its_ship_speeds_up() {
        let old = ship_at(500.0, 0.0);
        let dt = 1.0 / 60.0;
        let v = (old.velocity.0 + 6.0, old.velocity.1);
        let none = (0.0, 0.0);
        let f = Frame::measured(old.pose, v, old.spin + 0.3, Some(&old), none, dt);
        assert!((f.acceleration.0 - 360.0).abs() < 1e-9 && f.acceleration.1.abs() < 1e-9);
        assert!((f.spin_acceleration - 18.0).abs() < 1e-9);
        assert_eq!(f.felt_push, f.acceleration, "nothing bent its path");
        let new = Frame::measured(old.pose, v, 1.0, None, (4.0, -2.0), dt);
        assert_eq!((new.acceleration, new.spin_acceleration), (none, 0.0));
        assert_eq!(new.felt_push, none, "a ship new this tick feels no push");
        // Of a change of 6 px/s, 4 only bent its path: aboard, 2 are felt.
        let f = Frame::measured(old.pose, v, old.spin, Some(&old), (4.0, 0.0), dt);
        assert!((f.felt_push.0 - 120.0).abs() < 1e-9 && f.felt_push.1.abs() < 1e-9);
    }
}
