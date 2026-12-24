//! # The harness's walk-aboard-any-body checks (plan G-0045 "one kind of body", slice 3)
//!
//! **What it's for.** Since slice 3 a player walks aboard ANY big body in its own frame (a raft, a chunk sliding down
//! a slope), not only ships. The older walking checks (`FeetSlip`, `floating_checks.rs`) measure the feet in the
//! scenario's FIRST SHIP's frame, so they can't see a raft or a chunk. These look at **the body under player 0's
//! feet**: the one they're aboard, or (on the planet) the piece their feet stand on. That way the same check fails on
//! the old game (you stand on the chunk as an obstacle and it slides out from under you) and passes on the new one.
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: the hand-back and boarding counters now
//!   lib.rs Runner::tick ──► observe() here: one sample a tick (the body under the feet, the feet in its frame,
//!                           a move key held?)
//!   lib.rs Runner::check ──(BodyFeetSlip / BodyHandBack / BoardedBodies)──► check() here
//! ```
//!
//! WHY its own file: `lib.rs` is shared with every track; this keeps its change to one block of variants, one match
//! arm, one `Mark` field and one line in each tick.

use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::{PLAYER_H, PLAYER_W, to_local};

/// Ticks in the 1 s window `BodyFeetSlip` measures over (as `FeetSlip`).
const WINDOW: usize = 60;

/// One tick's sample: the body under player 0's feet and the feet in its frame (None: on nothing that is a body),
/// and whether the script held a move key that tick.
#[derive(Clone, Copy, Debug)]
struct Sample {
    under: Option<(u32, f64)>,
    moving: bool,
}

/// What these checks remember from a `Mark` on.
#[derive(Clone, Debug, Default)]
pub(crate) struct AboardMark {
    samples: Vec<Sample>,
    body_gone_at_mark: u64,
    boarded_bodies_at_mark: u64,
}

/// What a `Mark` remembers.
pub(crate) fn mark(s: &Session) -> AboardMark {
    let st = s.aboard_stats();
    AboardMark {
        samples: Vec::new(),
        body_gone_at_mark: st.body_gone,
        boarded_bodies_at_mark: st.boarded_bodies,
    }
}

/// Every tick after a `Mark`: one sample. `moving` = the script held Left or Right for player 0 this tick.
pub(crate) fn observe(mark: &mut AboardMark, s: &Session, moving: bool) {
    let under = body_under_feet(s).and_then(|id| feet_along(s, id).map(|u| (id, u)));
    mark.samples.push(Sample { under, moving });
}

/// The body under player 0's feet now: the one they're aboard, or (on the planet, standing) the piece whose picture
/// holds a pixel just under any column of their feet (lowest id first, so it always picks the same).
fn body_under_feet(s: &Session) -> Option<u32> {
    let me = s.me();
    if let Some((id, _, _)) = me.aboard {
        return s.server_pieces().contains_key(&id).then_some(id);
    }
    if !me.on_ground {
        return None;
    }
    let width = s.world.size().width_px() as f64;
    let row = me.y + PLAYER_H as f64 + 0.5; // the pixel row just under the feet
    s.server_pieces().values().find_map(|p| {
        let solid_under = (0..PLAYER_W).any(|dx| {
            let (u, v) = to_local(p.pose, (me.x + dx as f64 + 0.5, row), width);
            let bx = (u + p.bitmap.w as f64 / 2.0).floor() as i64;
            let by = (v + p.bitmap.h as f64 / 2.0).floor() as i64;
            p.bitmap.get(bx, by) != 0
        });
        solid_under.then_some(p.id)
    })
}

/// Player 0's feet along body `id`'s deck (u, px from its middle, right +) now.
fn feet_along(s: &Session, id: u32) -> Option<f64> {
    let pose = s.server_pieces().get(&id)?.pose;
    let me = s.me();
    let feet = (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64);
    Some(to_local(pose, feet, s.world.size().width_px() as f64).0)
}

/// The worst slip along the deck (px/s) over any whole second since the mark in which no move key was held and the
/// feet stayed on the same body (a shorter such stretch counts by its own average, as `FeetSlip` does). None: no
/// stretch of two ticks or more.
fn worst_slip(samples: &[Sample]) -> Option<f64> {
    let mut worst: Option<f64> = None;
    let mut run: Vec<f64> = Vec::new();
    let mut body = None;
    let mut finish = |run: &mut Vec<f64>| {
        let slip = slip_of(run);
        if let Some(x) = slip {
            worst = Some(worst.map_or(x, |w: f64| w.max(x)));
        }
        run.clear();
    };
    for x in samples {
        match x.under.filter(|_| !x.moving) {
            Some((id, u)) if body == Some(id) => run.push(u),
            Some((id, u)) => {
                finish(&mut run);
                body = Some(id);
                run.push(u);
            }
            None => {
                finish(&mut run);
                body = None;
            }
        }
    }
    finish(&mut run);
    worst
}

/// One still stretch's slip (px/s): the most the feet moved in any whole second, or its average speed if shorter.
fn slip_of(us: &[f64]) -> Option<f64> {
    if us.len() > WINDOW {
        (us.windows(WINDOW + 1))
            .map(|w| (w[WINDOW] - w[0]).abs())
            .reduce(f64::max)
    } else if us.len() >= 2 {
        Some((us[us.len() - 1] - us[0]).abs() * WINDOW as f64 / (us.len() - 1) as f64)
    } else {
        None
    }
}

/// Evaluate one of these checks. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let m = &mark.aboard;
    let ticks = m.samples.len();
    let st = s.aboard_stats();
    match c {
        Check::BodyFeetSlip { max_px_s } => match worst_slip(&m.samples) {
            Some(slip) => (
                slip <= *max_px_s,
                format!(
                    "BodyFeetSlip ≤ {max_px_s}: the feet slid {slip:.2} px/s along the body under them in the worst still second ({ticks} ticks {since})"
                ),
            ),
            None => (
                false,
                format!(
                    "BodyFeetSlip ≤ {max_px_s}: never stood still on a body for 2 ticks or more {since}"
                ),
            ),
        },
        Check::BodyHandBack {
            min,
            max,
            max_jump_px,
        } => {
            let n = st.body_gone - m.body_gone_at_mark;
            let jump = st.body_gone_jump_max_px;
            (
                (*min..=*max).contains(&n) && jump <= *max_jump_px,
                format!(
                    "BodyHandBack {min}..{max}, jump ≤ {max_jump_px}: handed back {n} times when the body under them settled or went, biggest jump {jump:.3} px {since}"
                ),
            )
        }
        Check::BoardedBodies { min, max } => {
            let n = st.boarded_bodies - m.boarded_bodies_at_mark;
            (
                (*min..=*max).contains(&n),
                format!(
                    "BoardedBodies {min}..{max}: walked aboard {n} bodies that aren't ships {since}"
                ),
            )
        }
        _ => (false, format!("not an aboard check: {c:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(id: u32, u: f64) -> Sample {
        Sample {
            under: Some((id, u)),
            moving: false,
        }
    }

    /// A still second on one body that slides 30 px under the feet is a 30 px/s slip; changing body or holding a
    /// move key starts a new stretch, so walking and stepping across don't count as slipping.
    #[test]
    fn slip_counts_still_stretches_on_one_body() {
        let sliding: Vec<Sample> = (0..=60).map(|t| on(5, t as f64 * 0.5)).collect();
        assert_eq!(worst_slip(&sliding), Some(30.0));
        let mut steady: Vec<Sample> = (0..40).map(|_| on(5, 3.0)).collect();
        steady.push(on(6, 0.0)); // a new body: its own stretch (one tick: no slip measured)
        steady.push(Sample {
            under: Some((6, 50.0)),
            moving: true,
        });
        steady.extend((0..40).map(|_| on(6, 50.0)));
        assert_eq!(worst_slip(&steady), Some(0.0));
        assert_eq!(worst_slip(&[on(1, 0.0)]), None, "one tick is no stretch");
    }
}
