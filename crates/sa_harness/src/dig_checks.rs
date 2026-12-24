//! # The harness's dig-any-body checks (plan G-0045 "one kind of body", slice 4)
//!
//! **What it's for.** Since slice 4 a player can dig into any body that isn't Lost: a raft, a crate, a falling or
//! floating chunk (before, only ships). These checks read the server's dig numbers (`ShipDigStats`, appended fields)
//! and a body's picture, so a script can say "one block of the floating planks went, as crumbs, and nothing else":
//!
//! ```text
//!   lib.rs Runner::check ──(BodyPixels / BodyDugPx / BodiesDugAway / BodyParts / DigSplits / BodyDigCrumbs)──►
//!       check() here ──► (passed?, one line for the log)
//! ```
//!
//! All counts are since the start of the script (deterministic run to run), except `BodyPixels` and `BodyParts`,
//! which read the body as it is now. WHY its own file: `lib.rs` is shared with every track; this keeps its change to
//! one block of variants and one match arm.

use crate::Check;
use crate::floating_checks::body_id;
use sa_client::session::Session;

/// Evaluate one dig-any-body check.
pub(crate) fn check(c: &Check, s: &Session) -> (bool, String) {
    let st = s.ship_dig_stats();
    match c {
        Check::BodyPixels { body, min, max } => {
            let n = body_id(s, *body)
                .and_then(|id| s.server_pieces().get(&id))
                .map_or(0, |p| p.bitmap.count());
            (
                (*min..=*max).contains(&n),
                format!("BodyPixels({body:?}) {min}..{max}: {n} pixels in its picture now"),
            )
        }
        Check::BodyDugPx { min, max } => (
            (*min..=*max).contains(&st.body_px),
            format!(
                "BodyDugPx {min}..{max}: {} px dug out of bodies that aren't ships in {} cuts (since the start)",
                st.body_px, st.body_cuts
            ),
        ),
        Check::BodiesDugAway { min, max } => (
            (*min..=*max).contains(&st.dug_away),
            format!(
                "BodiesDugAway {min}..{max}: {} bodies dug down to nothing; their room water: {} px poured out, {} px with nowhere to go",
                st.dug_away, st.water_poured, st.water_no_room
            ),
        ),
        Check::BodyParts { body, min, max } => {
            let n = body_id(s, *body)
                .and_then(|id| s.server_pieces().get(&id))
                .map_or(0, |p| sa_server::bitmap_parts(&p.bitmap));
            (
                (*min..=*max).contains(&n),
                format!(
                    "BodyParts({body:?}) {min}..{max}: {n} separate parts now (still one body; most parts any cut left: {})",
                    st.parts_max
                ),
            )
        }
        Check::DigSplits { min, max } => (
            (*min..=*max).contains(&st.split_cuts),
            format!(
                "DigSplits {min}..{max}: {} cuts left a body in separate parts (most: {})",
                st.split_cuts, st.parts_max
            ),
        ),
        Check::BodyDigCrumbs { min, max } => (
            (*min..=*max).contains(&st.crumbs),
            format!(
                "BodyDigCrumbs {min}..{max}: {} crumbs dropped by digging bodies, {} dug pixels found no free cell",
                st.crumbs, st.crumbs_no_room
            ),
        ),
        _ => unreachable!("not a dig-any-body check: {c:?}"),
    }
}
