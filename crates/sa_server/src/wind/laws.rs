//! # How the wind's numbers follow gravity (Spike 1 M4; rows of the law table in `gravity_here.rs`)
//!
//! **What it's for.** Some of the wind's numbers are tuned on Earth: how hard a push must be to wake a resting block,
//! how much wind lifts a grain. On the Moon the same block slides at a sixth of the push, so those must follow gravity
//! or the wind would blow past things that ought to move. The wind itself and how hard it pushes are the air's
//! business: the same everywhere.
//!
//! **Slice 2's rows are on** (the push and the wake); each of the others says which slice switches it on. A slice asks
//! `GravityHere::scale(&WIND_WAKE)`, so the table and the code can't disagree. At 1 g every factor is exactly 1.

use crate::gravity_here::{Follows, Law, LawRow};

/// How fast the wind blows: the weather's, on every planet.
pub const WIND_SPEED: LawRow = LawRow {
    system: "wind speed",
    at_1g: "0 to 200 px/s by weather",
    law: Law::Same,
    follows: Follows::Now,
    at: "sa_sim wind/, wind/tuning.rs",
};

/// How hard wind pushes a body (`wind.body_push`): air on a surface, whatever the body weighs there.
pub const WIND_PUSH: LawRow = LawRow {
    system: "wind's push on bodies",
    at_1g: "1.0x (air drag's k)",
    law: Law::Same,
    follows: Follows::Now,
    at: "wind/bodies.rs",
};

/// A resting body wakes when the wind would push it this hard (`wind.wake_accel`). It slides once the push beats
/// friction, and friction is × g: at a fixed 135 px/s² a Moon block that slides at about 100 would never wake.
pub const WIND_WAKE: LawRow = LawRow {
    system: "wind wakes a resting body (wake_accel 135 px/s²)",
    at_1g: "135 px/s²",
    law: Law::TimesG,
    follows: Follows::Now,
    at: "wind/bodies.rs",
};

/// The wind needed to lift a loose grain (`wind.lift_min`): the lift goes with speed², the grain's weight with g.
pub const WIND_LIFT: LawRow = LawRow {
    system: "wind lifts grains (lift_min 100 px/s)",
    at_1g: "100 px/s",
    law: Law::SqrtG,
    follows: Follows::Later("M4 slice 3"),
    at: "wind (slice 3)",
};

/// The hop a lifted grain starts with: × √g reaches the same height everywhere (as the lone drip's cap does).
pub const WIND_HOP: LawRow = LawRow {
    system: "a lifted grain's hop",
    at_1g: "set in slice 3",
    law: Law::SqrtG,
    follows: Follows::Later("M4 slice 3"),
    at: "wind (slice 3)",
};

/// How long wind waves take to die down once it is calm: waves ring × 1/√g as slowly on a light planet.
pub const WIND_WAVES_CALM: LawRow = LawRow {
    system: "wind waves gone after calm (3 s)",
    at_1g: "3 s",
    law: Law::InvSqrtG,
    follows: Follows::Later("M4 slice 3"),
    at: "wind (slice 3), its scripts",
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tuning;
    use crate::gravity_here::LAWS;

    /// Every wind row is in the table. One still waiting for its slice multiplies its number by exactly 1 at every
    /// gravity; one that is on by exactly 1 at 1 g and what its law says on the Moon and on a heavy planet.
    #[test]
    fn the_winds_rows_follow_gravity_once_they_are_on() {
        let at = |g: f64| {
            let t = Tuning {
                planet_g: g,
                ..Tuning::default()
            };
            t.gravity_planet()
        };
        for (row, moon, heavy) in [
            (WIND_SPEED, 1.0, 1.0),
            (WIND_PUSH, 1.0, 1.0),
            (WIND_WAKE, 0.16, 4.0),
            (WIND_LIFT, 0.4, 2.0),
            (WIND_HOP, 0.4, 2.0),
            (WIND_WAVES_CALM, 2.5, 0.5),
        ] {
            assert!(LAWS.contains(&row), "{}", row.system);
            for (g, on) in [(0.16, moon), (1.0, 1.0), (4.0, heavy)] {
                let want = match row.follows {
                    Follows::Now => on,
                    _ => 1.0,
                };
                let got = at(g).scale(&row);
                assert!((got - want).abs() < 1e-12, "{} at {g} g: {got}", row.system);
            }
            assert_eq!(at(1.0).factor(row.law), 1.0, "{}", row.system);
            assert!((at(0.16).factor(row.law) - moon).abs() < 1e-12);
            assert!((at(4.0).factor(row.law) - heavy).abs() < 1e-12);
        }
    }
}
