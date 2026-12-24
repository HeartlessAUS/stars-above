//! # The old setting commands, as table keys (Spike 1 bridge, plan G-0025 T2)
//!
//! **What it's for.** Before the table, every setting had its own `DebugCmd` variant (`Gravity(0.38)`,
//! `Space(AirDrag(2.0))`…), and test scripts, the F5 tabs and your settings all used them. They keep working: each
//! one is now just a key and a value, and goes through [`Tuning::set_key`](crate::Tuning::set_key) like
//! `DebugCmd::Set`. One line per variant, **no clamps here** (the row clamps).
//!
//! ```text
//!   Debug(Gravity(0.38)) ──from_legacy──► ("planet_g", Float(0.38)) ──set_key──► clamp by the row ──► planet_g
//! ```
//!
//! Actions (`SimStep`, `SupportFullSweep`, `Space(SetOrbit…)`, `Space(PlaceShip…)`, `Floating(TestPath…)`,
//! `Floating(PutOnDeck…)`) aren't settings: the server carries them out, and this gives None for them, as it does for
//! `Set` (which already is a key and a value).

use sa_net::{Choices, DebugCmd, FloatingCmd, ParticleCmd, ShipCmd, SpaceCmd, TuneValue, WaterCmd};

/// A choice as a value.
fn ch<C: Choices>(c: C) -> TuneValue {
    TuneValue::Choice(c.ron_name())
}

/// An old setting command as (key, value); None for actions and for `Set`.
pub fn from_legacy(cmd: &DebugCmd) -> Option<(&'static str, TuneValue)> {
    use TuneValue::{Bool as B, Float as F, Int as I};
    Some(match *cmd {
        DebugCmd::Gravity(v) => ("planet_g", F(v)),
        DebugCmd::StepUp(v) => ("step_up_px", I(v)),
        DebugCmd::RunSpeed(v) => ("run_speed", F(v)),
        DebugCmd::JumpSpeed(v) => ("jump_speed", F(v)),
        DebugCmd::MiningMode(c) => ("mining_mode", ch(c)),
        DebugCmd::MiningOrder(c) => ("mining_order", ch(c)),
        DebugCmd::MiningSpeed(v) => ("mining_speed", F(v)),
        DebugCmd::MiningEdge(v) => ("mining_edge_px", F(v)),
        DebugCmd::MiningSplitSpeed(b) => ("mining_split_speed", B(b)),
        DebugCmd::SimPause(b) => ("sim_paused", B(b)),
        DebugCmd::SimSpeed(n) => ("sim_speed", I(n as i64)),
        DebugCmd::FallPx(v) => ("sim.fall_px", I(v)),
        DebugCmd::WaterSpread(v) => ("sim.water_spread", I(v)),
        DebugCmd::WaterSearch(v) => ("sim.water_search_px", I(v)),
        DebugCmd::Crumbs(b) => ("sim.crumbs", B(b)),
        DebugCmd::CrumbMaxPx(v) => ("sim.crumb_max_px", I(v)),
        DebugCmd::CrumbDiagonalHolds(b) => ("sim.crumb_diagonal_holds", B(b)),
        DebugCmd::PackPx(v) => ("sim.pack_px", I(v)),
        DebugCmd::CrumbFadeS(v) => ("sim.crumb_fade_s", F(v)),
        DebugCmd::CrumbCheckTicks(v) => ("sim.crumb_check_ticks", I(v)),
        DebugCmd::WaterDrag(v) => ("water_drag", F(v)),
        DebugCmd::SwimSpeed(v) => ("swim_speed", F(v)),
        DebugCmd::WaterExitJump(v) => ("water_exit_jump", F(v)),
        DebugCmd::DunkToRearm(b) => ("dunk_to_rearm", B(b)),
        DebugCmd::Swimming(b) => ("swimming", B(b)),
        DebugCmd::WaterDisplace(b) => ("sim.water_displace", B(b)),
        DebugCmd::DisplaceLiftPx(v) => ("displace_lift_px", I(v)),
        DebugCmd::WaterFollowsGravity(b) => ("sim.water_follows_gravity", B(b)),
        DebugCmd::SandBuriesPlayer(b) => ("sand_buries_player", B(b)),
        DebugCmd::PlacedSandFalls(b) => ("placed_sand_falls", B(b)),
        DebugCmd::HeldSand(b) => ("held_sand", B(b)),
        DebugCmd::DisturbPx(v) => ("disturb_px", I(v)),
        DebugCmd::HeldSpreads(b) => ("held_spreads", B(b)),
        DebugCmd::SandFeetPx(v) => ("sand_feet_px", I(v)),
        DebugCmd::SandWallPx(v) => ("sand_wall_px", I(v)),
        DebugCmd::FeetSinkPx(v) => ("feet_sink_px", I(v)),
        DebugCmd::SinkSpeed(v) => ("sink_speed", F(v)),
        DebugCmd::SandJumpLoss(v) => ("sand_jump_loss", F(v)),
        DebugCmd::StruggleBurstPx(v) => ("struggle_burst_px", I(v)),
        DebugCmd::StruggleGapS(v) => ("struggle_gap_s", F(v)),
        DebugCmd::StruggleDepthPx(v) => ("struggle_depth_px", F(v)),
        DebugCmd::LandingCushionPx(v) => ("landing_cushion_px", F(v)),
        DebugCmd::PourRadius(v) => ("pour_radius_px", F(v)),
        DebugCmd::PourRate(v) => ("pour_rate", F(v)),
        DebugCmd::VacuumRadius(v) => ("vacuum_radius_px", F(v)),
        DebugCmd::VacuumRate(v) => ("vacuum_rate", F(v)),
        DebugCmd::Crumble(b) => ("support.on", B(b)),
        DebugCmd::SupportHoldPx(v) => ("support.hold_px", I(v)),
        DebugCmd::SupportTouchPx(v) => ("support.touch_px", I(v)),
        DebugCmd::HeapHolds(b) => ("support.heap_holds", B(b)),
        DebugCmd::SupportWarnPx(v) => ("support.warn_px", I(v)),
        DebugCmd::SupportBudget(v) => ("support.search_budget", I(v)),
        DebugCmd::BreakOff(b) => ("break_off", B(b)),
        DebugCmd::GraceTicks(v) => ("grace_ticks", I(v)),
        DebugCmd::MaxPieces(v) => ("max_pieces", I(v)),
        DebugCmd::SeamMargin(v) => ("seam_margin_px", I(v)),
        DebugCmd::BreakOffAtLoad(b) => ("break_off_at_load", B(b)),
        DebugCmd::PieceSubsteps(v) => ("piece_substeps", I(v)),
        DebugCmd::PushSearchCells(v) => ("push_search_cells", I(v)),
        DebugCmd::PackFillsCell(b) => ("sim.pack_fills_cell", B(b)),
        // WHY × 1000: the old command is in KB/s, the field in bytes/s. Saturating, so a huge script value still
        // clamps to the top of the range, exactly as the old `kb.clamp(10, 1000) * 1000` did.
        DebugCmd::NetBudget(kb) => ("net.budget_bytes_per_s", I(kb.saturating_mul(1000))),
        DebugCmd::ChunkGap(v) => ("net.chunk_gap", I(v)),
        DebugCmd::NearRadius(v) => ("net.near_radius", I(v)),
        DebugCmd::PoseGap(v) => ("net.pose_gap", I(v)),
        DebugCmd::BurstShare(v) => ("net.burst_share", F(v)),
        DebugCmd::ChunkEncoding(c) => ("net.chunk_encoding", ch(c)),
        DebugCmd::BudgetOwnView(b) => ("net.budget_own_view", B(b)),
        DebugCmd::GuestsCanDebug(b) => ("net.guests_can_debug", B(b)),
        DebugCmd::JoinMode(c) => ("net.join_mode", ch(c)),
        DebugCmd::GuestSpawn(c) => ("net.guest_spawn", ch(c)),
        DebugCmd::MaxPlayers(v) => ("net.max_players", I(v)),
        DebugCmd::StatsEvery(v) => ("net.stats_every", I(v)),
        DebugCmd::Particles(c) => return particle(c),
        DebugCmd::Ship(c) => return ship(c),
        DebugCmd::PlaceIntoLiquid(c) => ("place_into_liquid", ch(c)),
        DebugCmd::ZoneRadius(v) => ("zone.radius_tiles", I(v)),
        DebugCmd::FarChunks(c) => ("zone.far", ch(c)),
        DebugCmd::Water(c) => return water(c),
        DebugCmd::Space(c) => return space(c),
        DebugCmd::Floating(FloatingCmd::Model(m)) => ("floating.model", ch(m)),
        DebugCmd::Floating(
            FloatingCmd::TestPath(_)
            | FloatingCmd::PutOnDeck { .. }
            | FloatingCmd::Tip { .. }
            | FloatingCmd::FillRoom { .. }
            | FloatingCmd::OpenHole { .. }
            | FloatingCmd::FillCargo { .. },
        ) => {
            return None;
        }
        DebugCmd::Wind(_) => return None, // Spike 1 M4: an action (`wind.rs`); wind's settings go by `Set`
        DebugCmd::SimStep | DebugCmd::SupportFullSweep | DebugCmd::Set { .. } => return None,
    })
}

/// The F5 Particles tab's old commands.
fn particle(c: ParticleCmd) -> Option<(&'static str, TuneValue)> {
    use TuneValue::{Bool as B, Float as F, Int as I};
    Some(match c {
        ParticleCmd::Settle(b) => ("particles.settle", B(b)),
        ParticleCmd::RestTicks(v) => ("particles.rest_ticks", I(v)),
        ParticleCmd::RestSpeed(v) => ("particles.rest_speed", F(v)),
        ParticleCmd::RestSpin(v) => ("particles.rest_spin", F(v)),
        ParticleCmd::SnapAngleDeg(v) => ("particles.snap_angle_deg", F(v)),
        ParticleCmd::SnapToBlocks(b) => ("particles.snap_to_blocks", B(b)),
        ParticleCmd::MaxParticles(v) => ("particles.max_particles", I(v)),
        ParticleCmd::ChipImpulse(v) => ("particles.chip_impulse", F(v)),
        ParticleCmd::ChipMaxPx(v) => ("particles.chip_max_px", I(v)),
        ParticleCmd::CrumbsFly(b) => ("particles.crumbs_fly", B(b)),
        ParticleCmd::SplashAmount(a) => ("particles.splash", ch(a)),
        ParticleCmd::SplashSpeed(v) => ("particles.splash_speed", F(v)),
        ParticleCmd::ClashSpeed(v) => ("particles.clash_speed", F(v)),
        ParticleCmd::ChipSpeedShare(v) => ("particles.chip_speed_share", F(v)),
        ParticleCmd::SplashThrowShare(v) => ("particles.splash_throw_share", F(v)),
        ParticleCmd::ParticleWaterDrag(v) => ("particles.water_drag", F(v)),
        // A simulation switch shown on the Crumbs tab (the crumb fading rule lives in `sa_sim`).
        ParticleCmd::OnlyMiningCrumbsFade(b) => ("sim.only_mining_crumbs_fade", B(b)),
        ParticleCmd::SettlePxPerTick(v) => ("particles.settle_px_per_tick", I(v)),
    })
}

/// The F5 Ship tab's old commands.
fn ship(c: ShipCmd) -> Option<(&'static str, TuneValue)> {
    use TuneValue::{Bool as B, Float as F};
    Some(match c {
        ShipCmd::Thrust(v) => ("ship.thrust", F(v)),
        ShipCmd::Tilt(v) => ("ship.tilt", F(v)),
        ShipCmd::SpinDamping(v) => ("ship.spin_damping", F(v)),
        ShipCmd::AimStrength(v) => ("ship.aim_strength", F(v)),
        ShipCmd::BoardReach(v) => ("ship.board_reach", F(v)),
        ShipCmd::CrateCcd(b) => ("ship.crate_ccd", B(b)),
        ShipCmd::NetWeight(v) => ("ship.net_weight", F(v)),
    })
}

/// The F5 Water tab's old commands.
fn water(c: WaterCmd) -> Option<(&'static str, TuneValue)> {
    use TuneValue::{Bool as B, Int as I};
    Some(match c {
        WaterCmd::Model(m) => ("water.model", ch(m)),
        WaterCmd::Levelling(l) => ("water.levelling", ch(l)),
        WaterCmd::RescansPerTick(v) => ("water.rescans_per_tick", I(v)),
        WaterCmd::LevelTolerancePx(v) => ("water.level_tolerance_px", I(v)),
        WaterCmd::LevelMaxPerBody(v) => ("water.level_max_per_body", I(v)),
        WaterCmd::LevelMaxPerTick(v) => ("water.level_max_per_tick", I(v)),
        WaterCmd::FallingSpeedsUp(b) => ("water.falling_speeds_up", B(b)),
        WaterCmd::FallTopSpeed(v) => ("water.fall_top_speed", I(v)),
        WaterCmd::FallAccel(v) => ("water.fall_accel", I(v)),
        WaterCmd::LevelKeepAwayPx(v) => ("water.level_keep_away_px", I(v)),
        WaterCmd::Waves(w) => ("water.waves", ch(w)),
        WaterCmd::WaveStiffness(v) => ("water.wave_stiffness", I(v)),
        WaterCmd::WaveDamping(v) => ("water.wave_damping", I(v)),
        WaterCmd::WaveSpread(v) => ("water.wave_spread", I(v)),
        WaterCmd::KickSpeed(v) => ("water.kick_speed", I(v)),
        WaterCmd::KickShare(v) => ("water.kick_share", I(v)),
        WaterCmd::Currents(b) => ("water.currents", B(b)),
        WaterCmd::CurrentsPush(p) => ("water.currents_push", ch(p)),
        WaterCmd::CurrentDamping(v) => ("water.current_damping", I(v)),
        WaterCmd::WakeShare(v) => ("water.wake_share", I(v)),
        WaterCmd::CurrentSteer(v) => ("water.current_steer", I(v)),
        WaterCmd::SurgeUnits(v) => ("water.surge_units", I(v)),
        WaterCmd::SplashDepthPx(v) => ("water.splash_depth_px", I(v)),
    })
}

/// The F5 Space tab's old commands (its actions give None).
fn space(c: SpaceCmd) -> Option<(&'static str, TuneValue)> {
    use TuneValue::{Bool as B, Float as F};
    Some(match c {
        SpaceCmd::HoldHeight(v) => ("space.hold_height_px", F(v)),
        SpaceCmd::GravityFade(f) => ("space.gravity_fade", ch(f)),
        SpaceCmd::StraightFadePx(v) => ("space.straight_fade_px", F(v)),
        SpaceCmd::OrbitMaths(b) => ("space.orbit_maths", B(b)),
        SpaceCmd::SidewaysPush(p) => ("space.sideways_push", ch(p)),
        SpaceCmd::AtmosphereTop(v) => ("space.atmosphere_top_px", F(v)),
        SpaceCmd::ScaleHeight(v) => ("space.scale_height_px", F(v)),
        SpaceCmd::AirDrag(v) => ("space.air_drag", F(v)),
        SpaceCmd::DragOn(d) => ("space.drag_on", ch(d)),
        SpaceCmd::ReentryHeat(h) => ("space.reentry_heat", ch(h)),
        SpaceCmd::HeatRate(v) => ("space.heat_rate", F(v)),
        SpaceCmd::HeatFromSpeed(v) => ("space.heat_from_speed", F(v)),
        SpaceCmd::CoolRate(v) => ("space.cool_rate", F(v)),
        SpaceCmd::ThrustReference(r) => ("space.thrust_reference", ch(r)),
        SpaceCmd::ThrustInSpace(v) => ("space.thrust_in_space", F(v)),
        SpaceCmd::LostAbove(v) => ("space.lost_above_px", F(v)),
        SpaceCmd::ExitRule(r) => ("space.exit_rule", ch(r)),
        SpaceCmd::LostToSpace(l) => ("space.lost_to_space", ch(l)),
        SpaceCmd::SubstepsFrom(f) => ("space.substeps_from", ch(f)),
        SpaceCmd::SetOrbit(..)
        | SpaceCmd::PlaceShip(..)
        | SpaceCmd::OrbitWreck(..)
        | SpaceCmd::ShipAccel(..) => return None,
    })
}
