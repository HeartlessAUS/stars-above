//! The F5 **Particles** tab's settings: settling, pixel particles, chips and splashes (M4 slices 3–4,
//! `particle_tuning.rs`). Ranges = the old clamps exactly. (Its one simulation switch, "only mining crumbs fade",
//! sits on the Crumbs tab.)

use super::{TuningRow, choice_row};
use sa_net::SplashAmount;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = settling();
    rows.extend(particles());
    rows.extend(splashes());
    rows
}

/// Settling: pieces at rest turning back into pixels.
fn settling() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("particles.settle", |t| &mut t.particles.settle)
            .label("settle pieces at rest into pixels")
            .help("On: a piece that stays slow for the rest time turns back into pixels. Off: pieces stay pieces once they land.")
            .legacy("Particles(Settle)"),
        TuningRow::uint("particles.rest_ticks", 1, 600, |t| &mut t.particles.rest_ticks)
            .label("rest time (ticks; 30 = 0.5 s)")
            .help("How long (ticks) a piece must stay slow before it settles. 30 = half a second.")
            .legacy("Particles(RestTicks)"),
        TuningRow::float("particles.rest_speed", 0.0, 200.0, |t| &mut t.particles.rest_speed)
            .label("rest speed (px/s)")
            .help("\"Slow\" for settling means moving slower than this (px/s; 8 = one block a second).")
            .legacy("Particles(RestSpeed)"),
        TuningRow::float("particles.rest_spin", 0.0, 5.0, |t| &mut t.particles.rest_spin)
            .label("rest spin (radians/s)")
            .help("\"Slow\" also means turning slower than this (radians per second; 0.2 is about 11 degrees a second).")
            .legacy("Particles(RestSpin)"),
        TuningRow::float("particles.snap_angle_deg", 0.0, 45.0, |t| &mut t.particles.snap_angle_deg)
            .label("snap to 90 deg within (0 = off)")
            .help("A settling piece tilted less than this many degrees from a quarter turn is turned to it exactly.")
            .legacy("Particles(SnapAngleDeg)"),
        TuningRow::switch("particles.snap_to_blocks", |t| &mut t.particles.snap_to_blocks)
            .label("snap to block grid (up to 4 px)")
            .help("On: a settling piece square to the grid slides up to 4 px onto the block grid if that spot is free.")
            .legacy("Particles(SnapToBlocks)"),
        TuningRow::uint("particles.settle_px_per_tick", 0, 100_000, |t| &mut t.particles.settle_px_per_tick)
            .label("settle px a tick (!) 0 = no limit")
            .help("At most this many piece pixels settle back into the world in one tick, lowest and nearest a player first.")
            .risk("0 or high: a big collapse settles in one slow tick; low: pieces stay pieces longer")
            .legacy("Particles(SettlePxPerTick)"),
    ]
}

/// Pixel particles and chips.
fn particles() -> Vec<TuningRow> {
    vec![
        TuningRow::uint("particles.max_particles", 0, 50_000, |t| &mut t.particles.max_particles)
            .label("max particles (!) more = slower")
            .help("Most flying particles at once. Over the cap the oldest land at once, where they are; none are deleted.")
            .risk("more = slower: each one is stepped every tick")
            .legacy("Particles(MaxParticles)"),
        TuningRow::float("particles.chip_impulse", 0.0, 100_000.0, |t| &mut t.particles.chip_impulse)
            .label("chip impulse (kg m/s) to chip")
            .help("How hard a landing must be to knock pixels off a piece (mass times speed lost). 0 = every landing chips.")
            .legacy("Particles(ChipImpulse)"),
        TuningRow::uint("particles.chip_max_px", 0, 256, |t| &mut t.particles.chip_max_px)
            .label("px one landing chips (0 = off)")
            .help("The most pixels one hard landing knocks off (from the outline facing the hit). 0 = no chips.")
            .legacy("Particles(ChipMaxPx)"),
        TuningRow::switch("particles.crumbs_fly", |t| &mut t.particles.crumbs_fly)
            .label("mining crumbs fly as particles")
            .help("Off (default): crumbs left by mining drop in the pixel grid. On: they fly as particles first.")
            .legacy("Particles(CrumbsFly)"),
        TuningRow::float("particles.clash_speed", 0.0, 600.0, |t| &mut t.particles.clash_speed)
            .label("clash throw speed (px/s)")
            .help("How fast (px/s) a clashing pixel is thrown up and out when a piece settles where something already is.")
            .legacy("Particles(ClashSpeed)"),
        TuningRow::float("particles.chip_speed_share", 0.0, 2.0, |t| &mut t.particles.chip_speed_share)
            .label("chip bounce (share of speed lost)")
            .help("Chips fly off at this share of the speed the landing lost (0.5 = half).")
            .legacy("Particles(ChipSpeedShare)"),
        TuningRow::float("particles.water_drag", 0.0, 1.0, |t| &mut t.particles.water_drag)
            .label("water drag on particles (a tick)")
            .help("Share of a heavy particle's speed water takes away each tick it flies through water.")
            .legacy("Particles(ParticleWaterDrag)"),
    ]
}

/// Splashes (slice 4).
fn splashes() -> Vec<TuningRow> {
    vec![
        choice_row!("particles.splash", SplashAmount, particles.splash)
            .label("splash amount")
            .help("Share of the water a fast body pushes aside that is thrown as particles; the rest is pushed aside.")
            .risk("high (100%) = more particles to send over the network")
            .legacy("Particles(SplashAmount)"),
        TuningRow::float("particles.splash_speed", 0.0, 2000.0, |t| &mut t.particles.splash_speed)
            .label("splash from speed (px/s)")
            .help("A piece or player entering water faster than this (px/s) splashes. 300 is about falling 6 blocks at 1 g.")
            .legacy("Particles(SplashSpeed)"),
        TuningRow::float("particles.splash_throw_share", 0.0, 2.0, |t| &mut t.particles.splash_throw_share)
            .label("splash throw (x body speed)")
            .help("Splash water flies at this share of the body's speed.")
            .legacy("Particles(SplashThrowShare)"),
        TuningRow::float("particles.lone_drip_speed", 0.0, 2000.0, |t| &mut t.particles.lone_drip_speed)
            .label("lone drip splash top (px/s)")
            .help("A single drop of water lying on its own (no water beside it) that you splash flies at most this fast. 120 = about 8 px high. 0 = no limit: it flies as fast as water from a pool, which threw lone drips high into the air when you landed or jumped beside them."),
    ]
}
