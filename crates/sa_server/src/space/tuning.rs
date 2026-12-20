//! # The F5 Space tab's numbers (Spike 1 M1, plan G-0022 part A2)
//!
//! **What it's for.** Every world setting about flying to space lives here, in one struct inside the server's
//! [`Tuning`] (`tuning.space`), so it can change live from the F5 **Space** tab (`DebugCmd::Space(SpaceCmd)`) and is
//! saved with the world. The planet's shape (where its average ground is, its ring radius) isn't a setting: it comes
//! from the world's size ([`PlanetShape`], kept in `tuning.planet`).
//!
//! ```text
//!  F5 Space tab ──DebugCmd::Space(cmd) or Set──► Tuning::apply ──► the settings table (rows in
//!                                                 `tuning_table/space.rs`, ranges there) ──► tuning.space.*
//!  everyone who needs gravity ──► Tuning::gravity_px_at(y) ──► Tuning::ring() (this file) ──► space/ring.rs
//! ```
//!
//! The defaults are P-0013's (Hearty accepted them; A-0018): hold height 1,000 px, distance² fading, orbit maths on,
//! the edge of space at 1,600 px, the lost-above line at 20,000 px. The air and heat numbers are used from slice C
//! on; until then they're stored and shown but change nothing.

use super::flight_model::FlightRule;
use super::ring::{Fade, PlanetShape, Ring};
use crate::physics::RingRule;
use crate::tuning::Tuning;
use sa_net::{
    DragOn, ExitRule, FlightModel, GravityFade, LostToSpace, ReentryHeat, SidewaysPush,
    SubstepsFrom, ThrustReference,
};

/// The F5 Space tab. Saved with the world as part of [`Tuning`], so `#[serde(default)]` like it: a save from before
/// M1 loads with these defaults. Heights are px above the average ground.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SpaceTuning {
    /// Where gravity starts to fade (px above the average ground). Below it, the planet's full gravity; above it,
    /// less and less, so orbits are possible. 0 to 4,000; default 2,500 (flight track, G-0027 C: Hearty's I-0137
    /// "we need more space between the planet and space"; Spike 1's was 1,000).
    pub hold_height_px: f64,
    /// How gravity fades above the hold height: distance² (default, a real planet), a straight line, or ⚠ never
    /// (no orbits, you can't escape).
    pub gravity_fade: GravityFade,
    /// Straight-line fading only: how far above the hold height gravity reaches 0 (px). 1,000 to 20,000; default
    /// 6,000.
    pub straight_fade_px: f64,
    /// Orbit maths (stored angular momentum and the ring push) on pieces: on (default). ⚠ Off: going sideways fast
    /// never makes an orbit; pieces fly as in Spike 0.
    pub orbit_maths: bool,
    /// How a sideways push (thrust; from slice C drag) changes a piece's speed high up: scaled by R ÷ (R + h)
    /// (default, energy-consistent) or ⚠ raw (launches ~10% quicker, but orbits can gain or lose energy).
    pub sideways_push: SidewaysPush,
    /// The edge of space (px above the average ground): no air, drag or heat above it, and you can't get out of a
    /// ship above it. 0 to 8,000; default 4,000 (flight track G-0027 C, × 2.5; was 1,600).
    pub atmosphere_top_px: f64,
    /// (Slice C.) How fast the air thins with height: its density is e^(−h ÷ this). 50 to 2,000 px; default 1,000
    /// (flight track G-0027 C, × 2.5; was 400).
    pub scale_height_px: f64,
    /// (Slice C.) Air drag, × the default: 1 = the M5 ship falls at 600 px/s at the ground; 0 = no air (Spike 0).
    /// 0 to 3.
    pub air_drag: f64,
    /// Which pieces feel air drag: ships (default; a crate in the hold is shielded by the hull) or every piece. WHY
    /// ships only by default (C4, run 2): with drag on falling rock too, the lowest-hold-line stress test
    /// (`scale_review_tests`) lost one piece out of the bottom of the world (drag 1×; 0.5× and 2× didn't): drag changes
    /// rock's paths enough to find that old tunnelling weakness.
    pub drag_on: DragOn,
    /// (Slice C.) Re-entry heat: a glow and a gauge (default), or off. Never damages anything yet.
    pub reentry_heat: ReentryHeat,
    /// (Slice C.) How fast ships heat up, × the default (1 = the reference dip peaks at 70%). 0 to 5.
    pub heat_rate: f64,
    /// Slower than this (px/s), no heating. 0 to 1,500; default 650. WHY 650, not the plan's 450 (run 2, measured):
    /// the tiny ship falls at 600 px/s at the ground (air drag 1×), and with 450 a long fall at that speed heated it
    /// to ~60% (the same glow as coming back from orbit). Above 600, only real re-entry speeds heat.
    pub heat_from_speed: f64,
    /// (Slice C.) How fast a hot ship cools: this share of its heat per second. 0.05 to 2; default 0.3.
    pub cool_rate: f64,
    /// What a ship's thrust (F5 Ship tab, "1.3") is a multiple of: its weight on THIS planet's ground (default;
    /// 1.3 lifts off with 30% to spare anywhere) or its weight at 1 g (Spike 0; the same on a 1 g planet).
    pub thrust_reference: ThrustReference,
    /// Thrust above the edge of space, × this (a launch brake to try in the slider session). 0.1 to 1; 1 = no brake
    /// (default).
    pub thrust_in_space: f64,
    /// The lost-above line (px above the average ground): a piece nobody rides that climbs past it is frozen there
    /// and counted; a ridden ship meets a ceiling there (its upward speed is taken away; the rider keeps control).
    /// ⚠ Low: ridden ships hit the ceiling sooner. 4,000 to 100,000; default 20,000.
    pub lost_above_px: f64,
    /// (Slice C.) Where E may get you out of a ship: anywhere below the edge of space (default; you fall to the
    /// ground) or only inside the world (Spike 0).
    pub exit_rule: ExitRule,
    /// What happens to a piece nobody rides that flies past the lost-above line: **driftmail** (default, Hearty's
    /// I-0104 option 1: it's written as one small file into `outbox/` next to `saves/` and leaves the world, with a
    /// ledger line "exported") or kept frozen at the line (run 1's rule). `space/driftmail.rs`.
    pub lost_to_space: LostToSpace,
    /// Which pieces decide the physics step's substeps: only those that can hit something this tick (default;
    /// outside review PH-04, `physics/reach.rs`) or the fastest piece anywhere (Spike 0: one ship in orbit made a
    /// collapse elsewhere cost 2–3× its physics time).
    pub substeps_from: SubstepsFrom,
    // ---- Flight track run 1 (plan G-0027): appended, so saves and presets from before load with the defaults ----
    /// How a SHIP flies above the edge of space (part A, Hearty's I-0121): m1a real orbit (default, today), m1b hover
    /// ⚠ (no weight, no ring push: stop anywhere) or m1c level hold (the ring push never more than the weight: speed
    /// holds your height, never climbs you). Only ships and the crates in their holds; below the edge of space all
    /// three are the same. `space/flight_model.rs`.
    pub flight_model: FlightModel,
    /// Landing helpers (part D, Hearty's I-0138: "both, weak, as a spike setting for testing"): off (default: hard
    /// landings stay, as Hearty wants for a home-made thruster on a platform) or on. On, a RIDDEN ship inside the air
    /// and close to the ground below it falls slower and is nudged upright. No fuel yet. `ship/landing_assist.rs`.
    pub landing_assist: bool,
    /// Landing helpers: how close to the ground below (px, from the ship's lowest point) they start. 0 to 1,000;
    /// default 150.
    pub landing_assist_height_px: f64,
    /// Landing helpers: the share of the ship's weight they can cancel while it falls (0 to 1; default 0.3, weak).
    /// Never more than the fall itself, so they slow a fall and never lift the ship.
    pub landing_assist_lift: f64,
    /// Landing helpers: how hard they turn the ship upright (a spring, rad/s² for each radian off upright; 0 to 20;
    /// default 2, weak: the tilt keys turn at 6). Your own steering is always stronger.
    pub landing_assist_level: f64,
}

impl Default for SpaceTuning {
    fn default() -> Self {
        SpaceTuning {
            hold_height_px: 2500.0, // flight track (G-0027 C, I-0137): × 2.5, was 1,000
            gravity_fade: GravityFade::DistanceSquared,
            straight_fade_px: 6000.0,
            orbit_maths: true,
            sideways_push: SidewaysPush::Scaled,
            atmosphere_top_px: 4000.0, // flight track (G-0027 C): was 1,600
            scale_height_px: 1000.0,   // flight track (G-0027 C): was 400
            air_drag: 1.0,
            drag_on: DragOn::ShipsOnly,
            reentry_heat: ReentryHeat::GlowAndGauge,
            heat_rate: 1.0,
            heat_from_speed: 650.0,
            cool_rate: 0.3,
            thrust_reference: ThrustReference::Planet,
            thrust_in_space: 1.0,
            lost_above_px: 20_000.0,
            exit_rule: ExitRule::BelowEdgeOfSpace,
            lost_to_space: LostToSpace::Driftmail,
            substeps_from: SubstepsFrom::CanHitSomething,
            flight_model: FlightModel::RealOrbit,
            landing_assist: false,
            landing_assist_height_px: 150.0,
            landing_assist_lift: 0.3,
            landing_assist_level: 2.0,
        }
    }
}

impl SpaceTuning {
    /// These settings with Spike 1's atmosphere (hold height 1,000, edge of space 1,600, scale height 400): the
    /// defaults before the flight track's taller one (plan G-0027 part C). Tests that measured orbits, heat or air
    /// with those heights pin them, so they keep testing what they tested (the same three numbers as
    /// `presets/spike1-defaults.ron`, which the scripts and sky / orbit scenarios use).
    pub fn with_spike1_atmosphere(self) -> SpaceTuning {
        SpaceTuning {
            hold_height_px: 1000.0,
            atmosphere_top_px: 1600.0,
            scale_height_px: 400.0,
            ..self
        }
    }
}

impl Tuning {
    /// This planet as orbit maths sees it: its shape (from the world size), its gravity up to the hold height (1 g ×
    /// `planet_g`, the same product Spike 0 used, so gravity below the hold height is bit for bit unchanged) and how
    /// it fades above.
    pub fn ring(&self) -> Ring {
        let fade = match self.space.gravity_fade {
            GravityFade::DistanceSquared => Fade::DistanceSquared,
            GravityFade::StraightLine => Fade::Straight(self.space.straight_fade_px),
            GravityFade::NeverFades => Fade::Never,
        };
        Ring::new(
            self.planet,
            self.gravity * self.planet_g,
            self.space.hold_height_px,
            fade,
        )
    }

    /// What a ship's thrust number multiplies, as an acceleration (px/s²), for a ship at world y: its weight on this
    /// planet's average ground (or at 1 g, with `thrust_reference` = 1 g), × `thrust_in_space` above the edge of
    /// space (part A4, V-0012 #12).
    pub fn thrust_weight_px(&self, y: f64) -> f64 {
        let ring = self.ring();
        let weight = match self.space.thrust_reference {
            ThrustReference::Planet => ring.gravity(0.0),
            ThrustReference::OneG => self.gravity,
        };
        if ring.height(y) > self.space.atmosphere_top_px {
            weight * self.space.thrust_in_space
        } else {
            weight
        }
    }

    /// The lost-above line's world y (px, y down; negative = above the world's top edge).
    pub fn lost_above_y(&self) -> f64 {
        self.planet.ground_y_px - self.space.lost_above_px
    }

    /// C6 (V-0012 #4): may a player get out of a ship with the top of their box at world y? Below the edge of space
    /// (default: you fall to the ground), or with `exit_rule` = inside the world only, at y ≥ 0 (Spike 0). The client
    /// asks the same question for its "Can't get out" hint, so nothing is sent for it.
    pub fn can_leave_at(&self, y: f64) -> bool {
        match self.space.exit_rule {
            ExitRule::BelowEdgeOfSpace => self.ring().height(y) < self.space.atmosphere_top_px,
            ExitRule::InsideWorld => y >= 0.0,
        }
    }

    /// The ring rule the physics step uses on pieces (B1, `physics/ring.rs`): this planet's ring and how sideways
    /// pushes count; None with orbit maths off (pieces fly as in Spike 0).
    pub(crate) fn ring_rule(&self) -> Option<RingRule> {
        self.space.orbit_maths.then(|| RingRule {
            ring: self.ring(),
            scaled: self.space.sideways_push == SidewaysPush::Scaled,
        })
    }

    /// Flight track (G-0027 A): how ships fly above the edge of space this step (`space/flight_model.rs`).
    pub(crate) fn flight_rule(&self) -> FlightRule {
        FlightRule {
            model: self.space.flight_model,
            ring: self.ring(),
            edge_px: self.space.atmosphere_top_px,
        }
    }

    /// Set the planet's shape from its world size (the server does this for every new or loaded world, a guest after
    /// decoding the host's `Tuning`: it isn't saved or sent, because it always comes from the world).
    pub fn set_planet(&mut self, size: sa_world::WorldSize) {
        self.planet = PlanetShape::of(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{DebugCmd, SpaceCmd};
    use sa_world::WorldSize;

    /// Every Space setting: its default, its clamps at both ends, and the setting surviving a RON round trip (how the
    /// world saves it).
    #[test]
    fn every_space_setting_has_its_default_clamps_and_round_trips() {
        let mut t = Tuning::default();
        assert_eq!(t.space, SpaceTuning::default());
        let s = t.space;
        // Flight track (G-0027 C, Hearty's I-0137): the taller atmosphere, × 2.5 (Spike 1 had 1,000 / 1,600 / 400).
        assert_eq!((s.hold_height_px, s.straight_fade_px), (2500.0, 6000.0));
        assert_eq!((s.atmosphere_top_px, s.scale_height_px), (4000.0, 1000.0));
        assert_eq!(
            (s.air_drag, s.heat_rate, s.heat_from_speed, s.cool_rate),
            (1.0, 1.0, 650.0, 0.3)
        );
        assert_eq!((s.thrust_in_space, s.lost_above_px), (1.0, 20_000.0));
        assert!(s.orbit_maths);
        assert_eq!(s.gravity_fade, GravityFade::DistanceSquared);
        assert_eq!(s.thrust_reference, ThrustReference::Planet);
        assert_eq!(s.drag_on, DragOn::ShipsOnly);
        assert_eq!(s.lost_to_space, LostToSpace::Driftmail);
        assert_eq!(s.substeps_from, SubstepsFrom::CanHitSomething);
        // Too low, then too high: each lands on its range's end.
        let low = [
            SpaceCmd::HoldHeight(-1.0),
            SpaceCmd::StraightFadePx(0.0),
            SpaceCmd::AtmosphereTop(-5.0),
            SpaceCmd::ScaleHeight(0.0),
            SpaceCmd::AirDrag(-1.0),
            SpaceCmd::HeatRate(-1.0),
            SpaceCmd::HeatFromSpeed(-1.0),
            SpaceCmd::CoolRate(0.0),
            SpaceCmd::ThrustInSpace(0.0),
            SpaceCmd::LostAbove(0.0),
        ];
        for c in low {
            t.apply(DebugCmd::Space(c));
        }
        let s = t.space;
        assert_eq!(
            (s.hold_height_px, s.straight_fade_px, s.atmosphere_top_px),
            (0.0, 1000.0, 0.0)
        );
        assert_eq!(
            (s.scale_height_px, s.air_drag, s.heat_rate),
            (50.0, 0.0, 0.0)
        );
        assert_eq!(
            (s.heat_from_speed, s.cool_rate, s.thrust_in_space),
            (0.0, 0.05, 0.1)
        );
        assert_eq!(s.lost_above_px, 4000.0);
        let high = [
            SpaceCmd::HoldHeight(1e9),
            SpaceCmd::StraightFadePx(1e9),
            SpaceCmd::AtmosphereTop(1e9),
            SpaceCmd::ScaleHeight(1e9),
            SpaceCmd::AirDrag(1e9),
            SpaceCmd::HeatRate(1e9),
            SpaceCmd::HeatFromSpeed(1e9),
            SpaceCmd::CoolRate(1e9),
            SpaceCmd::ThrustInSpace(1e9),
            SpaceCmd::LostAbove(1e9),
            SpaceCmd::GravityFade(GravityFade::StraightLine),
            SpaceCmd::OrbitMaths(false),
            SpaceCmd::SidewaysPush(SidewaysPush::Raw),
            SpaceCmd::DragOn(DragOn::EveryPiece),
            SpaceCmd::ReentryHeat(ReentryHeat::Off),
            SpaceCmd::ThrustReference(ThrustReference::OneG),
            SpaceCmd::ExitRule(ExitRule::InsideWorld),
            SpaceCmd::LostToSpace(LostToSpace::KeepFrozen),
            SpaceCmd::SubstepsFrom(SubstepsFrom::FastestAnywhere),
            SpaceCmd::SetOrbit(2000.0, 3756.0), // an action: changes no setting
        ];
        for c in high {
            t.apply(DebugCmd::Space(c));
        }
        let s = t.space;
        assert_eq!(s.drag_on, DragOn::EveryPiece);
        assert_eq!(s.lost_to_space, LostToSpace::KeepFrozen);
        assert_eq!(s.substeps_from, SubstepsFrom::FastestAnywhere);
        assert_eq!(
            (s.hold_height_px, s.straight_fade_px, s.atmosphere_top_px),
            (4000.0, 20_000.0, 8000.0)
        );
        assert_eq!(
            (s.scale_height_px, s.air_drag, s.heat_rate),
            (2000.0, 3.0, 5.0)
        );
        assert_eq!(
            (s.heat_from_speed, s.cool_rate, s.thrust_in_space),
            (1500.0, 2.0, 1.0)
        );
        assert_eq!(s.lost_above_px, 100_000.0);
        assert!(!s.orbit_maths);
        // RON round trip (the save's tuning text), every choice kept.
        let text = ron::to_string(&t).unwrap();
        let back: Tuning = ron::from_str(&text).unwrap();
        assert_eq!(back.space, t.space);
    }

    /// A save from before M1 has no `space`: it loads with the defaults. Scripts name the commands in RON.
    #[test]
    fn a_save_without_space_loads_the_defaults_and_scripts_name_the_commands() {
        let old: Tuning = ron::from_str("(planet_g: 0.5)").unwrap();
        assert_eq!(old.space, SpaceTuning::default());
        let c: SpaceCmd = ron::from_str("SetOrbit(2000.0, 3756.0)").unwrap();
        assert_eq!(c, SpaceCmd::SetOrbit(2000.0, 3756.0));
        let c: DebugCmd = ron::from_str("Space(GravityFade(NeverFades))").unwrap();
        assert_eq!(
            c,
            DebugCmd::Space(SpaceCmd::GravityFade(GravityFade::NeverFades))
        );
    }

    /// V-0012 #22's "round trip per new key": a guest decodes the host's `Tuning` from its bytes (`ServerMsg::Tuning`)
    /// and sets the planet's shape from its own copy of the world; its `gravity_px_at` then agrees with the host's
    /// at every height, for every fade shape.
    #[test]
    fn a_guest_decoded_tuning_gives_the_same_gravity_as_the_host() {
        let size = WorldSize::SPIKE0;
        for fade in GravityFade::ALL {
            let mut host = Tuning::default();
            host.set_planet(size);
            host.apply(DebugCmd::Gravity(0.38));
            host.apply(DebugCmd::Space(SpaceCmd::GravityFade(fade)));
            host.apply(DebugCmd::Space(SpaceCmd::HoldHeight(700.0)));
            let bytes = sa_net::codec::to_bytes(&host);
            let mut guest: Tuning = sa_net::codec::from_bytes(&bytes).unwrap();
            guest.set_planet(size);
            assert_eq!(guest, host, "{fade:?}");
            for y in [600.0, 0.0, -86.0, -1000.0, -5000.0, -30_000.0] {
                assert_eq!(
                    guest.gravity_px_at(y).to_bits(),
                    host.gravity_px_at(y).to_bits()
                );
            }
        }
    }
}
