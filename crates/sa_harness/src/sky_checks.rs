//! # The harness's sky checks (Spike 1 bridge, plan G-0025)
//!
//! **What it's for.** The script checks about the sky as stored world: bridge run 2 added `SkyChunks` (how many sky
//! chunks are stored now); run 3 adds `OrbitingPieces` and `SupportBand` here too. Their meanings are on the
//! [`Check`] variants in `lib.rs`.
//!
//! ```text
//!   lib.rs Runner::check ──(a sky check)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with every track; keeping the sky's checks here keeps that file's change to
//! one block of variants and one match arm. (Scripts using them: `save-load-sky`, `net-sky`, `sky-landing`,
//! `sky-look`.)

use crate::Check;
use sa_client::session::Session;

/// Evaluate one sky check (they all look at "now").
pub(crate) fn check(c: &Check, s: &Session) -> (bool, String) {
    match c {
        Check::SkyChunks { min, max } => {
            let n = s.sky_chunks_stored();
            (
                (*min..=*max).contains(&n),
                format!("SkyChunks {min}..{max}: {n} sky chunks stored now"),
            )
        }
        // Bridge run 3 (L3): Q-0030's wreckage keeps orbiting.
        Check::OrbitingPieces { min, max } => {
            let n = s.orbiting_pieces();
            (
                (*min..=*max).contains(&n),
                format!("OrbitingPieces {min}..{max}: {n} pieces orbiting now"),
            )
        }
        // Bridge run 3 (L2): support's band below the edge of space.
        Check::SupportBand { min_rows, max_rows } => {
            let n = s.support_band_rows();
            (
                (*min_rows..=*max_rows).contains(&n),
                format!("SupportBand {min_rows}..{max_rows}: {n} band rows now"),
            )
        }
        _ => (false, format!("not a sky check: {c:?}")),
    }
}
