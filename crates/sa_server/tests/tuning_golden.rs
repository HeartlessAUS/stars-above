//! # The settings table's "no value changes" proof (Spike 1 bridge, plan G-0025 T0 and T2)
//!
//! **What it's for.** The bridge moves every F5 setting's range from hand-written `clamp(…)` calls into one table
//! (`sa_server` `tuning_table.rs`). Hearty's rule for that refactor: **no value changes**. This file is the measure.
//!
//! T0 (written BEFORE the refactor, from untouched code): for every old ("legacy") setting command, a list of probe
//! values (below the minimum, the minimum, the default, the maximum, above the maximum, NaN for floats, plus a fixed
//! sweep that crosses every range's ends) is applied to `Tuning::default()`, and a 64-bit hash of the whole result
//! (its postcard bytes, so every field and every bit counts) goes into the committed golden file
//! `tests/fixtures/tuning_apply_golden.txt`, one line per probe: `<command> <hash>`.
//!
//! ```text
//!   Tuning::default() ──apply(Gravity(-1e9))──► postcard bytes ──FNV-1a 64──► "Gravity(-1000000000.0) 9c1e…"
//! ```
//!
//! WHY a hash of the whole tuning rather than the one field: it needs no table (the table didn't exist when the
//! golden was written), and it also catches side effects (a waves preset sets four fields).
//!
//! Write it once with `SA_WRITE_TUNING_GOLDEN=1 cargo test -p sa_server --test tuning_golden` (it refuses to
//! overwrite an existing file). The same run can save today's default tuning as RON for the end-of-run check:
//! `SA_WRITE_TUNING_DEFAULT=<path>`.

use sa_net::{
    ChunkEncoding, CurrentPush, DebugCmd, DragOn, ExitRule, FarChunks, FloatingCmd, FloatingModel,
    GravityFade, GuestSpawn, JoinMode, LevellingSpeed, LostToSpace, MiningMode, MiningOrder,
    ParticleCmd, PlaceIntoLiquid, ReentryHeat, ShipCmd, SidewaysPush, SpaceCmd, SplashAmount,
    SubstepsFrom, ThrustReference, WaterCmd, WaterModel, WavesPreset,
};
use sa_server::tuning_table::{from_legacy, row, rows};
use sa_server::{DISPLACE_LIFT_MAX_PX, PLANET_G_MAX, PLANET_G_MIN, SUPPORT_BUDGET_MAX, Tuning};
use std::path::PathBuf;

/// The committed golden file (relative to this crate).
fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tuning_apply_golden.txt")
}

/// A fixed sweep of floats that crosses both ends of every float range in the game (and 0).
const FLOAT_SWEEP: [f64; 13] = [
    -1e9, -1.0, 0.0, 0.01, 0.5, 1.0, 2.5, 7.0, 33.0, 300.0, 1999.0, 5000.0, 1e9,
];
/// A fixed sweep of whole numbers that crosses both ends of every whole-number range in the game.
const INT_SWEEP: [i64; 16] = [
    i64::MIN,
    -1_000_000,
    -1,
    0,
    1,
    2,
    7,
    16,
    33,
    65,
    600,
    1000,
    5000,
    300_001,
    2_000_000,
    i64::MAX,
];

/// Collects the probes for one run, skipping repeats (a range's minimum is often also in the sweep).
#[derive(Default)]
struct Probes {
    cmds: Vec<DebugCmd>,
    seen: std::collections::BTreeSet<String>,
}

impl Probes {
    fn push(&mut self, c: DebugCmd) {
        if self.seen.insert(format!("{c:?}")) {
            self.cmds.push(c);
        }
    }

    /// A float setting: its range (as the clamp has it), its default, below and above, NaN, and the sweep.
    fn float(&mut self, make: fn(f64) -> DebugCmd, (lo, hi): (f64, f64), default: f64) {
        let span = hi - lo;
        for v in [
            lo - span * 0.5 - 1.0,
            lo,
            default,
            hi,
            hi + span + 1.0,
            f64::NAN,
        ] {
            self.push(make(v));
        }
        for v in FLOAT_SWEEP {
            self.push(make(v));
        }
    }

    /// A whole-number setting: its range, its default, one below and one above, and the sweep.
    fn int(&mut self, make: fn(i64) -> DebugCmd, (lo, hi): (i64, i64), default: i64) {
        for v in [lo.saturating_sub(1), lo, default, hi, hi.saturating_add(1)] {
            self.push(make(v));
        }
        for v in INT_SWEEP {
            self.push(make(v));
        }
    }

    /// A switch: both ways.
    fn bool(&mut self, make: fn(bool) -> DebugCmd) {
        self.push(make(false));
        self.push(make(true));
    }

    /// A choice: every option.
    fn choice<C: Copy>(&mut self, make: fn(C) -> DebugCmd, all: &[C]) {
        for c in all {
            self.push(make(*c));
        }
    }
}

/// Every legacy setting command with its probe values (actions such as `SimStep` and `SetOrbit` aren't settings).
/// The ranges are copied from today's `apply` clamps; the sweep covers them even if one were copied wrong.
pub fn probes() -> Vec<DebugCmd> {
    let d = golden_base(); // the defaults the golden was recorded on (flight track G-0027 C: Spike 1's atmosphere)
    let mut p = Probes::default();
    // ---- Top-level DebugCmd settings (tuning.rs `apply`) ----
    p.float(DebugCmd::Gravity, (PLANET_G_MIN, PLANET_G_MAX), d.planet_g);
    p.int(DebugCmd::StepUp, (0, 16), d.step_up_px);
    p.float(DebugCmd::RunSpeed, (10.0, 600.0), d.run_speed);
    p.float(DebugCmd::JumpSpeed, (10.0, 800.0), d.jump_speed);
    p.choice(
        DebugCmd::MiningMode,
        &[MiningMode::Block, MiningMode::Circle],
    );
    let orders = [
        MiningOrder::FromAir,
        MiningOrder::FromCentre,
        MiningOrder::FromCursor,
    ];
    p.choice(DebugCmd::MiningOrder, &orders);
    p.float(DebugCmd::MiningSpeed, (1.0, 2000.0), d.mining_speed);
    p.float(DebugCmd::MiningEdge, (0.0, 4.0), d.mining_edge_px);
    p.bool(DebugCmd::MiningSplitSpeed);
    p.bool(DebugCmd::SimPause);
    for n in [0, 1, 4, 5, 9, u32::MAX] {
        p.push(DebugCmd::SimSpeed(n));
    }
    p.int(DebugCmd::FallPx, (1, 16), d.sim.fall_px);
    p.int(DebugCmd::WaterSpread, (0, 32), d.sim.water_spread);
    p.int(DebugCmd::WaterSearch, (0, 512), d.sim.water_search_px);
    p.bool(DebugCmd::Crumbs);
    p.int(DebugCmd::CrumbMaxPx, (0, 32), d.sim.crumb_max_px as i64);
    p.bool(DebugCmd::CrumbDiagonalHolds);
    p.int(DebugCmd::PackPx, (1, 64), d.sim.pack_px as i64);
    p.float(DebugCmd::CrumbFadeS, (0.0, 3600.0), d.sim.crumb_fade_s);
    p.int(
        DebugCmd::CrumbCheckTicks,
        (1, 600),
        d.sim.crumb_check_ticks as i64,
    );
    p.float(DebugCmd::WaterDrag, (0.05, 1.0), d.water_drag);
    p.float(DebugCmd::SwimSpeed, (0.0, 600.0), d.swim_speed);
    p.float(DebugCmd::WaterExitJump, (0.0, 2.0), d.water_exit_jump);
    p.bool(DebugCmd::DunkToRearm);
    p.bool(DebugCmd::Swimming);
    p.bool(DebugCmd::WaterDisplace);
    let lift = (1, DISPLACE_LIFT_MAX_PX);
    p.int(DebugCmd::DisplaceLiftPx, lift, d.displace_lift_px);
    p.bool(DebugCmd::WaterFollowsGravity);
    p.bool(DebugCmd::SandBuriesPlayer);
    p.bool(DebugCmd::PlacedSandFalls);
    p.bool(DebugCmd::HeldSand);
    p.int(DebugCmd::DisturbPx, (0, 64), d.disturb_px);
    p.bool(DebugCmd::HeldSpreads);
    p.int(DebugCmd::SandFeetPx, (0, 21), d.sand_feet_px);
    p.int(DebugCmd::SandWallPx, (1, 23), d.sand_wall_px);
    p.int(DebugCmd::FeetSinkPx, (0, 21), d.feet_sink_px);
    p.float(DebugCmd::SinkSpeed, (0.0, 600.0), d.sink_speed);
    p.float(DebugCmd::SandJumpLoss, (0.0, 1.0), d.sand_jump_loss);
    p.int(DebugCmd::StruggleBurstPx, (1, 22), d.struggle_burst_px);
    p.float(DebugCmd::StruggleGapS, (0.0, 5.0), d.struggle_gap_s);
    p.float(DebugCmd::StruggleDepthPx, (1.0, 512.0), d.struggle_depth_px);
    p.float(
        DebugCmd::LandingCushionPx,
        (0.0, 22.0),
        d.landing_cushion_px,
    );
    p.float(DebugCmd::PourRadius, (0.0, 24.0), d.pour_radius_px);
    p.float(DebugCmd::PourRate, (1.0, 5000.0), d.pour_rate);
    p.float(DebugCmd::VacuumRadius, (0.0, 32.0), d.vacuum_radius_px);
    p.float(DebugCmd::VacuumRate, (1.0, 10000.0), d.vacuum_rate);
    p.bool(DebugCmd::Crumble);
    p.int(DebugCmd::SupportHoldPx, (1, 64), d.support.hold_px as i64);
    p.int(DebugCmd::SupportTouchPx, (1, 8), d.support.touch_px as i64);
    p.bool(DebugCmd::HeapHolds);
    p.int(DebugCmd::SupportWarnPx, (1, 64), d.support.warn_px as i64);
    let budget = (0, SUPPORT_BUDGET_MAX as i64);
    p.int(
        DebugCmd::SupportBudget,
        budget,
        d.support.search_budget as i64,
    );
    p.bool(DebugCmd::BreakOff);
    p.int(DebugCmd::GraceTicks, (0, 60), d.grace_ticks as i64);
    p.int(DebugCmd::MaxPieces, (0, 2000), d.max_pieces as i64);
    p.int(DebugCmd::SeamMargin, (32, 1024), d.seam_margin_px);
    p.bool(DebugCmd::BreakOffAtLoad);
    p.int(DebugCmd::PieceSubsteps, (1, 16), d.piece_substeps as i64);
    let cells = (0, 1_000_000);
    p.int(DebugCmd::PushSearchCells, cells, d.push_search_cells as i64);
    p.bool(DebugCmd::PackFillsCell);
    // ---- Network (NetTuning::apply) ----
    let kb = (d.net.budget_bytes_per_s / 1000) as i64;
    p.int(DebugCmd::NetBudget, (10, 1000), kb);
    p.int(DebugCmd::ChunkGap, (1, 30), d.net.chunk_gap as i64);
    p.int(DebugCmd::NearRadius, (2, 64), d.net.near_radius as i64);
    p.int(DebugCmd::PoseGap, (1, 10), d.net.pose_gap as i64);
    p.float(DebugCmd::BurstShare, (0.0, 0.5), d.net.burst_share);
    let encodings = [ChunkEncoding::WholeOnly, ChunkEncoding::SmallerOf];
    p.choice(DebugCmd::ChunkEncoding, &encodings);
    p.bool(DebugCmd::BudgetOwnView);
    p.bool(DebugCmd::GuestsCanDebug);
    p.choice(
        DebugCmd::JoinMode,
        &[JoinMode::Rebuild, JoinMode::StreamAll],
    );
    let spawns = [GuestSpawn::NextToHost, GuestSpawn::ScenarioStart];
    p.choice(DebugCmd::GuestSpawn, &spawns);
    p.int(DebugCmd::MaxPlayers, (1, 8), d.net.max_players as i64);
    p.int(DebugCmd::StatsEvery, (10, 600), d.net.stats_every as i64);
    particle_probes(&mut p, &d);
    ship_probes(&mut p, &d);
    // ---- Spike 1 M0 (groundwork) ----
    let liquid = [PlaceIntoLiquid::PushAside, PlaceIntoLiquid::Refused];
    p.choice(DebugCmd::PlaceIntoLiquid, &liquid);
    p.int(DebugCmd::ZoneRadius, (1, 16), d.zone.radius_tiles as i64);
    p.choice(DebugCmd::FarChunks, &FarChunks::ALL);
    water_probes(&mut p, &d);
    space_probes(&mut p, &d);
    // ---- Spike 1 M3 slice A ----
    p.choice(
        |m| DebugCmd::Floating(FloatingCmd::Model(m)),
        &FloatingModel::ALL,
    );
    p.cmds
}

/// The F5 Particles tab (`particle_tuning.rs` `apply_particles`).
fn particle_probes(p: &mut Probes, d: &Tuning) {
    let q = d.particles;
    p.bool(|v| DebugCmd::Particles(ParticleCmd::Settle(v)));
    p.int(
        |v| DebugCmd::Particles(ParticleCmd::RestTicks(v)),
        (1, 600),
        q.rest_ticks as i64,
    );
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::RestSpeed(v)),
        (0.0, 200.0),
        q.rest_speed,
    );
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::RestSpin(v)),
        (0.0, 5.0),
        q.rest_spin,
    );
    let snap = q.snap_angle_deg;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::SnapAngleDeg(v)),
        (0.0, 45.0),
        snap,
    );
    p.bool(|v| DebugCmd::Particles(ParticleCmd::SnapToBlocks(v)));
    let most = q.max_particles as i64;
    p.int(
        |v| DebugCmd::Particles(ParticleCmd::MaxParticles(v)),
        (0, 50_000),
        most,
    );
    let imp = q.chip_impulse;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::ChipImpulse(v)),
        (0.0, 100_000.0),
        imp,
    );
    let chips = q.chip_max_px as i64;
    p.int(
        |v| DebugCmd::Particles(ParticleCmd::ChipMaxPx(v)),
        (0, 256),
        chips,
    );
    p.bool(|v| DebugCmd::Particles(ParticleCmd::CrumbsFly(v)));
    let amounts = [
        SplashAmount::Off,
        SplashAmount::Low,
        SplashAmount::Medium,
        SplashAmount::High,
    ];
    p.choice(
        |a| DebugCmd::Particles(ParticleCmd::SplashAmount(a)),
        &amounts,
    );
    let speed = q.splash_speed;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::SplashSpeed(v)),
        (0.0, 2000.0),
        speed,
    );
    let clash = q.clash_speed;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::ClashSpeed(v)),
        (0.0, 600.0),
        clash,
    );
    let share = q.chip_speed_share;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::ChipSpeedShare(v)),
        (0.0, 2.0),
        share,
    );
    let throw = q.splash_throw_share;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::SplashThrowShare(v)),
        (0.0, 2.0),
        throw,
    );
    let drag = q.water_drag;
    p.float(
        |v| DebugCmd::Particles(ParticleCmd::ParticleWaterDrag(v)),
        (0.0, 1.0),
        drag,
    );
    p.bool(|v| DebugCmd::Particles(ParticleCmd::OnlyMiningCrumbsFade(v)));
    let budget = q.settle_px_per_tick as i64;
    p.int(
        |v| DebugCmd::Particles(ParticleCmd::SettlePxPerTick(v)),
        (0, 100_000),
        budget,
    );
}

/// The F5 Ship tab (`ship/tuning.rs` `apply_ship`).
fn ship_probes(p: &mut Probes, d: &Tuning) {
    let s = d.ship;
    p.float(|v| DebugCmd::Ship(ShipCmd::Thrust(v)), (0.0, 5.0), s.thrust);
    p.float(|v| DebugCmd::Ship(ShipCmd::Tilt(v)), (0.0, 40.0), s.tilt);
    p.float(
        |v| DebugCmd::Ship(ShipCmd::SpinDamping(v)),
        (0.0, 20.0),
        s.spin_damping,
    );
    p.float(
        |v| DebugCmd::Ship(ShipCmd::AimStrength(v)),
        (0.0, 200.0),
        s.aim_strength,
    );
    p.float(
        |v| DebugCmd::Ship(ShipCmd::BoardReach(v)),
        (0.0, 256.0),
        s.board_reach,
    );
    p.bool(|v| DebugCmd::Ship(ShipCmd::CrateCcd(v)));
    p.float(
        |v| DebugCmd::Ship(ShipCmd::NetWeight(v)),
        (1.0, 20.0),
        s.net_weight,
    );
}

/// The F5 Water tab (`water_tuning.rs` `WaterTuning::apply`).
fn water_probes(p: &mut Probes, d: &Tuning) {
    let w = d.water;
    p.choice(|m| DebugCmd::Water(WaterCmd::Model(m)), &WaterModel::ALL);
    p.choice(
        |l| DebugCmd::Water(WaterCmd::Levelling(l)),
        &LevellingSpeed::ALL,
    );
    let rescans = w.rescans_per_tick as i64;
    p.int(
        |v| DebugCmd::Water(WaterCmd::RescansPerTick(v)),
        (8, 128),
        rescans,
    );
    let tol = w.level_tolerance_px;
    p.int(
        |v| DebugCmd::Water(WaterCmd::LevelTolerancePx(v)),
        (1, 8),
        tol,
    );
    let body = w.level_max_per_body;
    p.int(
        |v| DebugCmd::Water(WaterCmd::LevelMaxPerBody(v)),
        (1, 256),
        body,
    );
    let tick = w.level_max_per_tick;
    p.int(
        |v| DebugCmd::Water(WaterCmd::LevelMaxPerTick(v)),
        (1, 4096),
        tick,
    );
    p.bool(|v| DebugCmd::Water(WaterCmd::FallingSpeedsUp(v)));
    let top = w.fall_top_speed;
    p.int(
        |v| DebugCmd::Water(WaterCmd::FallTopSpeed(v)),
        (210, 1200),
        top,
    );
    let accel = w.fall_accel;
    p.int(
        |v| DebugCmd::Water(WaterCmd::FallAccel(v)),
        (100, 3600),
        accel,
    );
    let away = w.level_keep_away_px;
    p.int(
        |v| DebugCmd::Water(WaterCmd::LevelKeepAwayPx(v)),
        (0, 64),
        away,
    );
    p.choice(|x| DebugCmd::Water(WaterCmd::Waves(x)), &WavesPreset::ALL);
    let stiff = w.wave_stiffness;
    p.int(
        |v| DebugCmd::Water(WaterCmd::WaveStiffness(v)),
        (1, 64),
        stiff,
    );
    let damp = w.wave_damping;
    p.int(|v| DebugCmd::Water(WaterCmd::WaveDamping(v)), (0, 64), damp);
    let spread = w.wave_spread;
    p.int(
        |v| DebugCmd::Water(WaterCmd::WaveSpread(v)),
        (0, 96),
        spread,
    );
    let kick = w.kick_speed;
    p.int(|v| DebugCmd::Water(WaterCmd::KickSpeed(v)), (0, 600), kick);
    let ks = w.kick_share;
    p.int(|v| DebugCmd::Water(WaterCmd::KickShare(v)), (0, 100), ks);
    p.bool(|v| DebugCmd::Water(WaterCmd::Currents(v)));
    p.choice(
        |c| DebugCmd::Water(WaterCmd::CurrentsPush(c)),
        &CurrentPush::ALL,
    );
    let cd = w.current_damping;
    p.int(
        |v| DebugCmd::Water(WaterCmd::CurrentDamping(v)),
        (1, 128),
        cd,
    );
    let wake = w.wake_share;
    p.int(|v| DebugCmd::Water(WaterCmd::WakeShare(v)), (0, 256), wake);
    let steer = w.current_steer;
    p.int(
        |v| DebugCmd::Water(WaterCmd::CurrentSteer(v)),
        (1, 64),
        steer,
    );
    let surge = w.surge_units;
    p.int(|v| DebugCmd::Water(WaterCmd::SurgeUnits(v)), (1, 64), surge);
    let depth = w.splash_depth_px;
    p.int(
        |v| DebugCmd::Water(WaterCmd::SplashDepthPx(v)),
        (1, 64),
        depth,
    );
}

/// The F5 Space tab (`space/tuning.rs` `apply_space`; `SetOrbit` and `PlaceShip` are actions).
fn space_probes(p: &mut Probes, d: &Tuning) {
    let s = d.space;
    p.float(
        |v| sp(SpaceCmd::HoldHeight(v)),
        (0.0, 4000.0),
        s.hold_height_px,
    );
    p.choice(|f| sp(SpaceCmd::GravityFade(f)), &GravityFade::ALL);
    let fade = s.straight_fade_px;
    p.float(
        |v| sp(SpaceCmd::StraightFadePx(v)),
        (1000.0, 20_000.0),
        fade,
    );
    p.bool(|v| sp(SpaceCmd::OrbitMaths(v)));
    p.choice(|x| sp(SpaceCmd::SidewaysPush(x)), &SidewaysPush::ALL);
    let top = s.atmosphere_top_px;
    p.float(|v| sp(SpaceCmd::AtmosphereTop(v)), (0.0, 8000.0), top);
    let scale = s.scale_height_px;
    p.float(|v| sp(SpaceCmd::ScaleHeight(v)), (50.0, 2000.0), scale);
    p.float(|v| sp(SpaceCmd::AirDrag(v)), (0.0, 3.0), s.air_drag);
    p.choice(|x| sp(SpaceCmd::DragOn(x)), &DragOn::ALL);
    p.choice(|x| sp(SpaceCmd::ReentryHeat(x)), &ReentryHeat::ALL);
    p.float(|v| sp(SpaceCmd::HeatRate(v)), (0.0, 5.0), s.heat_rate);
    let from = s.heat_from_speed;
    p.float(|v| sp(SpaceCmd::HeatFromSpeed(v)), (0.0, 1500.0), from);
    p.float(|v| sp(SpaceCmd::CoolRate(v)), (0.05, 2.0), s.cool_rate);
    p.choice(|x| sp(SpaceCmd::ThrustReference(x)), &ThrustReference::ALL);
    let brake = s.thrust_in_space;
    p.float(|v| sp(SpaceCmd::ThrustInSpace(v)), (0.1, 1.0), brake);
    let lost = s.lost_above_px;
    p.float(|v| sp(SpaceCmd::LostAbove(v)), (4000.0, 100_000.0), lost);
    p.choice(|x| sp(SpaceCmd::ExitRule(x)), &ExitRule::ALL);
    p.choice(|x| sp(SpaceCmd::LostToSpace(x)), &LostToSpace::ALL);
    p.choice(|x| sp(SpaceCmd::SubstepsFrom(x)), &SubstepsFrom::ALL);
}

/// One Space tab command as a `DebugCmd` (a plain function, so the probes' closures capture nothing).
fn sp(c: SpaceCmd) -> DebugCmd {
    DebugCmd::Space(c)
}

/// FNV-1a, 64 bits: a small, dependency-free hash of a tuning's bytes (only for comparing, never stored in saves).
fn fnv64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The hash of a whole tuning (postcard bytes: every field, every bit).
fn hash(t: &Tuning) -> u64 {
    // Spike 1 M3 slice B appended `floating.aboard` and M3 run 3 (slices C and D) the density, buoyancy and room water
    // fields after it (all at the end of `floating`), then bridge run 3 appended `sky` (L5) as `Tuning`'s last saved
    // field, so their bytes come last in postcard (which writes a struct's fields in order, with nothing between them;
    // a tuple the same). The golden was written before any of them existed: hash every byte before them, exactly as
    // the golden did, and insist the new tail is their defaults (no legacy command may touch them).
    let f = &t.floating;
    // Fix run 18 (E-0100) appended `flooding_near_ticks` at the end of `zone`, in the middle: cut it out first (`zone`
    // comes before `water`, `space` and the tail, so the cuts below are unchanged).
    let all = without_flooding_near_field(t, &sa_net::codec::to_bytes(t));
    let mut tail = sa_net::codec::to_bytes(&(
        f.aboard,
        f.density_model,
        f.buoyancy,
        f.water_drag,
        f.settle_afloat,
        f.room_water_weight,
        f.slosh_lag_s,
        f.leak_speed, // M3 run 4 (D4), appended after slosh_lag_s
        f.leak_k,
        f.leak_cap,
        f.settle_on_ships, // M3 run 4 (finding 2)
        (
            // M3 run 5a (E0, E2, design gap 8(3)): nested so the tuple stays under serde's 16 (same bytes as flat)
            f.ships_diggable,
            f.dig_every_ticks,
            f.ships_can_sink,
            f.unsinkable_max_pct,
            f.room_water_min_g,
        ),
        (f.own_splash_px, f.own_splash_speed), // M3 run 6a (E-0026), after run 5a's
        f.water_out_beside,                    // fix run 8 (E-0041), after run 6a's
        // background walls part B (G-0039), after fix run 8's; then fix run 9's two (nested: serde's 16)
        (
            f.back_hole_rate,
            f.beside_max_rise_px,
            f.dug_holes_stay_outside,
            f.slope_buoyancy_px,      // fix run 10a (E-0058), after fix run 9's
            f.wall_less_rooms_go,     // fix run 10a (E-0059)
            f.spin_watch_hands_off_s, // fix run 11 (E-0070/E-0071)
        ),
        // Gravity everywhere S1 (G-0049), after fix run 11's: the 16th and last slot of this tuple (nest the next).
        (
            f.gravity_model,
            f.drag_follows_gravity,
            f.slosh_follows_gravity,
            f.depth_watch_still_s,
            f.powder_ground_px, // fix run 16 (E-0088), after S1's (same bytes as flat)
            // Fix run 17 (G-0057), after fix run 16's (same bytes as flat).
            f.pour_rate,
            f.pour_max_angle_deg,
            f.room_water_fits_bodies,
            f.room_water_floats_bodies,
            f.crate_net_hull_only,
            f.falling_water_lifts,
            // Ship tests S4, after fix run 17's (same bytes as flat).
            f.room_water_feels_thrust,
            f.room_water_feel_min_g,
            f.spill_covered,
            f.water_meet, // I-0161 run 2 S3, after fix run 17's
            f.meet_speed,
        ),
    ));
    let floating_tail = tail.len();
    tail.extend(sa_net::codec::to_bytes(&t.sky));
    // M3 run 5b appended `max_permanent_pieces` after `sky` (finding 3): part of the tail, checked below.
    tail.extend(sa_net::codec::to_bytes(&t.max_permanent_pieces));
    // Background walls (G-0039) appended `background` after it: part of the tail too, checked below.
    tail.extend(sa_net::codec::to_bytes(&t.background));
    // Background walls part B appended `mining` and `crumbs` after it: part of the tail too.
    tail.extend(sa_net::codec::to_bytes(&t.mining));
    tail.extend(sa_net::codec::to_bytes(&t.crumbs));
    // Plan G-0045 slice 1 appended `bodies` after `crumbs`: part of the tail too (I-0161 run 2 S2: in its short form).
    #[derive(serde::Serialize)]
    struct Bodies(
        #[serde(with = "sa_server::bodies_tuning::on_the_wire")]
        sa_server::bodies_tuning::BodiesTuning,
    );
    tail.extend(sa_net::codec::to_bytes(&Bodies(t.bodies)));
    // Plan G-0056 (room cargo) slice 1 appended `cargo` after `bodies`: part of the tail too.
    tail.extend(sa_net::codec::to_bytes(&t.cargo));
    // Spike 1 M4 slice 1 appended `wind` and `weather` after `cargo`: part of the tail too, in their short wire form.
    #[derive(serde::Serialize)]
    struct Wind(
        #[serde(with = "sa_server::wind::on_the_wire")] sa_server::wind::WindTuning,
        #[serde(with = "sa_server::wind::on_the_wire")] sa_server::wind::WeatherTuning,
    );
    tail.extend(sa_net::codec::to_bytes(&Wind(t.wind, t.weather)));
    assert!(
        all.ends_with(&tail),
        "M3's floating settings, the sky and the permanent piece budget are the last fields"
    );
    // Flight track run 1 (G-0027) appended five fields at the end of `space`, which comes just before `floating` in
    // postcard's bytes (`planet` isn't serialised): cut them out of the middle the same way (`without_flight_fields`).
    let head = without_flight_fields(t, &all[..all.len() - tail.len()], floating_tail);
    // Fix run 2 (G-0032) appended two fields at the end of `water`, which comes just before `space`: cut them out too.
    let head = without_player_water_fields(t, &head, floating_tail);
    // Fix run 9 (E-0050) appended `lone_drip_speed` at the end of `particles`, in the middle: cut it out too.
    let head = without_lone_drip_field(t, &head);
    // Fix run 15 appended `water_past_players` and `powder_moves_water_aside` at the end of `sim`: cut them out too.
    let head = without_past_players_field(t, &head);
    // HS-0 appended four fields at the end of `net`, in the middle: cut them out too.
    let head = without_player_news_fields(t, &head);
    let d = Tuning::default().floating;
    assert_eq!(
        (
            f.aboard,
            f.density_model,
            f.buoyancy,
            f.water_drag,
            f.settle_afloat
        ),
        (
            d.aboard,
            d.density_model,
            d.buoyancy,
            d.water_drag,
            d.settle_afloat
        ),
        "a legacy command changed an M3 floating setting"
    );
    assert_eq!(
        (
            f.room_water_weight,
            f.slosh_lag_s,
            f.leak_speed,
            f.leak_k,
            f.leak_cap,
            f.settle_on_ships
        ),
        (
            d.room_water_weight,
            d.slosh_lag_s,
            d.leak_speed,
            d.leak_k,
            d.leak_cap,
            d.settle_on_ships
        ),
        "a legacy command changed an M3 room water setting"
    );
    assert_eq!(
        (
            f.ships_diggable,
            f.dig_every_ticks,
            f.ships_can_sink,
            f.unsinkable_max_pct,
            f.room_water_min_g
        ),
        (
            d.ships_diggable,
            d.dig_every_ticks,
            d.ships_can_sink,
            d.unsinkable_max_pct,
            d.room_water_min_g
        ),
        "a legacy command changed an M3 run 5a setting"
    );
    assert_eq!(
        (f.own_splash_px, f.own_splash_speed),
        (d.own_splash_px, d.own_splash_speed),
        "a legacy command changed an M3 run 6a setting"
    );
    assert_eq!(
        f.water_out_beside, d.water_out_beside,
        "a legacy command changed fix run 8's setting"
    );
    assert_eq!(
        f.powder_ground_px, d.powder_ground_px,
        "a legacy command changed fix run 16's setting"
    );
    assert_eq!(
        (
            f.pour_rate,
            f.pour_max_angle_deg,
            f.room_water_fits_bodies,
            f.room_water_floats_bodies,
            f.crate_net_hull_only,
            f.falling_water_lifts
        ),
        (
            d.pour_rate,
            d.pour_max_angle_deg,
            d.room_water_fits_bodies,
            d.room_water_floats_bodies,
            d.crate_net_hull_only,
            d.falling_water_lifts
        ),
        "a legacy command changed fix run 17's settings"
    );
    assert_eq!(
        (
            f.room_water_feels_thrust,
            f.room_water_feel_min_g,
            f.spill_covered
        ),
        (
            d.room_water_feels_thrust,
            d.room_water_feel_min_g,
            d.spill_covered
        ),
        "a legacy command changed ship tests S4's settings"
    );
    assert_eq!(
        (f.water_meet, f.meet_speed),
        (d.water_meet, d.meet_speed),
        "a legacy command changed I-0161 run 2 S3's water settings"
    );
    assert_eq!(
        t.sky,
        Tuning::default().sky,
        "a legacy command changed a sky setting"
    );
    assert_eq!(
        t.max_permanent_pieces,
        Tuning::default().max_permanent_pieces,
        "a legacy command changed the permanent piece budget"
    );
    assert_eq!(
        t.background,
        Tuning::default().background,
        "a legacy command changed a background-wall setting"
    );
    // Background walls part B (G-0039): mining crumbs and the back-wall hole rate have no legacy command either.
    assert_eq!(
        (t.mining, t.crumbs, f.back_hole_rate),
        (
            Tuning::default().mining,
            Tuning::default().crumbs,
            d.back_hole_rate
        ),
        "a legacy command changed a mining-crumb setting"
    );
    assert_eq!(
        t.bodies,
        Tuning::default().bodies,
        "a legacy command changed a bodies setting (plan G-0045)"
    );
    assert_eq!(
        t.cargo,
        Tuning::default().cargo,
        "a legacy command changed a room cargo setting (plan G-0056)"
    );
    fnv64(&head)
}

/// `head` (every byte of a tuning before the floating tail) without the flight track's five appended `space` fields
/// (G-0027: flight model and landing helpers), checked to be their defaults: no legacy command may touch them.
/// `floating_tail` = how many bytes of `floating` are M3's appended fields (already cut off `head`).
fn without_flight_fields(t: &Tuning, head: &[u8], floating_tail: usize) -> Vec<u8> {
    let s = &t.space;
    let flight = sa_net::codec::to_bytes(&(
        s.flight_model,
        s.landing_assist,
        s.landing_assist_height_px,
        s.landing_assist_lift,
        s.landing_assist_level,
    ));
    let floating_old = sa_net::codec::to_bytes(&t.floating).len() - floating_tail;
    let end_of_space = head.len() - floating_old;
    let start = end_of_space - flight.len();
    assert_eq!(
        &head[start..end_of_space],
        &flight[..],
        "the flight fields are the end of `space`"
    );
    let d = Tuning::default().space;
    assert_eq!(
        (s.flight_model, s.landing_assist, s.landing_assist_height_px),
        (d.flight_model, d.landing_assist, d.landing_assist_height_px),
        "a legacy command changed a flight setting"
    );
    assert_eq!(
        (s.landing_assist_lift, s.landing_assist_level),
        (d.landing_assist_lift, d.landing_assist_level),
        "a legacy command changed a landing helper"
    );
    let mut out = head[..start].to_vec();
    out.extend_from_slice(&head[end_of_space..]);
    out
}

/// Fix run 18 (E-0100): a tuning's bytes `all` without `zone.flooding_near_ticks`, appended at the end of `zone` in
/// the middle of the bytes, checked to be its default (no legacy command may touch it). Found as the one byte that
/// changes when that field alone is set to another one-byte value (postcard writes a u32 under 128 as one byte).
fn without_flooding_near_field(t: &Tuning, all: &[u8]) -> Vec<u8> {
    let d = Tuning::default().zone.flooding_near_ticks;
    assert_eq!(
        t.zone.flooding_near_ticks, d,
        "a legacy command changed fix run 18's zone setting"
    );
    assert!(d < 127, "one byte in postcard");
    let mut other = *t;
    other.zone.flooding_near_ticks = d + 1;
    let moved = sa_net::codec::to_bytes(&other);
    assert_eq!(moved.len(), all.len(), "the same length");
    let at: Vec<usize> = (0..all.len()).filter(|&i| all[i] != moved[i]).collect();
    assert_eq!(at.len(), 1, "the field is one byte");
    let mut out = all[..at[0]].to_vec();
    out.extend_from_slice(&all[at[0] + 1..]);
    out
}

/// `head` without HS-0's four `net` fields (positions by interest), appended at the end of `net` (a bool and three
/// small numbers: one byte each in postcard), in the middle of the bytes: cut out the same way as fix run 15's, checked
/// to be their defaults (no legacy command may touch them).
fn without_player_news_fields(t: &Tuning, head: &[u8]) -> Vec<u8> {
    let n = sa_net::codec::to_bytes(&t.net);
    let at: Vec<usize> = (0..=head.len().saturating_sub(n.len()))
        .filter(|&i| head[i..i + n.len()] == n[..])
        .collect();
    assert_eq!(at.len(), 1, "`net`'s bytes appear once");
    let ours = |t: &Tuning| {
        let n = t.net;
        (
            n.all_players_every_tick,
            n.players_near_most,
            n.players_crowd_every,
            n.players_far_every,
        )
    };
    assert_eq!(
        ours(t),
        ours(&Tuning::default()),
        "a legacy command changed an HS-0 setting"
    );
    let end = at[0] + n.len();
    let mut out = head[..end - 4].to_vec();
    out.extend_from_slice(&head[end..]);
    out
}

/// `head` without fix run 15's two `sim` fields, `water_past_players` (E-0090) and `powder_moves_water_aside`
/// (E-0087, E-0091), appended at the end of `sim` (bools: one byte each in postcard), in the middle of the bytes: cut
/// out the same way as the lone drip speed, checked to be their defaults (no legacy command may touch them).
fn without_past_players_field(t: &Tuning, head: &[u8]) -> Vec<u8> {
    let s = sa_net::codec::to_bytes(&t.sim);
    let at: Vec<usize> = (0..=head.len().saturating_sub(s.len()))
        .filter(|&i| head[i..i + s.len()] == s[..])
        .collect();
    assert_eq!(at.len(), 1, "`sim`'s bytes appear once");
    let d = Tuning::default().sim;
    assert_eq!(
        (t.sim.water_past_players, t.sim.powder_moves_water_aside),
        (d.water_past_players, d.powder_moves_water_aside),
        "a legacy command changed fix run 15's water settings"
    );
    let end = at[0] + s.len();
    let mut out = head[..end - 2].to_vec();
    out.extend_from_slice(&head[end..]);
    out
}

/// Fix run 9 (E-0050): `head` without `particles.lone_drip_speed`, the last field of `particles` (8 bytes, an f64),
/// checked to be its default: no legacy command may touch it. `particles` sits in the middle of `Tuning`, so it is
/// found by its own bytes (they appear exactly once).
/// I-0161 run 2 S1 appended `particles.heavy_sink_in_water` (1 byte, a bool) after it, and S3 `particles.splash_way`
/// (1 byte, a choice) and `particles.spray_air_drag` (8 bytes): cut out the same way.
fn without_lone_drip_field(t: &Tuning, head: &[u8]) -> Vec<u8> {
    let p = sa_net::codec::to_bytes(&t.particles);
    let at: Vec<usize> = (0..=head.len().saturating_sub(p.len()))
        .filter(|&i| head[i..i + p.len()] == p[..])
        .collect();
    assert_eq!(at.len(), 1, "`particles`' bytes appear once");
    assert_eq!(
        t.particles.lone_drip_speed,
        Tuning::default().particles.lone_drip_speed,
        "a legacy command changed fix run 9's particle setting"
    );
    assert_eq!(
        t.particles.heavy_sink_in_water,
        Tuning::default().particles.heavy_sink_in_water,
        "a legacy command changed I-0161 run 2 S1's particle setting"
    );
    let d = Tuning::default().particles;
    assert_eq!(
        (t.particles.splash_way, t.particles.spray_air_drag),
        (d.splash_way, d.spray_air_drag),
        "a legacy command changed I-0161 run 2 S3's splash settings"
    );
    let end = at[0] + p.len();
    let mut out = head[..end - 8 - 1 - 1 - 8].to_vec();
    out.extend_from_slice(&head[end..]);
    out
}

/// `head` (as [`without_flight_fields`] left it: the flight fields already cut out of `space`) without fix run 2's
/// two appended `water` fields (`fall_push`, `flows_past`; G-0032) and fix run 3's five after them (`body_px`,
/// `held_look_px`, `head_look_px`, `flows_past_px`, `fall_push_swim_top`; G-0033, I-0144), checked to be their
/// defaults: no legacy command may touch them. `water` is serialised just before `space`, which is just before
/// `floating`'s old part.
fn without_player_water_fields(t: &Tuning, head: &[u8], floating_tail: usize) -> Vec<u8> {
    let (w, s) = (&t.water, &t.space);
    let fields = sa_net::codec::to_bytes(&(
        w.fall_push,
        w.flows_past,
        w.body_px,
        w.held_look_px,
        w.head_look_px,
        w.flows_past_px,
        w.fall_push_swim_top,
        w.flows_round_px,          // fix run 9 (E-0049), appended after fix run 3's
        w.push_max_rise_px,        // fix run 10a (E-0051/E-0065), after fix run 9's
        w.waves_follow_gravity,    // gravity everywhere S2 (G-0049), after fix run 10a's
        w.splashes_follow_gravity, // gravity everywhere S2
    ));
    let flight = sa_net::codec::to_bytes(&(
        s.flight_model,
        s.landing_assist,
        s.landing_assist_height_px,
        s.landing_assist_lift,
        s.landing_assist_level,
    ));
    let floating_old = sa_net::codec::to_bytes(&t.floating).len() - floating_tail;
    let space_old = sa_net::codec::to_bytes(&t.space).len() - flight.len();
    let end_of_water = head.len() - floating_old - space_old;
    let start = end_of_water - fields.len();
    assert_eq!(
        &head[start..end_of_water],
        &fields[..],
        "fix run 2's fields are the end of `water`"
    );
    let d = Tuning::default().water;
    assert_eq!(
        (w.fall_push, w.flows_past),
        (d.fall_push, d.flows_past),
        "a legacy command changed a fix run 2 water setting"
    );
    assert_eq!(
        (
            w.body_px,
            w.held_look_px,
            w.head_look_px,
            w.flows_past_px,
            w.fall_push_swim_top
        ),
        (
            d.body_px,
            d.held_look_px,
            d.head_look_px,
            d.flows_past_px,
            d.fall_push_swim_top
        ),
        "a legacy command changed a fix run 3 water setting"
    );
    assert_eq!(
        w.flows_round_px, d.flows_round_px,
        "a legacy command changed fix run 9's water setting"
    );
    assert_eq!(
        w.push_max_rise_px, d.push_max_rise_px,
        "a legacy command changed fix run 10a's water setting"
    );
    assert_eq!(
        (w.waves_follow_gravity, w.splashes_follow_gravity),
        (d.waves_follow_gravity, d.splashes_follow_gravity),
        "a legacy command changed a gravity S2 water setting"
    );
    let mut out = head[..start].to_vec();
    out.extend_from_slice(&head[end_of_water..]);
    out
}

/// Today's result for every probe: `<command> <hash>` lines.
fn lines_now() -> Vec<String> {
    probes()
        .into_iter()
        .map(|c| {
            let text = format!("{c:?}");
            let mut t = golden_base();
            t.apply(c);
            format!("{text} {:016x}", hash(&t))
        })
        .collect()
}

/// The tuning the golden was recorded on: today's defaults with Spike 1's atmosphere (hold height 1,000, edge of space
/// 1,600, scale height 400). The flight track (plan G-0027 part C) made the default atmosphere taller; the golden is
/// never regenerated, so the probes keep the base they were recorded on.
fn golden_base() -> Tuning {
    let mut t = Tuning::default();
    t.space = t.space.with_spike1_atmosphere();
    t
}

/// The golden file's probe lines (comments and blank lines skipped).
fn golden_lines() -> Vec<String> {
    let text = std::fs::read_to_string(golden_path()).expect("the golden file (T0) is committed");
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// T0: write the golden file once (only with `SA_WRITE_TUNING_GOLDEN=1`, never over an existing one), and save
/// today's default tuning as RON where `SA_WRITE_TUNING_DEFAULT` says. `SA_DUMP_TUNING_TABLE=<path>` writes the
/// settings table as one line per row (key, tab, kind and range, label, legacy command), for reviews and reports.
#[test]
fn write_the_golden_once_when_asked() {
    if let Ok(path) = std::env::var("SA_WRITE_TUNING_DEFAULT") {
        std::fs::write(path, ron::to_string(&Tuning::default()).unwrap()).unwrap();
    }
    if let Ok(path) = std::env::var("SA_DUMP_TUNING_TABLE") {
        let lines: Vec<String> = rows()
            .iter()
            .map(|r| {
                let risk = if r.risk.is_some() { " (!)" } else { "" };
                let yours = r.yours.unwrap_or("-");
                let kind = format!("{:?}", r.kind);
                format!(
                    "{} | {} | {kind} | {}{risk} | {} | {yours}",
                    r.key, r.tab, r.label, r.legacy
                )
            })
            .collect();
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }
    if std::env::var("SA_WRITE_TUNING_GOLDEN").as_deref() != Ok("1") {
        return;
    }
    let path = golden_path();
    assert!(
        !path.exists(),
        "the golden file exists: it is never rewritten"
    );
    let lines = lines_now();
    let mut text = String::from(
        "# Spike 1 bridge T0: every legacy setting command at its probe values, applied to Tuning::default(),\n\
         # written from the untouched code (main 3c56ca0) before the settings table. `<command> <FNV-1a 64 of the\n\
         # tuning's postcard bytes>`. Never regenerated: `tests/tuning_golden.rs` compares against it.\n",
    );
    text.push_str(&format!("# {} probes\n", lines.len()));
    for l in lines {
        text.push_str(&l);
        text.push('\n');
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
}

/// T0/T2: every legacy command at every probe value gives exactly the golden result, and `Set` with the same key and
/// value gives exactly what the legacy command gives. The one deliberate difference from the golden (GP-07): a NaN
/// float now gives the setting's default (the golden recorded NaN passing straight through), so for a NaN probe the
/// result must be the default tuning and the golden must NOT be (proving it really was the NaN case).
#[test]
fn every_legacy_command_gives_the_golden_result() {
    let golden = golden_lines();
    let probes = probes();
    assert_eq!(probes.len(), golden.len(), "the probe list changed");
    let base_hash = format!("{:016x}", hash(&golden_base()));
    let default_hash = format!("{:016x}", hash(&Tuning::default()));
    let mut wrong = Vec::new();
    for (cmd, g) in probes.into_iter().zip(&golden) {
        let (text, golden_hash) = g.rsplit_once(' ').expect("`<command> <hash>`");
        // A NaN gives the setting's default: checked on today's defaults (the flight track moved three of them).
        let base = if text.contains("NaN") {
            Tuning::default()
        } else {
            golden_base()
        };
        let mut legacy = base;
        legacy.apply(cmd.clone());
        assert_eq!(text, format!("{cmd:?}"), "the golden's probe order");
        let now = format!("{:016x}", hash(&legacy));
        let expect = if text.contains("NaN") {
            assert_ne!(golden_hash, base_hash, "{text}: today NaN passed through");
            default_hash.as_str()
        } else {
            golden_hash
        };
        if now != expect {
            wrong.push(format!("{text}: now {now}, expected {expect}"));
        }
        let (key, value) = from_legacy(&cmd).expect("a setting command");
        let mut set = base;
        set.apply(DebugCmd::Set {
            key: key.into(),
            value,
        });
        if set != legacy && !text.contains("NaN") {
            wrong.push(format!(
                "{text}: Set({key}) differs from the legacy command"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The legacy name a row records for a command: `Gravity`, or `Space(AirDrag)` for the grouped tabs.
fn legacy_name(cmd: &DebugCmd) -> String {
    let text = format!("{cmd:?}");
    let outer: String = text.chars().take_while(|c| c.is_alphanumeric()).collect();
    match outer.as_str() {
        "Particles" | "Ship" | "Water" | "Space" | "Floating" => {
            let inner: String = text[outer.len() + 1..]
                .chars()
                .take_while(|c| c.is_alphanumeric())
                .collect();
            format!("{outer}({inner})")
        }
        _ => outer,
    }
}

/// T1: every legacy setting command has exactly one row (the row whose `legacy` names it), and every row is reached
/// by exactly one legacy command.
#[test]
fn every_legacy_command_has_exactly_one_row() {
    let mut by_legacy: std::collections::BTreeMap<String, &'static str> = Default::default();
    for cmd in probes() {
        let (key, _) = from_legacy(&cmd).expect("a setting command");
        let name = legacy_name(&cmd);
        let row = row(key).unwrap_or_else(|| panic!("{name}: no row '{key}'"));
        assert_eq!(row.legacy, name, "{key}");
        let first = by_legacy.entry(name.clone()).or_insert(key);
        assert_eq!(*first, key, "{name} maps to two keys");
    }
    let keys: std::collections::BTreeSet<&str> = by_legacy.values().copied().collect();
    assert_eq!(keys.len(), by_legacy.len(), "two commands share a row");
    // Spike 1 M3 slice B: rows added after the bridge have no legacy command (`legacy` empty; listed exactly in
    // `tuning_table/tests.rs` SET_ONLY). Every row WITH one is reached by exactly one command.
    let with_legacy = rows().iter().filter(|r| !r.legacy.is_empty()).count();
    assert_eq!(keys.len(), with_legacy, "a row no legacy command reaches");
    assert_eq!(with_legacy, 143);
}
