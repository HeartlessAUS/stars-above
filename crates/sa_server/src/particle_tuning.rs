//! # The F5 Particles tab's numbers (M4 slices 3 and 4, G-0015)
//!
//! **What it's for.** Everything about pieces settling back into pixels, pixel particles, chips and splashes that
//! can reasonably be a choice lives here, in one struct inside the server's [`Tuning`] (`tuning.particles`). Each
//! one changes live from the F5 **Particles** tab through `DebugCmd::Particles(ParticleCmd)`, so the server stays
//! the authority. Numbers marked ⚠ can surprise (or cost) when pushed far.
//!
//! ```text
//!  F5 Particles tab ──DebugCmd::Particles(cmd) or Set──► Tuning::apply ──► the settings table (rows and ranges in
//!                                                        `tuning_table/particles.rs`) ──► tuning.particles.*
//! ```
//!
//! WHY its own file and struct: the Crumble tab was full, and keeping the slice 3–4 settings together means the
//! code that uses them (`crumble/settle.rs`, `crumble/chips.rs`, `particles.rs`, `splash.rs`) has one place to look.

use sa_net::SplashAmount;

/// The F5 Particles tab: settling, particles, chips and splashes. Defaults from the spec (G-0015) and A-0017.
/// Saved with the world (M6) as part of [`Tuning`], so `#[serde(default)]` like it: a save from before a field
/// existed loads with that field's default.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ParticleTuning {
    // ---- Settling (pieces turn back into pixels) ----
    /// On (default): a piece that has stayed slow for `rest_ticks` turns back into pixels in the grid. Off: the slice
    /// 2 world, pieces stay pieces once they land (for comparing).
    pub settle: bool,
    /// How long (ticks) a piece must stay slow before it settles. 30 = half a second. 1 to 600.
    pub rest_ticks: u32,
    /// "Slow" means moving slower than this (px/s; 8 = one block a second). Rapier putting a piece to sleep also
    /// counts as slow. 0 to 200.
    pub rest_speed: f64,
    /// "Slow" also means turning slower than this (radians per second; 0.2 ≈ 11° a second). 0 to 5.
    pub rest_spin: f64,
    /// A settling piece tilted less than this many degrees from a quarter turn is turned to the quarter turn exactly
    /// (15 = default; 0 = never snap, every piece settles at the angle it stopped at). 0 to 45.
    pub snap_angle_deg: f64,
    /// On (default, A-0017): a settling piece that is square to the grid slides up to 4 px onto the block grid, if
    /// that spot overlaps no rock, piece or player. WHY: a piece settling between grid lines splits every block into
    /// part-blocks the support rule ignores (under 32 px), so they'd turn to rubble; snapped, blocks stay whole.
    pub snap_to_blocks: bool,
    /// The settle budget: at most this many piece pixels settle back into the world in one tick, the lowest pieces
    /// first, then those nearest a player (a piece bigger than the budget still settles, alone in its tick, so nothing
    /// waits for ever). The rest stay pieces, resting, and settle in the next ticks. 0 = no limit. Default 256 px
    /// (one 2 × 2-block island a tick), from measuring `net-many-pieces` (300 islands): see the script's header.
    /// WHY: unlimited, a pile settled dozens of pieces in one tick (measured 37 ms, over the 16.7 ms tick; 8.5 ms
    /// with the budget), each one jostling its neighbours, and the guest's near chunks fell 20 ticks behind. ⚠ 0 or
    /// high: those bursts; low: pieces stay pieces (bodies in the physics world) longer. 0 to 100,000.
    pub settle_px_per_tick: u32,
    // ---- Particles ----
    /// Most flying particles at once. ⚠ More = slower (each one is stepped every tick). Over the cap the OLDEST land
    /// at once, where they are; none are deleted. 0 to 50,000.
    pub max_particles: u32,
    /// How hard a landing must be to knock pixels off a piece: its mass (kg) times the speed it lost in one tick (m/s;
    /// a block is half a metre). A 1-block stone cube weighs 2.6 kg; a 2 × 2 one falling 8 blocks lands at about
    /// 220. 0 = every landing chips. 0 to 100,000.
    pub chip_impulse: f64,
    /// The most pixels one hard landing knocks off (from the outline facing the hit). 0 = no chips. 0 to 256.
    pub chip_max_px: u32,
    /// Off (default, the M3 decision): crumbs left by mining drop in the pixel grid. On: they fly as particles first,
    /// with a little random speed (they still land as crumbs).
    pub crumbs_fly: bool,
    /// How fast (px/s) a clashing pixel is thrown up and out when a piece settles where something already is.
    /// 0 to 600.
    pub clash_speed: f64,
    /// Chips fly off at this share of the speed the landing lost (0.5 = half). 0 to 2.
    pub chip_speed_share: f64,
    /// Share of a heavy particle's speed water takes away each tick it flies through water (0.15). Water particles
    /// stop at water: they land on it. 0 to 1.
    pub water_drag: f64,
    // ---- Splashes (slice 4) ----
    /// Share of the water a fast body pushes aside that is thrown as particles: off 0 / low 25% / medium 50%
    /// (default, A-0017) / ⚠ high 100% (more network traffic). The rest is pushed aside as before.
    pub splash: SplashAmount,
    /// A piece or player entering water faster than this (px/s) splashes. 300 ≈ falling 6 blocks at 1 g (a running
    /// jump into a pool is about 250, so it doesn't splash). 0 to 2,000.
    pub splash_speed: f64,
    /// Splash water flies at this share of the body's speed (0.6). 0 to 2.
    pub splash_throw_share: f64,
    /// Fix run 9 (E-0050): a lone water pixel (no water beside it, a drip on the ground) a player splashes flies at most
    /// this fast (px/s; 120 default ≈ 8 px high at 1 g; 0 = no limit, as before). WHY: a drip got the full splash a
    /// body of water gets, so landing beside one threw it far up (Hearty: "single drips can rise quite high").
    pub lone_drip_speed: f64,
    /// I-0161 run 2 S1 (G-0058, main's decision on `pillar-by-sinking-ship`): a HEAVY particle (sand, gravel, a
    /// crumb, a stone chip: denser than water) that stops in water lands right there, swapping places with that
    /// water pixel (the water goes to the nearest free cell, as it would as the grain sank). Off (as before): it was
    /// put on the nearest free cell ABOVE, the water's surface, and sank back from there, so flung sand piled up on
    /// the sea. Light chips (planks) keep the old rule: they float.
    pub heavy_sink_in_water: bool,
    /// I-0161 run 2 S3 (`meet.rs`): which way the water a PIECE hits is thrown. Free side (default): water hit in the
    /// air is carried along and slides back past the hull, a pool throws a crown up and to both sides. ⚠ Back fan: as
    /// before S3, straight back against the motion wherever the water was. Players keep the back fan.
    pub splash_way: crate::meet::SplashWay,
    /// I-0161 run 2 S3 (`meet.rs`): how fast the air slows water a piece hit out of the air (share of its sideways and
    /// upward speed a second; 0 to 40, default 20). WHY: the drops start at the hull's own speed, and without air a
    /// coasting ship (which the air does slow) is overtaken by its own spray. 0 = no air, like every other particle.
    pub spray_air_drag: f64,
}

impl Default for ParticleTuning {
    fn default() -> Self {
        ParticleTuning {
            settle: true,
            rest_ticks: 30,
            rest_speed: 8.0,
            rest_spin: 0.2,
            snap_angle_deg: 15.0,
            snap_to_blocks: true,
            settle_px_per_tick: 256,
            max_particles: 5_000,
            chip_impulse: 150.0,
            chip_max_px: 12,
            crumbs_fly: false,
            clash_speed: 60.0,
            chip_speed_share: 0.5,
            water_drag: 0.15,
            splash: SplashAmount::Medium,
            splash_speed: 300.0,
            splash_throw_share: 0.6,
            lone_drip_speed: 120.0,
            heavy_sink_in_water: true,
            splash_way: crate::meet::SplashWay::FreeSide,
            spray_air_drag: 20.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::Tuning;
    use sa_net::{DebugCmd, ParticleCmd};

    #[test]
    fn the_particles_tab_changes_its_numbers_within_limits() {
        let mut t = Tuning::default();
        let p = t.particles;
        assert!(
            p.settle && p.snap_to_blocks && !p.crumbs_fly,
            "spec defaults"
        );
        assert_eq!((p.rest_ticks, p.max_particles), (30, 5_000));
        assert_eq!(p.splash, SplashAmount::Medium, "A-0017");
        assert!(t.sim.only_mining_crumbs_fade, "rubble never fades");
        for c in [
            ParticleCmd::Settle(false),
            ParticleCmd::RestTicks(0),
            ParticleCmd::RestSpeed(-4.0),
            ParticleCmd::SnapAngleDeg(90.0),
            ParticleCmd::MaxParticles(1_000_000),
            ParticleCmd::ChipMaxPx(-1),
            ParticleCmd::SplashAmount(SplashAmount::High),
            ParticleCmd::ParticleWaterDrag(3.0),
            ParticleCmd::OnlyMiningCrumbsFade(false),
            ParticleCmd::SettlePxPerTick(-5),
        ] {
            t.apply(DebugCmd::Particles(c));
        }
        let p = t.particles;
        assert!(!p.settle);
        assert_eq!(
            (p.rest_ticks, p.rest_speed, p.snap_angle_deg),
            (1, 0.0, 45.0)
        );
        assert_eq!((p.max_particles, p.chip_max_px), (50_000, 0));
        assert_eq!((p.splash.share(), p.water_drag), (1.0, 1.0));
        assert!(!t.sim.only_mining_crumbs_fade);
        assert_eq!(p.settle_px_per_tick, 0, "clamped: 0 = no limit");
        t.apply(DebugCmd::Particles(ParticleCmd::SettlePxPerTick(
            10_000_000,
        )));
        assert_eq!(t.particles.settle_px_per_tick, 100_000);
    }

    /// A save made before the settle budget existed loads with its default (serde default on the struct).
    #[test]
    fn an_older_particles_section_gets_the_default_settle_budget() {
        let old = "(settle: false, rest_ticks: 45)";
        let p: ParticleTuning = ron::from_str(old).unwrap();
        assert!(!p.settle);
        assert_eq!(p.rest_ticks, 45);
        assert_eq!(
            p.settle_px_per_tick,
            ParticleTuning::default().settle_px_per_tick
        );
    }
}
