//! The F5 **Water** tab's settings (Spike 1 M2, G-0023; `water_tuning.rs`). Ranges = the old clamps exactly. Nine are
//! seeded from your `water.*` settings when a world starts. M3's floating settings sat here (under More) until M3 run
//! 6a gave them their own Floating tab (`tuning_table/floating.rs`).

use super::{TuningRow, choice_row};
use sa_net::{Choices, CurrentPush, LevellingSpeed, WaterModel, WavesPreset};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = levelling();
    rows.extend(falling());
    rows.extend(waves());
    rows.extend(currents());
    rows.extend(player_and_water()); // fix run 2 (G-0032): E-0007, I-0135
    rows.extend(gravity_follows()); // gravity everywhere S2 (G-0049)
    rows.extend(past_players()); // fix run 15 (E-0090)
    rows
}

/// Gravity everywhere S2 (G-0049): the water surface follows the planet's gravity (`gravity_here.rs`, the law
/// table's S2 rows). Set-only rows under More; slice S3 gathers every "follows gravity" row into one F5 group.
fn gravity_follows() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("water.waves_follow_gravity", |t| &mut t.water.waves_follow_gravity)
            .label("waves follow gravity (!)")
            .help("On (default): surface ripples roll slower on a light planet and faster on a heavy one (the springs pull back and spread × g, so a ripple runs at √g; the same everywhere at 1 g). Off: Earth's waves on every planet, as before gravity S2.")
            .risk("off: ripples on the Moon run as fast as on Earth"),
        TuningRow::switch("water.splashes_follow_gravity", |t| &mut t.water.splashes_follow_gravity)
            .label("splashes follow gravity")
            .help("On (default): the splash speed, the wave-kick speed, the lone-drip cap and the floating bodies' own-splash speed × √g, and on heavy planets the splash depth window × √g, so the same drop splashes about the same on every planet (exactly as before at 1 g). Off: Earth's numbers, so nothing splashes on the Moon or Mars and fast bodies throw fewer drops on heavy planets."),
    ]
}

/// Fix run 15 (E-0090): water flows through a player's body instead of standing against it. Set-only, appended.
fn past_players() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("sim.water_past_players", |t| &mut t.sim.water_past_players)
            .label("water flows past players (!)")
            .help("On (default): water stopped by your body flows through it to the open space on your other side when it would flow there anyway (falling on down, or levelling out), so you never hold water back like a wall (Hearty's raft: a column of water up to your head). Your body stays dry. Off: before fix run 15, water stood against you.")
            .risk("off: standing beside water holds it back like a dam, up to your head"),
        TuningRow::switch("sim.powder_moves_water_aside", |t| &mut t.sim.powder_moves_water_aside)
            .label("grains push water aside (!)")
            .help("On (default): sand, gravel or a crumb falling from the air into water pushes the water pixel beside it (or diagonally below), so pouring gravel into a pool never lifts water up the pile. Off: before fix run 15, the grain swapped places with the water, lifting it on top of itself, and the next grain lifted it again: water climbed a gravel cone to its peak.")
            .risk("off: water rides up a pile of gravel or crumbs poured into it"),
    ]
}

/// The player and water (fix run 2, G-0032): falling water carries you down (E-0007) and water flows past a player
/// walking through it (I-0135). Set-only rows (no legacy command), like the floating rows.
fn player_and_water() -> Vec<TuningRow> {
    vec![
        TuningRow::float("water.fall_push", 0.0, 60.0, |t| &mut t.water.fall_push)
            .label("falling water pushes you down (!)")
            .help("How hard water falling on you (a waterfall, a stream down your sides) carries you down, per second at full cover: your falling speed is pulled toward the top falling speed, scaled by the planet's gravity. Falling water never counts as being in water, so you can't swim up it either way. 0 = no push.")
            .risk("high values pin you under a waterfall: you can't jump or swim out from under it"),
        TuningRow::switch("water.flows_past", |t| &mut t.water.flows_past)
            .label("water flows past you")
            .help("On: walking or running through water, the water in front of you goes to the space you just left behind you, at the same height, so the surface stays level. Off: the water-lite rule, which pushes it up over your head and piles it in front of you."),
        // Fix run 3 (I-0144): fix run 2's built-in numbers (`water_fall.rs`, `water.rs`), appended after its rows.
        TuningRow::int("water.body_px", 1, 64, |t| &mut t.water.body_px)
            .label("water body from (px wide) (!)")
            .help("How far sideways water beside you must reach (or reach a wall) to count as a body of water you can swim in; narrower water running down past you is a falling stream and carries you down instead.")
            .risk("small values let you swim up waterfalls and thin streams again"),
        TuningRow::int("water.held_look_px", 4, 256, |t| &mut t.water.held_look_px)
            .label("water held up: look down (px)")
            .help("How far below your feet the game looks for what holds the water beside you up (ground, a piece, a pool). Water deeper than this counts as a sea: held up."),
        TuningRow::int("water.head_look_px", 1, 64, |t| &mut t.water.head_look_px)
            .label("drops on your head from (px)")
            .help("How far above your head falling drops count as landing on you (they carry you down with the falling water push)."),
        TuningRow::int("water.flows_past_px", 0, 64, |t| &mut t.water.flows_past_px)
            .label("water closes in behind you (px)")
            .help("With 'water flows past you' on: how much nearer the space behind a body walking through water counts, so the water goes there instead of up over your head. 10 = the player's width; 0 = no pull behind."),
        TuningRow::switch("water.fall_push_swim_top", |t| &mut t.water.fall_push_swim_top)
            .label("falling water: swim top speed (!)")
            .help("On: falling water carries a swimmer down no faster than water lets anyone sink (top falling speed x water drag). Off (as fix run 2 built it): toward the top falling speed in air, so under a stream a swimmer sinks up to about 25% faster.")
            .risk("on: changes how every swimmer under falling water moves (18 recorded test scripts replay differently)"),
        // Fix run 9 (E-0049): water passes a standing player (`water_round.rs`).
        TuningRow::int("water.flows_round_px", 0, 22, |t| &mut t.water.flows_round_px)
            .label("water flows round you (px/tick)")
            .help("Water standing against one side of you, with empty space at the same height on your other side (a notch you stand in, a step behind you), goes round you into it, up to this many pixels a tick, until both sides are level. 0 = off: you dam the water like a wall, as before fix run 9."),
        // Fix run 10a (E-0051/E-0065): water you push aside in the sea never stands above it (`water.rs`).
        TuningRow::int("water.push_max_rise_px", -1, 64, |t| &mut t.water.push_max_rise_px)
            .label("pushed water: rise over sea (!)")
            .help("In the sea, water your body pushes aside lands no higher than this many px above the sea's surface round you; what would go higher goes onto the surface beside you, so the sea rises evenly. -1 = off: as before fix run 10a, when sinking deep (or standing on a sunk ship) stacked it into a pillar over you.")
            .risk("-1 lets pillars of water stand on the sea over a sinking player"),
    ]
}

/// The model and the leveller.
fn levelling() -> Vec<TuningRow> {
    vec![
        choice_row!("water.model", WaterModel, water.model)
            .label("water rules")
            .help("Which water rules run: Spike 1 (levelling, waves, currents) or Spike 0's water exactly.")
            .legacy("Water(Model)")
            .yours("water.model"),
        choice_row!("water.levelling", LevellingSpeed, water.levelling)
            .label("levelling (!) fast can pop")
            .help("How fast connected water bodies level out: off, slow, medium (default) or fast.")
            .risk("fast can make surfaces pop and jump")
            .legacy("Water(Levelling)")
            .yours("water.levelling_speed"),
        TuningRow::uint("water.rescans_per_tick", 8, 128, |t| &mut t.water.rescans_per_tick)
            .label("rechecks a tick (!) high = slow")
            .help("The most water chunks whose bodies are worked out again in one tick.")
            .risk("larger = slower frames: about 19 µs a chunk at worst")
            .legacy("Water(RescansPerTick)")
            .yours("water.rescans_per_tick"),
        TuningRow::int("water.level_tolerance_px", 1, 8, |t| &mut t.water.level_tolerance_px)
            .label("level within (px)")
            .help("How uneven (px) a water body may stay before the leveller moves water.")
            .legacy("Water(LevelTolerancePx)")
            .yours("water.level_tolerance_px"),
        TuningRow::int("water.level_max_per_body", 1, 256, |t| &mut t.water.level_max_per_body)
            .label("most px a body a tick")
            .help("The most pixels the leveller moves for one body in one tick.")
            .legacy("Water(LevelMaxPerBody)"),
        TuningRow::int("water.level_max_per_tick", 1, 4096, |t| &mut t.water.level_max_per_tick)
            .label("most px a tick in all")
            .help("The most pixels the leveller moves in one tick, every body together.")
            .legacy("Water(LevelMaxPerTick)"),
        TuningRow::int("water.level_keep_away_px", 0, 64, |t| &mut t.water.level_keep_away_px)
            .label("keep away from players (px)")
            .help("The leveller leaves water within this many px of a player alone, so it doesn't fight a swimmer.")
            .legacy("Water(LevelKeepAwayPx)"),
    ]
}

/// Falling water.
fn falling() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("water.falling_speeds_up", |t| &mut t.water.falling_speeds_up)
            .label("falling water speeds up")
            .help("On: falling water speeds up the further it falls. Off: it falls at Spike 0's steady speed.")
            .legacy("Water(FallingSpeedsUp)")
            .yours("water.falling_speeds_up"),
        TuningRow::int("water.fall_top_speed", 210, 1200, |t| &mut t.water.fall_top_speed)
            .label("top fall speed (px/s)")
            .help("The fastest falling water goes, px/s (210 = Spike 0's speed).")
            .legacy("Water(FallTopSpeed)")
            .yours("water.fall_top_speed"),
        TuningRow::int("water.fall_accel", 100, 3600, |t| &mut t.water.fall_accel)
            .label("speeds up by (px/s²)")
            .help("How fast falling water speeds up at 1 g, px/s² (900 = 0.25 px a tick, every tick).")
            .legacy("Water(FallAccel)"),
    ]
}

/// Surface waves (run 2, slice D). Picking a preset also sets the three spring numbers below it (one row, several
/// fields: the custom setter is `WaterTuning::set_waves`).
fn waves() -> Vec<TuningRow> {
    vec![
        TuningRow::choice::<WavesPreset>(
            "water.waves",
            |t| index_of(t.water.waves),
            |t, i| t.water.set_waves(WavesPreset::CHOICES[i]),
        )
        .label("surface waves")
        .help("Surface waves: off, calm (default; ripples gone in about 2.5 s) or lively. Picking one sets the springs below.")
        .legacy("Water(Waves)")
        .yours("water.waves"),
        TuningRow::int("water.wave_stiffness", 1, 64, |t| &mut t.water.wave_stiffness)
            .label("wave stiffness (/256)")
            .help("How hard a wave springs back to the flat surface, in 1/256 of its height a tick.")
            .legacy("Water(WaveStiffness)"),
        TuningRow::int("water.wave_damping", 0, 64, |t| &mut t.water.wave_damping)
            .label("wave damping (/256)")
            .help("How much of a wave's speed is lost each tick, in 1/256.")
            .legacy("Water(WaveDamping)"),
        TuningRow::int("water.wave_spread", 0, 96, |t| &mut t.water.wave_spread)
            .label("wave spread (/256)")
            .help("How much each surface column shares with its neighbours each tick, in 1/256.")
            .legacy("Water(WaveSpread)"),
        TuningRow::int("water.kick_speed", 0, 600, |t| &mut t.water.kick_speed)
            .label("kick above (px/s)")
            .help("A player crossing a water surface faster than this (px/s) kicks up waves.")
            .legacy("Water(KickSpeed)"),
        TuningRow::int("water.kick_share", 0, 100, |t| &mut t.water.kick_share)
            .label("kick size (px per 1000 px/s)")
            .help("How high a kick pushes the surface, in thousandths of a px per px/s of speed (at most 8 px).")
            .legacy("Water(KickShare)"),
    ]
}

/// The current map (run 2, slice E) and the splash depth (review GP-04).
fn currents() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("water.currents", |t| &mut t.water.currents)
            .label("currents")
            .help("The current map: wakes behind swimmers, flow, and surges at walls.")
            .legacy("Water(Currents)")
            .yours("water.currents"),
        choice_row!("water.currents_push", CurrentPush, water.currents_push)
            .label("carry swimmers (!) strongly")
            .help("How hard currents carry swimmers: off, gently (default) or strongly.")
            .risk("strongly = four times gently: a strong current can carry you away")
            .legacy("Water(CurrentsPush)")
            .yours("water.currents_push"),
        TuningRow::int("water.current_damping", 1, 128, |t| &mut t.water.current_damping)
            .label("current damping (/256)")
            .help("How much of a current is lost each tick, in 1/256.")
            .legacy("Water(CurrentDamping)"),
        TuningRow::int("water.wake_share", 0, 256, |t| &mut t.water.wake_share)
            .label("wake share (/256)")
            .help("How much of a swimmer's speed goes into the current behind them, in 1/256.")
            .legacy("Water(WakeShare)"),
        TuningRow::int("water.current_steer", 1, 64, |t| &mut t.water.current_steer)
            .label("steer water above (x4 px/s)")
            .help("Water flows the current's way first when the current is at least this strong (units of 4 px/s).")
            .legacy("Water(CurrentSteer)"),
        TuningRow::int("water.surge_units", 1, 64, |t| &mut t.water.surge_units)
            .label("surge above (x4 px/s)")
            .help("A surface pixel rises 1 px where the current under it pushes up at least this hard (units of 4 px/s).")
            .legacy("Water(SurgeUnits)"),
        TuningRow::int("water.splash_depth_px", 1, 64, |t| &mut t.water.splash_depth_px)
            .label("splash only top px (GP-04)")
            .help("Water deeper than this many px under the surface is pushed aside, never thrown as a splash.")
            .legacy("Water(SplashDepthPx)"),
    ]
}

/// A waves preset's place in the menu.
fn index_of(w: WavesPreset) -> usize {
    WavesPreset::CHOICES
        .iter()
        .position(|c| *c == w)
        .unwrap_or(0)
}
