//! # Read-only views of a player for the gameplay log (report key, plan G-0026 step 3)
//!
//! **What it's for.** The flight log (`sa_client`'s `flight_log.rs`) writes down, every tick, what the player is
//! doing. Two things it needs live inside the server and weren't readable from outside: the water round the player's
//! box (rows under water, feet wet, swimming) and the push from outside the controller (`extra_accel`). This file
//! only READS: [`Server::player_view`] works the water out with the very function the player's own rule uses
//! (`water::wet_rows`), so the log shows what the rule saw. Nothing here changes the world.

use crate::{PLAYER_H, Server, water};

/// What the log needs to know about one player that `PlayerState` doesn't carry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerView {
    /// How many of the box's 22 rows are in water, and whether the bottom row (the feet) is (0 / false with
    /// swimming off, or while aboard a ship: its water is its rooms').
    pub wet_rows: u8,
    pub feet_wet: bool,
    /// More than half the box's rows are in water: the swimming rule's own threshold, measured on rows.
    pub swimming: bool,
    /// The push from outside the controller this tick, px/s² (a speeding-up ship's pull on a player aboard).
    pub extra_accel: (f64, f64),
}

impl Server {
    /// Player `id`'s water and outside push (see [`PlayerView`]); None if there's no such player walking (a rider
    /// isn't in the list: their box is out of the world).
    pub fn player_view(&self, id: u32) -> Option<PlayerView> {
        let p = self.players.iter().find(|p| p.id == id)?;
        let mut view = PlayerView {
            extra_accel: p.extra_accel,
            ..Default::default()
        };
        let on_planet = matches!(p.place, crate::place::Place::Planet);
        if self.tuning.swimming && on_planet {
            let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
            let around = self.tuning.sim.water_displace;
            let rows = water::wet_rows(&self.world, &self.materials, x0, y0, around);
            let wet = rows.iter().filter(|&&w| w).count();
            view.wet_rows = wet as u8;
            view.feet_wet = rows[PLAYER_H as usize - 1];
            view.swimming = wet * 2 > PLAYER_H as usize;
        }
        Some(view)
    }
}
