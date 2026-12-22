//! The F5 **Space** tab's settings: flying to space (Spike 1 M1, G-0022; `space/tuning.rs`). Ranges = the old clamps
//! exactly. Heights are px above the average ground. Five are seeded from your `space.*` settings.

use super::{TuningRow, choice_row};
use sa_net::{
    DragOn, ExitRule, FlightModel, GravityFade, LostToSpace, ReentryHeat, SidewaysPush,
    SkyBlocksHold, SkySandGravity, SubstepsFrom, ThrustReference,
};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = gravity();
    rows.extend(air());
    rows.extend(ships());
    rows.extend(sky()); // Spike 1 bridge run 3 (L5)
    rows.extend(flight()); // flight track run 1 (G-0027 A and D)
    rows
}

/// Flight track run 1 (plan G-0027): how ships fly above the edge of space (part A) and the landing helpers (part D).
/// Set-only rows (no legacy command); placed by hand on the Space tab (`space_tab.rs` `flight_rows`).
fn flight() -> Vec<TuningRow> {
    vec![
        choice_row!("space.flight_model", FlightModel, space.flight_model)
            .label("ships in space fly (!) m1b")
            .help("How a ship flies above the edge of space. m1a real orbit (default): speed holds you up, more speed climbs you, brake and you fall. m1b hover: no weight, thrust only, stop anywhere and look down. m1c level hold: enough sideways speed holds your height but never climbs you. Below the edge of space all three are the same; loose pieces always orbit for real.")
            .risk("m1b: orbits stop mattering for your ship; drifting things will leave you behind"),
        TuningRow::switch("space.landing_assist", |t| &mut t.space.landing_assist)
            .label("landing helpers (test)")
            .help("Landing helpers, a spike test (off by default: hard landings stay). On, a ship you ride inside the air and close to the ground below it falls a little slower and is nudged upright. No fuel yet."),
        TuningRow::float("space.landing_assist_height_px", 0.0, 1000.0, |t| {
            &mut t.space.landing_assist_height_px
        })
        .label("helpers start below (px)")
        .help("How close to the ground below (px, from the ship's lowest point) the landing helpers start working."),
        TuningRow::float("space.landing_assist_lift", 0.0, 1.0, |t| &mut t.space.landing_assist_lift)
            .label("helpers cancel weight (share)")
            .help("The share of the ship's weight the landing helpers cancel while it falls (0.3 = weak). They only slow a fall; they never lift the ship."),
        TuningRow::float("space.landing_assist_level", 0.0, 20.0, |t| &mut t.space.landing_assist_level)
            .label("helpers level the ship (spring)")
            .help("How hard the landing helpers turn the ship upright (2 = weak; the tilt keys turn at 6, so your steering always wins)."),
    ]
}

/// Gravity: the hold height, how it fades, orbit maths and the sideways push.
fn gravity() -> Vec<TuningRow> {
    vec![
        TuningRow::float("space.hold_height_px", 0.0, 4000.0, |t| &mut t.space.hold_height_px)
            .label("gravity holds up to (px)")
            .help("Where gravity starts to fade (px above the average ground). Below it, full gravity; above it, less and less.")
            .legacy("Space(HoldHeight)"),
        choice_row!("space.gravity_fade", GravityFade, space.gravity_fade)
            .label("then it fades")
            .help("How gravity fades above the hold height: distance squared (a real planet, default) or a straight line.")
            .risk("never fades = the same pull however high: no orbits and no escape")
            .legacy("Space(GravityFade)"),
        TuningRow::float("space.straight_fade_px", 1000.0, 20_000.0, |t| &mut t.space.straight_fade_px)
            .label("straight line: gone after (px)")
            .help("Straight-line fading only: how far above the hold height gravity reaches 0 (px).")
            .legacy("Space(StraightFadePx)"),
        TuningRow::switch("space.orbit_maths", |t| &mut t.space.orbit_maths)
            .label("orbit maths (!) off: no orbits")
            .help("Orbit maths (the ring push and the sideways scaling) on pieces: on (default).")
            .risk("off: going sideways fast never makes an orbit; pieces fly as in Spike 0")
            .legacy("Space(OrbitMaths)"),
        choice_row!("space.sideways_push", SidewaysPush, space.sideways_push)
            .label("sideways push high up")
            .help("How a sideways push changes a piece's speed high up: scaled by R / (R + h) (default, keeps orbits' energy).")
            .risk("raw: launches are about 10% quicker, but orbits can gain or lose energy")
            .legacy("Space(SidewaysPush)"),
    ]
}

/// The air: the edge of space, how fast it thins, drag, and re-entry heat.
fn air() -> Vec<TuningRow> {
    vec![
        TuningRow::float("space.atmosphere_top_px", 0.0, 8000.0, |t| &mut t.space.atmosphere_top_px)
            .label("edge of space (px)")
            .help("The edge of space (px above the average ground): no air, drag or heat above it, and no getting out.")
            // M3 run 5b (finding 4): what a move costs, when blocks in the sky are below it.
            .risk("moving it while blocks in the sky are below it rebuilds what holds them up: a hitch each move")
            .legacy("Space(AtmosphereTop)"),
        TuningRow::float("space.scale_height_px", 50.0, 2000.0, |t| &mut t.space.scale_height_px)
            .label("air thins every (px)")
            .help("How fast the air thins with height: its density is e^(-h / this).")
            .legacy("Space(ScaleHeight)"),
        TuningRow::float("space.air_drag", 0.0, 3.0, |t| &mut t.space.air_drag)
            .label("air drag (x) 0 = none")
            .help("Air drag, times the default: 1 = the M5 ship falls at 600 px/s at the ground; 0 = no air (Spike 0).")
            .legacy("Space(AirDrag)"),
        choice_row!("space.drag_on", DragOn, space.drag_on)
            .label("drag slows (!) every piece")
            .help("Which pieces feel air drag: ships only (default; a crate in the hold slows with its ship) or every piece.")
            .risk("every piece: falling rock's paths change, and the lowest-hold-line stress test lost a piece")
            .legacy("Space(DragOn)")
            .yours("space.drag_on"),
        choice_row!("space.reentry_heat", ReentryHeat, space.reentry_heat)
            .label("re-entry heat")
            .help("Re-entry heat: a glow and a gauge (default), or off. It never damages anything yet.")
            .legacy("Space(ReentryHeat)")
            .yours("space.reentry_heat"),
        TuningRow::float("space.heat_rate", 0.0, 5.0, |t| &mut t.space.heat_rate)
            .label("heating (x)")
            .help("How fast ships heat up, times the default (1 = the reference dip peaks at 70%).")
            .legacy("Space(HeatRate)"),
        TuningRow::float("space.heat_from_speed", 0.0, 1500.0, |t| &mut t.space.heat_from_speed)
            .label("heats above (px/s)")
            .help("Slower than this (px/s), no heating. 650 so a long fall at 600 px/s doesn't glow.")
            .legacy("Space(HeatFromSpeed)"),
        TuningRow::float("space.cool_rate", 0.05, 2.0, |t| &mut t.space.cool_rate)
            .label("cools (share a second)")
            .help("How fast a hot ship cools: this share of its heat per second.")
            .legacy("Space(CoolRate)"),
    ]
}

/// Thrust, getting out, the lost-above line, driftmail and the substeps.
fn ships() -> Vec<TuningRow> {
    vec![
        choice_row!("space.thrust_reference", ThrustReference, space.thrust_reference)
            .label("thrust is")
            .help("What a ship's thrust is a multiple of: its weight on this planet's ground (default) or at 1 g (Spike 0).")
            .legacy("Space(ThrustReference)"),
        TuningRow::float("space.thrust_in_space", 0.1, 1.0, |t| &mut t.space.thrust_in_space)
            .label("thrust in space (x)")
            .help("Thrust above the edge of space, times this (a launch brake). 1 = no brake (default).")
            .legacy("Space(ThrustInSpace)"),
        choice_row!("space.exit_rule", ExitRule, space.exit_rule)
            .label("E gets you out")
            .help("Where E may get you out of a ship: anywhere below the edge of space (default) or only inside the world.")
            .legacy("Space(ExitRule)")
            .yours("space.exit_rule"),
        TuningRow::float("space.lost_above_px", 4000.0, 100_000.0, |t| &mut t.space.lost_above_px)
            .label("lost-above line (px) (!)")
            .help("The lost-above line (px above the average ground): pieces nobody rides leave there; ridden ships meet a ceiling.")
            .risk("low: ridden ships hit the ceiling sooner")
            .legacy("Space(LostAbove)"),
        choice_row!("space.lost_to_space", LostToSpace, space.lost_to_space)
            .label("past the line")
            .help("A piece nobody rides past the lost-above line: driftmail (a file in outbox/, default) or kept frozen there.")
            .legacy("Space(LostToSpace)")
            .yours("space.lost_to_space"),
        choice_row!("space.substeps_from", SubstepsFrom, space.substeps_from)
            .label("substeps from")
            .help("Which pieces decide the physics substeps: those that can hit something this tick (default) or the fastest anywhere.")
            .legacy("Space(SubstepsFrom)")
            .yours("space.substeps_from"),
    ]
}

/// The sky's world settings (Spike 1 bridge run 3, L5; `sky_tuning.rs`). No hand-placed widget: they appear on this
/// tab under "More". Adding one = a field in `SkyTuning` + a row here.
fn sky() -> Vec<TuningRow> {
    vec![
        choice_row!("sky.blocks_hold", SkyBlocksHold, sky.blocks_hold)
            .label("sky blocks hold (!) anywhere")
            .help("What holds blocks up in the sky: above the edge of space they stay where you leave them and below it they crumble as on the ground (default), or anywhere.")
            .risk("anywhere: blocks float in the air over the planet too, and nothing above the old top edge ever crumbles"),
        choice_row!("sky.sand_gravity", SkySandGravity, sky.sand_gravity)
            .label("sand in the sky falls at")
            .help("How fast loose sand, water and crumbs fall in the sky: at the gravity where they are (slow high up, default) or the planet's full gravity everywhere."),
        // Fix run 10c (E-0062). Appended: SkyTuning's last field.
        TuningRow::uint("sky.band_headroom_rows", 0, 64, |t| &mut t.sky.band_headroom_rows)
            .label("sky support headroom (rows) (!)")
            .help(
                "Chunk rows (64 px each) of air that support's sky band is built with above the highest block in the \
                 sky. Something rising through the sky (a flown boat's splash, a tower) then rebuilds the whole support \
                 grid once every this-many-plus-one rows instead of at every new row (about 20 ms each). Changes no \
                 answer, only how often the grid is rebuilt. 0 = a rebuild at every new row (the old way).",
            )
            .risk("high values make every rebuild a little slower (more rows of air to count); 0 = a rebuild at every new sky row"),
    ]
}
