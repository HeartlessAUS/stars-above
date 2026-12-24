//! # The harness's room cargo checks (plan G-0056 "sand and crumbs inside ships", slice 1)
//!
//! **What it's for.** Room cargo keeps the grains that fall into a body's rooms in a grid of their own (`sa_sim`
//! `cargo.rs`, the server's `floating/room_cargo.rs`). These checks let a script say "the crumbs fell into the cabin
//! and lie on its floor, none is on a hull pixel, and the room water still fits round them":
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: the cargo steps so far (CargoSteps counts from here)
//!   lib.rs Runner::tick (and replayed ticks) ──► observe() here: this tick's misplaced grains, steps, and whether
//!                                                every body's room water fitted its free pixels
//!   lib.rs Runner::check ──(BodyCargo / CargoTotal / CargoMisplaced / CargoSteps / RoomWaterFits)──► check() here
//! ```
//!
//! WHY its own file: `lib.rs` is shared with every track; this keeps its change to one block of variants, one match
//! arm, one `Mark` field and one line in each tick path.

use crate::floating_checks::body_id;
use crate::{Check, Mark};
use sa_client::session::Session;

/// What the cargo checks remember from a `Mark` on.
#[derive(Clone, Debug, Default)]
pub(crate) struct CargoMark {
    /// Cargo steps since the start, at the mark.
    steps_at_mark: u64,
    /// The most cargo steps in one tick, and the most misplaced grains, on any tick since.
    steps_tick_peak: u32,
    misplaced_peak: u32,
    /// Opening pixels read for entry in one tick, at most (the cost of the entry pass with no cargo).
    reads_peak: u32,
    /// The longest a loose grain waited straight above an open opening (ticks), at most.
    waiting_peak: u32,
    /// Ticks since the mark on which some body's room water didn't fit its free pixels (and the first one's text).
    unfit_ticks: u32,
    first_unfit: Option<String>,
    ticks: u32,
    // ---- Slices 2 and 3 (appended). ----
    /// The counts since the start at the mark: poured out (into air + into water), released into the world, released
    /// with nowhere to go, taken by players (collected + scooped + vacuumed).
    poured_at_mark: u64,
    released_at_mark: u64,
    released_lost_at_mark: u64,
    taken_at_mark: u64,
    /// Player 0's feet last tick while aboard (body, y in its frame), and the most they rose in one tick since.
    last_feet: Option<(u32, f64)>,
    lift_peak: f64,
}

/// Grains poured out, released, released with nowhere to go and taken, since the start.
fn counts(st: &sa_server::CargoStats) -> (u64, u64, u64, u64) {
    (
        st.poured_out + st.poured_into_water,
        st.released,
        st.released_no_room,
        st.collected + st.scooped + st.vacuumed,
    )
}

/// Is player 0 standing aboard on cargo now (a grain in the pixel row just under their feet, across their box's
/// width)? And the words for the check's line.
fn on_cargo(s: &Session) -> (bool, String) {
    let Some((id, u, v)) = s.me().aboard else {
        return (false, "not aboard".to_string());
    };
    let Some(c) = s.body_cargo(id) else {
        return (false, format!("aboard body {id}, which holds no cargo"));
    };
    let row = (v as f64 + c.h as f64 / 2.0).floor() as i64;
    let half = sa_server::PLAYER_W as f64 / 2.0;
    let (x0, x1) = (
        (u as f64 - half + c.w as f64 / 2.0).floor() as i64,
        (u as f64 + half + c.w as f64 / 2.0).ceil() as i64,
    );
    let under = (x0..x1)
        .filter(|&x| (0..c.w).contains(&x) && (0..c.h).contains(&row))
        .filter(|&x| c.cells[(row * c.w + x) as usize] != 0)
        .count();
    (
        under > 0,
        format!(
            "{under} cargo grains under the feet (picture row {row}, feet at {u:.1}, {v:.1} aboard body {id})"
        ),
    )
}

/// What a `Mark` remembers for the cargo checks.
pub(crate) fn mark(s: &Session) -> CargoMark {
    let (poured, released, lost, taken) = counts(&s.cargo_stats());
    CargoMark {
        steps_at_mark: s.cargo_stats().steps,
        poured_at_mark: poured,
        released_at_mark: released,
        released_lost_at_mark: lost,
        taken_at_mark: taken,
        ..CargoMark::default()
    }
}

/// Every tick after a `Mark`: this tick's peaks, and whether every body's room water fitted.
pub(crate) fn observe(m: &mut CargoMark, s: &Session) {
    let st = s.cargo_stats();
    m.ticks += 1;
    m.steps_tick_peak = m.steps_tick_peak.max(st.steps_tick);
    m.reads_peak = m.reads_peak.max(st.reads_tick);
    m.waiting_peak = m.waiting_peak.max(st.waiting_ticks);
    m.misplaced_peak = m.misplaced_peak.max(s.cargo_misplaced());
    // Slice 2's `LiftPeak`: player 0's rise in one tick in the frame of the body they stand aboard.
    let feet = s.me().aboard.map(|(id, _, y)| (id, y as f64));
    if let (Some((was_id, was_y)), Some((id, y))) = (m.last_feet, feet)
        && was_id == id
    {
        m.lift_peak = m.lift_peak.max(was_y - y);
    }
    m.last_feet = feet;
    // WHY only with cargo somewhere: laying every body's water out each tick costs time in every script, and with no
    // cargo the free pixels are fix run 17's (its own counters watch them).
    if st.total_px == 0 {
        return;
    }
    if let Some(why) = water_unfit(s) {
        m.unfit_ticks += 1;
        m.first_unfit.get_or_insert(why);
    }
}

/// Does any body's room water fail to fit its free pixels now? Some(why): its laid-out water has fewer pixels than its
/// counts (it ran out of free pixels), or a water pixel lies on a grain.
fn water_unfit(s: &Session) -> Option<String> {
    for id in s.bodies_with_rooms() {
        let counts = s.room_water(id);
        let want: u32 = counts.iter().sum();
        if want == 0 {
            continue;
        }
        let Some((_, _, wet)) = s.room_water_pixels(id) else {
            continue;
        };
        let laid = wet.iter().filter(|w| **w).count() as u32;
        let on_grain = s.body_cargo(id).map_or(0, |c| {
            (wet.iter().zip(&c.cells))
                .filter(|(w, g)| **w && **g != 0)
                .count()
        });
        if laid != want || on_grain > 0 {
            return Some(format!(
                "tick {}: body {id} has {want} px of room water, {laid} laid out, {on_grain} on a grain",
                s.tick_count()
            ));
        }
    }
    None
}

/// Evaluate one cargo check. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let m = &mark.cargo;
    let st = s.cargo_stats();
    match c {
        Check::BodyCargo {
            body,
            room,
            min,
            max,
        } => {
            let per_room = body_id(s, *body)
                .and_then(|id| s.body_cargo(id))
                .map_or(Vec::new(), |c| c.per_room);
            let (n, which) = match room {
                Some(r) => (
                    per_room
                        .get((*r as usize).wrapping_sub(1))
                        .copied()
                        .unwrap_or(0),
                    format!("room {r}"),
                ),
                None => (per_room.iter().sum(), "every room".to_string()),
            };
            (
                (*min..=*max).contains(&n),
                format!(
                    "BodyCargo({body:?}, {which}) {min}..{max}: {n} grains lie in it now (per room {per_room:?}; since the start {} fell in, {} dug in)",
                    st.entered, st.dug_in
                ),
            )
        }
        Check::CargoTotal { min, max } => (
            (*min..=*max).contains(&st.total_px),
            format!(
                "CargoTotal {min}..{max}: {} grains in {} bodies' rooms now",
                st.total_px, st.bodies
            ),
        ),
        Check::CargoMisplaced { max } => (
            m.misplaced_peak <= *max,
            format!(
                "CargoMisplaced ≤ {max}: at most {} grains on a pixel that isn't a room pixel ({} ticks {since})",
                m.misplaced_peak, m.ticks
            ),
        ),
        Check::CargoSteps { max, per_tick_max } => {
            let n = st.steps - m.steps_at_mark;
            (
                n <= *max && m.steps_tick_peak <= *per_tick_max,
                format!(
                    "CargoSteps ≤ {max} (≤ {per_tick_max} a tick): {n} cargo steps, at most {} in a tick; entry read at most {} opening pixels a tick ({since})",
                    m.steps_tick_peak, m.reads_peak
                ),
            )
        }
        Check::RoomWaterFits => (
            m.unfit_ticks == 0,
            format!(
                "RoomWaterFits: room water didn't fit its free pixels on {} of {} ticks {since}{}",
                m.unfit_ticks,
                m.ticks,
                m.first_unfit
                    .as_ref()
                    .map_or(String::new(), |w| format!(" (first: {w})"))
            ),
        ),
        Check::CargoWaiting { max_ticks } => (
            m.waiting_peak <= *max_ticks,
            format!(
                "CargoWaiting ≤ {max_ticks} ticks: a loose grain waited at most {} ticks straight above a room's open opening ({since})",
                m.waiting_peak
            ),
        ),
        Check::CargoEntryReads { max } => (
            m.reads_peak <= *max,
            format!(
                "CargoEntryReads ≤ {max}: room cargo's entry read at most {} opening pixels in a tick ({since})",
                m.reads_peak
            ),
        ),
        Check::DigCrumbsLost { max } => {
            let d = s.ship_dig_stats();
            (
                d.crumbs_no_room <= *max,
                format!(
                    "DigCrumbsLost ≤ {max}: {} dug pixels found no free cell for their crumb since the start ({} crumbs dropped, {} dug into rooms' cargo)",
                    d.crumbs_no_room, d.crumbs, st.dug_in
                ),
            )
        }
        Check::CargoKg { body, min, max } => {
            let kg = body_id(s, *body)
                .and_then(|id| s.body_cargo(id))
                .map_or(0.0, |c| c.kg);
            (
                (*min..=*max).contains(&kg),
                format!("CargoKg({body:?}) {min}..{max}: its cargo weighs {kg:.2} kg now"),
            )
        }
        Check::CargoPoured { min, max } => {
            let n = counts(&st).0 - m.poured_at_mark;
            (
                (*min..=*max).contains(&n),
                format!(
                    "CargoPoured {min}..{max}: {n} grains poured out of rooms {since} ({} into water since the start)",
                    st.poured_into_water
                ),
            )
        }
        Check::CargoReleased { min, max, max_lost } => {
            let (_, released, lost, _) = counts(&st);
            let (n, l) = (
                released - m.released_at_mark,
                lost - m.released_lost_at_mark,
            );
            (
                (*min..=*max).contains(&n) && l <= *max_lost,
                format!(
                    "CargoReleased {min}..{max} (lost ≤ {max_lost}): {n} grains put back into the world by bodies or rooms that went, {l} with nowhere to go (exported) {since}"
                ),
            )
        }
        Check::CargoTaken { min, max } => {
            let n = counts(&st).3 - m.taken_at_mark;
            (
                (*min..=*max).contains(&n),
                format!(
                    "CargoTaken {min}..{max}: {n} grains taken out of rooms {since} (since the start: {} collected, {} dug, {} vacuumed)",
                    st.collected, st.scooped, st.vacuumed
                ),
            )
        }
        Check::LiftPeak { max_px } => (
            m.lift_peak <= *max_px,
            format!(
                "LiftPeak ≤ {max_px}: player 0 rose at most {:.2} px in one tick aboard {since}",
                m.lift_peak
            ),
        ),
        Check::OnCargo(want) => {
            let (on, why) = on_cargo(s);
            (on == *want, format!("OnCargo({want}): {why}"))
        }
        _ => unreachable!("not a room cargo check: {c:?}"),
    }
}
