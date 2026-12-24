//! # The harness's plough checks: bodies meeting loose grains (I-0161 run 2, slice S1; plan G-0058)
//!
//! **What it's for.** Slice S1 lets a fast body dent and fling loose sand, gravel and crumbs, paying for every grain
//! with its own momentum (`sa_server` `crumble/plough.rs`, `physics/plough.rs`). These checks read what it did:
//! - `MomentumLedger(max_err)`: on EVERY tick since the last `Mark`, the momentum the met grains took from bodies
//!   equals what went to the flung grains plus the world, and last tick's debt was paid (or dropped for a body that
//!   had gone). The worst tick's error must be at most `max_err` kg·px/s.
//! - `PloughBlocks(max, per_tick_max)`: soft blocks switched off for physics (ploughed or pinned) since the mark, in
//!   all and in the worst single tick: a cost gate on counts, never on µs.
//! - `PloughGap(max, min_rows)` (fix run 22): the widest gap this window draws between the first ship, going sideways,
//!   and the grains its hull touches, on any tick since the mark (`GapWatch`).
//! - `ParticlesMade(kind: Plough, …)` lives in `particle_checks.rs` (the `kind` it gained in S1).
//!
//! ```text
//!   lib.rs Runner::tick ──► observe() here, every tick: the worst ledger error and the most blocks switched off
//!   lib.rs Runner::check ──(MomentumLedger / PloughBlocks)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with other tracks; this keeps its change to one block of variants, one match
//! arm, one `Mark` field, one observe line and one module line.

use crate::floating_checks::{FloatBody, body_id};
use crate::{Check, Mark};
use sa_client::session::{ClientPiece, Session};
use sa_net::PiecePose;
use std::collections::{BTreeMap, BTreeSet};

/// What a `Mark` remembers for these checks, updated every tick since.
#[derive(Clone, Debug, Default)]
pub(crate) struct PloughMark {
    /// The worst tick's ledger error since the mark.
    worst_err: f64,
    /// Ticks looked at since the mark.
    ticks: u64,
    /// The most blocks switched off in one tick since the mark.
    max_offs_tick: usize,
    /// Fix run 22: the gap ahead of the first ship, as this window draws it.
    gap: GapWatch,
}

/// The air drawn between a ploughing ship and the grains ahead of it, row by row (`PloughGap`).
#[derive(Clone, Debug, Default)]
struct GapWatch {
    /// The grains just ahead of the hull at the last tick (world px), in the rows where it touched one.
    grains: BTreeSet<(i64, i64)>,
    /// Rows measured, the widest gap as drawn, and what it would be without `look.sand_gap`'s grains (px).
    rows: u64,
    worst: i64,
    worst_bare: i64,
}

/// How near (px) a grain must be ahead of the hull to count as touching it: loose grains shuffle a pixel or two a tick.
const TOUCH_PX: i64 = 2;

/// How far ahead (px) grains are remembered for the next tick: more than a tick's travel at 1,400 px/s.
const AHEAD_PX: i64 = 24;

/// The hull's front pixel in every row it covers at `pose`, moving `way` (+1 right, −1 left).
fn fronts(p: &ClientPiece, pose: &PiecePose, way: i64, width: f64) -> BTreeMap<i64, i64> {
    let at = sa_server::PieceAt {
        x: pose.x,
        y: pose.y,
        angle: pose.angle,
    };
    let r = ((p.w as f64).hypot(p.h as f64) / 2.0).ceil() as i64 + 1;
    let (mx, my) = (pose.x as i64, pose.y as i64);
    let mut out = BTreeMap::new();
    for y in my - r..=my + r {
        let front = (-r..=r).map(|k| mx - way * k).find(|&x| {
            let (u, v) = sa_server::to_local(at, (x as f64 + 0.5, y as f64 + 0.5), width);
            let cx = (u + p.w as f64 / 2.0).floor() as i64;
            let cy = (v + p.h as f64 / 2.0).floor() as i64;
            (0..p.w).contains(&cx)
                && (0..p.h).contains(&cy)
                && p.cells[(cy * p.w + cx) as usize] != 0
        });
        out.extend(front.map(|x| (y, x)));
    }
    out
}

impl GapWatch {
    /// This tick's gap. WHY from the hull's place a tick AGO: the window draws bodies blended between their last two
    /// places, so that is where the hull stands in the frame just after the tick, the worst one. WHY only pixels that
    /// held a grain at the last tick: a heap has dents, and air that was there before is drawn rightly.
    fn observe(&mut self, s: &Session) {
        let ploughs = s.crumble_stats().plough.event.is_some();
        let ship = body_id(s, FloatBody::Ship).and_then(|id| s.pieces.get(&id));
        let Some(p) = ship.filter(|_| ploughs || !self.grains.is_empty()) else {
            return;
        };
        let width = s.world.size().width_px() as f64;
        let dx = sa_world::shortest_dx(p.prev.x, p.pose.x, width);
        if dx.abs() < 1.0 || dx.abs() < 2.0 * (p.pose.y - p.prev.y).abs() {
            self.grains.clear(); // only ships going sideways are measured
            return;
        }
        let way = dx.signum() as i64;
        let grain =
            |x: i64, y: i64| sa_server::is_loose_grain(&s.materials, s.world.get_cell(x, y));
        let drawn: BTreeSet<(i64, i64)> = s.swept_grains().into_iter().map(|(at, _)| at).collect();
        let (now, before) = (
            fronts(p, &p.pose, way, width),
            fronts(p, &p.prev, way, width),
        );
        let mut grains = BTreeSet::new();
        for (&y, &x) in &now {
            let Some(ahead) = (1..=TOUCH_PX).find(|k| grain(x + way * k, y)) else {
                continue;
            };
            let next = (1..=AHEAD_PX).map(|k| (x + way * k, y));
            grains.extend(next.filter(|&(x, y)| grain(x, y)));
            let Some(&was) = before.get(&y) else {
                continue;
            };
            let gone = (1..(x - was) * way + ahead)
                .map(|k| (was + way * k, y))
                .filter(|at| self.grains.contains(at) && !grain(at.0, at.1));
            let bare = gone.clone().count() as i64;
            let left = gone.filter(|at| !drawn.contains(at)).count() as i64;
            self.rows += (bare > 0) as u64;
            self.worst = self.worst.max(left);
            self.worst_bare = self.worst_bare.max(bare);
        }
        self.grains = grains;
    }
}

/// What a `Mark` remembers (nothing yet: everything is collected tick by tick).
pub(crate) fn mark() -> PloughMark {
    PloughMark::default()
}

/// Every tick (`Runner::tick`): note this tick's ledger error and blocks switched off.
pub(crate) fn observe(m: &mut PloughMark, s: &Session) {
    let k = s.crumble_stats();
    m.ticks += 1;
    m.worst_err = m.worst_err.max(k.plough.ledger.err);
    m.max_offs_tick = m.max_offs_tick.max(k.physics.plough.offs_tick);
    m.gap.observe(s);
}

/// Evaluate one plough check. `since` is the "since mark '…'" phrase; `origin` the start corner (`from: Start`).
pub(crate) fn check(
    c: &Check,
    s: &Session,
    mark: &Mark,
    since: &str,
    origin: (i64, i64),
) -> (bool, String) {
    let m = &mark.plough;
    let now = s.crumble_stats();
    let met = now.plough.met_px - mark.crumble.plough.met_px;
    let flung = now.plough.flung_px - mark.crumble.plough.flung_px;
    match c {
        Check::MomentumLedger { max_err } => {
            // WHY the fallback: a `Replay`/`ReplayInputs` step plays its ticks without `observe`, so the mark saw
            // none; the server's own worst tick since the start then stands in (never a check that saw nothing).
            let (worst, ticks, whence) = if m.ticks == 0 {
                (
                    now.plough.worst_err,
                    s.tick_count(),
                    "since the start (a replay)",
                )
            } else {
                (m.worst_err, m.ticks, since)
            };
            (
                worst <= *max_err,
                format!(
                    "MomentumLedger ≤ {max_err}: worst tick's error {worst:.3e} kg·px/s over {ticks} ticks {whence}; {met} grains met, {flung} flung"
                ),
            )
        }
        Check::PloughBlocks { max, per_tick_max } => {
            let offs = now.physics.plough.offs - mark.crumble.physics.plough.offs;
            (
                offs <= *max && m.max_offs_tick <= *per_tick_max,
                format!(
                    "PloughBlocks ≤ {max} (≤ {per_tick_max} a tick): {offs} soft blocks switched off {since}, at most {} in one tick",
                    m.max_offs_tick
                ),
            )
        }
        Check::PloughGap { max, min_rows } => {
            let g = &m.gap;
            (
                g.worst <= *max && g.rows >= *min_rows,
                format!(
                    "PloughGap ≤ {max} px: at most {} px of air drawn between the ship and the grains it touches {since}, in {} rows (at least {min_rows}); {} px without the grains drawn in",
                    g.worst, g.rows, g.worst_bare
                ),
            )
        }
        Check::GrainsMet { min, max } => (
            (*min..=*max).contains(&met),
            format!(
                "GrainsMet {min}..{max}: {met} loose grains met by fast bodies {since} ({flung} flung)"
            ),
        ),
        // I-0161 run 2 S2 (`physics/bounce.rs`).
        Check::FastMeetings { max } => {
            let n = now.physics.fast_pairs - mark.crumble.physics.fast_pairs;
            (
                n <= *max,
                format!(
                    "FastMeetings ≤ {max}: two bodies met fast enough to bounce {n} times {since}"
                ),
            )
        }
        // I-0161 run 2 S2 (`crumble/knock.rs`).
        Check::KnockedLoose { min, max } => {
            let (k, before) = (now.knock, mark.crumble.knock);
            let n = k.loosened - before.loosened;
            (
                (*min..=*max).contains(&n),
                format!(
                    "KnockedLoose {min}..{max}: {n} settled pieces ({} px) knocked loose {since}; {} remembered now, {} forgotten because they changed",
                    k.loosened_px - before.loosened_px,
                    k.remembered,
                    k.changed - before.changed
                ),
            )
        }
        Check::BodyBottomY { body, min, max } => {
            let p =
                crate::floating_checks::body_id(s, *body).and_then(|id| s.server_pieces().get(&id));
            match p {
                // `bounds` ends are excluded: the lowest pixel row is y1 - 1.
                Some(p) => {
                    let y = p.bounds().3 - 1 - origin.1;
                    (
                        (*min..=*max).contains(&y),
                        format!(
                            "BodyBottomY({body:?}) {min}..{max}: its lowest pixel row is {y} px below the start corner"
                        ),
                    )
                }
                None => (
                    false,
                    format!("BodyBottomY({body:?}): there's no such body"),
                ),
            }
        }
        _ => (false, format!("{c:?} isn't a plough check")),
    }
}
