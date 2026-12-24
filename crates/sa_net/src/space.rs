//! # Spike 1 M1 "Up and away": the space settings the debug panel sends (plan G-0022)
//!
//! **What it's for.** M1 lets the M5 ship fly from the pad into a real orbit and back. Every number about that
//! (where gravity starts to fade, the edge of space, air, heat, the lost-above line) is a world setting the server
//! owns, so the F5 **Space** tab changes it with [`crate::DebugCmd::Space`]`(`[`SpaceCmd`]`)`, exactly like the Ship
//! tab's `DebugCmd::Ship`. This file holds that command and its choice types; the numbers themselves, their ranges
//! and their help text live in `sa_server`'s `space/tuning.rs`.
//!
//! ```text
//!  F5 Space tab / a script's Debug(Space(...)) ──DebugCmd::Space(SpaceCmd)──► server
//!     a setting (HoldHeight, OrbitMaths…)  ──► Tuning::apply_space ──► tuning.space.*
//!     an action (SetOrbit, PlaceShip)      ──► the server moves a ship (sa_server space/actions.rs)
//! ```
//!
//! Heights are px ABOVE the average ground (up +), unlike world y, which points down. A script writes, for example,
//! `Debug(Space(HoldHeight(1000.0)))`, `Debug(Space(OrbitMaths(false)))` or `Debug(Space(SetOrbit(2000.0, 3756.0)))`.

use serde::{Deserialize, Serialize};

/// How gravity fades above the hold height (`space.gravity_fade`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GravityFade {
    /// Like a real planet (default): g × ((R + hold) ÷ (R + h))², so it's a quarter where the distance from the
    /// planet's middle doubles. Orbits are real Kepler ellipses.
    #[default]
    DistanceSquared,
    /// Straight down to nothing at `straight_fade_px` above the hold height (simpler to feel; orbits still close).
    StraightLine,
    /// ⚠ Never fades (Spike 0): the same pull however high you go, so there are no orbits and no escape.
    NeverFades,
}

/// How a sideways push (thrust, drag) changes a piece's speed round the planet (`space.sideways_push`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SidewaysPush {
    /// Like a real ring planet (default): high up, a sideways push changes the ground speed by only R ÷ (R + h) of
    /// itself, so orbits keep their energy.
    #[default]
    Scaled,
    /// ⚠ Raw (easier): the push changes the ground speed in full. Launches are about 10% quicker, but thrusting
    /// sideways and back can gain or lose orbital energy.
    Raw,
}

/// Which pieces feel air drag (`space.drag_on`; slice C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DragOn {
    /// Every piece: ships, crates and falling rock.
    EveryPiece,
    /// Only ships (default since run 2's regression check, C4: with drag on every piece, one piece of the
    /// lowest-hold-line stress test fell out of the bottom of the world). Run 3: a crate in a hold is slowed WITH its
    /// ship, as one (else the braked hull and the unbraked crate tipped the ship); falling rock flies as in Spike 0.
    #[default]
    ShipsOnly,
}

/// What re-entry heat does (`space.reentry_heat`; slice C). Damage comes after Hearty's try-it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReentryHeat {
    /// No heat at all.
    Off,
    /// A hot ship glows and the rider sees a heat gauge (default). Never damages anything.
    #[default]
    GlowAndGauge,
}

/// What a ship's thrust is a multiple of (`space.thrust_reference`, V-0012 #12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThrustReference {
    /// The ship's weight on THIS planet's ground (default): 1.3 lifts off with 30% to spare on any planet.
    #[default]
    Planet,
    /// Its weight at 1 g (Spike 0): on a light planet the same thrust is much stronger, on a heavy one too weak.
    OneG,
}

/// Where E may get you out of a ship (`space.exit_rule`; slice C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExitRule {
    /// Anywhere below the edge of space (default): you fall to the ground. Above it E is refused.
    #[default]
    BelowEdgeOfSpace,
    /// Only inside the world (below its top edge, y ≥ 0), as in Spike 0.
    InsideWorld,
}

/// What happens to a piece nobody rides that flies past the lost-above line (`space.lost_to_space`; Hearty's
/// I-0104 option 1, "driftmail").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LostToSpace {
    /// Driftmail (default): it's written as one small file into the `outbox/` folder next to `saves/` (its pixels by
    /// material name, where it came from, when, how fast) and leaves the world. Reading those files back into a
    /// world comes later.
    #[default]
    Driftmail,
    /// It's frozen at the line for ever and counted (run 1's rule).
    KeepFrozen,
}

/// Which pieces decide how many substeps a tick's physics step is split into (`space.substeps_from`; outside
/// review PH-04).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubstepsFrom {
    /// Only pieces that can hit something this tick (default): a ship alone in the sky doesn't make a collapse on the
    /// far side of the planet cost 3× its physics time.
    #[default]
    CanHitSomething,
    /// The fastest piece anywhere (Spike 0): one fast piece makes every piece step 2–4 times a tick.
    FastestAnywhere,
}

/// The F5 **Space** tab (Spike 1 M1). Sent as `DebugCmd::Space(...)`. Settings are clamped to their ranges by the
/// server (`sa_server` `space/tuning.rs` has the full help text); the last two are actions, not settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum SpaceCmd {
    /// Height (px above the average ground) where gravity starts to fade (0–4,000; default 1,000).
    HoldHeight(f64),
    /// How gravity fades above the hold height.
    GravityFade(GravityFade),
    /// Straight-line fade only: how far above the hold height gravity reaches 0 (1,000–20,000 px; default 6,000).
    StraightFadePx(f64),
    /// Orbit maths on (default) or off (⚠ going sideways fast never makes an orbit).
    OrbitMaths(bool),
    /// How a sideways push counts high up (scaled, default; or raw ⚠).
    SidewaysPush(SidewaysPush),
    /// The edge of space (px above the average ground; 0–8,000; default 1,600): no air, drag or heat above it.
    AtmosphereTop(f64),
    /// How fast the air thins: its scale height in px (50–2,000; default 400). Slice C.
    ScaleHeight(f64),
    /// Air drag, × the default (0–3; 1 = the M5 ship falls at 600 px/s at the ground; 0 = Spike 0). Slice C.
    AirDrag(f64),
    /// Which pieces feel air drag. Slice C.
    DragOn(DragOn),
    /// Re-entry heat: off, or glow + gauge (default). Slice C.
    ReentryHeat(ReentryHeat),
    /// How fast ships heat up, × the default (0–5). Slice C.
    HeatRate(f64),
    /// Slower than this (px/s), no heating (0–1,500; default 650, run 2). Slice C.
    HeatFromSpeed(f64),
    /// How fast a hot ship cools, per second (0.05–2; default 0.3). Slice C.
    CoolRate(f64),
    /// What a ship's thrust is a multiple of: its weight on this planet (default) or at 1 g (Spike 0).
    ThrustReference(ThrustReference),
    /// Thrust above the edge of space, × (0.1–1; 1 = no brake).
    ThrustInSpace(f64),
    /// The lost-above line, px above the average ground (4,000–100,000; default 20,000).
    LostAbove(f64),
    /// Where E may get you out of a ship. Slice C.
    ExitRule(ExitRule),
    /// What happens to a piece nobody rides past the lost-above line: driftmail (default) or kept frozen.
    LostToSpace(LostToSpace),
    /// Which pieces decide the physics substeps: those that can hit something (default) or the fastest anywhere.
    SubstepsFrom(SubstepsFrom),
    // ---- Actions (like `SimStep`: the server does something once; nothing is stored) ----
    /// Put the ship you ride (else the scenario's first ship) on the orbit whose lowest and highest points are
    /// these heights (px above the average ground), at its x: at the lowest point, moving right, upright; its crate
    /// and rider go with it. `SetOrbit(h, h)` = a circular orbit.
    SetOrbit(f64, f64),
    /// Put that ship at this height (px above the average ground) at its x, upright, moving at (vx, vy) px/s
    /// (y DOWN +, as everywhere in world pixels).
    PlaceShip(f64, f64, f64),
    /// Spike 1 bridge run 3 (L3): put the newest loose rock (debris piece) on the orbit whose lowest and highest
    /// points are these heights, like `SetOrbit` does a ship: at its x, at the lowest point, moving right, level.
    /// For wreckage scripts (`wreck-keeps-orbiting`).
    OrbitWreck(f64, f64),
    /// Ship tests S4: push that ship steadily at (gx, gy) × the gravity where it is (y DOWN +) for this many ticks,
    /// as if the whole ship and what it carries were speeding up evenly (the push turns nothing). For scripts:
    /// `ShipAccel(-3.0, -1.0, 20)` = a 3 g brake on a ship flying right, held up meanwhile.
    ShipAccel(f64, f64, u32),
}

impl SpaceCmd {
    /// Is this an action the server carries out (true), rather than a setting it stores (false)?
    pub fn is_action(&self) -> bool {
        matches!(
            self,
            SpaceCmd::SetOrbit(..)
                | SpaceCmd::PlaceShip(..)
                | SpaceCmd::OrbitWreck(..)
                | SpaceCmd::ShipAccel(..)
        )
    }
}

impl GravityFade {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            GravityFade::DistanceSquared => "distance²",
            GravityFade::StraightLine => "straight line",
            GravityFade::NeverFades => "never fades ⚠",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [GravityFade; 3] = [
        GravityFade::DistanceSquared,
        GravityFade::StraightLine,
        GravityFade::NeverFades,
    ];
}

impl ThrustReference {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            ThrustReference::Planet => "× weight on this planet",
            ThrustReference::OneG => "× weight at 1 g (Spike 0)",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [ThrustReference; 2] = [ThrustReference::Planet, ThrustReference::OneG];
}

impl SidewaysPush {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            SidewaysPush::Scaled => "scaled (R ÷ (R + h))",
            SidewaysPush::Raw => "raw (easier) ⚠",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [SidewaysPush; 2] = [SidewaysPush::Scaled, SidewaysPush::Raw];
}

impl DragOn {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            DragOn::EveryPiece => "every piece",
            DragOn::ShipsOnly => "ships only",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [DragOn; 2] = [DragOn::ShipsOnly, DragOn::EveryPiece];
}

impl ReentryHeat {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            ReentryHeat::Off => "off",
            ReentryHeat::GlowAndGauge => "glow + gauge",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [ReentryHeat; 2] = [ReentryHeat::GlowAndGauge, ReentryHeat::Off];
}

impl ExitRule {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            ExitRule::BelowEdgeOfSpace => "below the edge of space",
            ExitRule::InsideWorld => "inside the world only (Spike 0)",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [ExitRule; 2] = [ExitRule::BelowEdgeOfSpace, ExitRule::InsideWorld];
}

impl LostToSpace {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            LostToSpace::Driftmail => "driftmail (to outbox/)",
            LostToSpace::KeepFrozen => "keep frozen at the line",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [LostToSpace; 2] = [LostToSpace::Driftmail, LostToSpace::KeepFrozen];
}

impl SubstepsFrom {
    /// The name used in the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            SubstepsFrom::CanHitSomething => "pieces that can hit something",
            SubstepsFrom::FastestAnywhere => "fastest piece anywhere (Spike 0)",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [SubstepsFrom; 2] =
        [SubstepsFrom::CanHitSomething, SubstepsFrom::FastestAnywhere];
}

/// How a SHIP flies above the edge of space (`space.flight_model`; flight track, plan G-0027 part A, Hearty's idea
/// I-0121). Below the edge of space every model is the same (normal gravity and air), and loose pieces (debris,
/// crates, sky sand, wreckage) always follow real orbits whatever this says. A crate in a ship's hold follows its
/// ship's model (`sa_server` `space/flight_model.rs` says why). Set through `DebugCmd::Set` (no legacy command).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlightModel {
    /// m1a, real orbits (default, Spike 1 M1): weight pulls you down and going sideways fast pushes you up (the ring
    /// push), so speed holds you up and climbs you; brake and you fall.
    #[default]
    RealOrbit,
    /// m1b, hover ⚠: no weight and no ring push on the ship. Thrust only: stop anywhere and look down at the world.
    /// Orbits stop mattering for your ship; drifting things will leave you behind.
    Hover,
    /// m1c, level hold: weight stays, but the ring push is never more than the weight, so enough sideways speed holds
    /// your height exactly and never climbs you; slower, you fall.
    LevelHold,
}

impl crate::tune::Choices for FlightModel {
    const CHOICES: &'static [Self] = &[
        FlightModel::RealOrbit,
        FlightModel::Hover,
        FlightModel::LevelHold,
    ];
    fn label(self) -> &'static str {
        match self {
            FlightModel::RealOrbit => "m1a real orbit",
            FlightModel::Hover => "m1b hover (!)",
            FlightModel::LevelHold => "m1c level hold",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_actions() {
        assert_eq!(GravityFade::default(), GravityFade::DistanceSquared);
        assert_eq!(ThrustReference::default(), ThrustReference::Planet);
        assert_eq!(SidewaysPush::default(), SidewaysPush::Scaled);
        assert!(SpaceCmd::SetOrbit(2000.0, 3756.0).is_action());
        assert!(SpaceCmd::PlaceShip(900.0, 0.0, 0.0).is_action());
        assert!(!SpaceCmd::HoldHeight(1000.0).is_action());
        // (Scripts name these in RON: `sa_server` `space/tuning.rs` tests reading them.)
    }
}
