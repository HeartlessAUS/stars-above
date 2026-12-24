//! # Flight log: fast bodies hitting water (I-0161 run 2, slice S3; plan G-0058)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty, N-0036). When a ship dives into the sea oddly (it
//! stops as if the water were rock, bounces off it, or isn't slowed at all), a report should say what the water rule did
//! (`sa_server` `meet.rs`, `sa_server::PloughCounts`):
//!
//! ```text
//!   a body faster than the meet speed met water, then none for WATER_QUIET_TICKS
//!       ──► event "body 1 hit water at 551 px/s: 4210 px met, 1130 thrown, lost 320 px/s to it (18 ticks)"
//!   every frame, F3 and the F5 Particles tab ──► "water met: 4210 px (1130 thrown), last tick 212"
//!   every tick, the facts detectors #30 and #31 read:
//!       each body faster than the meet speed: its velocity and whether only water lies ahead of it
//!       the momentum ledger's error this tick (what bodies paid against what the grains and the water got)
//! ```
//!
//! A line of the log is one dive, not one tick: a boat slapping down on a choppy sea several times within
//! [`WATER_QUIET_TICKS`] is one event.

use super::FlightLog;
use crate::detectors::WaterBodyFact;
use crate::session::Session;
use sa_server::CrumbleStats;
use sa_world::Behaviour;

/// How many ticks (half a second) without any body meeting water end a [`Dive`].
const WATER_QUIET_TICKS: u32 = 30;

/// One dive being added up.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Dive {
    /// The body of the first tick, its speed then (px/s), and the totals: pixels met, thrown, speed lost to them.
    body: u32,
    speed: f64,
    met: u64,
    thrown: u64,
    lost: f64,
    /// Ticks in which water was met (0 = no dive open), and ticks since the last one.
    ticks: u64,
    quiet: u32,
}

/// The F3 / F5 line: water met and thrown by fast bodies since the start, and met by the biggest body last tick.
pub fn water_line(k: &CrumbleStats) -> String {
    let p = &k.plough;
    format!(
        "water met: {} px ({} thrown), last tick {}",
        p.water_px,
        p.water_thrown_px,
        p.water_event.map_or(0, |e| e.met)
    )
}

impl FlightLog {
    /// Note a dive once no body has met water for [`WATER_QUIET_TICKS`] (see the file header).
    pub(super) fn water_events(&mut self, k: &CrumbleStats, tick: u64) {
        let d = &mut self.dive;
        if let Some(e) = k.plough.water_event {
            if d.ticks == 0 {
                (d.body, d.speed) = (e.body, e.speed);
            }
            d.ticks += 1;
            d.quiet = 0;
            d.met += e.met as u64;
            d.thrown += e.flung as u64;
            if e.body == d.body {
                d.lost += e.lost;
            }
        } else if d.ticks > 0 {
            d.quiet += 1;
            if d.quiet >= WATER_QUIET_TICKS {
                let d = std::mem::take(d);
                let what = format!(
                    "body {} hit water at {:.0} px/s: {} px met, {} thrown, lost {:.0} px/s to it ({} ticks)",
                    d.body, d.speed, d.met, d.thrown, d.lost, d.ticks
                );
                self.note(tick, what);
            }
        }
    }
}

/// Detector #30's facts: every server body's velocity, whether it is faster than the meet speed, and (looked at for
/// the fast ones only) whether water and nothing else it could hit (no solid pixel, no other body) lies round it and in
/// the strip it reaches next tick. Empty while the water rule is off.
pub fn water_body_facts(s: &Session) -> Vec<WaterBodyFact> {
    let t = s.tuning();
    if !t.floating.meets_water() {
        return Vec::new();
    }
    let pieces = s.server_pieces();
    let mut out = Vec::new();
    for (&id, p) in pieces {
        let (vx, vy, _) = p.velocity();
        let v = (vx, vy);
        let fast = vx.hypot(vy) > t.water_meet_speed_at(p.pose.x, p.pose.y);
        // WHY a slow body isn't looked round: #30 asks where a FAST one ended up, and what a fast one was about to hit
        // is seen on its last fast tick (the look goes a tick's travel ahead). A harbour full of slow ones costs nothing.
        if !fast {
            let only_water_ahead = true;
            out.push(WaterBodyFact {
                id,
                v,
                fast,
                only_water_ahead,
            });
            continue;
        }
        let (water, other) = ahead(s, p.bounds(), v);
        // Another body within a block of this one: whatever its speed does next may be a knock, not the water.
        let (x0, y0, x1, y1) = p.bounds();
        let near = sa_world::BLOCK_PX;
        let touches = pieces.iter().any(|(&other, q)| {
            let (a0, b0, a1, b1) = q.bounds();
            other != id && a0 < x1 + near && a1 > x0 - near && b0 < y1 + near && b1 > y0 - near
        });
        out.push(WaterBodyFact {
            id,
            v,
            fast,
            only_water_ahead: water > 0 && other == 0 && !touches,
        });
    }
    out
}

/// Water pixels and other pixels (anything solid, grains included) in the strip round a body's bounds that it could
/// reach in the next tick at `v`, at least a block each way: what it is in and about to hit. Outside the bounds only,
/// so a big hull costs its edge, not its area.
fn ahead(s: &Session, (x0, y0, x1, y1): (i64, i64, i64, i64), v: (f64, f64)) -> (u32, u32) {
    let reach = |d: f64| ((d * sa_server::TICK_DT).abs().ceil() as i64).max(sa_world::BLOCK_PX);
    let (rx, ry) = (reach(v.0), reach(v.1));
    let (mut water, mut other) = (0u32, 0u32);
    let mut look = |x: i64, y: i64| {
        let c = s.world.get_cell(x, y);
        if c == 0 {
            return;
        }
        if s.materials.kind(c) == Behaviour::Liquid {
            water += 1;
        } else {
            other += 1;
        }
    };
    for y in (y0 - ry)..(y1 + ry) {
        // Every second row and column: a wall or a floor is a block thick, so it can't be missed.
        if (y - y0) % 2 != 0 {
            continue;
        }
        if (y0..y1).contains(&y) {
            for d in (1..=rx).step_by(2) {
                look(x0 - d, y);
                look(x1 - 1 + d, y);
            }
        } else {
            for x in ((x0 - rx)..(x1 + rx)).step_by(2) {
                look(x, y);
            }
        }
    }
    (water, other)
}
