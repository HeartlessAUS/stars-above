//! # Pixel particles and settling: their messages (M4 slices 3 and 4, G-0015)
//!
//! **What it's for.** The F5 **Particles** tab's settings travel to the server as one [`DebugCmd`] variant,
//! `DebugCmd::Particles(ParticleCmd)`, so the server stays the authority (like every other F5 setting). And the
//! server tells clients where the flying pixels are with `ServerMsg::ParticleFrame`, a list of [`ParticleDot`]s.
//!
//! ```text
//!  F5 Particles tab ──ParticleCmd──► server tuning (settle, chips, splashes, particle cap)
//!  server particles ──ParticleFrame (every tick there are any)──► client draws one pixel per dot
//! ```
//!
//! WHY a frame of positions for now: it is the simplest message that is always right. M7 (G-0017) replaces it with
//! burst events (where, how many, a seed) that clients animate themselves; the server already collects those
//! bursts in one place per tick (`sa_server`'s `Particles::news`).
//!
//! [`DebugCmd`]: crate::DebugCmd

use serde::{Deserialize, Serialize};

/// How much of the water a fast body pushes aside is thrown as splash particles (the rest is pushed aside as before).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplashAmount {
    /// No splashes: all the water is pushed aside.
    Off,
    /// A quarter of it flies.
    Low,
    /// Half of it flies (the default, A-0017).
    #[default]
    Medium,
    /// All of it flies. ⚠ More particles = more to send over the network.
    High,
}

impl SplashAmount {
    /// The share of pushed-aside water that is thrown (0 to 1).
    pub fn share(self) -> f64 {
        match self {
            SplashAmount::Off => 0.0,
            SplashAmount::Low => 0.25,
            SplashAmount::Medium => 0.5,
            SplashAmount::High => 1.0,
        }
    }
}

/// The F5 **Particles** tab's settings (M4 slices 3 and 4). Sent as `DebugCmd::Particles(...)`; a script writes
/// e.g. `Debug(Particles(Settle(false)))`. Every number is clamped to a sensible range by the server.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ParticleCmd {
    /// On (default): pieces that have come to rest turn back into pixels. Off: the slice 2 world (they stay pieces).
    Settle(bool),
    /// Ticks a piece must be slow before it settles (30 = 0.5 s).
    RestTicks(i64),
    /// "Slow" for settling: moving slower than this (px/s).
    RestSpeed(f64),
    /// "Slow" for settling: turning slower than this (radians/s).
    RestSpin(f64),
    /// A settling piece within this many degrees of a quarter turn is turned to it exactly (0 = never).
    SnapAngleDeg(f64),
    /// On (default): a settling piece slides up to 4 px onto the block grid, if that spot is free.
    SnapToBlocks(bool),
    /// Most flying particles at once (⚠ more = slower). Over it, the oldest land at once.
    MaxParticles(i64),
    /// How hard a landing must be to knock pixels off a piece (kg × m/s).
    ChipImpulse(f64),
    /// The most pixels one hard landing knocks off.
    ChipMaxPx(i64),
    /// Off (default, the M3 decision): mining crumbs drop in the grid. On: they fly as particles.
    CrumbsFly(bool),
    /// Share of the pushed-aside water a fast body throws (off / low / medium / ⚠ high).
    SplashAmount(SplashAmount),
    /// A body entering water faster than this (px/s) splashes.
    SplashSpeed(f64),
    /// How fast (px/s) a clashing pixel is thrown up and out when a piece settles.
    ClashSpeed(f64),
    /// Chips fly off at this share of the speed the landing lost.
    ChipSpeedShare(f64),
    /// Splash water flies at this share of the body's speed.
    SplashThrowShare(f64),
    /// Share of a particle's speed water takes away each tick it flies through water (0 to 1).
    ParticleWaterDrag(f64),
    /// On (default): only crumbs that mining cut loose fade; settling rubble and other crumbs never do. Off: the M3
    /// rule, every landed crumb of a fading material may fade (⚠ settle rubble can vanish: pixels lost).
    OnlyMiningCrumbsFade(bool),
    /// Most piece pixels that settle back into the world in one tick (pieces nearest a player first; one piece
    /// bigger than this still settles, on its own). 0 = no limit. ⚠ 0 or high: a big collapse settles in one tick
    /// (a slow tick, and a burst of chunk changes guests get late); low: pieces stay pieces longer.
    /// (Added after the M7 C–D merge, for the 300-island `net-many-pieces` script; PROTOCOL_VERSION 4.)
    SettlePxPerTick(i64),
}

/// One flying pixel, as the client draws it: its world pixel (x wrapped into the strip, y down) and its byte
/// (material and flags, exactly as it will land).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticleDot {
    pub x: i32,
    pub y: i32,
    pub cell: u8,
}

impl ParticleDot {
    /// Bytes one dot would take on the wire (x and y as 2 bytes each, the byte): for the report and M7's budget.
    pub const WIRE_BYTES: usize = 5;
}
