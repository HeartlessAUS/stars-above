//! # The harness's ship-test checks: bodies meeting water, grains and each other (idea I-0161, run 1)
//!
//! **What it's for.** Hearty's ship test scenarios (fly into water, sand and debris; fly a flooded ship; loose
//! things inside a ship's rooms) need a few numbers the older checks don't give: how fast ANY body moves sideways,
//! how far it went, how the sideways momentum was shared out after a crash, whether world pixels ended up under a
//! body's hull, and whether a loose body sits inside the first ship's rooms. `body` is `Ship` (the scenario's first
//! ship) or `Piece(n)` (its loose piece number n), as in the floating checks.
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: every piece's x and sideways momentum at the mark
//!   lib.rs Runner::check ──(one of the checks below)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! Mass, here, is the body's pixels' densities added up, 64 pixels at density 1 = 1 kg (as the ship layouts'
//! comments count it). WHY not Rapier's own mass: the harness only needs a fair share between bodies, and the
//! materials table gives it without asking the physics engine; with `floating.density_model` = Average the engine
//! spreads the same total evenly, so the total is the same.
//!
//! WHY its own file: `lib.rs` is shared with other tracks; this keeps its change to one block of variants, one match
//! arm, one `Mark` field and one module line.

use crate::floating_checks::{FloatBody, body_id};
use crate::{Check, Mark, Pixels};
use sa_client::session::Session;
use sa_server::in_hollow;
use std::collections::BTreeMap;

/// One piece at the mark: its middle's x (px) and its sideways momentum (kg·px/s, right +).
#[derive(Clone, Copy, Debug, Default)]
struct AtMark {
    x: f64,
    momentum: f64,
}

/// What a `Mark` remembers for these checks: every piece by id.
#[derive(Clone, Debug, Default)]
pub(crate) struct ShipTestMark {
    pieces: BTreeMap<u32, AtMark>,
}

/// A piece's mass: its pixels' densities added up, 64 px at density 1 = 1 kg.
fn mass_kg(s: &Session, p: &sa_server::Piece) -> f64 {
    let sum: f64 = p
        .bitmap
        .cells
        .iter()
        .filter(|&&c| c != 0)
        .map(|&c| s.materials.density(c) as f64)
        .sum();
    sum / 64.0
}

/// A piece's sideways momentum now (kg·px/s, right +).
fn momentum(s: &Session, p: &sa_server::Piece) -> f64 {
    mass_kg(s, p) * p.velocity().0
}

/// What a `Mark` remembers (see [`ShipTestMark`]).
pub(crate) fn mark(s: &Session) -> ShipTestMark {
    let pieces = s
        .server_pieces()
        .iter()
        .map(|(&id, p)| {
            let at = AtMark {
                x: p.pose.x,
                momentum: momentum(s, p),
            };
            (id, at)
        })
        .collect();
    ShipTestMark { pieces }
}

/// The sideways momentum of every piece now, added up.
fn total_momentum(s: &Session) -> f64 {
    s.server_pieces().values().map(|p| momentum(s, p)).sum()
}

/// How many world pixels matching `what` lie under `body`'s hull pixels now (its footprint), and the footprint's size.
fn world_under(s: &Session, body: FloatBody, what: &Pixels) -> Option<(usize, usize)> {
    let id = body_id(s, body)?;
    let p = s.server_pieces().get(&id)?;
    let n = p
        .footprint
        .iter()
        .filter(|&&(x, y)| crate::matches(what, s.world.get_cell(x, y)))
        .count();
    Some((n, p.footprint.len()))
}

/// The total sideways momentum at a mark below which the momentum checks refuse to give a percentage (kg·px/s).
/// WHY: a ship resting on the pad still jitters by a hundredth of a px/s, so a percentage of THAT is meaningless
/// (a probe printed 33,897,310%); anything really thrown carries thousands.
const MOMENTUM_FLOOR: f64 = 1.0;

/// Evaluate one ship-test check. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let m = &mark.ship_tests;
    let width = s.world.size().width_px() as f64;
    let piece =
        |b: FloatBody| body_id(s, b).and_then(|id| s.server_pieces().get(&id).map(|p| (id, p)));
    match c {
        Check::BodySpeedX { body, min, max } => match piece(*body) {
            Some((_, p)) => {
                let vx = p.velocity().0;
                (
                    (*min..=*max).contains(&vx),
                    format!("BodySpeedX({body:?}) {min}..{max}: {vx:.1} px/s sideways now"),
                )
            }
            None => (false, format!("BodySpeedX({body:?}): there's no such body")),
        },
        Check::BodyMovedX { body, min, max } => match piece(*body) {
            Some((id, p)) => match m.pieces.get(&id) {
                Some(at) => {
                    let dx = sa_world::shortest_dx(at.x, p.pose.x, width);
                    (
                        (*min..=*max).contains(&dx),
                        format!("BodyMovedX({body:?}) {min}..{max}: {dx:.1} px {since}"),
                    )
                }
                None => (
                    false,
                    format!("BodyMovedX({body:?}): it didn't exist at the mark"),
                ),
            },
            None => (false, format!("BodyMovedX({body:?}): there's no such body")),
        },
        Check::MomentumKeptX { min_pct, max_pct } => {
            let before: f64 = m.pieces.values().map(|a| a.momentum).sum();
            let now = total_momentum(s);
            if before.abs() < MOMENTUM_FLOOR {
                return (
                    false,
                    format!(
                        "MomentumKeptX: nothing was moving sideways at the mark ({now:.1} now)"
                    ),
                );
            }
            let pct = now / before * 100.0;
            (
                (*min_pct..=*max_pct).contains(&pct),
                format!(
                    "MomentumKeptX {min_pct}..{max_pct}%: {pct:.1}% (every piece's sideways momentum {before:.1} at the mark, {now:.1} kg·px/s now)"
                ),
            )
        }
        Check::MomentumShareX {
            body,
            min_pct,
            max_pct,
        } => {
            let before: f64 = m.pieces.values().map(|a| a.momentum).sum();
            let Some((_, p)) = piece(*body) else {
                return (
                    false,
                    format!("MomentumShareX({body:?}): there's no such body"),
                );
            };
            if before.abs() < MOMENTUM_FLOOR {
                return (
                    false,
                    format!("MomentumShareX({body:?}): nothing was moving sideways at the mark"),
                );
            }
            let (mine, kg) = (momentum(s, p), mass_kg(s, p));
            let pct = mine / before * 100.0;
            (
                (*min_pct..=*max_pct).contains(&pct),
                format!(
                    "MomentumShareX({body:?}) {min_pct}..{max_pct}%: {pct:.1}% of the mark's {before:.1} kg·px/s ({kg:.2} kg at {:.1} px/s)",
                    p.velocity().0
                ),
            )
        }
        Check::WorldInBody {
            body,
            what,
            min,
            max,
        } => match world_under(s, *body, what) {
            Some((n, all)) => (
                (*min..=*max).contains(&n),
                format!(
                    "WorldInBody({body:?}, {what:?}) {min}..{max}: {n} of its {all} hull pixels have that under them now"
                ),
            ),
            None => (
                false,
                format!("WorldInBody({body:?}): there's no such body"),
            ),
        },
        Check::BodyInShip { body, inside } => {
            let ship = s
                .server_ships()
                .first()
                .and_then(|sh| s.server_pieces().get(&sh.id));
            match (piece(*body), ship) {
                (Some((_, p)), Some(sh)) => {
                    let now = in_hollow(sh, (p.pose.x, p.pose.y), width);
                    let (u, v) = sa_server::to_local(sh.pose, (p.pose.x, p.pose.y), width);
                    (
                        now == *inside,
                        format!(
                            "BodyInShip({body:?}, {inside}): its middle is at ({u:.1}, {v:.1}) from the ship's middle, in a hollow of it: {now}"
                        ),
                    )
                }
                _ => (
                    false,
                    format!("BodyInShip({body:?}): there's no such body or no ship"),
                ),
            }
        }
        _ => (false, format!("{c:?} isn't a ship-test check")),
    }
}

#[cfg(test)]
mod tests {
    use crate::{Runner, parse, start_session};
    use std::path::PathBuf;

    /// Play `steps` on `scenario` headless and return the runner (its log and failures).
    fn run(scenario: &str, steps: &str) -> Runner {
        let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let script = parse(&format!(r#"(scenario: "{scenario}", steps: [{steps}])"#)).unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        r
    }

    /// A ship thrown at 400 px/s reads about 400 px/s sideways at once, and nothing else moves, so every piece's
    /// momentum is the ship's: kept 100% one tick later (within a few %), and the ship holds all of it. A range that
    /// excludes the real number fails, so the checks aren't passing by accident.
    #[test]
    fn a_thrown_ship_holds_all_the_sideways_momentum() {
        let r = run(
            "ship-ram-debris",
            "Debug(Space(AirDrag(0.0))), Wait(10), Debug(Space(PlaceShip(66.0, 400.0, 0.0))), Wait(1), Mark(\"thrown\"),
             Check(BodySpeedX(body: Ship, min: 395, max: 405)),
             Wait(1),
             Check(MomentumKeptX(min_pct: 98, max_pct: 102)),
             Check(MomentumShareX(body: Ship, min_pct: 98, max_pct: 102)),
             Check(BodySpeedX(body: Ship, min: 0, max: 10))",
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.log);
        assert!(
            r.failures[0].starts_with("BodySpeedX(Ship) 0..10: "),
            "{:?}",
            r.failures
        );
    }

    /// With nothing moving at the mark, the momentum checks fail with a plain sentence instead of a huge percentage.
    #[test]
    fn momentum_checks_need_something_moving_at_the_mark() {
        let r = run(
            "ship-flood-fly",
            "Wait(10), Mark(\"still\"), Check(MomentumKeptX(min_pct: 0, max_pct: 1000000000))",
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.log);
        assert!(
            r.failures[0].contains("nothing was moving"),
            "{:?}",
            r.failures
        );
    }
}
