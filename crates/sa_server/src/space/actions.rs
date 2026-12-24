//! # The F5 Space tab's actions: put a ship in orbit (Spike 1 M1, plan G-0022 part B2)
//!
//! **What it's for.** Testing an orbit by flying there takes skill and a minute; these put the flown ship (the one
//! someone rides, else the scenario's first ship) straight onto a path, so a script or Hearty can watch it hold.
//! - `SetOrbit(low, high)`: on the orbit whose lowest point is `low` px above the average ground and highest `high`,
//!   at its lowest point now, moving right (`Ring::orbit_through` gives the speed), upright;
//! - `PlaceShip(height, vx, vy)`: at that height, moving at (vx, vy) px/s (y down +), upright;
//! - `OrbitWreck(low, high)` (Spike 1 bridge L3): like `SetOrbit`, but for the newest loose rock (`sky/wreck.rs`);
//! - `ShipAccel(gx, gy, ticks)` (ship tests S4): a steady push on the ship for that long, for scripts.
//!
//! The ship keeps its x. Its loose crate keeps its place in the hold and moves with it at the same speed (the rider
//! sits in the seat anyway: `ship.rs` puts them there every tick). The lap count starts again (`flight.rs`).
//!
//! ```text
//!   F5 Space tab / script Debug(Space(SetOrbit(2000, 3756)))
//!     ──► Server::handle: an action (SpaceCmd::is_action), not a setting
//!     ──► space_action (here) ──► crumble.place(ship and crate) ──► the physics bodies move; poses catch up next tick
//! ```

use crate::Server;
use crate::piece::Pose;
use crate::ship::{to_local, to_world};
use sa_net::SpaceCmd;

impl Server {
    /// Do one F5 Space tab action (`SetOrbit`, `PlaceShip`; see the file header). Settings never come here: they go to
    /// `Tuning::apply_space`. No ship, or an orbit that can't be (lowest below the ground, or above the highest):
    /// nothing happens.
    pub(crate) fn space_action(&mut self, c: SpaceCmd) {
        let ring = self.tuning.ring();
        let (h, vel) = match c {
            SpaceCmd::SetOrbit(low, high) => match ring.orbit_through(low, high) {
                Some(l) => (low, (ring.vx_of(low, l), 0.0)),
                None => return,
            },
            SpaceCmd::PlaceShip(h, vx, vy) => (h, (vx, vy)),
            SpaceCmd::OrbitWreck(low, high) => return self.orbit_newest_rock(low, high), // bridge L3 (`sky/wreck.rs`)
            SpaceCmd::ShipAccel(gx, gy, ticks) => {
                // Ship tests S4: a steady push, carried out before physics (`floating/room_down.rs` `add_test_push`).
                if let Some(ship) = self.flown_ship() {
                    self.floating.push_ship(ship, (gx, gy), ticks);
                }
                return;
            }
            _ => return,
        };
        if let Some(id) = self.flown_ship() {
            self.move_ship(id, ring.y_at(h), vel);
            self.laps.restart();
        }
    }

    /// Put ship `id` at world height `y` (its middle), upright, at its x, moving at `vel` (px/s, y down +), its crates
    /// with it, keeping their places in the hold.
    fn move_ship(&mut self, id: u32, y: f64, vel: (f64, f64)) {
        let width = self.world.size().width_px() as f64;
        let pieces = self.crumble.pieces();
        let Some(ship) = pieces.get(&id).map(|p| p.pose) else {
            return;
        };
        let to = Pose {
            x: ship.x,
            y,
            angle: 0.0,
        };
        let mut moves = vec![(id, to)];
        for c in self.ships.crates_of(id) {
            if let Some(p) = pieces.get(&c) {
                let (x, y) = to_world(to, to_local(ship, (p.pose.x, p.pose.y), width));
                let angle = p.pose.angle - ship.angle; // its tilt in the hold stays the same
                moves.push((
                    c,
                    Pose {
                        x: x.rem_euclid(width),
                        y,
                        angle,
                    },
                ));
            }
        }
        for (piece, pose) in moves {
            self.crumble.place(piece, pose, (vel.0, vel.1, 0.0));
        }
    }
}
