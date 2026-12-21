//! # Read-only views of a player for the gameplay log (report key, plan G-0026 step 3)
//!
//! **What it's for.** The flight log (`sa_client`'s `flight_log.rs`) writes down, every tick, what the player is
//! doing. Two things it needs live inside the server and weren't readable from outside: the water round the player's
//! box (rows under water, feet wet, swimming) and the push from outside the controller (`extra_accel`). This file
//! only READS: [`Server::player_view`] works the water out with the very function the player's own rule uses
//! (`water::wet_rows_near`, with the same fall counters and pieces), so the log shows what the rule saw. Nothing here
//! changes the world.
//!
//! Fix run 2 (G-0032) adds the player's water contact the bug-reporting rule asks for: the falling water touching
//! them at the start of the tick (E-0007: what carries them down) and how many water pixels their body pushed aside
//! (I-0135: water flowing past them).

use crate::water_fall::{FallRule, FallingNear, Nearby};
use crate::{PLAYER_H, Server, water};

/// What the log needs to know about one player that `PlayerState` doesn't carry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerView {
    /// How many of the box's 22 rows are in water, and whether the bottom row (the feet) is (0 / false with
    /// swimming off). Fix run 3 (E-0008): aboard a ship too, the world's water at the box's spot in the world.
    pub wet_rows: u8,
    pub feet_wet: bool,
    /// More than half the box's rows are in water: the swimming rule's own threshold, measured on rows.
    pub swimming: bool,
    /// The push from outside the controller this tick, px/s² (a speeding-up ship's pull on a player aboard).
    pub extra_accel: (f64, f64),
    /// Fix run 2 (E-0007): the falling water touching the box at the start of the last tick: rows beside it with
    /// falling water (left and right, 0–44) plus columns with drops falling onto the head (0–10). 0 = none.
    pub falling_water: u8,
    /// Fix run 2 (E-0007): how much that falling water carried the player down, 0–100 (% of full cover).
    pub falling_share_pct: u8,
    /// Fix run 2 (I-0135): water pixels the body pushed aside or splashed out in the last tick.
    pub water_pushed: u16,
    /// Fix run 3 (E-0013): how heavy (kg) the player is on the deck of the ship they stand on (0 when not standing
    /// aboard one). Above the edge of space it's only `floating.aboard.player_weight_space` of their weight.
    pub weight_on_ship_kg: f32,
}

impl Server {
    /// Player `id`'s water and outside push (see [`PlayerView`]); None if there's no such player walking (a rider
    /// isn't in the list: their box is out of the world).
    pub fn player_view(&self, id: u32) -> Option<PlayerView> {
        let p = self.players.iter().find(|p| p.id == id)?;
        let mut view = PlayerView {
            extra_accel: p.extra_accel,
            falling_water: (p.falling_contact.side_rows + p.falling_contact.head_cols) as u8,
            falling_share_pct: (p.falling_contact.share() * 100.0).round() as u8,
            water_pushed: p.water_pushed.min(u16::MAX as u32) as u16,
            ..Default::default()
        };
        let on_planet = matches!(p.place, crate::place::Place::Planet);
        if let (crate::place::Place::Ship(id), true) = (p.place, p.on_ground)
            && let Some(frame) = self.crumble.places().frame(id)
        {
            let kg = crate::floating::aboard_weight_kg(&self.tuning, frame.pose.y);
            view.weight_on_ship_kg = kg as f32;
        }
        if self.tuning.swimming {
            // Fix run 3 (E-0008): aboard too, at the box's spot in the world (what the aboard water rule reads).
            let (x0, y0) = if on_planet {
                (p.x.floor() as i64, p.y.floor() as i64)
            } else {
                p.world_box(self.crumble.places())
            };
            let around = self.tuning.sim.water_displace;
            let width = self.world.size().width_px();
            let rule = FallRule::of(&self.tuning); // fix run 3 (I-0144): the same distances the rule uses
            let falling = FallingNear::round_box(self.sim.falling(), width, (x0, y0), &rule);
            let pieces = (!self.crumble.pieces().is_empty()).then(|| self.crumble.mask());
            let near = Nearby {
                falling: falling.as_ref(),
                pieces: pieces.as_deref(),
                rule,
            };
            let rows = water::wet_rows_near(&self.world, &self.materials, x0, y0, around, &near);
            let wet = rows.iter().filter(|&&w| w).count();
            view.wet_rows = wet as u8;
            view.feet_wet = rows[PLAYER_H as usize - 1];
            view.swimming = wet * 2 > PLAYER_H as usize;
        }
        Some(view)
    }
}
