//! # The harness's body checks: rooms by shape (plan G-0045 "one kind of body", slice 2)
//!
//! **What it's for.** Since slice 2 any enclosed body (a raft, half a boat) can have rooms, so the room checks that
//! looked at "the scenario's first ship" (`floating_checks.rs`) get siblings that look at ANY body by
//! [`FloatBody`] (`Piece(n)` = the scenario's loose piece number n), plus the room finder's own deterministic counts
//! (bodies pre-checked, rooms built, pockets refused), which gate its cost instead of microseconds.
//!
//! ```text
//!   lib.rs mark_now ──► mark() here (nothing to remember yet)
//!   lib.rs Runner::tick ──► observe() here: one sample a tick for the scenario's first four loose pieces
//!                           (room water in all its rooms, share under water)
//!   lib.rs Runner::check ──(one of the body checks)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with every track; this keeps its change to one block of variants, one match
//! arm, one `Mark` field and one line in the tick.

use crate::floating_checks::{FloatBody, body_id};
use crate::{Check, Mark};
use sa_client::session::Session;

/// The bodies sampled every tick (the `Peak` checks): the scenario's first four loose pieces.
const SAMPLED: [FloatBody; 4] = [
    FloatBody::Piece(0),
    FloatBody::Piece(1),
    FloatBody::Piece(2),
    FloatBody::Piece(3),
];

/// One body's sample on one tick: water in all its rooms, and its share under water (percent; None: dry or gone).
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    water: u32,
    under: Option<f64>,
}

/// Every tick's samples since the last `Mark`.
#[derive(Clone, Debug, Default)]
pub(crate) struct BodyMark {
    samples: Vec<[Sample; 4]>,
}

/// What a `Mark` remembers for the body checks.
pub(crate) fn mark() -> BodyMark {
    BodyMark::default()
}

/// Every tick after a `Mark`: one sample of each [`SAMPLED`] body.
pub(crate) fn observe(mark: &mut BodyMark, s: &Session) {
    mark.samples.push(SAMPLED.map(|b| sample(s, b)));
}

/// Body `body`'s sample now.
fn sample(s: &Session, body: FloatBody) -> Sample {
    let Some(id) = body_id(s, body) else {
        return Sample::default();
    };
    Sample {
        water: s.room_water(id).iter().sum(),
        under: s.float_info(id).map(|i| i.submerged_pct()),
    }
}

/// Body `body`'s rooms with pixels now (0: none, or no such body).
fn rooms_of(s: &Session, body: FloatBody) -> u16 {
    body_id(s, body).map_or(0, |id| {
        s.room_flows(id).iter().filter(|r| r.size > 0).count() as u16
    })
}

/// The samples of `body` since the mark (None: it isn't one of the sampled bodies).
fn samples_of(m: &BodyMark, body: FloatBody) -> Option<Vec<Sample>> {
    let i = SAMPLED.iter().position(|b| *b == body)?;
    Some(m.samples.iter().map(|x| x[i]).collect())
}

/// Evaluate one body check. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let rooms = s.floating_stats().rooms;
    match c {
        Check::BodyRooms { body, min, max } => {
            let n = rooms_of(s, *body);
            in_range(
                *min,
                *max,
                n,
                format!("BodyRooms({body:?}) {min}..{max}: {n} rooms now"),
            )
        }
        Check::BodyRoomWater { body, min, max } => {
            let n: u32 = body_id(s, *body).map_or(0, |id| s.room_water(id).iter().sum());
            let line =
                format!("BodyRoomWater({body:?}) {min}..{max}: {n} water pixels in its rooms now");
            in_range(*min, *max, n, line)
        }
        Check::BodyRoomWaterPeak { body, min, max } => {
            let Some(xs) = samples_of(&mark.bodies, *body) else {
                return (
                    false,
                    format!("BodyRoomWaterPeak({body:?}): only Piece(0..3) are sampled"),
                );
            };
            let peak = xs.iter().map(|x| x.water).max().unwrap_or(0);
            let line = format!(
                "BodyRoomWaterPeak({body:?}) {min}..{max}: at most {peak} water pixels in its rooms ({} ticks {since})",
                xs.len()
            );
            in_range(*min, *max, peak, line)
        }
        Check::BodySubmergedPeak {
            body,
            min_pct,
            max_pct,
        } => {
            let Some(xs) = samples_of(&mark.bodies, *body) else {
                return (
                    false,
                    format!("BodySubmergedPeak({body:?}): only Piece(0..3) are sampled"),
                );
            };
            let peak = xs.iter().filter_map(|x| x.under).fold(0.0f64, f64::max);
            let line = format!(
                "BodySubmergedPeak({body:?}) {min_pct}..{max_pct}%: at most {peak:.1}% under water ({} ticks {since})",
                xs.len()
            );
            in_range(*min_pct, *max_pct, peak, line)
        }
        Check::BodiesWithRooms { min, max } => {
            let n = s.bodies_with_rooms().len();
            in_range(
                *min,
                *max,
                n,
                format!("BodiesWithRooms {min}..{max}: {n} bodies have rooms now"),
            )
        }
        Check::RoomPrechecks { min, max } => {
            let n = rooms.prechecks;
            let line = format!(
                "RoomPrechecks {min}..{max}: {n} bodies pre-checked for rooms since the start ({} queued)",
                rooms.queued_total
            );
            in_range(*min, *max, n, line)
        }
        Check::RoomBuilds {
            min,
            max,
            per_tick_max,
        } => {
            let (n, most) = (rooms.builds, rooms.max_tick_builds);
            let line = format!(
                "RoomBuilds {min}..{max} (≤ {per_tick_max} a tick): {n} room builds since the start, at most {most} in one tick ({} gave rooms; slowest {} µs)",
                rooms.bodies_given_rooms, rooms.max_us
            );
            ((*min..=*max).contains(&n) && most <= *per_tick_max, line)
        }
        Check::RoomsRefused { min, max } => {
            let n = rooms.refused;
            let line = format!(
                "RoomsRefused {min}..{max}: {n} pockets weren't rooms (matter inside) since the start"
            );
            in_range(*min, *max, n, line)
        }
        Check::BodyTilt { body, min, max } => {
            let Some(p) = body_id(s, *body).and_then(|id| s.server_pieces().get(&id).cloned())
            else {
                return (false, format!("BodyTilt({body:?}): no such body now"));
            };
            let deg = wrap_deg(p.pose.angle.to_degrees());
            in_range(
                *min,
                *max,
                deg,
                format!("BodyTilt({body:?}) {min}..{max}: {deg:.1}° (clockwise +)"),
            )
        }
        Check::BodySunk { body, sunk } => {
            let now = body_id(s, *body)
                .and_then(|id| s.ship_sunk(id))
                .unwrap_or(false);
            let word = if now { "" } else { "not " };
            (
                now == *sunk,
                format!("BodySunk({body:?}, {sunk}): it is {word}sunk now"),
            )
        }
        Check::BodyIsPiece { body, piece } => {
            let now = body_id(s, *body).is_some();
            let word = if now {
                "still a body"
            } else {
                "gone (settled or never made)"
            };
            (
                now == *piece,
                format!("BodyIsPiece({body:?}, {piece}): it is {word}"),
            )
        }
        Check::WetSettled { min, max } => {
            let (n, px) = (rooms.wet_settled, rooms.wet_settled_px);
            let line = format!(
                "WetSettled {min}..{max}: {n} bodies settled with their room water since the start ({px} water pixels)"
            );
            in_range(*min, *max, n, line)
        }
        Check::RoomWaterIn { min, max } => {
            let n = rooms.water_in_px;
            let line = format!(
                "RoomWaterIn {min}..{max}: {n} world water pixels became room water since the start"
            );
            in_range(*min, *max, n, line)
        }
        _ => (false, format!("{c:?} isn't a body check")),
    }
}

/// `(min..=max).contains(n)` with its log line.
fn in_range<T: PartialOrd>(min: T, max: T, n: T, line: String) -> (bool, String) {
    (n >= min && n <= max, line)
}

/// An angle in degrees brought into −180..180.
fn wrap_deg(d: f64) -> f64 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}
