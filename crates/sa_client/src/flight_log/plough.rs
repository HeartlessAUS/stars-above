//! # Flight log: bodies ploughing through loose grains (I-0161 run 2, slice S1; plan G-0058)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty, N-0036). When a ship rams a sand heap oddly (it
//! stops dead, or sails through as if the sand weren't there), a report should say what the plough rule did. This
//! file turns the server's plough counts (`sa_server::PloughCounts`, `crumble/plough.rs`) into:
//!
//! ```text
//!   a ploughing episode ends (some body met grains, then a tick with none)
//!       ──► event "body 3 ploughed 832 px of sand/crumbs (flung 832) at 400 px/s, lost 137 px/s"
//!   fast pieces took substeps of their own (`physics/apart.rs`), then none for a second
//!       ──► event "fast pieces stepped apart on 48 ticks: at most 5 pieces in 3 groups, 4 substeps"
//!   every frame, F3 and the F5 Particles tab ──► "plough: met N, flung F, ploughed blocks K, ledger error E"
//!   every tick, the facts detectors #21 and #22 read:
//!       each body faster than the plough speed: its speed and whether only loose grains lie ahead of it
//!       the ship you ride under thrust, its engine pushing it up: how many loose grains lie on its roof
//! ```

use super::FlightLog;
use crate::detectors::PloughBodyFact;
use crate::session::Session;
use sa_server::{CrumbleStats, is_loose_grain};
use sa_world::{Behaviour, MaterialTable};

/// One ploughing episode being added up (consecutive ticks in which some body met grains).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Episode {
    /// The body of the biggest tick so far, and the totals.
    body: u32,
    met: u64,
    flung: u64,
    /// The speed at the episode's first tick (px/s) and the speed lost to grains, added up (px/s).
    speed: f64,
    lost: f64,
    /// Ticks in the episode (0 = none open).
    ticks: u64,
}

/// How many ticks (1 s) without a fast piece end a [`StepApart`] spell, so a block bouncing down a slope is one event.
const APART_QUIET_TICKS: u32 = 60;

/// S1 finish: one spell of fast pieces taking physics substeps of their own (`sa_server` `physics/apart.rs`), being
/// added up for the flight log.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct StepApart {
    /// Ticks in which some piece stepped apart (0 = no spell open), and ticks since the last one.
    ticks: u32,
    quiet: u32,
    /// The most pieces, groups and substeps in one tick.
    pieces: usize,
    groups: usize,
    substeps: u32,
}

/// The F3 / F5 line: "plough: met N, flung F, ploughed blocks K, ledger error E" (since the start, but the blocks
/// switched off for physics right now and the worst tick's ledger error), then the pieces stepping apart now.
pub fn plough_line(k: &CrumbleStats) -> String {
    let p = &k.plough;
    format!(
        "plough: met {}, flung {}, ploughed blocks {}, ledger error {:.1e}; apart: {} fast pieces in {} groups",
        p.met_px,
        p.flung_px,
        k.physics.plough.ploughed,
        p.worst_err,
        k.physics.pieces_apart,
        k.physics.groups_apart
    )
}

impl FlightLog {
    /// S1 finish: note a spell of fast pieces stepping apart once it has been over for [`APART_QUIET_TICKS`].
    pub(super) fn apart_events(&mut self, k: &CrumbleStats, tick: u64) {
        let (p, a) = (&k.physics, &mut self.apart);
        if p.pieces_apart > 0 {
            a.ticks += 1;
            a.quiet = 0;
            a.pieces = a.pieces.max(p.pieces_apart);
            a.groups = a.groups.max(p.groups_apart);
            a.substeps = a.substeps.max(p.substeps);
        } else if a.ticks > 0 {
            a.quiet += 1;
            if a.quiet >= APART_QUIET_TICKS {
                let a = std::mem::take(a);
                let what = format!(
                    "fast pieces stepped apart on {} ticks: at most {} pieces in {} groups, {} substeps",
                    a.ticks, a.pieces, a.groups, a.substeps
                );
                self.note(tick, what);
            }
        }
    }

    /// I-0161 run 2 S1: note a ploughing episode once it ends (see the file header). `k`: the server's counts now.
    pub(super) fn plough_events(&mut self, k: &CrumbleStats, tick: u64) {
        match k.plough.event {
            Some(e) => {
                let ep = &mut self.plough;
                if ep.ticks == 0 {
                    (ep.body, ep.speed) = (e.body, e.speed);
                }
                ep.ticks += 1;
                ep.met += e.met as u64;
                ep.flung += e.flung as u64;
                ep.lost += e.lost;
            }
            None if self.plough.ticks > 0 => {
                let ep = std::mem::take(&mut self.plough);
                let what = format!(
                    "body {} ploughed {} px of sand/crumbs (flung {}) at {:.0} px/s, lost {:.0} px/s ({} ticks)",
                    ep.body, ep.met, ep.flung, ep.speed, ep.lost, ep.ticks
                );
                self.note(tick, what);
            }
            None => {}
        }
    }
}

/// Detector #21's facts: every server body near or above the plough speed now, with its speed and whether the strip
/// it reaches next tick (outside its own footprint) holds loose grains and nothing firm. Empty while the plough rule
/// is off.
pub fn plough_body_facts(s: &Session) -> Vec<PloughBodyFact> {
    let t = s.tuning();
    if !t.bodies.ploughs() {
        return Vec::new();
    }
    let speed = t.plough_speed_here();
    let mut out = Vec::new();
    for (&id, p) in s.server_pieces() {
        let (vx, vy, _) = p.velocity();
        let v = (vx, vy);
        let now = v.0.hypot(v.1);
        if now < speed * t.bodies.plough_keep_share {
            continue;
        }
        let (grains, firm) = ahead(s, &s.materials, p.bounds(), v);
        out.push(PloughBodyFact {
            id,
            speed: now,
            fast: now > speed,
            only_soft_ahead: grains > 0 && firm == 0,
        });
    }
    out
}

/// Loose grains and firm pixels (rock, packed dirt: anything solid that isn't a grain) in the strip a body's bounds
/// sweep through in the next tick at `v` (at least a pixel), outside the bounds themselves: what it is about to hit.
fn ahead(
    s: &Session,
    table: &MaterialTable,
    (x0, y0, x1, y1): (i64, i64, i64, i64),
    v: (f64, f64),
) -> (u32, u32) {
    let step = |d: f64| (d * sa_server::TICK_DT).abs().ceil().max(1.0) as i64 * d.signum() as i64;
    let (dx, dy) = (step(v.0), step(v.1));
    let (ax0, ax1) = (x0 + dx.min(0), x1 + dx.max(0));
    let (ay0, ay1) = (y0 + dy.min(0), y1 + dy.max(0));
    let (mut grains, mut firm) = (0u32, 0u32);
    for y in ay0..ay1 {
        for x in ax0..ax1 {
            if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                continue;
            }
            let c = s.world.get_cell(x, y);
            if c == 0 {
                continue;
            }
            if is_loose_grain(table, c) {
                grains += 1;
            } else if table.kind(c) != Behaviour::Liquid {
                firm += 1;
            }
        }
    }
    (grains, firm)
}

/// Does the engine of a ship turned by `angle` (radians) push it up, into grains lying on top of it: at least half its
/// thrust (within 60° of upright)? WHY (S1 finish, `upturned-ship-keel-replay`): the tiny ship lay exactly upside down
/// with its engine burning and 20 px of sand on its keel. The engine pushed it into the ground, so of course it didn't
/// move; detector #22 called that "pinned under grains", twice.
fn engine_lifts(angle: f64) -> bool {
    angle.cos() >= 0.5
}

/// Detector #22's facts: loose grains in the block row on top of the ship you ride (one block, `BLOCK_PX`: the same
/// band as the server's pin rule), while its engine burns (the thrust flame is on) and pushes it up
/// ([`engine_lifts`]); 0 otherwise.
pub fn pinned_grains_px(s: &Session) -> u32 {
    let me = s.me();
    let (Some(id), Some(_)) = (me.riding, me.flame) else {
        return 0;
    };
    let Some(p) = s.server_pieces().get(&id) else {
        return 0;
    };
    if !engine_lifts(p.pose.angle) {
        return 0;
    }
    let (x0, y0, x1, _) = p.bounds();
    let mut n = 0;
    for y in y0 - sa_world::BLOCK_PX..y0 {
        for x in x0..x1 {
            n += is_loose_grain(&s.materials, s.world.get_cell(x, y)) as u32;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Detector #22 is about a ship that pushes UP against the grains on it: upright, or leaning up to 60°. On its side or
    /// upside down (as in `upturned-ship-keel-replay`, angle -3.1415) its engine pushes it along or into the ground.
    #[test]
    fn only_an_engine_pushing_up_can_be_pinned() {
        for deg in [0.0, 30.0, -59.0f64] {
            assert!(engine_lifts(deg.to_radians()), "{deg}");
        }
        for angle in [
            90.0f64.to_radians(),
            70.0f64.to_radians(),
            -std::f64::consts::PI,
        ] {
            assert!(!engine_lifts(angle), "{angle}");
        }
    }
}
