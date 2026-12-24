//! # Grains a fast body has cleared but isn't drawn over yet (fix run 22)
//!
//! **What it's for.** A ship ploughing through sand at 400 px/s used to push a sheer wall of sand along about 7 px ahead
//! of its hull, as if something invisible did the pushing. The world was right and so was the hull; they were drawn at
//! different times. The window draws a body BETWEEN its last two places (so it moves smoothly), up to a whole tick
//! behind, but the ground as it is NOW, with every grain the hull has met already gone:
//!
//! ```text
//!   the world after tick N      ░░░░ = grains    hull now  ▐████▌░░░░
//!   what the window drew                  hull drawn  ▐████▌  gap ░░░░     gap = up to one tick's travel (6.7 px)
//!   with this file                        hull drawn  ▐████▌▒▒▒▒▒▒░░░░     ▒ = grains that went this tick, still drawn
//! ```
//!
//! **How.** Just before a chunk's news is applied, [`note`] keeps the loose grains that are about to vanish near a fast
//! body, with the colour each had. [`Session::swept_grains`] gives back the ones under a body's newest place that it
//! wasn't over a tick ago; the window paints them before the bodies, so the hull covers them as it gets there. It is
//! what `look/swim_gap.rs` does for the water round a swimmer.
//!
//! **Looks only, in this window only.** The server and the network know nothing of it, and nothing in the game reads it.
//! A child of `session.rs`.

use super::{ClientPiece, Session};
use crate::view;
use sa_net::{PiecePose, ServerMsg};
use sa_server::{PieceAt, is_loose_grain};
use sa_world::{CHUNK_PX, Material, shortest_dx};

/// A body that moved less than this in its last tick (px) leaves no gap worth painting (at 60 ticks a second: 90 px/s).
const MIN_TRAVEL_PX: f64 = 1.5;

/// The grains that vanished near fast bodies in the last ticks.
#[derive(Default)]
pub(super) struct Swept(Vec<Grain>);

/// One vanished grain: where it was, the colour it was drawn in, and the last `Players` tick before it went.
#[derive(Clone, Copy, Debug)]
struct Grain {
    at: (i64, i64),
    colour: [u8; 3],
    tick: u64,
}

impl Swept {
    /// A new tick (`Players`): forget what went before the tick before it. WHY one tick more than is drawn: chunks may
    /// come before or after `Players` in a tick's messages; what is drawn is decided by the bodies' places.
    pub(super) fn on_tick(&mut self, tick: u64) {
        self.0.retain(|g| g.tick + 1 >= tick && g.tick <= tick);
    }
}

/// The chunk whose pixels `m` changes, if it is that kind of news.
pub(super) fn chunk_of(m: &ServerMsg) -> Option<(i64, i64)> {
    match m {
        ServerMsg::Chunk { cx, cy, .. }
        | ServerMsg::ChunkRle { cx, cy, .. }
        | ServerMsg::ChunkDelta { cx, cy, .. } => Some((*cx, *cy)),
        _ => None,
    }
}

/// How far `p` moved in its last tick (px, x the short way round).
fn travel(p: &ClientPiece, width: f64) -> f64 {
    shortest_dx(p.prev.x, p.pose.x, width).hypot(p.pose.y - p.prev.y)
}

/// Do `p`'s own pixels cover the middle of world pixel (x, y) at `pose`? (The server's footprint rule.)
fn covers(p: &ClientPiece, pose: &PiecePose, (x, y): (i64, i64), width: f64) -> bool {
    let at = PieceAt {
        x: pose.x,
        y: pose.y,
        angle: pose.angle,
    };
    let (u, v) = sa_server::to_local(at, (x as f64 + 0.5, y as f64 + 0.5), width);
    let (cx, cy) = (
        (u + p.w as f64 / 2.0).floor() as i64,
        (v + p.h as f64 / 2.0).floor() as i64,
    );
    (0..p.w).contains(&cx) && (0..p.h).contains(&cy) && p.cells[(cy * p.w + cx) as usize] != 0
}

impl Session {
    /// Chunk (cx, cy) is about to change: its cells as they are, if a fast body is near enough to have cleared some.
    /// WHY a copy: which grains went is only known once the news is applied. 4 KB, and only beside a fast body.
    pub(super) fn before_chunk(&self, (cx, cy): (i64, i64)) -> Option<Vec<u8>> {
        let width = self.world.size().width_px() as f64;
        let half = CHUNK_PX as f64 / 2.0;
        let middle = ((cx * CHUNK_PX) as f64 + half, (cy * CHUNK_PX) as f64 + half);
        let near = self.pieces.values().any(|p| {
            let far = travel(p, width);
            // Its longest reach, and two ticks' travel: its newest place may not have come yet.
            let reach = (p.w as f64).hypot(p.h as f64) / 2.0 + 2.0 * far + half;
            far >= MIN_TRAVEL_PX
                && shortest_dx(p.pose.x, middle.0, width).abs() <= reach
                && (p.pose.y - middle.1).abs() <= reach
        });
        near.then(|| self.world.chunk_cells(cx, cy).to_vec())
    }

    /// Chunk (cx, cy) has changed from `old`: note its loose grains that went, in the colours they had.
    pub(super) fn after_chunk(&mut self, (cx, cy): (i64, i64), old: &[u8]) {
        let new = self.world.chunk_cells(cx, cy);
        if new.len() != old.len() {
            return;
        }
        for (i, (&was, &now)) in old.iter().zip(new).enumerate() {
            if now != 0 || !is_loose_grain(&self.materials, was) {
                continue;
            }
            // Its light top edge, where nothing solid lay on it (a chunk's top row counts as covered: a tiny shade).
            let open_above = (i.checked_sub(CHUNK_PX as usize))
                .is_some_and(|above| !Material::from_u8(old[above]).is_solid());
            let i = i as i64;
            let at = (cx * CHUNK_PX + i % CHUNK_PX, cy * CHUNK_PX + i / CHUNK_PX);
            let colour = view::grain_colour(&self.materials, was, at, open_above);
            self.swept.0.push(Grain {
                at,
                colour,
                tick: self.last_tick,
            });
        }
    }

    /// The grains to go on drawing until the bodies that cleared them are drawn over them: world pixel and colour. Under
    /// a body's newest place, not under the one before, and empty now.
    pub fn swept_grains(&self) -> Vec<((i64, i64), [u8; 3])> {
        let width = self.world.size().width_px() as f64;
        let fast: Vec<&ClientPiece> = (self.pieces.values())
            .filter(|p| !self.swept.0.is_empty() && travel(p, width) >= MIN_TRAVEL_PX)
            .collect();
        (self.swept.0.iter())
            .filter(|g| {
                self.world.get_cell(g.at.0, g.at.1) == 0
                    && (fast.iter()).any(|p| {
                        covers(p, &p.pose, g.at, width) && !covers(p, &p.prev, g.at, width)
                    })
            })
            .map(|g| (g.at, g.colour))
            .collect()
    }
}
