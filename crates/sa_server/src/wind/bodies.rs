//! # The wind pushes loose bodies, ships and boats (Spike 1 M4, slice 2)
//!
//! **What it's for.** Once a tick, before the physics step, every body the wind can reach gets one push, worked out from
//! how much of it faces the wind. It is the same air that slows a falling ship (`space/air.rs`), only moving:
//!
//! ```text
//!   does any wind blow? ── no ──► nothing at all (calm is exactly the game without wind)
//!        │ yes: for each body
//!        ├─ frozen, indoors (in a ship's room), all under water, in space ──► none
//!        ├─ asleep, and even the strongest gust couldn't wake it ──► none, and no look at the wind either
//!        ▼
//!   ONE look at the wind, at the middle of its outline (`WindField::at`: height, gust, shelter, local winds)
//!        ├─ asleep and the push is too weak to wake it ──► none
//!        ▼
//!   push = k × air × width facing the wind × (1 − share under water) × wind × (wind − its speed along the wind)
//!        ──► a push at one spot in its `FloatPlan.extra`, beside buoyancy and cargo; the force pass adds it, and the
//!            landing check is told to expect it, so a gust never reads as a hit
//! ```
//!
//! **Why that formula.** At rest it is the air's plain push (wind²); it shrinks to nothing as the body reaches the wind's
//! own speed, so nothing is ever blown faster than the wind; and it fades in smoothly from calm. Loose bodies feel no
//! drag in still air (`space.drag_on`: ships only), so \"the difference between moving and still air\" can't be used for
//! them: it would push a block for ever faster.
//!
//! **Bodies that do feel drag in still air** (ships, or everything with `space.drag_on`: every piece) get exactly that
//! difference, so together the two are the drag of the air as it moves past them. `wind.body_push` then counts as a
//! stronger or weaker wind. A ship and the crates in its hold speed up as one, as they are slowed as one
//! (`physics/ring.rs` `DragGroups`): the push is shared out by mass. And as still air never turns a ship, nor does the
//! wind: the push goes in at the centre of mass.
//!
//! **Waking.** Rapier ignores forces on a sleeping body. One on the ground wakes when the push is `wind.wake_accel`
//! (× gravity, as the friction that holds it is); one afloat, which no friction holds, when the wind would make it drift
//! `wind.wake_afloat`. One that was woken and went nowhere (a boat against its quay) is left longer each time, unless it
//! blows harder than when it last failed: otherwise it would cost a tick's work for ever and move nothing.
//!
//! ⚠ **A full ship is blown like an empty one**: room water and cargo are weight, not mass, for now.

use super::laws::WIND_WAKE;
use super::tuning::WindPushes;
use crate::floating::FloatInfo;
use crate::physics::{FloatPlan, PX_PER_M, PointForce};
use crate::{BodyKind, Piece, Server, TICK_DT};
use std::collections::{BTreeMap, BTreeSet};

/// A body moving along the wind this much (px/s) faster than it, and still pushed on, is a fault (detector #36).
const PAST_PX_S: f64 = 20.0;

/// A body that went less far than this (px) since the wind last woke it went nowhere.
const WENT_PX: f64 = 4.0;
/// How long (ticks) it is then left asleep: this × the times in a row, at most [`REST_MOST`].
const REST_TICKS: u64 = 120;
const REST_MOST: u64 = 1_800;

/// A body the wind pushed on though it already outran it (detector #36).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlownPast {
    pub body: u32,
    /// Its speed along the wind, and the wind's (px/s).
    pub speed: f64,
    pub wind: f64,
}

/// When and where the wind last woke a body (see the file header).
#[derive(Clone, Copy, Debug)]
pub(super) struct Woken {
    at: (f64, f64),
    tick: u64,
    /// The hardest push that has woken it here, and how many times in a row it went nowhere.
    push: f64,
    idle: u64,
}

/// One body in the wind, all it takes to work out its push (px, px/s, y down).
pub(super) struct InWind<'a> {
    /// The wind there and the body's own speed.
    pub wind: (f64, f64),
    pub v: (f64, f64),
    /// The air's drag constant × how thick the air is × the share out of the water ÷ the mass it moves.
    pub k: f64,
    /// How wide the body is across a direction (px).
    pub across: &'a dyn Fn((f64, f64)) -> f64,
    /// It is slowed by still air already.
    pub feels_drag: bool,
    /// `wind.body_push`.
    pub strength: f64,
}

/// The air's drag for air moving past at `u` (px/s²): along `u`, never more than stops the difference in one tick.
fn drag(k: f64, u: (f64, f64), across: &dyn Fn((f64, f64)) -> f64) -> (f64, f64) {
    let speed = u.0.hypot(u.1);
    if speed <= 0.0 {
        return (0.0, 0.0);
    }
    let a = (k * across(u) * speed).min(1.0 / TICK_DT);
    (a * u.0, a * u.1)
}

impl InWind<'_> {
    /// What the wind adds to the body's speed (px/s²; see the file header).
    pub(super) fn push(&self) -> (f64, f64) {
        let (wx, wy) = self.wind;
        let speed = wx.hypot(wy);
        if speed <= 0.0 || self.strength <= 0.0 {
            return (0.0, 0.0);
        }
        if self.feels_drag {
            let s = self.strength.sqrt(); // the push goes with wind²
            let moving = drag(self.k, (wx * s - self.v.0, wy * s - self.v.1), self.across);
            let still = drag(self.k, self.v, self.across); // what it feels anyway, the other way round
            return (moving.0 + still.0, moving.1 + still.1);
        }
        let (dx, dy) = (wx / speed, wy / speed);
        let behind = speed - (self.v.0 * dx + self.v.1 * dy);
        let rate = (self.k * self.strength * (self.across)((wx, wy)) * speed).min(1.0 / TICK_DT);
        (rate * behind * dx, rate * behind * dy)
    }

    /// The fault detector #36 looks for, asked of the finished push: does it still drive the body along the wind though
    /// the body is already faster than the wind? (With the drag of still air counted, where it feels that.)
    pub(super) fn past(&self, push: (f64, f64)) -> Option<(f64, f64)> {
        let (wx, wy) = self.wind;
        let speed = wx.hypot(wy);
        if speed <= 0.0 {
            return None;
        }
        let along = |a: (f64, f64)| (a.0 * wx + a.1 * wy) / speed;
        let (mut a, mut wind) = (along(push), speed);
        if self.feels_drag {
            a -= along(drag(self.k, self.v, self.across));
            wind *= self.strength.sqrt().max(1.0);
        }
        let v = along(self.v);
        (v > wind + PAST_PX_S && a > 0.0).then_some((v, wind))
    }
}

/// How wide (px) a body's picture is across direction `u`, turned as it lies now.
fn across_picture(p: &Piece, u: (f64, f64)) -> f64 {
    let speed = u.0.hypot(u.1);
    if speed <= 0.0 {
        return 0.0;
    }
    let (s, c) = p.pose.angle.sin_cos();
    // The direction along the picture's own axes.
    let (a, b) = ((u.0 * c + u.1 * s) / speed, (u.1 * c - u.0 * s) / speed);
    p.bitmap.w as f64 * b.abs() + p.bitmap.h as f64 * a.abs()
}

impl Server {
    /// Before physics, after every other load (`floating/buoyancy.rs`): the wind's push on each body, added to its plan.
    /// `infos`: how much of each body is under water this tick.
    pub(crate) fn wind_loads(
        &mut self,
        plans: &mut BTreeMap<u32, FloatPlan>,
        infos: &BTreeMap<u32, FloatInfo>,
    ) {
        let t = &self.tuning;
        let field = self.wind.field(t, &self.world, self.world_time());
        let (pushes, strength) = (t.wind.pushes, t.wind.body_push);
        let (Some(air), Some(physics)) = (t.air(), self.crumble.physics()) else {
            return;
        };
        if pushes == WindPushes::Nothing || strength <= 0.0 || !field.blows() {
            self.wind.woken.clear();
            return;
        }
        // Bodies lying in a ship's room are out of the wind; crates in a hold go with their ship.
        let holds = self.crumble.drag_groups();
        let mut indoors: BTreeSet<u32> = holds.values().flatten().copied().collect();
        indoors.extend(self.floating.bodies_in_rooms());
        let strongest = field.strongest();
        let any_way = !field.sources.is_empty();
        let every_piece = t.space.drag_on == sa_net::DragOn::EveryPiece;
        let (mut looks, mut pushed, mut woken, mut hardest) = (0u32, 0u32, 0u64, 0.0f64);
        let mut past = None;
        let mut wakes = Vec::new();
        for (&id, p) in self.crumble.pieces() {
            let kind = p.kind();
            if p.is_frozen() || !kind.floats() || indoors.contains(&id) {
                continue;
            }
            if pushes == WindPushes::ShipsAndCrates && kind == BodyKind::Debris {
                continue;
            }
            // Where it is and how fast, asked of the physics: on the tick after a jump (put into orbit, placed by a
            // command) the piece itself still says the old place, and a push there, far from the body, would spin it.
            let (Some((pose, _)), Some(m)) = (physics.piece_pose(id), physics.piece_motion(id))
            else {
                continue;
            };
            let dry = 1.0 - infos.get(&id).map_or(0.0, |i| i.submerged_pct() / 100.0);
            let thick = air.density_at_y(pose.y);
            if dry <= 0.0 || thick <= 0.0 {
                continue;
            }
            let mass_of = |id: u32| physics.piece_motion(id).map_or(0.0, |m| m.mass);
            let crates = holds.get(&id).map_or(&[][..], |c| c.as_slice());
            let own = m.mass;
            let mass = own + crates.iter().map(|&c| mass_of(c)).sum::<f64>();
            if own <= 0.0 {
                continue;
            }
            let v = (m.vx, m.vy);
            let across = |u: (f64, f64)| across_picture(p, u);
            // The weather blows sideways; a local wind may blow any way, so then a body counts as wide as it can be.
            let widest = (p.bitmap.w as f64).hypot(p.bitmap.h as f64);
            let at_most = |u: (f64, f64)| if any_way { widest } else { across(u) };
            let mut b = InWind {
                wind: (strongest, 0.0),
                v: (0.0, 0.0),
                k: air.k * thick * dry / mass,
                across: &at_most,
                feels_drag: every_piece || kind == BodyKind::Ship,
                strength,
            };
            // How hard a push wakes it, if it is asleep and nothing else is waking it this tick.
            let asleep = p.asleep && !plans.get(&id).is_some_and(|p| p.wake);
            let wake_at = asleep.then(|| {
                let afloat = (infos.get(&id).filter(|i| i.afloat)).and_then(|_| plans.get(&id));
                match afloat {
                    // Afloat it drifts at push ÷ (water drag × share under).
                    Some(plan) => t.wind.wake_afloat * plan.drag_per_s * plan.share,
                    None => {
                        let here = t.gravity_here(pose.x, pose.y);
                        t.wind.wake_accel * here.scale(&WIND_WAKE)
                    }
                }
            });
            let size = |a: (f64, f64)| a.0.hypot(a.1);
            if let Some(least) = wake_at
                && size(b.push()) < least
            {
                continue; // not even the strongest gust would wake it
            }
            looks += 1;
            let s = field.at(pose.x, pose.y);
            b.wind = (s.vx, s.vy);
            b.v = (v.0, v.1);
            b.across = &across;
            let a = b.push();
            let hard = size(a);
            if hard <= 0.0 {
                continue;
            }
            if let Some(least) = wake_at {
                let (was, at) = (self.wind.woken.get(&id), (pose.x, pose.y));
                let Some(now) = wake(was, at, self.tick, hard, least) else {
                    continue;
                };
                wakes.push((id, now));
                woken += 1;
            }
            past = past.or(b.past(a).map(|(speed, wind)| BlownPast {
                body: id,
                speed,
                wind,
            }));
            pushed += 1;
            hardest = hardest.max(hard);
            for (body, kg) in
                std::iter::once((id, own)).chain(crates.iter().map(|&c| (c, mass_of(c))))
            {
                let Some((q, _)) = physics.piece_pose(body) else {
                    continue;
                };
                // Where still air's drag is felt evenly it never turns a body, and nor may moving air: at its centre of
                // mass. A loose body is pushed at its picture's middle, so one with a heavy keel leans over.
                let off = match b.feels_drag {
                    true => physics.balance_offset(body).unwrap_or_default(),
                    false => (0.0, 0.0),
                };
                let at = (q.x + off.0, q.y + off.1);
                let plan = plans.entry(body).or_insert(FloatPlan {
                    centre: (q.x, q.y),
                    ..FloatPlan::default()
                });
                plan.extra.push(PointForce {
                    at,
                    force_n: (a.0 * kg / PX_PER_M, a.1 * kg / PX_PER_M),
                });
                plan.wake |= wake_at.is_some();
            }
        }
        let pieces = self.crumble.pieces();
        self.wind.woken.retain(|id, _| pieces.contains_key(id));
        self.wind.woken.extend(wakes);
        let st = &mut self.wind.stats;
        st.looked(looks);
        st.bodies = pushed;
        st.hardest = hardest;
        st.woken += woken;
        st.past = st.past.or(past);
    }
}

/// Does a push of `hard` px/s² wake a sleeping body at `at`? It must be at least `least`, and see the file header for one
/// that was woken before. Returns what to remember.
fn wake(was: Option<&Woken>, at: (f64, f64), tick: u64, hard: f64, least: f64) -> Option<Woken> {
    if hard < least {
        return None;
    }
    let fresh = Woken {
        at,
        tick,
        push: hard,
        idle: 0,
    };
    let Some(w) = was.filter(|w| (at.0 - w.at.0).hypot(at.1 - w.at.1) < WENT_PX) else {
        return Some(fresh);
    };
    let idle = w.idle + 1;
    let rested = tick >= w.tick + (REST_TICKS * idle).min(REST_MOST);
    (rested || hard > w.push * 1.1).then_some(Woken {
        at: w.at,
        push: w.push.max(hard),
        idle,
        ..fresh
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1-block planks piece's numbers at the ground (0.7 kg, 8 px either way).
    fn planks(wind: (f64, f64), v: (f64, f64), feels_drag: bool) -> InWind<'static> {
        InWind {
            wind,
            v,
            k: crate::space::air::DRAG_K / 0.7,
            across: &|_| 8.0,
            feels_drag,
            strength: 1.0,
        }
    }

    /// The plan's own number: 120 px/s of wind pushes a resting planks block at 330 px/s², under the 630 friction holds.
    /// Nothing in calm; and the push is the air's whether or not the body feels drag.
    #[test]
    fn a_resting_block_feels_the_wind_squared() {
        for feels_drag in [false, true] {
            let (x, y) = planks((-120.0, 0.0), (0.0, 0.0), feels_drag).push();
            assert!((x + 330.0).abs() < 2.0 && y == 0.0, "{x}, {y}");
            assert_eq!(
                planks((0.0, 0.0), (300.0, 90.0), feels_drag).push(),
                (0.0, 0.0)
            );
        }
    }

    /// Blown for a minute at any strength, a body comes up to the wind's speed and never past it (a ship: past a wind as
    /// much stronger as the setting makes it), whatever speed it began with; and detector #36's fault never shows.
    #[test]
    fn nothing_is_blown_faster_than_the_wind() {
        for feels_drag in [false, true] {
            for strength in [0.5f64, 1.0, 3.0] {
                for start in [-300.0, 0.0, 119.0, 500.0] {
                    let most = if feels_drag {
                        120.0 * strength.sqrt()
                    } else {
                        120.0
                    };
                    let mut v = start;
                    for _ in 0..3_600 {
                        let mut b = planks((120.0, 0.0), (v, 0.0), feels_drag);
                        b.strength = strength;
                        let a = b.push();
                        assert_eq!(b.past(a), None, "at {v}");
                        let still = if feels_drag {
                            drag(b.k, b.v, b.across).0
                        } else {
                            0.0
                        };
                        v += (a.0 - still) * TICK_DT;
                        assert!(v <= most.max(start) + 1e-6, "{v}");
                    }
                    assert!((v - most).abs() < 3.0, "from {start}, x{strength}: {v}");
                }
            }
        }
    }

    /// The formula the plan had for every body: with no drag in still air it drives a block past the wind. The detector's
    /// question says so.
    #[test]
    fn the_detector_sees_a_push_past_the_wind() {
        let moving = planks((120.0, 0.0), (150.0, 0.0), true);
        let a = moving.push();
        let loose = planks((120.0, 0.0), (150.0, 0.0), false);
        assert!(a.0 > 0.0);
        assert_eq!(loose.past(a), Some((150.0, 120.0)));
        assert_eq!(loose.past(loose.push()), None);
    }

    /// Falling straight down through a side wind, a loose block is pushed sideways only: the wind neither holds it up nor
    /// presses it down.
    #[test]
    fn a_side_wind_does_not_change_a_fall() {
        let (x, y) = planks((120.0, 0.0), (0.0, 500.0), false).push();
        assert!(x > 300.0);
        assert_eq!(y, 0.0);
    }

    /// A body the wind woke for nothing is left longer each time; a harder push, or having gone somewhere, wakes it at
    /// once.
    #[test]
    fn a_body_that_goes_nowhere_is_left_asleep_longer() {
        let at = (50.0, 60.0);
        let mut last = wake(None, at, 1_000, 200.0, 135.0).unwrap();
        assert!(wake(None, at, 1_000, 100.0, 135.0).is_none());
        let mut waits = Vec::new();
        for _ in 0..20 {
            let from = last.tick;
            last = (from..)
                .find_map(|t| wake(Some(&last), at, t, 200.0, 135.0))
                .unwrap();
            waits.push(last.tick - from);
        }
        assert_eq!(waits[..3], [120, 240, 360]);
        assert_eq!(waits[19], REST_MOST);
        let next = last.tick + 1;
        assert!(
            wake(Some(&last), at, next, 230.0, 135.0).is_some(),
            "harder"
        );
        let moved = wake(Some(&last), (56.0, 60.0), next, 200.0, 135.0).unwrap();
        assert_eq!(moved.idle, 0);
    }
}
