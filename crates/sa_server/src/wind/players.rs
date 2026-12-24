//! # The wind on players (Spike 1 M4, slices 2 and 2b)
//!
//! **What it's for.** An ordinary storm leaves players alone; a heavy storm is a threat (Hearty). In one, a jump lands
//! further downwind, walking into the wind is slower and walking with it a little faster; standing still you stay put.
//!
//! ```text
//!   the weather's STEADY wind there      up to player_from (170) ─► nothing at all (a storm is 160)
//!     (no gusts; `hold_on_players`)      … player_full (200) ─────► takes hold bit by bit; all of it from there on
//!   × the wind at the player             (gusts, height, shelter; also behind the walls and roofs of the ship they're on)
//!   + local winds (fans, script boxes)   always, whatever the weather
//!          │
//!          ├─ on foot ──► the speed you walk at: × (1 − walk_against) into a heavy storm, × (1 + walk_with) with it
//!          └─ in the air ──► one of three ways (`wind.player_model`):
//!   steer (default)  the speed your keys ease you toward is moved by share × wind: with no keys you drift, holding a
//!                    key you are faster downwind and slower upwind, and you are always the one steering
//!   drift            you are carried by share × wind, and your own speed stays as it was (Celeste's way)
//!   ⚠ force          a real push, as on a block of your size and weight; and the wind takes away your braking in the
//!                    air, so what it has given you stays
//! ```
//!
//! **On foot** is standing, or walking down a slope: there the feet leave the ground for a few ticks at every step, and
//! that must not count as a jump. So: on the ground, or not rising with something to stand on within a block under you.
//!
//! **When** (`wind.players`): never, walking and in the air (default), or ⚠ always (carried on foot as in the air). None
//! in water or in a seat.
//!
//! **The same on the ground, on a loose piece and on a deck.** Aboard a body a player lives in the body's own frame, so
//! the wind is turned into it: how much of it blows along the deck. A side wind never lifts anyone off a leaning deck.
//! The body's own walls and roofs shelter by the world's rule (`sa_sim` `wind/shelter.rs`), because the shelter map
//! knows only the world's pixels. How the ship itself moves doesn't count: only wind that blows.
//!
//! **Up and down** (only local winds blow that way: a fan, a vent): share × wind is the speed you are carried at, against
//! gravity too, but only if that is faster than you already move that way. With `force` it is the real push, which lifts
//! nobody at the speeds fans will have.
//!
//! This file works the wind out, once a tick for each player it can reach; `player.rs` steps 1 to 4 use it. Nothing is
//! kept between ticks, so nothing is saved.

use super::bodies::InWind;
use super::tuning::{WindPlayerModel, WindPlayers};
use crate::physics::PLAYER_MASS_KG;
use crate::piece::Bitmap;
use crate::place::Place;
use crate::player::{Player, approach};
use crate::{PLAYER_H, PLAYER_W, Server};
use sa_net::PlayerInput;
use sa_sim::wind::ShelterReach;

/// ⚠ force: braking in the air fades out as the wind picks up, all gone from this wind on (px/s).
const NO_BRAKE_PX_S: f64 = 50.0;

/// The wind `walk_against` and `walk_with` are given for (px/s): a heavy storm's (200) at the ground (60% of it).
const WALK_WIND_PX_S: f64 = 120.0;
/// However hard it blows, this share of your walking speed is left: you can always get out of it.
const WALK_LEAST: f64 = 0.1;

/// A ship's walls shelter as the world's do: 8 px downwind for each px they stand above you. They are looked for every
/// this many px (a wall is a block, 8 px, thick).
const DECK_REACH_PER_PX: f64 = 8.0;
const DECK_LOOK_PX: usize = 4;

/// What the wind does to one player this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerWind {
    pub(crate) model: WindPlayerModel,
    /// It carries them on the ground too.
    pub(crate) always: bool,
    /// Share × wind × how thick the air is (px/s, y down; aboard: along the deck, and into it).
    pub(crate) carry: (f64, f64),
    /// ⚠ force: the push (px/s²), and how much braking in the air is left (0 to 1).
    pub(crate) push: (f64, f64),
    pub(crate) brake: f64,
    /// On foot: what a walk to the left and to the right is multiplied by.
    pub(crate) walk: (f64, f64),
}

impl PlayerWind {
    /// Step 1, in the air: the speed the keys ease toward and how fast, `keys` = a direction is held.
    pub(crate) fn steer(&self, target: f64, accel: f64, keys: bool) -> (f64, f64) {
        match self.model {
            WindPlayerModel::Steer => (target + self.carry.0, accel),
            WindPlayerModel::Drift => (target, accel),
            WindPlayerModel::Force if keys => (target, accel),
            WindPlayerModel::Force => (target, accel * self.brake),
        }
    }

    /// Step 1, on foot: the speed the keys ease toward. Standing still (0) stays standing still.
    pub(crate) fn walk(&self, target: f64) -> f64 {
        target
            * if target < 0.0 {
                self.walk.0
            } else {
                self.walk.1
            }
    }

    /// Step 2: how fast you may still be rising after letting go of jump (`cut`, px/s): never less than an updraught
    /// carries you, or it could only lift players who hold the key.
    pub(crate) fn jump_cut(&self, cut: f64) -> f64 {
        match self.model {
            WindPlayerModel::Force => cut,
            _ => cut.max(-self.carry.1),
        }
    }

    /// Step 3: the up-and-down speed after gravity (`pull`, px/s²) has had its turn; `ease` = how fast the air changes a
    /// player's speed.
    pub(crate) fn lift(&self, vy: f64, pull: f64, ease: f64, dt: f64) -> f64 {
        let to = self.carry.1;
        match self.model {
            WindPlayerModel::Force => vy + self.push.1 * dt,
            _ if to == 0.0 || (to - vy) * to <= 0.0 => vy, // already going that way as fast
            _ => approach(vy, to, (pull + ease) * dt),
        }
    }

    /// Step 4: how far the wind carries them sideways besides their own speed (px/s).
    pub(crate) fn drift(&self) -> f64 {
        match self.model {
            WindPlayerModel::Drift => self.carry.0,
            _ => 0.0,
        }
    }
}

/// What walking to the left and to the right is multiplied by in a wind of `along` px/s (+ = right).
fn walk_factors(along: f64, against: f64, with: f64) -> (f64, f64) {
    let hard = along.abs() / WALK_WIND_PX_S;
    let (slower, faster) = ((1.0 - against * hard).max(WALK_LEAST), 1.0 + with * hard);
    if along > 0.0 {
        (slower, faster)
    } else {
        (faster, slower)
    }
}

/// How much of the weather's wind gets past the walls and roofs of the body a player is aboard: 0 = none (under its roof,
/// right behind its deckhouse) to 1. `at`: the middle of the player's box in the body's pixels from its picture's
/// middle; `along`: which way the wind blows along the deck (its sign).
fn past_own_walls(b: &Bitmap, at: (f64, f64), along: f64, reach: ShelterReach) -> f64 {
    let (x, y) = (at.0 + b.w as f64 / 2.0, at.1 + b.h as f64 / 2.0);
    let (col, row) = (x.floor() as i64, y.floor() as i64);
    let from = (row - reach.roof_px as i64).max(0);
    let top = |c: i64| (from..row.min(b.h)).find(|&r| b.get(c, r) != 0);
    if top(col).is_some() {
        return 0.0; // a roof
    }
    let up: i64 = if along > 0.0 { -1 } else { 1 };
    let mut share = 1.0f64;
    for d in (0..reach.wall_px as i64).step_by(DECK_LOOK_PX) {
        let c = col + up * (d + 1);
        if (up < 0 && c < 0) || (up > 0 && c >= b.w) {
            break; // past the body's end
        }
        if let Some(top) = top(c) {
            let reaches = ((row - top) as f64 * DECK_REACH_PER_PX).min(reach.wall_px);
            share = share.min(d as f64 / reaches);
        }
    }
    share
}

impl Server {
    /// The wind on player number `i` of the list this tick (None: none reaches them; nothing changes then, to the last
    /// bit).
    pub(crate) fn wind_on_player(&mut self, i: usize) -> Option<PlayerWind> {
        let t = &self.tuning;
        let w = &t.wind;
        if w.players == WindPlayers::Never {
            return None;
        }
        let field = self.wind.field(t, &self.world, self.world_time());
        let air = t.air()?;
        if !field.blows() {
            return None;
        }
        let p = &self.players[i];
        let (wide, tall) = (PLAYER_W as f64, PLAYER_H as f64);
        let (x, y) = p.world_pos(self.crumble.places());
        let y = y + tall / 2.0;
        // Slice 2b: a storm that is no heavy one does nothing to them, so it costs no look at the wind either.
        let steady = field.steady(x, y);
        let hold = w.hold_on_players(steady);
        let thick = air.density_at_y(y);
        if (hold <= 0.0 && field.sources.is_empty()) || thick <= 0.0 {
            return None;
        }
        // The side of them the wind comes from: right behind a wall that is right behind the wall, so no wind at all.
        // (Only local winds: their middle.)
        let upwind = match steady {
            b if b > 0.0 => x,
            b if b < 0.0 => x + wide,
            _ => x + wide / 2.0,
        };
        let s = field.at(upwind, y);
        let reach = field.rules.shelter;
        self.wind.stats.looked(1);
        let weather = s.weather_px_s();
        let mut wind = (weather * hold + (s.vx - weather), s.vy);
        if let Place::Ship(id) = p.place {
            let (piece, frame) = (
                self.crumble.pieces().get(&id)?,
                self.crumble.places().frame(id)?,
            );
            let (sin, cos) = frame.pose.angle.sin_cos();
            let middle = (p.x + wide / 2.0, p.y + tall / 2.0);
            let mut blows = weather * hold;
            if blows != 0.0 && w.shelter {
                blows *= past_own_walls(&piece.bitmap, middle, blows * cos, reach);
            }
            let local = (s.vx - weather, s.vy);
            // Along the deck: what blows sideways, and what blows up or down where the deck leans. Into it: only what
            // blows up or down (see the file header).
            wind = ((blows + local.0) * cos + local.1 * sin, local.1 * cos);
        }
        let speed = wind.0.hypot(wind.1);
        if speed <= 0.0 {
            return None;
        }
        self.wind.stats.players += 1;
        let share = w.player_share * thick;
        let body = InWind {
            wind,
            v: (p.vx, p.vy),
            k: air.k * thick / PLAYER_MASS_KG,
            across: &|u| match u.0.abs() >= u.1.abs() {
                true => PLAYER_H as f64,
                false => PLAYER_W as f64,
            },
            feels_drag: false,
            strength: 1.0,
        };
        Some(PlayerWind {
            model: w.player_model,
            always: w.players == WindPlayers::Always,
            carry: (wind.0 * share, wind.1 * share),
            push: body.push(),
            brake: 1.0 - (speed * thick / NO_BRAKE_PX_S).min(1.0),
            walk: walk_factors(wind.0 * thick, w.walk_against, w.walk_with),
        })
    }

    /// Detector #38, asked before a player's step: how fast they go sideways if this wind must leave them alone, because
    /// they stand on the planet and hold no direction. None: nothing to watch.
    pub(crate) fn stands_in_wind(&self, i: usize, input: &PlayerInput) -> Option<f64> {
        let p = &self.players[i];
        let watch = p.wind.is_some_and(|w| !w.always)
            && p.on_ground
            && input.move_x == 0
            && !input.jump
            && p.place == Place::Planet;
        watch.then_some(p.vx.abs())
    }
}

impl super::WindState {
    /// Detector #38, asked after the step: a player who stood still in the wind (`before`: their speed then) must not
    /// have been sped up by it.
    pub(crate) fn note_slide(&mut self, p: &Player, before: Option<f64>) {
        if before.is_some_and(|v| p.vx.abs() > v + 0.01) {
            self.stats.slid = self.stats.slid.or(Some((p.id, p.vx)));
        }
    }
}

#[cfg(test)]
mod tests;
