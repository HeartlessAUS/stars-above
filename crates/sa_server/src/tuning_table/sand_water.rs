//! The F5 **Sand & water** tab's settings (see `tuning_table.rs` for what a row is). Ranges = the old clamps exactly.

use super::{After, TuningRow};
use crate::tuning::DISPLACE_LIFT_MAX_PX;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = simulation();
    rows.extend(swimming());
    rows.extend(held_sand());
    rows
}

/// Pause, speed and the fall and flow numbers.
fn simulation() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("sim_paused", |t| &mut t.sim_paused)
            .label("pause simulation")
            .help("Pause the sand and water simulation (the step button then runs one tick at a time).")
            .legacy("SimPause"),
        TuningRow::uint("sim_speed", 0, 4, |t| &mut t.sim_speed)
            .label("sim steps per tick")
            .help("Simulation steps per server tick: 0 = frozen, 1 = normal, up to 4 = fast-forward.")
            .legacy("SimSpeed"),
        TuningRow::int("sim.fall_px", 1, 16, |t| &mut t.sim.fall_px)
            .label("fall (px/tick at 1 g)")
            .help("How many pixels sand and water can fall in one tick on a 1 g planet.")
            .legacy("FallPx"),
        TuningRow::int("sim.water_spread", 0, 32, |t| &mut t.sim.water_spread)
            .label("water flow (px/tick)")
            .help("How many pixels water can flow sideways in one tick.")
            .legacy("WaterSpread"),
        TuningRow::int("sim.water_search_px", 0, 512, |t| &mut t.sim.water_search_px)
            .label("water looks (px)")
            .help("How far (px) a water surface looks sideways for a lower spot to flow to.")
            .legacy("WaterSearch"),
    ]
}

/// Swimming, leaving the water, and pushing water aside (Q-0014 B1, X-0017, G-0014).
fn swimming() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("swimming", |t| &mut t.swimming)
            .label("swimming (water slows; hold jump)")
            .help("More than half your box in water slows you down and holding jump swims up. Off = water does nothing to you.")
            .legacy("Swimming"),
        TuningRow::float("water_drag", 0.05, 1.0, |t| &mut t.water_drag)
            .label("water drag (x)")
            .help("In water, your run speed, gravity and top falling speed are multiplied by this (0.5 = half).")
            .legacy("WaterDrag"),
        TuningRow::float("swim_speed", 0.0, 600.0, |t| &mut t.swim_speed)
            .label("swim up (px/s)")
            .help("In water, holding jump swims up at this speed (px/s).")
            .legacy("SwimSpeed"),
        TuningRow::float("water_exit_jump", 0.0, 2.0, |t| &mut t.water_exit_jump)
            .label("exit jump (x a normal jump)")
            .help(
                "Leaving the water while swimming up, your upward speed is set to this times a jump, so every exit \
                 reaches the same height. 1 = a normal jump; 0 = you just bob out.",
            )
            .legacy("WaterExitJump"),
        TuningRow::switch("dunk_to_rearm", |t| &mut t.dunk_to_rearm)
            .label("dunk to re-arm the exit jump")
            .help(
                "On: after an exit jump, the next one only works once you've been fully under water or on dry ground; \
                 meanwhile jump at the surface treads water. Off: the old surface bobbing.",
            )
            .legacy("DunkToRearm"),
        TuningRow::switch("sim.water_displace", |t| &mut t.sim.water_displace)
            .label("push water (pools rise round you)")
            .help("On: players block water and push it aside, so pools rise round them. Off: water flows through you.")
            .legacy("WaterDisplace")
            .after(After::WakeWaterRoundPlayers),
        TuningRow::int("displace_lift_px", 1, DISPLACE_LIFT_MAX_PX, |t| &mut t.displace_lift_px)
            .label("push reach (px)")
            .help(
                "How far (px) a water pixel your body pushes aside may go to find room: up, down or sideways. At most \
                 256, because water with nowhere to go is looked for this far every tick.",
            )
            .legacy("DisplaceLiftPx"),
        TuningRow::switch("sim.water_follows_gravity", |t| &mut t.sim.water_follows_gravity)
            .label("water flow follows gravity")
            .help("On: water's sideways flow and levelling follow the planet's gravity. Off: the same speed everywhere.")
            .legacy("WaterFollowsGravity"),
    ]
}

/// Sand and the player (Q-0014 A and C) and the planet's held sand (Q-0019).
fn held_sand() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("sand_buries_player", |t| &mut t.sand_buries_player)
            .label("sand buries you (you must dig out)")
            .help(
                "Off (default): sand never traps you; your feet push it aside and you can always struggle up. On: sand \
                 acts like rock to your body, so you dig yourself out.",
            )
            .legacy("SandBuriesPlayer"),
        TuningRow::switch("placed_sand_falls", |t| &mut t.placed_sand_falls)
            .label("placed sand falls")
            .help("On: placed sand and gravel fall like loose sand. Off: placed powder stays put.")
            .legacy("PlacedSandFalls"),
        TuningRow::switch("held_sand", |t| &mut t.held_sand)
            .label("generated sand is fixed until disturbed")
            .help(
                "On: the planet's own sand is held like rock until a change comes near it. Switching it off lets every \
                 held pixel go at once (caves' sand ceilings fall); on again affects only new worlds.",
            )
            .legacy("HeldSand")
            .after(After::LetGoHeldSand),
        TuningRow::int("disturb_px", 0, 64, |t| &mut t.disturb_px)
            .label("disturb distance px (!) big = more falls")
            .help("How close (px, diagonals included) a change must come to held sand to let it go. 8 = one block.")
            .risk("big = digging near a sand pocket brings much more of it down at once")
            .legacy("DisturbPx"),
        TuningRow::switch("held_spreads", |t| &mut t.held_spreads)
            .label("loosening spreads with falling sand (!)")
            .help("Off (default): falling sand doesn't let more held sand go, so a dig drops only the sand near it.")
            .risk("on: every moving pixel counts as a change, so one dig can bring down a whole sand pocket")
            .legacy("HeldSpreads"),
    ]
}
