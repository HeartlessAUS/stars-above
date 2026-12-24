//! # The harness's floating checks (Spike 1 M3, plan G-0024)
//!
//! **What it's for.** The script checks that look at a player standing on a ship (P8: "walking aboard"):
//! `FeetSlip`, `OnGroundShare` and `FeetMoved` (their meanings are on the [`Check`] variants in `lib.rs`). They look
//! at player 0's feet (the middle of the box's bottom edge) in the scenario's FIRST ship's own frame: u along the
//! deck from the ship's middle (right +), v across it (down +; the tiny ship's roof is v = −20). Every tick after a
//! `Mark` adds one sample; "since the last `Mark`" means those samples.
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: the feet in the ship's frame now (FeetMoved measures from it)
//!   lib.rs Runner::tick ──► observe() here: one sample a tick (feet u and v, on the ground?, a move key held?)
//!   lib.rs Runner::check ──(one of the floating checks)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! The numbers are spike 004's (`spikes/004-walk-aboard/analyse.py`): slip = how far the feet moved along the deck
//! in a whole second (60 ticks) in which no move key was held, so on a deck that carries you properly it is 0 and on
//! today's game, where the ship slides out from under you at 300 px/s, it is 300.
//!
//! **Slice C (floating):** `Submerged` (a body's share under the waterline now, the server's own number) and `Bob`
//! (how far a body rose and fell since the mark). They look at a [`FloatBody`]: the scenario's first ship, or one of
//! its loose `pieces` by number (`Bob` follows the ship and the first four pieces).
//!
//! WHY its own file: `lib.rs` is shared with every track; keeping the new checks here keeps that file's change to
//! one block of variants, one match arm, one `Mark` field and one line in the tick.

use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::{PLAYER_H, PLAYER_W, to_local};
use serde::Deserialize;

/// Ticks in the 1 s window `FeetSlip` measures over.
const WINDOW: usize = 60;

/// Spike 1 M3 slice C: which body a floating check (`Submerged`, `Bob`) looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum FloatBody {
    /// The scenario's first ship.
    Ship,
    /// The scenario's loose piece number n (its `pieces` list, 0 = the first).
    Piece(usize),
}

/// The piece id of `body` now (None: no such body, or it has settled back into pixels). Plan G-0045 slice 2:
/// `body_checks.rs` reads it too.
pub(crate) fn body_id(s: &Session, body: FloatBody) -> Option<u32> {
    let id = match body {
        FloatBody::Ship => s.server_ships().first()?.id,
        FloatBody::Piece(n) => *s.loose_pieces().get(n)?,
    };
    s.server_pieces().contains_key(&id).then_some(id)
}

/// The y of `body`'s middle now (px, y down), for `Bob`.
fn body_y(s: &Session, body: FloatBody) -> Option<f64> {
    let id = body_id(s, body)?;
    s.server_pieces().get(&id).map(|p| p.pose.y)
}

/// The bodies `Bob` can follow, in a fixed order: the first ship, then the first four loose pieces.
const FOLLOWED: [FloatBody; 5] = [
    FloatBody::Ship,
    FloatBody::Piece(0),
    FloatBody::Piece(1),
    FloatBody::Piece(2),
    FloatBody::Piece(3),
];

/// One tick's sample: the feet in the first ship's frame (None: no ship), standing on something?, a move key
/// held by the script that tick?, (slice C) the y of each followed body ([`FOLLOWED`]), and (run 4) the first ship's
/// water per room and how far its water's lagged roll was from the ship's own (degrees, the short way round).
#[derive(Clone, Debug)]
struct Sample {
    feet: Option<(f64, f64)>,
    on_ground: bool,
    moving: bool,
    body_y: [Option<f64>; 5],
    rooms: Vec<u32>,
    lag_off_deg: Option<f64>,
    /// Run 5a: player 0 is in a ship's place (aboard), and the first ship's share under water (percent, None: dry).
    aboard: bool,
    ship_under: Option<f64>,
    /// Run 5a: the water in every room of every ship, added up.
    all_rooms: u32,
    /// Fix run 8: water pixels standing on floating ships' decks (`FloatingStats::deck_water_px`).
    deck_water: u64,
    /// Fix run 9: the tallest water above the sea beside a floating body (`FloatingStats::water_above_sea_px`).
    above_sea: u64,
}

/// What the floating checks remember from a `Mark` on: where the feet were in the ship's frame then, and one
/// [`Sample`] for every tick since; (run 5a) the pixels dug out of ships so far then.
#[derive(Clone, Debug, Default)]
pub(crate) struct FloatMark {
    feet_at_mark: Option<(f64, f64)>,
    samples: Vec<Sample>,
    dug_at_mark: u64,
}

/// Player 0's feet in the scenario's first ship's own frame now (None: no ship).
fn feet_on_ship(s: &Session) -> Option<(f64, f64)> {
    let id = s.server_ships().first()?.id;
    let pose = s.server_pieces().get(&id)?.pose;
    let me = s.me();
    let feet = (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64);
    Some(to_local(pose, feet, s.world.size().width_px() as f64))
}

/// What a `Mark` remembers for the floating checks.
pub(crate) fn mark(s: &Session) -> FloatMark {
    FloatMark {
        feet_at_mark: feet_on_ship(s),
        samples: Vec::new(),
        dug_at_mark: s.ship_dig_stats().px,
    }
}

/// Every tick after a `Mark`: one sample. `moving` = the script held Left or Right for player 0 this tick.
pub(crate) fn observe(mark: &mut FloatMark, s: &Session, moving: bool) {
    let ship = body_id(s, FloatBody::Ship);
    mark.samples.push(Sample {
        feet: feet_on_ship(s),
        on_ground: s.me().on_ground,
        moving,
        body_y: FOLLOWED.map(|b| body_y(s, b)),
        rooms: ship.map_or(Vec::new(), |id| s.room_water(id)),
        lag_off_deg: ship.and_then(|id| lag_off_deg(s, id)),
        aboard: s.me().aboard.is_some(),
        ship_under: ship
            .and_then(|id| s.float_info(id))
            .map(|i| i.submerged_pct()),
        // Plan G-0045: every body with rooms (slice 1: the ships).
        all_rooms: (s.bodies_with_rooms().iter())
            .map(|&id| s.room_water(id).iter().sum::<u32>())
            .sum(),
        deck_water: s.floating_stats().deck_water_px,
        above_sea: s.floating_stats().water_above_sea_px,
    });
}

/// Run 4 (wrap-up finding 1): how far ship `id`'s room water's lagged roll is from the ship's own angle now, degrees,
/// the short way round (None: no room water record).
fn lag_off_deg(s: &Session, id: u32) -> Option<f64> {
    let (lag, _) = s.room_water_down(id)?;
    let angle = s.server_pieces().get(&id)?.pose.angle;
    let d = (angle - lag).rem_euclid(std::f64::consts::TAU);
    Some(d.min(std::f64::consts::TAU - d).to_degrees())
}

/// The worst slip along the deck (px/s) over any whole second since the mark with no move key held, or None if
/// there was no still stretch of two ticks or more (or no ship). A still stretch shorter than a second counts by
/// its own average speed (spike 004's `analyse.py` did the same for its 50-tick hover).
fn worst_slip(samples: &[Sample]) -> Option<f64> {
    still_stretches(samples)
        .into_iter()
        .filter_map(|run| {
            let us: Vec<f64> = run.iter().filter_map(|x| x.feet.map(|f| f.0)).collect();
            if us.len() > WINDOW {
                // Every whole second in the stretch: px moved in 60 ticks = px/s.
                (us.windows(WINDOW + 1))
                    .map(|w| (w[WINDOW] - w[0]).abs())
                    .reduce(f64::max)
            } else if us.len() >= 2 {
                Some((us[us.len() - 1] - us[0]).abs() * WINDOW as f64 / (us.len() - 1) as f64)
            } else {
                None
            }
        })
        .reduce(f64::max)
}

/// The runs of samples in a row with no move key held and the ship there.
fn still_stretches(samples: &[Sample]) -> Vec<&[Sample]> {
    samples
        .split(|x| x.moving || x.feet.is_none())
        .filter(|run| !run.is_empty())
        .collect()
}

/// A share of the samples, in percent (0 with none).
fn share(samples: &[Sample], keep: impl Fn(&Sample) -> bool) -> f64 {
    let n = samples.iter().filter(|x| keep(x)).count();
    100.0 * n as f64 / samples.len().max(1) as f64
}

/// Evaluate one floating check. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let m = &mark.floating;
    let ticks = m.samples.len();
    match c {
        Check::FeetSlip { max_px_s } => match worst_slip(&m.samples) {
            Some(slip) => (
                slip <= *max_px_s,
                format!(
                    "FeetSlip ≤ {max_px_s}: the feet slid {slip:.2} px/s along the deck in the worst still second ({ticks} ticks {since})"
                ),
            ),
            None => (
                false,
                format!(
                    "FeetSlip ≤ {max_px_s}: no still stretch of 2 ticks or more (or no ship) {since}"
                ),
            ),
        },
        Check::OnGroundShare { min_pct } => {
            let pct = share(&m.samples, |x| x.on_ground);
            (
                pct >= *min_pct,
                format!(
                    "OnGroundShare ≥ {min_pct}%: on the ground {pct:.1}% of {ticks} ticks {since}"
                ),
            )
        }
        Check::FeetMoved { min, max } => {
            let (Some(a), Some(b)) = (m.feet_at_mark, feet_on_ship(s)) else {
                return (false, "FeetMoved: no ship now or at the mark".into());
            };
            let du = b.0 - a.0;
            (
                (*min..=*max).contains(&du),
                format!(
                    "FeetMoved {min}..{max}: the feet moved {du:.2} px along the deck (right +) {since}"
                ),
            )
        }
        Check::Submerged {
            body,
            min_pct,
            max_pct,
        } => submerged(s, *body, *min_pct, *max_pct),
        Check::RoomWater { room, min, max } => room_water(s, *room, *min, *max),
        Check::RoomWaterPeak { room, min, max } => {
            let in_room = |x: &Sample| -> u32 {
                match *room {
                    0 => x.rooms.iter().sum(),
                    r => x.rooms.get(r as usize - 1).copied().unwrap_or(0),
                }
            };
            let peak = m.samples.iter().map(in_room).max().unwrap_or(0);
            let which = if *room == 0 {
                "all rooms".to_string()
            } else {
                format!("room {room}")
            };
            (
                (*min..=*max).contains(&peak),
                format!(
                    "RoomWaterPeak({which}) {min}..{max}: at most {peak} water pixels ({ticks} ticks {since})"
                ),
            )
        }
        Check::RoomWaterLagPeak { max_deg, min_deg } => {
            let worst = (m.samples.iter())
                .filter_map(|x| x.lag_off_deg)
                .fold(0.0f64, f64::max);
            (
                worst <= *max_deg && worst >= *min_deg,
                format!(
                    "RoomWaterLagPeak {min_deg}..{max_deg}°: the room water's roll was at most {worst:.1}° from the ship's ({ticks} ticks {since})"
                ),
            )
        }
        Check::BobPeriod { body, min_s, max_s } => {
            bob_period_check(m, *body, *min_s, *max_s, since)
        }
        Check::BobTurns { body, min, max } => {
            let turns = turning_points(&followed_ys(m, *body), BOB_TURN_PX);
            (
                (*min..=*max).contains(&turns.len()),
                format!(
                    "BobTurns({body:?}) {min}..{max}: it turned round {} times (at ticks {turns:?}) {since}",
                    turns.len()
                ),
            )
        }
        Check::Bob {
            body,
            min_px,
            max_px,
        } => {
            let i = FOLLOWED.iter().position(|b| b == body).unwrap_or(0);
            let ys: Vec<f64> = m.samples.iter().filter_map(|x| x.body_y[i]).collect();
            let bob = ys.iter().copied().fold(f64::MIN, f64::max)
                - ys.iter().copied().fold(f64::MAX, f64::min);
            let bob = if ys.is_empty() { 0.0 } else { bob };
            (
                (*min_px..=*max_px).contains(&bob),
                format!(
                    "Bob({body:?}) {min_px}..{max_px}: it rose and fell over {bob:.2} px ({} ticks seen {since})",
                    ys.len()
                ),
            )
        }
        Check::Openings { min, max } => {
            let Some(id) = body_id(s, FloatBody::Ship) else {
                return (false, "Openings: no ship".into());
            };
            let n: u32 = s.room_flows(id).iter().map(|r| r.openings).sum();
            (
                (*min..=*max).contains(&n),
                format!(
                    "Openings {min}..{max}: the first ship's rooms have {n} opening pixels now"
                ),
            )
        }
        Check::RoomSize { room, min, max } => {
            let Some(id) = body_id(s, FloatBody::Ship) else {
                return (false, "RoomSize: no ship".into());
            };
            let flows = s.room_flows(id);
            let n = flows.iter().find(|r| r.room == *room).map_or(0, |r| r.size);
            (
                (*min..=*max).contains(&n),
                format!("RoomSize {min}..{max}: the first ship's room {room} has {n} pixels now"),
            )
        }
        Check::ShipSunk(want) => {
            let Some(id) = body_id(s, FloatBody::Ship) else {
                return (false, "ShipSunk: no ship".into());
            };
            let sunk = s.ship_sunk(id).unwrap_or(false);
            (
                sunk == *want,
                format!(
                    "ShipSunk({want}): the first ship is {}sunk now",
                    if sunk { "" } else { "not " }
                ),
            )
        }
        Check::ShipDug { min, max } => {
            let n = s.ship_dig_stats().px - m.dug_at_mark;
            (
                (*min..=*max).contains(&n),
                format!("ShipDug {min}..{max}: {n} pixels dug out of ships {since}"),
            )
        }
        Check::AboardShare { min_pct, max_pct } => {
            let pct = share(&m.samples, |x| x.aboard);
            (
                (*min_pct..=*max_pct).contains(&pct),
                format!(
                    "AboardShare {min_pct}..{max_pct}%: aboard a ship {pct:.1}% of {ticks} ticks {since}"
                ),
            )
        }
        Check::AllShipsRoomWaterPeak { max } => {
            let peak = m.samples.iter().map(|x| x.all_rooms).max().unwrap_or(0);
            (
                peak <= *max,
                format!(
                    "AllShipsRoomWaterPeak max {max}: at most {peak} water pixels in all ships' rooms ({ticks} ticks {since})"
                ),
            )
        }
        Check::SubmergedPeak { min_pct, max_pct } => {
            let peak = (m.samples.iter())
                .filter_map(|x| x.ship_under)
                .fold(0.0f64, f64::max);
            (
                (*min_pct..=*max_pct).contains(&peak),
                format!(
                    "SubmergedPeak {min_pct}..{max_pct}%: the first ship was at most {peak:.1}% under water ({ticks} ticks {since})"
                ),
            )
        }
        Check::DeckWaterPeak { min, max } => {
            let peak = m.samples.iter().map(|x| x.deck_water).max().unwrap_or(0);
            let wet = m.samples.iter().filter(|x| x.deck_water > 0).count();
            (
                (*min..=*max).contains(&peak),
                format!(
                    "DeckWaterPeak {min}..{max}: at most {peak} water pixels stood on the floating ships' decks; wet on {wet} of {ticks} ticks {since}"
                ),
            )
        }
        Check::WaterAboveSea { max } => {
            let px = s.floating_stats().water_above_sea_px;
            (
                px <= *max,
                format!(
                    "WaterAboveSea ..{max}: water stands {px} px above the sea round a floating body or a player now"
                ),
            )
        }
        Check::WaterAboveSeaPeak { max, held_ticks } => {
            let above: Vec<u64> = m.samples.iter().map(|x| x.above_sea).collect();
            let peak = held_peak(&above, *held_ticks);
            let text = match *held_ticks <= 1 {
                // The instant reading: the same words as before fix run 14.
                true => format!(
                    "WaterAboveSeaPeak ..{max}: water stood at most {peak} px above the sea round a floating body or a player {since}"
                ),
                false => format!(
                    "WaterAboveSeaPeak ..{max}: water stood at most {peak} px above the sea round a floating body or a player for {held_ticks} ticks in a row (for one tick: {} px) {since}",
                    held_peak(&above, 1)
                ),
            };
            (peak <= *max, text)
        }
        Check::WaterAboveSeaPeakAtLeast { min, held_ticks } => {
            let above: Vec<u64> = m.samples.iter().map(|x| x.above_sea).collect();
            let peak = held_peak(&above, *held_ticks);
            let held = match *held_ticks <= 1 {
                true => String::new(), // the instant reading: the same words as before fix run 14
                false => format!(" for {held_ticks} ticks in a row"),
            };
            (
                peak >= *min,
                format!(
                    "WaterAboveSeaPeakAtLeast {min}..: water stood at most {peak} px above the sea round a floating body or a player{held} {since}"
                ),
            )
        }
        _ => (false, format!("{c:?} isn't a floating check")),
    }
}

/// Fix run 14: `WaterAboveSeaPeak`'s default `held_ticks`: detector #12's window at 1 g (`dev.water_tower_ticks`,
/// 30 ticks = half a second), so the check and the in-game detector agree on what a water tower is. Plain ticks: it
/// doesn't stretch on the Moon the way the detector's window does (a Moon script writes its own `held_ticks`).
pub(crate) fn default_held_ticks() -> u32 {
    sa_client::detectors::DetectorSettings::default().water_tower_ticks
}

/// Fix run 14: the tallest reading `values` held for `ticks` samples in a row: the largest h such that some run of
/// `ticks` neighbouring samples is h or more on every one of them (the max over every window of the window's min).
/// `ticks` 0 or 1 = the plain peak; fewer samples than `ticks` = 0 (nothing was held that long).
/// WHY: water standing above the sea for one or two ticks is a splash falling through; a tower or a pillar stays.
pub(crate) fn held_peak(values: &[u64], ticks: u32) -> u64 {
    let w = (ticks as usize).max(1);
    (values.windows(w))
        .map(|win| win.iter().copied().min().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

/// Gravity everywhere S1: how far (px) a body's y must come back from a turning point before that turn counts (a
/// pixel of wave noise on a resting boat isn't a bob).
const BOB_TURN_PX: f64 = 0.25;

/// `BobPeriod`: the bob period of `body` since the mark (see [`bob_period`]) against `min_s..=max_s`.
fn bob_period_check(
    m: &FloatMark,
    body: FloatBody,
    min_s: f64,
    max_s: f64,
    since: &str,
) -> (bool, String) {
    let ys = followed_ys(m, body);
    let turns = turning_points(&ys, BOB_TURN_PX);
    match bob_period(&turns) {
        Some(s) => (
            (min_s..=max_s).contains(&s),
            format!(
                "BobPeriod({body:?}) {min_s}..{max_s} s: one bob takes {s:.2} s ({} turns at ticks {turns:?}, {} ticks seen {since})",
                turns.len(),
                ys.len()
            ),
        ),
        None => (
            false,
            format!(
                "BobPeriod({body:?}) {min_s}..{max_s} s: no bob ({} turn(s) of {BOB_TURN_PX} px or more in {} ticks {since})",
                turns.len(),
                ys.len()
            ),
        ),
    }
}

/// `body`'s y on every tick since the mark (the ticks it was followed; `BobPeriod`, `BobTurns`).
fn followed_ys(m: &FloatMark, body: FloatBody) -> Vec<f64> {
    let i = FOLLOWED.iter().position(|b| *b == body).unwrap_or(0);
    m.samples.iter().filter_map(|x| x.body_y[i]).collect()
}

/// The ticks (index into `ys`) where a body's y turned round: the deepest point of each dip and the highest of
/// each rise, each counted once y has come back `turn_px` from it.
///
/// ```text
///   y (down +)      ╲      ╱╲     ╱‾╲
///                    ╲    ╱  ╲___╱   ╲__  turns: the bottom of the first dip, the top after it, the next bottom…
///                     ╲__╱
/// ```
fn turning_points(ys: &[f64], turn_px: f64) -> Vec<usize> {
    let Some(&first) = ys.first() else {
        return Vec::new();
    };
    let (mut dir, mut ext, mut turns) = (0i8, (0usize, first), Vec::new());
    for (i, &y) in ys.iter().enumerate() {
        let going_on = (dir >= 0 && y > ext.1) || (dir <= 0 && y < ext.1);
        if dir == 0 && (y - first).abs() > turn_px {
            (dir, ext) = (if y > first { 1 } else { -1 }, (i, y));
        } else if dir != 0 && going_on {
            ext = (i, y);
        } else if dir != 0 && (y - ext.1).abs() > turn_px {
            turns.push(ext.0);
            (dir, ext) = (-dir, (i, y));
        }
    }
    turns
}

/// One whole bob in seconds from its turning points: twice the average time from one turn to the next (60 ticks a
/// second). None with fewer than two turns.
fn bob_period(turns: &[usize]) -> Option<f64> {
    let (&a, &b) = (turns.first()?, turns.last()?);
    (turns.len() >= 2).then(|| 2.0 * (b - a) as f64 / (turns.len() - 1) as f64 / 60.0)
}

/// `RoomWater`: the water in room `room` of the scenario's first ship now.
fn room_water(s: &Session, room: u16, min: u32, max: u32) -> (bool, String) {
    let Some(id) = body_id(s, FloatBody::Ship) else {
        return (false, "RoomWater: no ship".into());
    };
    let n = (s
        .room_water(id)
        .get((room as usize).wrapping_sub(1))
        .copied())
    .unwrap_or(0);
    (
        (min..=max).contains(&n),
        format!("RoomWater(room {room}) {min}..{max}: {n} water pixels in it"),
    )
}

/// `Submerged`: the share of `body`'s displacing pixels under the waterline beside it now (the server's floating
/// step's own number), percent. A body not touching water is 0% under.
fn submerged(s: &Session, body: FloatBody, min: f64, max: f64) -> (bool, String) {
    let Some(id) = body_id(s, body) else {
        return (false, format!("Submerged({body:?}): no such body now"));
    };
    let pct = s.float_info(id).map_or(0.0, |i| i.submerged_pct());
    (
        (min..=max).contains(&pct),
        format!("Submerged({body:?}) {min}..{max}%: {pct:.1}% of it is under the waterline"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(us: &[f64], moving_from: usize) -> Vec<Sample> {
        (us.iter().enumerate())
            .map(|(i, &u)| Sample {
                feet: Some((u, -20.0)),
                on_ground: i % 2 == 0,
                moving: i >= moving_from,
                body_y: [None; 5],
                rooms: Vec::new(),
                lag_off_deg: None,
                aboard: false,
                ship_under: None,
                all_rooms: 0,
                deck_water: 0,
                above_sea: 0,
            })
            .collect()
    }

    /// Slip is px per whole still second: 5 px a tick = 300 px/s; ticks with a move key held split the stretches, and
    /// a still stretch shorter than a second counts by its average speed.
    #[test]
    fn slip_is_measured_over_whole_still_seconds() {
        let sliding: Vec<f64> = (0..120).map(|i| -5.0 * i as f64).collect();
        assert_eq!(worst_slip(&samples(&sliding, 999)), Some(300.0));
        let still = vec![1.0; 120];
        assert_eq!(worst_slip(&samples(&still, 999)), Some(0.0));
        let short = worst_slip(&samples(&sliding, 30)).unwrap(); // 30 still ticks, then walking
        assert!((short - 300.0).abs() < 1e-9, "{short}");
        assert_eq!(
            worst_slip(&samples(&sliding, 1)),
            None,
            "one still tick: no speed"
        );
        assert_eq!(share(&samples(&still, 999), |x| x.on_ground), 50.0);
    }

    /// Gravity everywhere S1: a damped bob of 1.25 s (Earth's boat) and 3.1 s (the Moon's) read back within a tick
    /// or two; a body that sinks in and stops (the Moon's boat before S1) or one with only wave noise under 0.25 px
    /// has no bob.
    #[test]
    fn the_bob_period_comes_from_the_turning_points() {
        let bob = |period_s: f64, ticks: usize| -> Vec<f64> {
            (0..ticks)
                .map(|i| {
                    let t = i as f64 / 60.0;
                    let w = std::f64::consts::TAU / period_s;
                    100.0 + 10.0 * (-0.4 * t).exp() * (w * t).sin()
                })
                .collect()
        };
        for want in [1.25, 3.1] {
            let p = bob_period(&turning_points(&bob(want, 600), BOB_TURN_PX)).unwrap();
            assert!((p - want).abs() < 0.05, "want {want} s, got {p}");
        }
        let sinks_in: Vec<f64> = (0..600)
            .map(|i| 100.0 + 30.0 * (1.0 - (-(i as f64) / 40.0).exp()))
            .collect();
        assert_eq!(bob_period(&turning_points(&sinks_in, BOB_TURN_PX)), None);
        let noise: Vec<f64> = (0..600).map(|i| 100.0 + 0.1 * (i as f64).sin()).collect();
        assert!(turning_points(&noise, BOB_TURN_PX).is_empty());
        assert_eq!(bob_period(&[]), None);
    }

    /// Fix run 14: a 2-tick splash of 25 px over a sea that holds 10 px reads 10 when held 30 ticks, 25 for one tick;
    /// a pillar of 40 px held 30 ticks reads 40 either way; fewer samples than the window read 0; the default window
    /// is detector #12's (30 ticks).
    #[test]
    fn held_water_counts_only_what_stays() {
        let mut splash = vec![10u64; 100];
        splash[50] = 25;
        splash[51] = 25;
        assert_eq!(held_peak(&splash, 30), 10);
        assert_eq!(held_peak(&splash, 1), 25);
        assert_eq!(held_peak(&splash, 0), 25, "0 = the plain peak too");
        let mut pillar = vec![0u64; 100];
        pillar[20..50].iter_mut().for_each(|v| *v = 40);
        assert_eq!(held_peak(&pillar, 30), 40);
        assert_eq!(held_peak(&pillar, 31), 0, "held 30 ticks, not 31");
        assert_eq!(held_peak(&[5, 6], 30), 0);
        assert_eq!(held_peak(&[], 1), 0);
        assert_eq!(default_held_ticks(), 30);
    }

    /// Fix run 14: a script that leaves `held_ticks` out gets detector #12's window; `held_ticks: 1` is the old instant
    /// reading.
    #[test]
    fn water_above_sea_peak_reads_its_window() {
        let c: Check = ron::from_str("WaterAboveSeaPeak(max: 23)").unwrap();
        assert!(matches!(
            c,
            Check::WaterAboveSeaPeak {
                max: 23,
                held_ticks: 30
            }
        ));
        let c: Check = ron::from_str("WaterAboveSeaPeak(max: 4, held_ticks: 1)").unwrap();
        assert!(matches!(
            c,
            Check::WaterAboveSeaPeak {
                max: 4,
                held_ticks: 1
            }
        ));
    }
}
