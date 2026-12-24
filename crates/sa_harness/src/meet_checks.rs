//! # The harness's water checks: fast bodies meeting water (I-0161 run 2, slice S3; plan G-0058)
//!
//! **What it's for.** Slice S3 makes a fast body pay for the water it hits by that water's mass, and throws the water
//! the right way (`sa_server` `meet.rs`). These checks read what it did:
//! - `WaterMet(min, max)`: water pixels fast bodies paid for since the mark. `max: 0` proves nothing ever reached the
//!   meet speed in water, so the new rule can't have touched the scene.
//! - `BodySpeedY(body, min, max)`: a body's up-down speed now (px/s, down +): how fast it still sinks.
//! - `FasterThan(body, than, min, max)`: one body's speed as a multiple of another's, now.
//! - `BodyBottomY`, `BodySpeedX`, `MomentumLedger` come from S1 and run 1.
//! - `SplashMeanX(from, min, max)` / `SplashMeanY(from, min, max)`: the average speed the water thrown since the mark
//!   started with, sideways (right +) and up-down (down +), for water hit in the `Air` or in a `Pool`.
//! - `SprayBehind(body, min_pct, max_pct)`: the share of the water drops flying now that are behind the body's middle,
//!   seen the way it is going: does the spray stream back past the hull, or fly ahead of it?
//!
//! ```text
//!   lib.rs Runner::check ──(one of these)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with other tracks; this keeps its change to one block of variants, one match
//! arm and one module line.

use crate::floating_checks::{FloatBody, body_id};
use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::ThrownSum;

/// Where thrown water was hit (`SplashMeanX`, `SplashMeanY`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum HitWater {
    /// Falling, or with air under it: a falling column, a stream, a drip.
    Air,
    /// Held up by more water or by ground: a pool, the sea.
    Pool,
}

/// A body's velocity now (px/s, y DOWN), if it is there.
fn velocity(s: &Session, body: FloatBody) -> Option<(f64, f64)> {
    let id = body_id(s, body)?;
    s.server_pieces().get(&id).map(|p| {
        let (vx, vy, _) = p.velocity();
        (vx, vy)
    })
}

/// The water thrown since the mark from `from`: how many pixels, and their average speed (px/s, y DOWN).
fn thrown(s: &Session, mark: &Mark, from: HitWater) -> (u64, (f64, f64)) {
    let pick = |p: &sa_server::PloughCounts| -> ThrownSum {
        match from {
            HitWater::Air => p.water_from_air,
            HitWater::Pool => p.water_from_pool,
        }
    };
    let (now, then) = (pick(&s.crumble_stats().plough), pick(&mark.crumble.plough));
    let n = now.px - then.px;
    let k = n.max(1) as f64;
    (n, ((now.vx - then.vx) / k, (now.vy - then.vy) / k))
}

/// Evaluate one water check. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    match c {
        Check::WaterMet { min, max } => {
            let (now, then) = (s.crumble_stats().plough, mark.crumble.plough);
            let n = now.water_px - then.water_px;
            let flew = now.water_thrown_px - then.water_thrown_px;
            (
                (*min..=*max).contains(&n),
                format!(
                    "WaterMet {min}..{max}: fast bodies paid for {n} water pixels {since} ({flew} thrown)"
                ),
            )
        }
        Check::BodySpeedY { body, min, max } => match velocity(s, *body) {
            Some((_, vy)) => (
                (*min..=*max).contains(&vy),
                format!("BodySpeedY({body:?}) {min}..{max}: {vy:.1} px/s downwards now"),
            ),
            None => (false, format!("BodySpeedY({body:?}): there's no such body")),
        },
        Check::FasterThan {
            body,
            than,
            min,
            max,
        } => match (velocity(s, *body), velocity(s, *than)) {
            (Some(a), Some(b)) => {
                let (a, b) = (a.0.hypot(a.1), b.0.hypot(b.1));
                // WHY at least 1 px/s: a body at rest would make any other one infinitely faster.
                let times = a / b.max(1.0);
                (
                    (*min..=*max).contains(&times),
                    format!(
                        "FasterThan({body:?}, {than:?}) {min}..{max}: {times:.2} times as fast ({a:.1} against {b:.1} px/s)"
                    ),
                )
            }
            _ => (
                false,
                format!("FasterThan({body:?}, {than:?}): one of them isn't there"),
            ),
        },
        Check::SplashMeanX { from, min, max } => {
            let (n, (vx, _)) = thrown(s, mark, *from);
            (
                n > 0 && (*min..=*max).contains(&vx),
                format!(
                    "SplashMeanX({from:?}) {min}..{max}: {vx:.1} px/s sideways on average over {n} pixels {since}"
                ),
            )
        }
        Check::SplashMeanY { from, min, max } => {
            let (n, (_, vy)) = thrown(s, mark, *from);
            (
                n > 0 && (*min..=*max).contains(&vy),
                format!(
                    "SplashMeanY({from:?}) {min}..{max}: {vy:.1} px/s downwards on average over {n} pixels {since}"
                ),
            )
        }
        Check::SprayBehind {
            body,
            min_pct,
            max_pct,
        } => {
            let id = body_id(s, *body);
            let Some(p) = id.and_then(|id| s.server_pieces().get(&id)) else {
                return (
                    false,
                    format!("SprayBehind({body:?}): there's no such body"),
                );
            };
            let width = s.world.size().width_px() as f64;
            let (x0, _, x1, _) = p.bounds();
            let ahead = p.velocity().0.signum();
            let half = (x1 - x0) as f64 / 2.0;
            // How far each flying drop is ahead of the body's middle, the way it is going (px, the short way round).
            let at: Vec<f64> = (s.particles.iter())
                .filter(|d| s.materials.kind(d.cell) == sa_world::Behaviour::Liquid)
                .map(|d| ahead * sa_world::shortest_dx(p.pose.x, d.x as f64 + 0.5, width))
                .collect();
            let n = at.len();
            let behind = at.iter().filter(|&&d| d < 0.0).count();
            let past_bow = at.iter().filter(|&&d| d > half).count();
            let pct = behind as f64 * 100.0 / n.max(1) as f64;
            (
                n > 0 && (*min_pct..=*max_pct).contains(&pct),
                format!(
                    "SprayBehind({body:?}) {min_pct}..{max_pct}%: {pct:.0}% of {n} flying drops are behind its middle, {past_bow} ahead of its bow"
                ),
            )
        }
        _ => (false, format!("{c:?} isn't a water check")),
    }
}
