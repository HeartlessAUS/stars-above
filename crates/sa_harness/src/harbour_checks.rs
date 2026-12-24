//! # The harness's harbour checks: a guest watching the boat, and the soak's cost counts (Spike 1 M3 run 6b)
//!
//! **What it's for.** Plan G-0024 table F asks two things the older checks can't say:
//! - **F3 (network):** does a guest's window draw the host standing ON the deck of the guest's own copy of the boat
//!   (`GuestFeetOnDeck`), and does it show the host aboard at all (`SeesAboard`)? The window draws a player aboard by
//!   their feet in the ship's own frame on its own blended pose of that ship (`sa_client` `session/aboard_view.rs`),
//!   so these checks redo exactly that sum with the guest's session and measure the gap to the hull under the feet.
//!   Plan G-0045 slice 5: in a scenario with no ship they watch its first loose piece instead (`net-raft`'s raft).
//! - **F4 (the soak):** how much floating work the harbour costs, gated on COUNTS that repeat exactly run to run
//!   (`FloatingBodies`: the most bodies the floating pass looked at in one tick; `OpeningsChecked`: the room openings
//!   flooding looked at, added up), never on microseconds. The microseconds are still printed in the check's line,
//!   for the report. `ShipRoomWaterPeak` watches one ship's rooms by its place in the scenario's ship list (the
//!   soak's sealed boat is the second).
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: an empty list of samples
//!   lib.rs Runner::tick ──► observe() here: one small sample a tick (host's player aboard? each guest's gap to the
//!                           deck, whether it shows them aboard; floating bodies, openings, µs; room water per ship)
//!   lib.rs Runner::evaluate ──(one of the checks below)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with every track; this keeps that file's change to one block of variants,
//! one match arm, one `Mark` field and one line in the tick.

use crate::net::Guests;
use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::{PLAYER_H, PLAYER_W, to_local};

/// Ticks player 0 must have stood aboard (on the server) before a tick counts for `GuestFeetOnDeck`/`SeesAboard`.
/// WHY: a guest hears about a handover with the next `Players` message and blends over the gap between messages,
/// so for the first few ticks after stepping aboard it still (rightly) draws the player at their world spot.
const SETTLE_TICKS: u32 = 10;

/// How far above and below the feet `deck_gap` looks for the hull's top (px, the ship's own frame).
const SEARCH_PX: i64 = 12;

/// One tick's sample.
#[derive(Clone, Debug, Default)]
struct Sample {
    /// Player 0 had stood aboard a ship for at least [`SETTLE_TICKS`] ticks (on the server) this tick.
    settled_aboard: bool,
    /// Per guest (index 0 = client 1): the gap between player 0's DRAWN feet and the top of the hull under them on
    /// that guest's own copy of the ship (px; None: the guest doesn't draw them aboard, or has no copy of the ship).
    guest_gap: Vec<Option<f64>>,
    /// Per guest: its copy of player 0's state says they are aboard.
    guest_sees_aboard: Vec<bool>,
    /// Floating bodies the floating pass looked at this tick (in water), and its time (µs: printed, never gated).
    floating_bodies: usize,
    floating_us: u64,
    /// Room openings flooding looked at this tick (all ships).
    openings: u32,
    /// The water in every room of each of the scenario's ships, in ship-list order.
    ship_rooms: Vec<u32>,
    /// The first ship's water per room as the host's server has it, and as each guest knows it (index 0 = client 1).
    host_rooms: Vec<u32>,
    guest_rooms: Vec<Vec<u32>>,
    /// The first ship's pose (x, y, angle in radians) on the server this tick, for `ShipWrecked`'s "still".
    ship_pose: Option<(f64, f64, f64)>,
    /// Fix run 20: this tick the game said the first ship rests on something while nothing solid was under it
    /// (`ShipRestsOnNothing`).
    rests_on_nothing: bool,
}

/// What the harbour checks remember from a `Mark` on: one [`Sample`] per tick since, and how many ticks in a row
/// player 0 has stood aboard (counted from the mark: a mark taken while standing aboard waits [`SETTLE_TICKS`] too).
#[derive(Clone, Debug, Default)]
pub(crate) struct HarbourMark {
    samples: Vec<Sample>,
    aboard_run: u32,
}

/// What a `Mark` remembers for the harbour checks: nothing yet.
pub(crate) fn mark() -> HarbourMark {
    HarbourMark::default()
}

/// The body the guest checks (`GuestFeetOnDeck`, `SeesRoomWaterWithin`) watch: the scenario's first ship, or, in a
/// scenario with no ship at all, its first loose piece (plan G-0045 slice 5, `net-raft`: the raft is a body with rooms
/// by shape, not a ship). WHY only when there is no ship: every older script has a ship, so it watches exactly what
/// it did before; in a scenario without one these checks used to find nothing and fail.
pub(crate) fn watched_body(s: &Session) -> Option<u32> {
    (s.server_ships().first().map(|sh| sh.id)).or_else(|| s.loose_pieces().first().copied())
}

/// Every tick after a `Mark`: one sample (see [`Sample`]).
pub(crate) fn observe(mark: &mut HarbourMark, s: &Session, guests: &Guests) {
    let me = s.me();
    let standing_aboard = me.aboard.is_some() && me.on_ground;
    mark.aboard_run = if standing_aboard {
        mark.aboard_run.saturating_add(1)
    } else {
        0
    };
    let ship = watched_body(s);
    let n = guests.count() as u32;
    let floating = s.floating_stats();
    mark.samples.push(Sample {
        settled_aboard: mark.aboard_run >= SETTLE_TICKS,
        guest_gap: (1..=n)
            .map(|c| ship.and_then(|id| guests.get(c).and_then(|g| deck_gap(g, me.id, id))))
            .collect(),
        guest_sees_aboard: (1..=n)
            .map(|c| (guests.seen_state(s, c, me.id)).is_some_and(|p| p.aboard.is_some()))
            .collect(),
        floating_bodies: floating.in_water,
        floating_us: floating.us,
        openings: s.flood_stats().openings_checked,
        ship_rooms: (s.server_ships().iter())
            .map(|sh| s.room_water(sh.id).iter().sum::<u32>())
            .collect(),
        host_rooms: ship.map_or(Vec::new(), |id| s.room_water_seen(id)),
        guest_rooms: (1..=n)
            .map(|c| (ship.zip(guests.get(c))).map_or(Vec::new(), |(id, g)| g.room_water_seen(id)))
            .collect(),
        ship_pose: ship
            .and_then(|id| s.server_pieces().get(&id))
            .map(|p| (p.pose.x, p.pose.y, p.pose.angle)),
        rests_on_nothing: ship.is_some_and(|id| rests_on_nothing(s, id)),
    });
}

/// Fix run 20: does the game say body `id`, in water, rests on something solid (`FloatInfo::afloat` false) while
/// nothing solid lies within [`GROUND_PX`] straight below any of its pixels: no world pixel and no other piece?
/// Looked up in the world here, not taken from the game's own answer, so the check can catch that answer being wrong.
/// (Cheap: the search only runs on ticks the game says "resting".)
fn rests_on_nothing(s: &Session, id: u32) -> bool {
    if s.float_info(id).is_none_or(|i| i.afloat) {
        return false;
    }
    let pieces = s.server_pieces();
    let Some(body) = pieces.get(&id) else {
        return false;
    };
    let mine: std::collections::HashSet<(i64, i64)> = body.footprint.iter().copied().collect();
    let others: std::collections::HashSet<(i64, i64)> = (pieces.values())
        .filter(|p| p.id != id)
        .flat_map(|p| p.footprint.iter().copied())
        .collect();
    !body.footprint.iter().any(|&(x, y)| {
        (1..=GROUND_PX).map(|d| (x, y + d)).any(|at| {
            !mine.contains(&at) && (others.contains(&at) || s.world.get(at.0, at.1).is_solid())
        })
    })
}

/// `ShipWrecked`: the first ship rests on the ground now (a hull pixel within [`GROUND_PX`] above solid world ground
/// that isn't its own), its rooms hold at least `min_flooded_pct` of their size in water, and it has moved less than
/// [`STILL_PX`] and [`STILL_DEG`] over the last `still_ticks` samples.
///
/// WHY beside `ShipSunk` and not instead of it (main agent's call, 22 Dec): `ShipSunk` keeps its exact meaning (the
/// ship's highest pixel is under the waterline beside it), but a holed boat can come to rest bow-down on the harbour
/// floor with a dry, sealed hold keeping its stern a few px out of the water; for the try-it that boat has gone down.
fn ship_wrecked(
    s: &Session,
    samples: &[Sample],
    min_flooded_pct: f64,
    still_ticks: usize,
) -> (bool, String) {
    let Some(id) = s.server_ships().first().map(|sh| sh.id) else {
        return (false, "ShipWrecked: no ship".into());
    };
    let Some(piece) = s.server_pieces().get(&id) else {
        return (false, "ShipWrecked: the first ship is gone".into());
    };
    let gap = ground_gap(s, &piece.footprint);
    let on_ground = touches_ground(s, &piece.footprint);
    let flows = s.room_flows(id);
    let (water, size) = (flows.iter()).fold((0u64, 0u64), |(w, z), r| {
        (w + r.count as u64, z + r.size as u64)
    });
    let flooded = 100.0 * water as f64 / size.max(1) as f64;
    let moved = still_span(samples, still_ticks);
    let still = moved.is_some_and(|(px, deg)| px < STILL_PX && deg < STILL_DEG);
    let ok = on_ground && flooded >= min_flooded_pct && still;
    let moved_text = moved.map_or(
        format!("fewer than {still_ticks} ticks since the mark"),
        |(px, deg)| format!("moved {px:.2} px / {deg:.2}° in the last {still_ticks} ticks"),
    );
    (
        ok,
        format!(
            "ShipWrecked {min_flooded_pct}% flooded, still {still_ticks} ticks: on the ground {on_ground} (gap straight down {}), rooms {flooded:.0}% flooded ({water} of {size} px), {moved_text}",
            gap.map_or(format!("over {GAP_SEARCH_PX} px"), |g| format!("{g} px"))
        ),
    )
}

/// Fix run 11 (G): `ShipAwash`: the first ship is at least `min_under_pct` under water (`FloatInfo::submerged_pct`),
/// its rooms at least `min_flooded_pct` full, and still (as `ShipWrecked`) over the last `still_ticks` samples.
///
/// WHY a third check beside `ShipSunk` and `ShipWrecked` (Hearty's call, 22 Dec: "a is fine"): M3 run 6b found a dig
/// of about a second is a knife edge: 58 or 60 ticks of digging sink the boat, 59 or 61 leave it hanging bow-down at
/// 99.7% under, held up off the bottom by its sealed stern hold. For the try-it both have gone down.
fn ship_awash(
    s: &Session,
    samples: &[Sample],
    min_under_pct: f64,
    min_flooded_pct: f64,
    still_ticks: usize,
) -> (bool, String) {
    let Some(id) = s.server_ships().first().map(|sh| sh.id) else {
        return (false, "ShipAwash: no ship".into());
    };
    let Some(info) = s.float_info(id) else {
        return (false, "ShipAwash: the first ship isn't floating".into());
    };
    let under = info.submerged_pct();
    let flows = s.room_flows(id);
    let (water, size) = (flows.iter()).fold((0u64, 0u64), |(w, z), r| {
        (w + r.count as u64, z + r.size as u64)
    });
    let flooded = 100.0 * water as f64 / size.max(1) as f64;
    let moved = still_span(samples, still_ticks);
    let still = moved.is_some_and(|(px, deg)| px < STILL_PX && deg < STILL_DEG);
    let ok = under >= min_under_pct && flooded >= min_flooded_pct && still;
    let moved_text = moved.map_or(
        format!("fewer than {still_ticks} ticks since the mark"),
        |(px, deg)| format!("moved {px:.2} px / {deg:.2}° in the last {still_ticks} ticks"),
    );
    let sunk = s.ship_sunk(id).unwrap_or(false);
    (
        ok,
        format!(
            "ShipAwash {min_under_pct}% under, {min_flooded_pct}% flooded, still {still_ticks} ticks: {under:.1}% under (ShipSunk {sunk}), rooms {flooded:.0}% flooded ({water} of {size} px), {moved_text}"
        ),
    )
}

/// How close (px) above solid ground a hull pixel must be for `ShipWrecked`'s "on the ground".
const GROUND_PX: i64 = 2;
/// How far the ship may move (px, its middle) and turn (degrees) over `still_ticks` and still count as still.
const STILL_PX: f64 = 1.0;
const STILL_DEG: f64 = 1.0;

/// Does solid world ground (not water, not the ship's own footprint) lie within [`GROUND_PX`] of any of the ship's
/// footprint pixels, in any direction? WHY any direction: a boat that went down bow first rests its bow against the
/// harbour's sloping side as often as on the flat floor below it.
fn touches_ground(s: &Session, footprint: &[(i64, i64)]) -> bool {
    let own: std::collections::HashSet<(i64, i64)> = footprint.iter().copied().collect();
    footprint.iter().any(|&(x, y)| {
        (-GROUND_PX..=GROUND_PX).any(|dy| {
            (-GROUND_PX..=GROUND_PX).any(|dx| {
                !own.contains(&(x + dx, y + dy)) && s.world.get(x + dx, y + dy).is_solid()
            })
        })
    })
}

/// The smallest gap (px) between one of the ship's footprint pixels and solid world ground (not water, not its own
/// footprint) straight below it, looking at most [`GAP_SEARCH_PX`] down (None: none that close).
fn ground_gap(s: &Session, footprint: &[(i64, i64)]) -> Option<i64> {
    let own: std::collections::HashSet<(i64, i64)> = footprint.iter().copied().collect();
    (footprint.iter())
        .filter_map(|&(x, y)| {
            (1..=GAP_SEARCH_PX)
                .find(|&d| !own.contains(&(x, y + d)) && s.world.get(x, y + d).is_solid())
                .map(|d| d - 1)
        })
        .min()
}

/// How far below the hull `ground_gap` looks (px): enough to say in the check's line how far off the ground it is.
const GAP_SEARCH_PX: i64 = 64;

/// Over the last `n` samples: how far the first ship's middle moved (the larger of its x and y spans, px) and how far
/// it turned (degrees, the short way round from the first of them). None: fewer samples, or no ship in one of them.
fn still_span(samples: &[Sample], n: usize) -> Option<(f64, f64)> {
    if n == 0 || samples.len() < n {
        return None;
    }
    let poses: Vec<(f64, f64, f64)> = samples[samples.len() - n..]
        .iter()
        .map(|s| s.ship_pose)
        .collect::<Option<_>>()?;
    let span = |f: fn(&(f64, f64, f64)) -> f64| {
        let (lo, hi) =
            (poses.iter().map(f)).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        hi - lo
    };
    let a0 = poses[0].2;
    let turn = (poses.iter())
        .map(|p| {
            (p.2 - a0 + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI
        })
        .fold(0.0_f64, |m, d| m.max(d.abs()));
    Some((span(|p| p.0).max(span(|p| p.1)), turn.to_degrees()))
}

/// In guest window `g`: the gap (px) between player `player`'s drawn feet and the top of the hull of ship `ship`
/// under them, both as THIS window draws them (its blended pose of the ship, its copy of the ship's pixels).
/// Positive = feet above the deck, negative = sunk into it. None if `g` doesn't draw the player aboard or has no
/// copy of the ship.
///
/// WHY the nearest hull top across the whole box width: a player stands when any pixel is under their feet, and a
/// dug hole or the bow's slope can sit under the middle of the box.
fn deck_gap(g: &Session, player: u32, ship: u32) -> Option<f64> {
    let (_, x, y, _) = g.others_draw().into_iter().find(|o| o.0 == player)?;
    let piece = g.pieces.get(&ship)?;
    let pose = g.piece_draw_pose(piece);
    let pose = sa_server::PieceAt {
        x: pose.x,
        y: pose.y,
        angle: pose.angle,
    };
    let feet = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64);
    let (u, v) = to_local(pose, feet, g.world.size().width_px() as f64);
    // The ship's pixels are `w` × `h` with its middle at (0, 0) of its frame (as `player/aboard.rs` reads them).
    let (hw, hh) = (piece.w as f64 / 2.0, piece.h as f64 / 2.0);
    let solid = |c: i64, r: i64| {
        (0..piece.w).contains(&c)
            && (0..piece.h).contains(&r)
            && piece.cells[(r * piece.w + c) as usize] != 0
    };
    let left = (u - PLAYER_W as f64 / 2.0 + hw).floor() as i64;
    let feet_row = (v + hh).floor() as i64;
    let mut best: Option<f64> = None;
    for c in left..left + PLAYER_W {
        // The top of the hull in this column near the feet: a solid pixel with an empty one above it.
        for r in feet_row - SEARCH_PX..=feet_row + SEARCH_PX {
            if solid(c, r) && !solid(c, r - 1) {
                let gap = (r as f64 - hh) - v;
                if best.is_none_or(|b| gap.abs() < b.abs()) {
                    best = Some(gap);
                }
            }
        }
    }
    best
}

/// Evaluate one of the harbour checks (the `Check` variants are documented in `lib.rs`).
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let samples = &mark.harbour.samples;
    match c {
        Check::ShipWrecked {
            min_flooded_pct,
            still_ticks,
        } => ship_wrecked(s, samples, *min_flooded_pct, *still_ticks),
        Check::ShipAwash {
            min_under_pct,
            min_flooded_pct,
            still_ticks,
        } => ship_awash(s, samples, *min_under_pct, *min_flooded_pct, *still_ticks),
        Check::GuestFeetOnDeck { client, max_px } => feet_on_deck(samples, *client, *max_px, since),
        Check::SeesAboard { client, min_pct } => sees_aboard(samples, *client, *min_pct, since),
        Check::SeesRoomWaterWithin { client, max_ticks } => {
            room_water_lag(samples, *client, *max_ticks, since)
        }
        Check::FloatingBodies { min, max } => {
            let peak = samples.iter().map(|s| s.floating_bodies).max().unwrap_or(0);
            let total_us: u64 = samples.iter().map(|s| s.floating_us).sum();
            let avg_us = total_us as f64 / samples.len().max(1) as f64;
            let max_us = samples.iter().map(|s| s.floating_us).max().unwrap_or(0);
            (
                (*min..=*max).contains(&peak),
                format!(
                    "FloatingBodies {min}..{max}: at most {peak} bodies in water on one tick ({} ticks {since}); floating work avg {avg_us:.0} µs / max {max_us} µs (not gated)",
                    samples.len()
                ),
            )
        }
        Check::OpeningsChecked { min, max } => {
            let total: u64 = samples.iter().map(|s| s.openings as u64).sum();
            let peak = samples.iter().map(|s| s.openings).max().unwrap_or(0);
            (
                (*min..=*max).contains(&total),
                format!(
                    "OpeningsChecked {min}..{max}: {total} openings looked at (at most {peak} in one tick) {since}"
                ),
            )
        }
        Check::ShipAfloat(want) => {
            let id = s.server_ships().first().map(|sh| sh.id);
            let Some(info) = id.and_then(|id| s.float_info(id)) else {
                return (false, "ShipAfloat: the first ship isn't in water".into());
            };
            (
                info.afloat == *want,
                format!(
                    "ShipAfloat({want}): the game says the first ship is {} ({:.1}% under)",
                    if info.afloat {
                        "afloat"
                    } else {
                        "resting on something solid"
                    },
                    info.submerged_pct()
                ),
            )
        }
        Check::ShipRestsOnNothing { max_ticks } => {
            let n = samples.iter().filter(|s| s.rests_on_nothing).count();
            let first = samples.iter().position(|s| s.rests_on_nothing);
            (
                !samples.is_empty() && n <= *max_ticks,
                format!(
                    "ShipRestsOnNothing ≤ {max_ticks} ticks: on {n} of {} ticks the game said the first ship rests on something with nothing solid under it{} {since}",
                    samples.len(),
                    first.map_or(String::new(), |t| format!(" (first after {t} ticks)"))
                ),
            )
        }
        Check::FloodKeptNear { min, max } => {
            // Fix run 18 (E-0100): counted by the server since the start (`FloodStats::kept_near_ticks`).
            let n = s.flood_stats().kept_near_ticks;
            (
                (*min..=*max).contains(&n),
                format!(
                    "FloodKeptNear {min}..{max}: on {n} ticks since the start the zone kept a far flooding body at full speed"
                ),
            )
        }
        Check::ShipRoomWaterPeak { ship, max } => {
            let peak = (samples.iter())
                .filter_map(|s| s.ship_rooms.get(*ship).copied())
                .max();
            let ok = peak.is_some_and(|p| p <= *max);
            (
                ok,
                format!(
                    "ShipRoomWaterPeak(ship {ship}) ≤ {max}: at most {} water pixels in its rooms {since}",
                    peak.map_or("— (no such ship)".to_string(), |p| p.to_string())
                ),
            )
        }
        _ => unreachable!("not a harbour check: {c:?}"),
    }
}

/// `GuestFeetOnDeck`: on every tick player 0 had stood aboard for a while, guest `client` drew them aboard with
/// their feet within `max_px` of the deck it draws. Fails with no such tick (nothing was measured).
fn feet_on_deck(samples: &[Sample], client: u32, max_px: f64, since: &str) -> (bool, String) {
    let i = (client as usize).saturating_sub(1);
    let counted: Vec<Option<f64>> = (samples.iter())
        .filter(|s| s.settled_aboard)
        .map(|s| s.guest_gap.get(i).copied().flatten())
        .collect();
    let missing = counted.iter().filter(|g| g.is_none()).count();
    let worst = (counted.iter().flatten()).fold(0.0_f64, |w, g| w.max(g.abs()));
    let ok = client > 0 && !counted.is_empty() && missing == 0 && worst <= max_px;
    (
        ok,
        format!(
            "GuestFeetOnDeck(client {client}) ≤ {max_px} px: worst {worst:.2} px from the deck it draws over {} ticks standing aboard, {missing} of them not drawn aboard {since}",
            counted.len()
        ),
    )
}

/// `SeesAboard`: the share of ticks player 0 had stood aboard for a while in which guest `client`'s copy of their
/// state says aboard too, percent. Fails with no such tick.
fn sees_aboard(samples: &[Sample], client: u32, min_pct: f64, since: &str) -> (bool, String) {
    let i = (client as usize).saturating_sub(1);
    let counted: Vec<bool> = (samples.iter())
        .filter(|s| s.settled_aboard)
        .map(|s| s.guest_sees_aboard.get(i).copied().unwrap_or(false))
        .collect();
    let seen = counted.iter().filter(|&&b| b).count();
    let pct = 100.0 * seen as f64 / counted.len().max(1) as f64;
    let ok = client > 0 && !counted.is_empty() && pct >= min_pct;
    (
        ok,
        format!(
            "SeesAboard(client {client}) ≥ {min_pct}%: {pct:.1}% of {} ticks standing aboard {since}",
            counted.len()
        ),
    )
}

/// `SeesRoomWaterWithin`: on every tick since the mark, guest `client`'s room water per room in the first ship equals
/// what the host's server had on that tick or one of the `max_ticks` before it. Ticks closer than `max_ticks` to the
/// mark that match nothing seen since the mark are skipped (their history is before the mark). Fails if the host
/// never had any room water (nothing was measured).
fn room_water_lag(
    samples: &[Sample],
    client: u32,
    max_ticks: usize,
    since: &str,
) -> (bool, String) {
    let i = (client as usize).saturating_sub(1);
    let empty = Vec::new();
    let mut worst = 0;
    let mut late = 0;
    let mut first_late = None;
    for (t, s) in samples.iter().enumerate() {
        let seen = s.guest_rooms.get(i).unwrap_or(&empty);
        let lag = (0..=max_ticks.min(t)).find(|&k| &samples[t - k].host_rooms == seen);
        match lag {
            Some(k) => worst = worst.max(k),
            None if t < max_ticks => {}
            None => {
                late += 1;
                first_late.get_or_insert(t);
            }
        }
    }
    let wet = samples.iter().any(|s| s.host_rooms.iter().any(|&n| n > 0));
    let ok = client > 0 && wet && late == 0;
    (
        ok,
        format!(
            "SeesRoomWaterWithin(client {client}) {max_ticks} ticks: its room water was the host's from at most {worst} ticks before on every tick but {late} (first: {}) of {} {since}{}",
            first_late.map_or("none".to_string(), |t| format!("tick {t} after the mark")),
            samples.len(),
            if wet {
                ""
            } else {
                "; the host never had room water"
            }
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample with player 0 standing aboard, and one guest's gap and view.
    fn aboard(gap: Option<f64>, sees: bool) -> Sample {
        Sample {
            settled_aboard: true,
            guest_gap: vec![gap],
            guest_sees_aboard: vec![sees],
            ..Sample::default()
        }
    }

    /// The feet check passes only when every counted tick is drawn aboard within the limit; ticks off the deck
    /// don't count, and nothing counted is a failure (a script that never stood aboard proves nothing).
    #[test]
    fn feet_on_deck_counts_only_ticks_standing_aboard() {
        let off = Sample {
            guest_gap: vec![Some(40.0)],
            ..Sample::default()
        };
        let good = [aboard(Some(0.2), true), aboard(Some(-0.4), true), off];
        assert!(feet_on_deck(&good, 1, 0.5, "").0);
        assert!(!feet_on_deck(&good, 1, 0.3, "").0, "0.4 px is over 0.3");
        assert!(
            !feet_on_deck(&[aboard(None, true)], 1, 1.0, "").0,
            "not drawn aboard"
        );
        assert!(!feet_on_deck(&[], 1, 1.0, "").0, "nothing measured");
        assert!(
            !feet_on_deck(&good, 0, 1.0, "").0,
            "client 0 is the host, not a guest"
        );
    }

    /// The share counts only ticks standing aboard, and needs at least one.
    #[test]
    fn sees_aboard_is_a_share_of_ticks_standing_aboard() {
        let list = [
            aboard(None, true),
            aboard(None, true),
            aboard(None, false),
            Sample::default(),
        ];
        let (ok, text) = sees_aboard(&list, 1, 60.0, "");
        assert!(ok, "{text}");
        assert!(!sees_aboard(&list, 1, 70.0, "").0, "2 of 3 is 66.7%");
        assert!(
            !sees_aboard(&[Sample::default()], 1, 0.0, "").0,
            "nothing measured"
        );
    }

    /// `ShipWrecked`'s "still": the spans over the last n poses, the turn measured the short way round (a ship
    /// lying across ±180° isn't "turning" 360°); too few samples is not still.
    #[test]
    fn still_span_is_measured_over_the_last_samples() {
        let at = |x: f64, angle: f64| Sample {
            ship_pose: Some((x, 50.0, angle)),
            ..Sample::default()
        };
        let pi = std::f64::consts::PI;
        let list = vec![
            at(0.0, 0.0),
            at(10.0, 0.0),
            at(10.2, pi - 0.001),
            at(10.5, -pi + 0.001),
        ];
        let (px, deg) = still_span(&list, 2).unwrap();
        assert!((px - 0.3).abs() < 1e-9, "{px}");
        assert!(deg < 0.2, "across ±180° is a tiny turn: {deg}");
        assert!(
            still_span(&list, 4).unwrap().0 > 10.0,
            "the first sample moved 10 px"
        );
        assert_eq!(still_span(&list, 5), None, "too few samples");
    }

    /// The room water lag: the guest's counts may trail the host's by up to `max_ticks`, never further; a host with
    /// no room water at all proves nothing.
    #[test]
    fn room_water_lag_allows_news_up_to_max_ticks_old() {
        let at = |host: u32, guest: u32| Sample {
            host_rooms: vec![host],
            guest_rooms: vec![vec![guest]],
            ..Sample::default()
        };
        // The host fills 0, 1, 2, 3, 4, 5, 6; the guest's news arrives 3 ticks late.
        let list: Vec<Sample> = (0..7).map(|t| at(t, t.saturating_sub(3))).collect();
        assert!(room_water_lag(&list, 1, 3, "").0);
        let (ok, text) = room_water_lag(&list, 1, 2, "");
        assert!(!ok, "3 ticks late is over 2: {text}");
        let dry: Vec<Sample> = (0..5).map(|_| at(0, 0)).collect();
        assert!(!room_water_lag(&dry, 1, 4, "").0, "never any room water");
    }
}
