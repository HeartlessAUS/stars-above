//! # The harness's checks for "which way is down inside a ship" (Spike 1 M3, ship tests S4)
//!
//! **What it's for.** The water and sand in a ship lie along the pull it feels (`sa_server` `floating/room_down.rs`).
//! These checks let a script say "thrusting upside down it stayed on the floor", "the hard brake threw it forward and so
//! much of it over the edge" and "nothing swung to and fro meanwhile":
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: the counts so far (spilled, moved, news sent)
//!   lib.rs Runner::tick (and replayed ticks) ──► observe() here: this tick's lean and swings
//!   lib.rs Runner::check ──(RoomLean / RoomLeanPeak / RoomSwings / RoomWaterSpilled / RoomWaterMoved /
//!                           RoomWaterNewsSent)──► check() here
//! ```

use crate::floating_checks::{FloatBody, body_id};
use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::FloodStats;

/// What these checks remember from a `Mark` on: the server's counts then, and the peaks since.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RoomDownMark {
    at_mark: FloodStats,
    lean_peak: f64,
    swings_peak: u32,
}

pub(crate) fn mark(s: &Session) -> RoomDownMark {
    RoomDownMark {
        at_mark: s.flood_stats(),
        ..RoomDownMark::default()
    }
}

/// How far the first ship's contents lie from flat on its own floor (degrees, 0 to 180); None: nothing in its rooms.
fn lean(s: &Session) -> Option<f64> {
    let (roll, _) = s.room_water_down(body_id(s, FloatBody::Ship)?)?;
    Some(roll.to_degrees().abs())
}

/// Every tick after a `Mark`.
pub(crate) fn observe(m: &mut RoomDownMark, s: &Session) {
    m.lean_peak = m.lean_peak.max(lean(s).unwrap_or(0.0));
    m.swings_peak = m.swings_peak.max(s.flood_stats().down.swings);
}

/// Every pixel that went in or out since the start.
fn moved(st: &FloodStats) -> u64 {
    st.in_total + st.out_total
}

/// Evaluate one of these checks. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let m = &mark.room_down;
    let (now, was) = (s.flood_stats(), m.at_mark);
    match c {
        Check::RoomLean { min_deg, max_deg } => match lean(s) {
            Some(deg) => (
                (*min_deg..=*max_deg).contains(&deg),
                format!(
                    "RoomLean {min_deg}..{max_deg}°: the ship's water and cargo lie {deg:.1}° off its floor (pull now {:.2} g)",
                    now.down.pull_g
                ),
            ),
            None => (false, "RoomLean: nothing in the first ship's rooms".into()),
        },
        Check::RoomLeanPeak { min_deg, max_deg } => (
            (*min_deg..=*max_deg).contains(&m.lean_peak),
            format!(
                "RoomLeanPeak {min_deg}..{max_deg}°: at most {:.1}° off the ship's floor {since}",
                m.lean_peak
            ),
        ),
        Check::RoomSwings { max } => (
            m.swings_peak <= *max,
            format!(
                "RoomSwings ≤ {max}: the pull swung to and fro at most {} times in 5 s {since}",
                m.swings_peak
            ),
        ),
        Check::RoomWaterSpilled { min, max } => {
            let px = now.spill_total.saturating_sub(was.spill_total);
            (
                (*min..=*max).contains(&px),
                format!("RoomWaterSpilled {min}..{max}: {px} px went over an edge {since}"),
            )
        }
        Check::RoomWaterMoved { max } => {
            let px = moved(&now).saturating_sub(moved(&was));
            (
                px <= *max,
                format!("RoomWaterMoved ≤ {max}: {px} px went in or out {since}"),
            )
        }
        Check::RoomWaterNewsSent { max } => {
            let n = now.news_sent.saturating_sub(was.news_sent);
            (
                n <= *max,
                format!("RoomWaterNewsSent ≤ {max}: {n} messages to guests {since}"),
            )
        }
        Check::RoomsWeightless { min, max } => {
            let n = now.down.weightless;
            (
                (*min..=*max).contains(&n),
                format!("RoomsWeightless {min}..{max}: nothing pulls on what {n} bodies carry"),
            )
        }
        _ => (false, "not a room down check".into()),
    }
}
