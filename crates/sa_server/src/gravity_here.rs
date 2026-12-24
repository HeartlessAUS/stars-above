//! # Gravity here: the ONE answer to "how hard is the pull at this spot?" (gravity-everywhere plan, slice S0)
//!
//! **What it's for.** Hearty: "gravity will be changing alot … so it needs to be complete". Many systems feel
//! gravity: players, falling pieces, buoyancy, flooding, sand, water, waves, splashes, the detectors. Before this
//! file some asked [`Tuning::gravity_px_at`], some read `planet_g` straight from the settings, and some use numbers
//! tuned at Earth gravity that never change. Now every reader asks here, so a later change (Spike 2's planets and
//! moons, each with its own pull) changes ONE function, not twenty.
//!
//! ```text
//!   F5 planet_g, the scenario's gravity:, space.gravity_fade + the hold height
//!   (Spike 2: a list of wells, planets and moons)
//!        │
//!        ▼
//!   Tuning::gravity_here(x, y) ──► GravityHere { px, g, dir, sqrt_g, inv_sqrt_g, g_q16 }
//!        │                                   │
//!        ├─► players, pieces, buoyancy…  (px: the pull in px/s²)
//!        ├─► sand rules, sa_sim, leveller (g: the pull as a multiple of Earth's)
//!        ├─► waves (g_q16: a whole number, the same on every PC)
//!        └─► flight log, F9 reports (g, and the preset's name: "0.16 g (Moon)")
//! ```
//!
//! **Slice S0 changes nothing.** `px` is exactly what `gravity_px_at(y)` gave before (that function is now a one-line
//! wrapper round this one), and `g` is exactly `planet_g` wherever the pull is the planet's full one (below the hold
//! height). The [`LAWS`] table lists every number tuned at Earth gravity and the law it SHOULD follow; the ones that
//! don't follow yet ([`Follows::Later`]) scale by exactly 1.0 at every gravity ([`GravityHere::scale`]), so the game
//! plays as before until slices S1 (floating) and S2 (waves and splashes) switch them on behind settings.
//!
//! **Why `x` and `dir` when today's gravity ignores x and always points down?** So callers are ready for Spike 2,
//! where a moon's pull depends on where you are and may point sideways. Today `x` is ignored and `dir` is (0, 1).

use crate::Tuning;

/// Earth gravity as a 16-bit fraction: `g_q16` for exactly 1 g (whole-number systems multiply by g_q16 / 65,536).
/// The very constant the waves use (`sa_sim` `springs.rs`), so the two can't drift apart.
pub const ONE_G_Q16: i64 = sa_sim::water::springs::ONE_G_Q16;

/// The F5 gravity presets (Movement tab), lightest first: the name a log or report prints beside the number.
pub const GRAVITY_PRESETS: [(f64, &str); 5] = [
    (0.16, "Moon"),
    (0.38, "Mars"),
    (1.0, "Earth"),
    (2.5, "Heavy"),
    (4.0, "Crush"),
];

/// The gravity at one spot (see the file header). Copy it: it's six numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GravityHere {
    /// The pull, px/s² (exactly the old `gravity_px_at(y)`).
    pub px: f64,
    /// The pull as a multiple of Earth's (1.0 = 1 g): `planet_g` times how much of the planet's full pull is left
    /// here (1.0 exactly below the hold height, less above it).
    pub g: f64,
    /// Which way "down" is, as a unit vector (x, y; y points down). Always (0, 1) until Spike 2's wells.
    pub dir: (f64, f64),
    /// √g: what speeds driven by gravity scale with (water flow, wave speed, splash thresholds).
    pub sqrt_g: f64,
    /// 1 / √g: what times driven by gravity scale with (a bob, a slosh, a wave's period). WHY a floor: at 0 g a
    /// timing would be infinite, so g is floored at [`TIMING_MIN_G`] here (at most 10× Earth's time).
    pub inv_sqrt_g: f64,
    /// g as a whole number, g × 65,536 rounded (never below 0), for whole-number systems (the waves): worked out
    /// from the same f64 on the server and every window, so every copy gets the same integer.
    pub g_q16: i64,
}

/// The lightest gravity a TIMING is worked out for (1 / √g would be infinite at 0 g).
pub const TIMING_MIN_G: f64 = 0.01;

/// How a number tuned at Earth gravity should change with gravity (the plan's "rule each system follows").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    /// Stays the same on every planet (how high a boat floats, swim speed: your own muscles).
    Same,
    /// × g: how hard things are pulled (falling, weight, thrust's planet reference).
    TimesG,
    /// × √g: how fast water moves when gravity drives it (flow, waves, splash thresholds, drag on floaters).
    SqrtG,
    /// × 1/√g: how long gravity-driven motions take (a bob, a slosh, a detector's time window).
    InvSqrtG,
}

/// Does a system follow its law today?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follows {
    /// Yes: it reads the live gravity itself (`px` or `g` from here).
    Now,
    /// Not yet: the slice and the setting that will switch it on. Until then it scales by exactly 1.0.
    Later(&'static str),
    /// Never, on purpose (the reason; e.g. a feel choice with a setting offered later).
    Never(&'static str),
    /// Gravity everywhere S1: yes, while the named setting is on (its default); off, exactly 1.0 (the game before the
    /// slice). Its system asks [`GravityHere::scale_when`] with the setting's value.
    Setting(&'static str),
}

/// One row of the law table: a system, the number tuned at 1 g, its law, whether it follows yet, and where it lives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LawRow {
    pub system: &'static str,
    /// The 1-g number (as text: it may be a rate, a window or "the live pull").
    pub at_1g: &'static str,
    pub law: Law,
    pub follows: Follows,
    /// Where the number is used (file paths in this project).
    pub at: &'static str,
}

/// Gravity everywhere S1: the water drag on floating bodies, × √g while `floating.drag_follows_gravity` is on (its
/// default). A bob's speed grows with √g, so the drag that calms it must too, or the Moon's boat stops dead.
pub const FLOAT_DRAG: LawRow = LawRow {
    system: "water drag on floating bodies (10/s)",
    at_1g: "10 /s",
    law: Law::SqrtG,
    follows: Follows::Setting("floating.drag_follows_gravity (S1; real model only)"),
    at: "floating/buoyancy.rs, floating/tuning.rs drag_factor, physics/float.rs",
};

/// Fix run 14 (E-0076): the speed under which Rapier lets a floating body fall asleep (0.05 m/s), × √g with the same
/// switch as the water drag (`floating.drag_follows_gravity`): a bob's speeds shrink with √g, so with Earth's sleep
/// speed the Moon's boat fell asleep after one bob and stopped.
pub const FLOAT_SLEEP: LawRow = LawRow {
    system: "floating bodies fall asleep (Rapier's sleep speed)",
    at_1g: "0.05 m/s",
    law: Law::SqrtG,
    follows: Follows::Setting("floating.drag_follows_gravity (fix run 14; real model only)"),
    at: "physics/float.rs (FloatPlan::sleep_scale), floating/buoyancy.rs",
};

/// Gravity everywhere S1: the room water's slosh lag, × 1/√g while `floating.slosh_follows_gravity` is on (its
/// default): water runs across a tilting hold slower on a light planet.
pub const SLOSH_LAG: LawRow = LawRow {
    system: "slosh lag (0.3 s)",
    at_1g: "0.3 s",
    law: Law::InvSqrtG,
    follows: Follows::Setting("floating.slosh_follows_gravity (S1)"),
    at: "floating/room_water.rs, floating/tuning.rs slosh_lag_here",
};

/// Ship tests S4: the acceleration under which a body's room water and cargo feel no push, × g: a boat bobs with a share
/// of the planet's pull, so on a heavy planet the same bob is that much harder.
pub const ROOM_FEEL_MIN: LawRow = LawRow {
    system: "room water ignores small pushes (0.2 g)",
    at_1g: "0.2 g",
    law: Law::TimesG,
    follows: Follows::Now,
    at: "floating/room_down.rs, floating/tuning.rs feel_min_here",
};

/// Every system that should feel gravity, in one place (the gravity-everywhere plan's audit). The next agent adding a
/// system that feels gravity adds a row here. Rows marked `Later` are switched on by slices S1 and S2.
pub const LAWS: &[LawRow] = &[
    LawRow {
        system: "player fall and jump",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "player.rs, player/terrain.rs",
    },
    LawRow {
        system: "player top fall speed (max_fall 500 px/s)",
        at_1g: "500 px/s",
        law: Law::SqrtG,
        follows: Follows::Never("feel: a setting, off by default (gravity.top_fall_follows)"),
        at: "player.rs",
    },
    LawRow {
        system: "swim speed, exit jump",
        at_1g: "120 px/s",
        law: Law::Same,
        follows: Follows::Now,
        at: "player.rs",
    },
    LawRow {
        system: "feet in sand, landing cushion, struggle",
        at_1g: "planet g",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "player.rs (gravity_here at the player)",
    },
    LawRow {
        system: "falling water pushing you down",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "player.rs, water_fall.rs",
    },
    LawRow {
        system: "walking aboard (felt g), your weight on a deck",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "floating/aboard_tick.rs, physics/players.rs",
    },
    LawRow {
        system: "pieces and debris falling (Rapier)",
        at_1g: "the live pull, per body",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "crumble.rs, physics.rs",
    },
    LawRow {
        system: "settle and chip hit check",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "crumble/settle.rs",
    },
    LawRow {
        system: "flying particles",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "particles.rs",
    },
    LawRow {
        system: "sand, gravel, crumbs (sa_sim)",
        at_1g: "planet g; sky rows their own",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "lib.rs run_sim, sky/gravity.rs",
    },
    LawRow {
        system: "water flow sideways, falling water speed",
        at_1g: "planet g",
        law: Law::SqrtG,
        follows: Follows::Now,
        at: "sa_sim motion/liquid.rs (sim.water_follows_gravity)",
    },
    LawRow {
        system: "water leveller (bodies)",
        at_1g: "planet g",
        law: Law::SqrtG,
        follows: Follows::Later("S2: live in the sky, per body"),
        at: "water_tick.rs",
    },
    WAVES,
    WAVE_KICK,
    SPLASH_SPEED,
    SPLASH_DEPTH,
    LONE_DRIP,
    LawRow {
        system: "splash throw speed",
        at_1g: "the body's speed × share",
        law: Law::Same,
        follows: Follows::Now,
        at: "splash.rs",
    },
    LawRow {
        system: "buoyancy",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "physics/float.rs (real model; ⚠ arcade: floating.gravity_model, × 1/planet g)",
    },
    FLOAT_DRAG,
    FLOAT_SLEEP,
    LawRow {
        system: "flooding (Torricelli)",
        at_1g: "the live pull",
        law: Law::SqrtG,
        follows: Follows::Now,
        at: "floating/flooding.rs",
    },
    LawRow {
        system: "room water weight and felt g",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "physics/float.rs, floating/room_water.rs",
    },
    SLOSH_LAG,
    OWN_SPLASH,
    LawRow {
        system: "ship thrust (planet reference)",
        at_1g: "the planet's weight",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "space/tuning.rs (space.thrust_reference)",
    },
    LawRow {
        system: "landing assist",
        at_1g: "the live pull",
        law: Law::TimesG,
        follows: Follows::Now,
        at: "ship/landing_assist.rs",
    },
    LawRow {
        system: "crumble support (support.hold_px)",
        at_1g: "none",
        law: Law::Same,
        follows: Follows::Never(
            "open question: overhangs weaker on heavy worlds (gravity.support_follows, later)",
        ),
        at: "crumble/",
    },
    WATER_TOWER,
    PLOUGH_SPEED,
    KNOCK_SPEED,
    BOUNCE_SPEED,
    MEET_SPEED,
    // Spike 1 M4: the wind's numbers (`wind/laws.rs`; the last three wait for slice 3).
    crate::wind::laws::WIND_SPEED,
    crate::wind::laws::WIND_PUSH,
    crate::wind::laws::WIND_WAKE,
    crate::wind::laws::WIND_LIFT,
    crate::wind::laws::WIND_HOP,
    crate::wind::laws::WIND_WAVES_CALM,
    ROOM_FEEL_MIN, // ship tests S4
];

/// I-0161 run 2 S3 (plan G-0058): faster than this, a body pays for the water it hits by its mass and the plain water
/// drag stops growing. × √g with the water drag's own switch: a body dropped from the same height hits √g as fast, and
/// the drag it takes over from is × √g too, so the two always meet at the same place.
pub const MEET_SPEED: LawRow = LawRow {
    system: "water meet speed (floating.meet_speed 120)",
    at_1g: "120 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("floating.drag_follows_gravity (I-0161 run 2 S3; real model only)"),
    at: "meet.rs water_meet_speed_at, physics/float.rs, crumble/plough.rs",
};

/// I-0161 run 2 S1 (plan G-0058): a body must be faster than this to dent and fling loose grains (below it they are
/// ground). × √g like the splash speed: a body dropped from the same height hits √g as fast.
pub const PLOUGH_SPEED: LawRow = LawRow {
    system: "plough speed (bodies.plough_speed 300)",
    at_1g: "300 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("bodies.plough_follows_gravity (I-0161 run 2 S1)"),
    at: "physics/plough.rs, crumble/plough.rs",
};

/// I-0161 run 2 S2 (plan G-0058): a body must be faster than this to knock settled debris loose. × √g: it is about a
/// fall of one block, and a body falling a block hits √g as fast.
pub const KNOCK_SPEED: LawRow = LawRow {
    system: "knock speed (bodies.knock_speed 120)",
    at_1g: "120 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("bodies.plough_follows_gravity (I-0161 run 2 S2)"),
    at: "crumble/knock.rs",
};

/// I-0161 run 2 S2: two bodies must close faster than this to bounce off each other. × √g: a small drop between two
/// resting bodies (the thing that must not rattle) ends √g as fast.
pub const BOUNCE_SPEED: LawRow = LawRow {
    system: "bounce speed (bodies.bounce_speed 120)",
    at_1g: "120 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("bodies.plough_follows_gravity (I-0161 run 2 S2)"),
    at: "physics/bounce.rs",
};

// ---- Gravity everywhere S2 (the water surface): the rows S2 switches on, each behind a setting (on by default).
//      Their systems ask `scale_when(&ROW, setting)`, so the table and the code can't disagree. ----

/// S2: the surface waves' springs: stiffness and spread × g (so a ripple runs at √g and rings with a 1/√g period),
/// damping per tick as it is (`sa_sim` `springs.rs` `step_at_gravity`), while `water.waves_follow_gravity` is on.
pub const WAVES: LawRow = LawRow {
    system: "surface waves (springs)",
    at_1g: "stiffness 8, spread 48 (1/256)",
    law: Law::TimesG,
    follows: Follows::Setting("water.waves_follow_gravity (S2)"),
    at: "sa_sim water/springs.rs, water_waves.rs, sa_client waves.rs (the Waves message carries g)",
};

/// S2: a player (or falling water) crossing a surface kicks waves above this speed. Bodies fall √g as fast for the
/// same height, so the threshold × √g keeps "a jump in from the side makes ripples" true on the Moon.
pub const WAVE_KICK: LawRow = LawRow {
    system: "wave kick threshold (kick_speed 60)",
    at_1g: "60 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("water.splashes_follow_gravity (S2)"),
    at: "water_waves.rs",
};

/// S2: a body must hit water faster than this to splash; × √g for the same reason (on the Moon a slab dropped 88 px
/// lands at 159 px/s, under Earth's 300, and threw nothing).
pub const SPLASH_SPEED: LawRow = LawRow {
    system: "splash threshold (splash_speed 300)",
    at_1g: "300 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("water.splashes_follow_gravity (S2)"),
    at: "splash.rs at_gravity, particle_tuning.rs",
};

/// S2: only water within this many px of the surface may fly. A body falls √g as far in a tick, so the window grows
/// × √g on heavy worlds (never below the 1-g window: [`GravityHere::splash_depth_factor`]); at 4 g the fixed 6 px
/// window cut a slab's splash from 350 drops to 192 (334 with the window × √g).
pub const SPLASH_DEPTH: LawRow = LawRow {
    system: "splash depth window (6 px)",
    at_1g: "6 px a tick (× √g above 1 g, never smaller)",
    law: Law::SqrtG,
    follows: Follows::Setting("water.splashes_follow_gravity (S2)"),
    at: "splash.rs at_gravity, crumble.rs, player.rs",
};

/// S2: a drop thrown from a lone drip flies at most this fast; × √g so it reaches the same HEIGHT everywhere.
pub const LONE_DRIP: LawRow = LawRow {
    system: "lone drip cap (120 px/s)",
    at_1g: "120 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("water.splashes_follow_gravity (S2)"),
    at: "splash.rs at_gravity, particle_tuning.rs",
};

/// S2: a floating body moving slower than this makes no wave kicks with its own splash (M3 run 6a); × √g.
pub const OWN_SPLASH: LawRow = LawRow {
    system: "own-splash slow-body speed (30 px/s)",
    at_1g: "30 px/s",
    law: Law::SqrtG,
    follows: Follows::Setting("water.splashes_follow_gravity (S2)"),
    at: "floating/own_splash.rs",
};

/// S2: detector #12's time window: water must stand above the sea this long. Water falls back × 1/√g as slowly on a
/// light world (a Moon splash stood 25 px tall for 30 ticks: a false alarm), so the window × 1/√g.
pub const WATER_TOWER: LawRow = LawRow {
    system: "detector #12 water tower (30 ticks)",
    at_1g: "30 ticks",
    law: Law::InvSqrtG,
    follows: Follows::Setting("dev.detectors_follow_gravity (S2)"),
    at: "sa_client detectors.rs (TickFacts::gravity_g)",
};

/// Gravity everywhere S2: a law's factor at a bare gravity `g` (× Earth's), for code that knows only g, not the
/// tuning (the window's detectors read `TickFacts::gravity_g`). The same numbers as [`GravityHere::factor`]
/// (a test holds them equal); exactly 1.0 for every law at 1 g.
pub fn factor_at_g(law: Law, g: f64) -> f64 {
    match law {
        Law::Same => 1.0,
        Law::TimesG => g,
        Law::SqrtG => g.max(0.0).sqrt(),
        Law::InvSqrtG => 1.0 / g.max(TIMING_MIN_G).sqrt(),
    }
}

impl GravityHere {
    /// The gravity for a pull of `px` (px/s²) under this tuning: `g` is `planet_g` × the share of the planet's full
    /// pull that `px` is. WHY worked out this way: where `px` IS the full pull, the share is exactly 1.0 and `g` is
    /// `planet_g` bit for bit, so readers that used `planet_g` before get the very same number (identical
    /// fingerprints). With no full pull to compare with (1 g set to 0 in a test), `g` is `planet_g`.
    pub fn from_pull(t: &Tuning, px: f64) -> GravityHere {
        let full = t.gravity * t.planet_g;
        let g = if full > 0.0 && full.is_finite() {
            t.planet_g * (px / full)
        } else {
            t.planet_g
        };
        let sqrt_g = g.max(0.0).sqrt();
        GravityHere {
            px,
            g,
            dir: (0.0, 1.0),
            sqrt_g,
            inv_sqrt_g: 1.0 / g.max(TIMING_MIN_G).sqrt(),
            g_q16: g_q16(g),
        }
    }

    /// How much a number tuned at 1 g is multiplied by under `law` here: 1, g, √g or 1/√g (each exactly 1.0 at 1 g).
    pub fn factor(&self, law: Law) -> f64 {
        match law {
            Law::Same => 1.0,
            Law::TimesG => self.g,
            Law::SqrtG => self.sqrt_g,
            Law::InvSqrtG => self.inv_sqrt_g,
        }
    }

    /// What a system's 1-g number is multiplied by TODAY: its law's [`factor`](Self::factor) if it follows gravity
    /// already, exactly 1.0 if it doesn't yet (slice S0: nothing changes until S1/S2 switch each row on).
    pub fn scale(&self, row: &LawRow) -> f64 {
        match row.follows {
            Follows::Now => self.factor(row.law),
            Follows::Later(_) | Follows::Never(_) | Follows::Setting(_) => 1.0,
        }
    }

    /// Gravity everywhere S1: what a [`Follows::Setting`] row's 1-g number is multiplied by when its setting is `on`:
    /// its law's factor, or exactly 1.0 when off (the game before the slice). At 1 g both are exactly 1.0.
    pub fn scale_when(&self, row: &LawRow, on: bool) -> f64 {
        if on { self.factor(row.law) } else { 1.0 }
    }

    /// Gravity everywhere S2: the splash depth window's factor (see [`SPLASH_DEPTH`]): × √g on a heavy world while
    /// `on`, but never below 1, so a light world keeps the 1-g window (a slow body covers less in a tick anyway).
    pub fn splash_depth_factor(&self, on: bool) -> f64 {
        self.scale_when(&SPLASH_DEPTH, on).max(1.0)
    }

    /// Gravity everywhere S2: the gravity the surface waves step at, as `ServerMsg::Waves` carries it (1/2,048 g;
    /// `sa_net` `wave_g_to_wire`): this g while `on` ([`WAVES`]), exactly 1 g off. The server's springs step at the
    /// same rounded number as every window's (`wave_g_q16`), so they stay bit-identical.
    pub fn waves_g_wire(&self, on: bool) -> u16 {
        sa_net::wave_g_to_wire(self.scale_when(&WAVES, on))
    }

    /// "0.16 g (Moon)", "1 g (Earth)" or "0.73 g" (no preset that close): how logs and reports print it.
    pub fn label(&self) -> String {
        gravity_label(self.g)
    }
}

/// g × 65,536, rounded, never below 0 (see [`GravityHere::g_q16`]).
pub fn g_q16(g: f64) -> i64 {
    (g.max(0.0) * ONE_G_Q16 as f64).round() as i64
}

/// The F5 preset's name for gravity `g`, if one is within 0.005 g of it.
pub fn preset_name(g: f64) -> Option<&'static str> {
    GRAVITY_PRESETS
        .iter()
        .find(|(p, _)| (p - g).abs() < 0.005)
        .map(|&(_, name)| name)
}

/// "0.16 g (Moon)", "1 g (Earth)" or "0.73 g": two decimals at most, the preset's name when it's one of them.
pub fn gravity_label(g: f64) -> String {
    let number = format!("{g:.2}");
    let number = number.trim_end_matches('0').trim_end_matches('.');
    match preset_name(g) {
        Some(name) => format!("{number} g ({name})"),
        None => format!("{number} g"),
    }
}

impl Tuning {
    /// The gravity at world position (x, y) (see the file header). `x` is ignored until Spike 2's wells. Every system
    /// that feels gravity asks here (or through [`Tuning::gravity_px_at`], which is this function's `px`).
    pub fn gravity_here(&self, _x: f64, y: f64) -> GravityHere {
        GravityHere::from_pull(self, self.ring().gravity_at_y(y))
    }

    /// The planet's own full gravity (what `planet_g` means: the pull at the ground, with no fade), for systems that
    /// work with ONE gravity for the whole world: the sand simulation's base gravity and the water leveller. Its
    /// `g` is exactly `planet_g`.
    pub fn gravity_planet(&self) -> GravityHere {
        GravityHere::from_pull(self, self.gravity * self.planet_g)
    }

    /// I-0161 run 2 S1: the plough speed on this planet (px/s): `bodies.plough_speed`, × √g with
    /// `bodies.plough_follows_gravity` ([`PLOUGH_SPEED`]); exactly the setting at 1 g.
    pub fn plough_speed_here(&self) -> f64 {
        let b = &self.bodies;
        b.plough_speed
            * self
                .gravity_planet()
                .scale_when(&PLOUGH_SPEED, b.plough_follows_gravity)
    }

    /// I-0161 run 2 S2: the knock speed on this planet (px/s), as [`Tuning::plough_speed_here`] ([`KNOCK_SPEED`]).
    pub fn knock_speed_here(&self) -> f64 {
        let b = &self.bodies;
        b.knock_speed
            * self
                .gravity_planet()
                .scale_when(&KNOCK_SPEED, b.plough_follows_gravity)
    }

    /// I-0161 run 2 S2: the bounce rule on this planet: the share as set, from the bounce speed × √g ([`BOUNCE_SPEED`]).
    pub fn bounce_rule(&self) -> crate::physics::BounceRule {
        let b = &self.bodies;
        let scale = self
            .gravity_planet()
            .scale_when(&BOUNCE_SPEED, b.plough_follows_gravity);
        crate::physics::BounceRule {
            share: b.bounce,
            from_speed: b.bounce_speed * scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gravities the plan's sweep uses (F5's presets), plus a few awkward ones.
    const SWEEP: [f64; 8] = [0.05, 0.16, 0.38, 0.73, 1.0, 2.5, 4.0, 5.0];

    fn at(g: f64) -> Tuning {
        Tuning {
            planet_g: g,
            ..Tuning::default()
        }
    }

    /// `px` is exactly the old one-gravity function's answer, at every height and every planet gravity, and below the
    /// hold height `g` is `planet_g` bit for bit (so routing a `planet_g` reader through here changes nothing).
    #[test]
    fn gravity_here_is_exactly_the_old_answer() {
        for g in SWEEP {
            let t = at(g);
            let ground = t.planet.ground_y_px;
            let hold_y = ground - t.space.hold_height_px;
            for y in [
                ground + 500.0,
                ground,
                hold_y + 1.0,
                hold_y - 500.0,
                hold_y - 20_000.0,
            ] {
                let here = t.gravity_here(123.0, y);
                assert_eq!(
                    here.px.to_bits(),
                    t.ring().gravity_at_y(y).to_bits(),
                    "g {g}, y {y}"
                );
                assert_eq!(here.dir, (0.0, 1.0));
            }
            for y in [ground + 500.0, ground, hold_y + 1.0] {
                assert_eq!(
                    t.gravity_here(0.0, y).g.to_bits(),
                    g.to_bits(),
                    "g {g}, y {y}"
                );
            }
            assert_eq!(t.gravity_planet().g.to_bits(), g.to_bits(), "planet g {g}");
            assert_eq!(t.gravity_planet().px.to_bits(), (t.gravity * g).to_bits());
            // Above the hold height the pull fades, and g with it.
            assert!(t.gravity_here(0.0, hold_y - 20_000.0).g < g);
        }
    }

    /// Earth gravity scales every law by exactly 1.0 (the trick that keeps 1-g fingerprints identical), and
    /// g_q16 is exactly 65,536.
    #[test]
    fn earth_gravity_is_exactly_one_for_every_law() {
        let here = Tuning::default().gravity_planet();
        for law in [Law::Same, Law::TimesG, Law::SqrtG, Law::InvSqrtG] {
            assert_eq!(here.factor(law).to_bits(), 1.0f64.to_bits(), "{law:?}");
        }
        assert_eq!(here.g_q16, ONE_G_Q16);
    }

    /// Slice S0 switches no law on: every row that doesn't follow gravity yet scales by exactly 1.0 at every
    /// gravity, and the laws themselves are right (Moon: √0.16 = 0.4, 1/√0.16 = 2.5).
    #[test]
    fn rows_not_yet_following_scale_by_one_at_every_gravity() {
        for g in SWEEP {
            let here = at(g).gravity_planet();
            for row in LAWS.iter().filter(|r| r.follows != Follows::Now) {
                assert_eq!(
                    here.scale(row).to_bits(),
                    1.0f64.to_bits(),
                    "{} at {g}",
                    row.system
                );
            }
        }
        let moon = at(0.16).gravity_planet();
        assert!((moon.factor(Law::SqrtG) - 0.4).abs() < 1e-12);
        assert!((moon.factor(Law::InvSqrtG) - 2.5).abs() < 1e-12);
        assert_eq!(moon.factor(Law::TimesG), 0.16);
        assert_eq!(moon.g_q16, 10_486); // 0.16 × 65,536 = 10,485.76
    }

    /// Slice S1: the rows switched on behind a setting (water drag, slosh lag) follow their law with the setting on
    /// (Moon: drag × 0.4, slosh × 2.5; Heavy: drag × √2.5) and are exactly 1.0 with it off at every gravity; at 1 g
    /// both are exactly 1.0 (Earth's fingerprints can't move). Both are in the law table.
    #[test]
    fn setting_rows_follow_their_law_only_when_on() {
        for row in [FLOAT_DRAG, FLOAT_SLEEP, SLOSH_LAG] {
            assert!(LAWS.contains(&row), "{} is in the table", row.system);
            assert!(matches!(row.follows, Follows::Setting(_)));
            for g in SWEEP {
                let here = at(g).gravity_planet();
                assert_eq!(here.scale_when(&row, false).to_bits(), 1.0f64.to_bits());
                assert_eq!(here.scale_when(&row, true), here.factor(row.law));
            }
            let earth = Tuning::default().gravity_planet();
            assert_eq!(earth.scale_when(&row, true).to_bits(), 1.0f64.to_bits());
        }
        let moon = at(0.16).gravity_planet();
        assert!((moon.scale_when(&FLOAT_DRAG, true) - 0.4).abs() < 1e-12);
        assert!((moon.scale_when(&SLOSH_LAG, true) - 2.5).abs() < 1e-12);
        let heavy = at(2.5).gravity_planet();
        assert!((heavy.scale_when(&FLOAT_DRAG, true) - 2.5f64.sqrt()).abs() < 1e-12);
    }

    /// The table names every system the plan's audit found, once each, with where it lives.
    #[test]
    fn the_law_table_has_no_blank_or_repeated_rows() {
        let mut names: Vec<&str> = LAWS.iter().map(|r| r.system).collect();
        assert!(LAWS.iter().all(|r| !r.at.is_empty() && !r.at_1g.is_empty()));
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), LAWS.len(), "a system listed twice");
        assert!(LAWS.len() >= 25);
    }

    /// Labels: the preset's name beside the number, no trailing zeros, and a plain number between presets. A timing
    /// at 0 g is finite (floored), and g_q16 never goes below 0.
    #[test]
    fn labels_name_the_presets() {
        assert_eq!(gravity_label(0.16), "0.16 g (Moon)");
        assert_eq!(gravity_label(1.0), "1 g (Earth)");
        assert_eq!(gravity_label(2.5), "2.5 g (Heavy)");
        assert_eq!(gravity_label(4.0), "4 g (Crush)");
        assert_eq!(gravity_label(0.73), "0.73 g");
        let t = Tuning {
            gravity: 900.0,
            ..at(1.0)
        };
        let none = GravityHere::from_pull(&t, 0.0);
        assert_eq!((none.g, none.g_q16), (0.0, 0));
        assert!(none.inv_sqrt_g.is_finite() && none.inv_sqrt_g <= 10.0);
        assert_eq!(g_q16(-1.0), 0);
    }

    /// Gravity everywhere S2: the water-surface rows are in the table behind a setting; on, each follows its law
    /// (Moon: speeds × 0.4, waves × 0.16 g, detector window × 2.5); off, exactly 1.0 at every gravity; at 1 g both
    /// are exactly 1.0 (Earth's fingerprints can't move). The depth window never shrinks; the waves' wire gravity is
    /// exactly 1 g at 1 g or off. `factor_at_g` gives the very numbers `factor` does.
    #[test]
    fn s2_rows_follow_their_law_only_when_on() {
        let rows = [
            WAVES,
            WAVE_KICK,
            SPLASH_SPEED,
            SPLASH_DEPTH,
            LONE_DRIP,
            OWN_SPLASH,
            WATER_TOWER,
        ];
        let earth = Tuning::default().gravity_planet();
        for row in rows {
            assert!(LAWS.contains(&row), "{} is in the table", row.system);
            assert!(matches!(row.follows, Follows::Setting(_)), "{}", row.system);
            assert_eq!(earth.scale_when(&row, true).to_bits(), 1.0f64.to_bits());
            for g in SWEEP {
                let here = at(g).gravity_planet();
                assert_eq!(here.scale_when(&row, false).to_bits(), 1.0f64.to_bits());
                assert_eq!(here.scale_when(&row, true), here.factor(row.law));
                assert_eq!(factor_at_g(row.law, g), here.factor(row.law), "{g}");
                assert!(here.splash_depth_factor(true) >= 1.0);
            }
        }
        let moon = at(0.16).gravity_planet();
        assert!((moon.scale_when(&SPLASH_SPEED, true) - 0.4).abs() < 1e-12);
        assert!((moon.scale_when(&WATER_TOWER, true) - 2.5).abs() < 1e-12);
        assert_eq!(
            moon.splash_depth_factor(true),
            1.0,
            "a light world keeps the window"
        );
        assert_eq!(at(4.0).gravity_planet().splash_depth_factor(true), 2.0);
        assert_eq!(earth.waves_g_wire(true), sa_net::WAVE_G_ONE);
        assert_eq!(moon.waves_g_wire(false), sa_net::WAVE_G_ONE);
        assert_eq!(moon.waves_g_wire(true), sa_net::wave_g_to_wire(0.16));
    }
}
