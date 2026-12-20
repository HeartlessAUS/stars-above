//! # Landing helpers: weak, automatic, near the ground (flight track run 1, plan G-0027 part D)
//!
//! **What it's for.** Hearty's I-0138 ("atmospheric support thrusters") as a spike test: "both, weak, as a spike setting
//! for testing" · "automatic near ground, toggleable in production via game mechanics, (likely in the command chair,
//! control area)" · fuel or power "likely, undecided". Hard landings stay the default (Hearty: right for "i placed a
//! thruster on a little platform and launched it"), so `space.landing_assist` is OFF unless you turn it on (F5 →
//! Space). On, a ship someone RIDES, inside the air (below the edge of space), whose lowest point is within
//! `landing_assist_height_px` of the ground below it, gets two weak helps every tick:
//!
//! ```text
//!   falling (moving down)?  lift = min(landing_assist_lift × its weight here, its fall speed ÷ one tick)  UP,
//!                           at its centre of mass (so it never turns the ship). Never more than the weight
//!                           (lift ≤ 1), never more than stops the fall: it slows a fall, it never lifts you.
//!   always                  turn = landing_assist_level × (0 − tilt) − 2√level × spin  (a damped spring to upright,
//!                           capped at the level number itself: weak; the tilt keys turn at 6)
//! ```
//!
//! **Not now** (G-0027): fuel or power, the part on the default ship that carries it (needs ship building), the
//! command-chair switch. WHY the ground below and not the height above the average ground: a landing pad on a hill is
//! far above the average ground; what matters is how close YOUR ground is. WHY the scan is a few columns across the
//! hull: landing beside a ledge, the ground under one end is what you hit first.
//!
//! The rule is one pure function, [`assist`] (tested below); `ship.rs` `ships_drive` gathers its inputs and hands the
//! result to the physics (`Physics::assist_piece`, `physics/forces.rs`).

/// What the landing helpers do to one ship this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Assist {
    /// Upward push at the centre of mass, px/s² (0 = none).
    pub lift: f64,
    /// Turn toward upright, rad/s², clockwise on screen (0 = none).
    pub turn: f64,
}

/// The landing helpers' settings (`space.landing_assist…`, F5 Space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AssistSettings {
    pub on: bool,
    /// How close to the ground below (px, from the ship's lowest point) they start.
    pub height_px: f64,
    /// Share of the ship's weight they can cancel while it falls (0–1).
    pub lift: f64,
    /// The upright spring's strength, rad/s² per radian off upright.
    pub level: f64,
}

/// One ship's state for this tick, as the landing helpers see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipNow {
    /// Someone rides it.
    pub ridden: bool,
    /// It is inside the air (below the edge of space).
    pub in_air: bool,
    /// How far its lowest point is above the ground below it, px (None: no ground within the helpers' reach).
    pub clearance_px: Option<f64>,
    /// Its vertical speed, px/s, DOWN + (falling is positive).
    pub fall_speed: f64,
    /// Gravity where it is, px/s².
    pub gravity: f64,
    /// Its tilt, radians clockwise from upright, and its spin, rad/s clockwise.
    pub angle: f64,
    pub spin: f64,
}

/// THE rule (see the file header): the landing helpers' push and turn for one ship, `dt` = one tick (s).
pub fn assist(set: AssistSettings, ship: ShipNow, dt: f64) -> Assist {
    let near = ship.clearance_px.is_some_and(|c| c <= set.height_px);
    if !(set.on && ship.ridden && ship.in_air && near) {
        return Assist::default();
    }
    let lift = if ship.fall_speed > 0.0 {
        let most = set.lift.clamp(0.0, 1.0) * ship.gravity.max(0.0);
        most.min(ship.fall_speed / dt.max(1e-6)) // never more than stops the fall this tick
    } else {
        0.0
    };
    let k = set.level.max(0.0);
    let turn = (k * -wrap(ship.angle) - 2.0 * k.sqrt() * ship.spin).clamp(-k, k);
    Assist { lift, turn }
}

/// An angle wrapped into −π..π (the short way round to upright).
fn wrap(a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

impl crate::Server {
    /// The landing helpers for ship piece `p` this tick (`ridden`: someone rides it). Returns nothing at once when the
    /// setting is off or nobody rides it, so with the default (off) it costs nothing and changes nothing.
    pub(crate) fn landing_assist(&self, p: &crate::Piece, ridden: bool) -> Assist {
        let sp = self.tuning.space;
        if !(sp.landing_assist && ridden) {
            return Assist::default();
        }
        let set = AssistSettings {
            on: true,
            height_px: sp.landing_assist_height_px,
            lift: sp.landing_assist_lift,
            level: sp.landing_assist_level,
        };
        let (x0, _, x1, bottom) = p.bounds(); // `bottom`: the row just under its lowest pixel
        let solid = |x: i64, y: i64| self.world.get(x, y).is_solid();
        let (_, vy, spin) = p.velocity();
        let now = ShipNow {
            ridden,
            in_air: self.tuning.ring().height(p.pose.y) < sp.atmosphere_top_px,
            clearance_px: clearance_below(x0, x1, bottom, set.height_px, &solid),
            fall_speed: vy,
            gravity: self.tuning.gravity_px_at(p.pose.y),
            angle: p.pose.angle,
            spin,
        };
        assist(set, now, crate::TICK_DT)
    }
}

/// How far (px) the ground is below the ship's lowest point, looking down `reach` px from `bottom` (world y of its
/// lowest pixel row) in a few columns across `x0..x1` (world x, not wrapped): the nearest solid pixel in any of
/// them, or None if there's none within reach. `solid(x, y)` reads the world (the server's: sky platforms count).
pub fn clearance_below(
    x0: i64,
    x1: i64,
    bottom: i64,
    reach: f64,
    solid: &dyn Fn(i64, i64) -> bool,
) -> Option<f64> {
    let reach = reach.max(0.0).ceil() as i64;
    let columns = [x0, (x0 + x1) / 2, x1 - 1];
    (0..=reach).find_map(|d| {
        columns
            .iter()
            .any(|&x| solid(x, bottom + d))
            .then_some(d as f64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    fn on() -> AssistSettings {
        AssistSettings {
            on: true,
            height_px: 150.0,
            lift: 0.3,
            level: 2.0,
        }
    }

    fn falling(clearance: f64) -> ShipNow {
        ShipNow {
            ridden: true,
            in_air: true,
            clearance_px: Some(clearance),
            fall_speed: 300.0,
            gravity: 900.0,
            angle: 0.3,
            spin: 0.0,
        }
    }

    /// Off, not ridden, in space, or too high: nothing at all (hard landings stay the default).
    #[test]
    fn it_only_helps_a_ridden_ship_near_the_ground_inside_the_air() {
        let none = Assist::default();
        let off = AssistSettings { on: false, ..on() };
        assert_eq!(assist(off, falling(50.0), DT), none, "the setting off");
        let empty = ShipNow {
            ridden: false,
            ..falling(50.0)
        };
        assert_eq!(assist(on(), empty, DT), none, "nobody rides it");
        let space = ShipNow {
            in_air: false,
            ..falling(50.0)
        };
        assert_eq!(assist(on(), space, DT), none, "above the edge of space");
        assert_eq!(assist(on(), falling(151.0), DT), none, "too high");
        let far = ShipNow {
            clearance_px: None,
            ..falling(50.0)
        };
        assert_eq!(assist(on(), far, DT), none, "no ground within reach");
        assert_ne!(assist(on(), falling(150.0), DT), none, "at the height: on");
    }

    /// The lift: a share of the weight while falling, never more than stops the fall, none while rising.
    #[test]
    fn the_lift_slows_a_fall_and_never_lifts() {
        assert_eq!(assist(on(), falling(50.0), DT).lift, 270.0, "0.3 × 900");
        let slow = ShipNow {
            fall_speed: 2.0,
            ..falling(50.0)
        };
        assert!(
            (assist(on(), slow, DT).lift - 120.0).abs() < 1e-9,
            "only enough to stop 2 px/s"
        );
        let rising = ShipNow {
            fall_speed: -50.0,
            ..falling(50.0)
        };
        assert_eq!(assist(on(), rising, DT).lift, 0.0);
        let strong = AssistSettings { lift: 5.0, ..on() };
        assert_eq!(
            assist(strong, falling(50.0), DT).lift,
            900.0,
            "never more than the weight"
        );
    }

    /// The level: turns a tilted ship back toward upright, weakly (capped at the level number), and damps the spin.
    #[test]
    fn the_level_turns_toward_upright_weakly() {
        let right = assist(on(), falling(50.0), DT).turn;
        assert!(
            (-2.0..0.0).contains(&right),
            "tilted right: turn left, weakly: {right}"
        );
        let left = ShipNow {
            angle: -0.3,
            ..falling(50.0)
        };
        assert!(assist(on(), left, DT).turn > 0.0);
        let upright_spinning = ShipNow {
            angle: 0.0,
            spin: 1.0,
            ..falling(50.0)
        };
        assert!(
            assist(on(), upright_spinning, DT).turn < 0.0,
            "damps the spin"
        );
        let flipped = ShipNow {
            angle: 3.0 * std::f64::consts::TAU + 0.2,
            ..falling(50.0)
        };
        assert!(assist(on(), flipped, DT).turn < 0.0, "the short way round");
    }

    /// The ground below: the nearest solid pixel in any of the three columns, within reach.
    #[test]
    fn clearance_is_the_nearest_ground_under_the_hull() {
        let ground = |x: i64, y: i64| y >= 100 || (x == 9 && y >= 60);
        assert_eq!(
            clearance_below(0, 10, 50, 150.0, &ground),
            Some(10.0),
            "the right end's ledge"
        );
        assert_eq!(clearance_below(0, 8, 50, 150.0, &ground), Some(50.0));
        assert_eq!(
            clearance_below(0, 8, 50, 20.0, &ground),
            None,
            "out of reach"
        );
    }
}
