//! # The harness's settling and particle checks (M4 slices 3–4, G-0015)
//!
//! **What it's for.** The script checks that look at pieces settling back into pixels and at pixel particles:
//! `Particles`, `ParticlesMade`, `Splashed`, `Chipped`, `Settled`, `Rubble` and `SettleTilt` (their meanings are on
//! the [`Check`] variants in `lib.rs`). Counts "since the last `Mark`" subtract the counter saved at the mark.
//!
//! ```text
//!   lib.rs Runner::check ──(one of the slice 3–4 checks)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with other tracks (M6, M7); keeping the new checks here keeps that file's
//! change to one match arm.

use crate::{Check, Mark};
use sa_client::session::Session;

/// Evaluate one slice 3–4 check. `since` is the "since mark '…'" phrase for the log line.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let p = s.particle_stats();
    let k = s.crumble_stats();
    let made =
        |stats: &sa_server::ParticleStats, kind: sa_server::BurstKind| stats.made[kind as usize];
    match c {
        Check::Particles { min, max } => {
            let n = s.server_particles();
            in_range(*min, *max, n, format!("Particles {min}..{max}: {n} flying"))
        }
        Check::ParticlesMade { min, max, kind } => {
            let (n, what) = match kind {
                None => (p.made_total() - mark.particles.made_total(), String::new()),
                Some(k) => {
                    let b = k.burst();
                    (
                        made(&p, b) - made(&mark.particles, b),
                        format!(" ({k:?} only)"),
                    )
                }
            };
            in_range(
                *min,
                *max,
                n,
                format!("ParticlesMade {min}..{max}{what}: {n} made {since}"),
            )
        }
        Check::Splashed { min, max } => {
            let kind = sa_server::BurstKind::Splash;
            let n = made(&p, kind) - made(&mark.particles, kind);
            in_range(
                *min,
                *max,
                n,
                format!("Splashed {min}..{max}: {n} splash particles {since}"),
            )
        }
        Check::Chipped { min, max } => {
            let n = k.chipped_px - mark.crumble.chipped_px;
            in_range(
                *min,
                *max,
                n,
                format!("Chipped {min}..{max}: {n} pixels chipped off {since}"),
            )
        }
        Check::Settled { min, max } => {
            let n = k.settled - mark.crumble.settled;
            in_range(
                *min,
                *max,
                n,
                format!("Settled {min}..{max}: {n} pieces settled {since}"),
            )
        }
        Check::Rubble { min, max } => {
            let n = k.rubble_px - mark.crumble.rubble_px;
            in_range(
                *min,
                *max,
                n,
                format!("Rubble {min}..{max}: {n} settled pixels became rubble {since}"),
            )
        }
        Check::SettledBig { min, max } => {
            // Fix run 17: pieces of `BIG_SETTLE_PX` or more that settled (a raft, a ship turning into blocks).
            let n = k.big_settled - mark.crumble.big_settled;
            in_range(
                *min,
                *max,
                n,
                format!("SettledBig {min}..{max}: {n} pieces of 1,000 px or more settled {since}"),
            )
        }
        Check::SettleTilt { min, max } => {
            // Fold the angle to 0..45 degrees from the nearest quarter turn, like `PieceTilt`.
            let d = k.last_settle_deg.rem_euclid(90.0);
            let tilt = d.min(90.0 - d);
            (
                (*min..=*max).contains(&tilt),
                format!(
                    "SettleTilt {min}..{max}: the last piece settled {tilt:.1} degrees off level"
                ),
            )
        }
        _ => (false, format!("{c:?} isn't a settling or particle check")),
    }
}

/// Is `n` within `min..=max`? With the log line.
fn in_range<T: PartialOrd>(min: T, max: T, n: T, what: String) -> (bool, String) {
    ((min..=max).contains(&n), what)
}

/// Which particles `ParticlesMade(kind: …)` counts (I-0161 run 2 S1): the server's burst kinds by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum MadeKind {
    Clash,
    Chip,
    Splash,
    Crumb,
    /// Loose grains a fast body ploughed into and flung (I-0161 run 2 S1).
    Plough,
}

impl MadeKind {
    /// The server's burst kind.
    fn burst(self) -> sa_server::BurstKind {
        use sa_server::BurstKind as B;
        match self {
            MadeKind::Clash => B::Clash,
            MadeKind::Chip => B::Chip,
            MadeKind::Splash => B::Splash,
            MadeKind::Crumb => B::Crumb,
            MadeKind::Plough => B::Plough,
        }
    }
}
