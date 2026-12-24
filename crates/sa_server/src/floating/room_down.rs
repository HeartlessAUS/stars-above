//! # Which way is down inside a moving ship: room water and room cargo feel the thrust (Spike 1 M3, ship tests S4)
//!
//! **What it's for.** Water in a hold and sand on a cabin floor used to lie along the planet's pull, turned by the
//! hull's roll. So a ship flying upside down under thrust poured its water out of an open top, though a real pilot
//! would feel pressed to the floor, and a ship braking hard kept its water perfectly level. Here "down" becomes the
//! pull things inside the ship really feel:
//!
//! ```text
//!   after physics, each body whose rooms hold water or cargo (room_pulls_after_physics):
//!     a      = what pushed the body this tick (`place.rs` Frame::felt_push: its change of speed, less the bend of its
//!              path round the planet) × its own mass ÷ (its mass + what it carries)   WHY the masses: see `own_share`
//!     pull   = gravity − a, turned into the body's own picture and smoothed there (feel_smoothing_s, 0.25 s)
//!   before physics, first of all (room_water_lag):
//!     counts = floating.room_water_feels_thrust (1; 0 = the planet's pull and the roll only)
//!              × 0 while a is under floating.room_water_feel_min_g (0.2 g, × gravity here), fading in up to twice that
//!     target = the direction of  gravity × (1 − counts) + pull × counts  in the body's picture
//!     roll   = moves toward the target, floating.slosh_lag_s behind it (water takes a moment to run across a hold)
//!              ... unless almost nothing pulls (under floating.room_water_min_g): then it keeps the roll it had
//!   ONE roll per body, read by everything that asks where its WATER lies:
//!     room water's layout, weight and swimming · flooding's and pouring's levels · a crate floating in the hold ·
//!     the guests' news
//!   sand and crumbs read the target itself, with no lag (cargo's snapped down, cargo.tip_deg): dry grains don't slosh
//! ```
//!
//! **A thruster alone never tips the water.** It pushes along the ship's own "up", so whatever way the ship points, the
//! pull inside points at its floor. What makes water run forward is anything else that changes the ship's speed: the
//! sea, the ground, a wall, the air.
//!
//! WHY the pull is smoothed in the ship's picture, not in the world: a ship turning over under thrust presses its water
//! to the floor all the way round. Smoothed in the world, the push trails the turning hull by a quarter of a second,
//! and the water ran up the wall and out of the hatch (212 of 300 px in `flooded-ship-open-top-flies`). It also makes
//! letting go of the thrust right: the pull dies away toward the same floor however the ship tumbles.
//!
//! WHY the pull is kept here and not in the room water's record: a ship may hold only sand. WHY the fade above
//! the limit: a hard switch would make the water jump by up to 11° each time a bobbing boat's push crossed the line.
//!
//! **The share at 0 is the game before this**, to the last digit. Every script's fingerprint proves it.
//!
//! Saved with the world, so a save made in the middle of braking carries on exactly: the roll in `!floating`
//! (`snapshot.rs`), the pull in the optional `room_pull` section ([`Server::room_pull_to_save`]).

use super::FloatingState;
use super::aboard_tick::aboard_weight_kg;
use super::flooding::ONE_G_PX;
use crate::Server;
use crate::physics::{FloatPlan, PX_PER_M, PointForce};
use crate::piece::Pose;
use crate::place::Place;
use crate::ship::to_world;
use sa_save::{RoomPullSave, RoomPullSection};
use std::collections::{BTreeMap, VecDeque};

/// A swing of the pull inside a body counts once it has turned this far back (degrees; [`SwingWatch`]).
const SWING_DEG: f64 = 30.0;

/// How long a swing is remembered (ticks, 5 s).
const SWING_TICKS: u64 = 300;

/// Accelerations smaller than this (px/s²) never count, whatever the setting: rounding in the physics makes that much.
const NOISE_PX_S2: f64 = 1.0;

/// Which way one body's room water and cargo lie.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RoomDown {
    /// The roll they lie under (radians, clockwise +): 0 = on the body's own floor's side of its picture.
    pub(crate) roll: f64,
    /// How the body moves, as they feel it (None before its first physics step, and with the share at 0).
    motion: Option<RoomMotion>,
    /// Watching only: how often the push has swung the pull to and fro lately.
    swings: SwingWatch,
}

/// A body's motion as its contents feel it, smoothed (px/s²).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RoomMotion {
    /// The change of its speed, in the world (y down): only its size is used, to tell a bob from a push.
    accel: (f64, f64),
    /// The pull inside it, along its picture's own axes (y down).
    pull: (f64, f64),
}

/// Room contents' "down" for the flight log, the detectors and the harness (this tick).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoomDownStats {
    /// Bodies whose water or cargo is pushed by the body's own acceleration now, and the strongest of them: its id, the
    /// pull its contents feel (g) and how far that leans from the planet's down (degrees, right +).
    pub pushed: u32,
    pub body: u32,
    pub pull_g: f64,
    pub lean_deg: f64,
    /// The most times any body's pull has swung 30° or more to and fro in the last 5 s (detector #27).
    pub swings: u32,
    /// Bodies whose water and cargo (almost) nothing pulls on now: falling freely, or coasting in orbit.
    pub weightless: u32,
}

/// A steady test push on a ship (`SpaceCmd::ShipAccel`), × the gravity where it is, and the ticks it has left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TestPush {
    pub(crate) ship: u32,
    pub(crate) g: (f64, f64),
    pub(crate) ticks: u32,
}

/// What the things inside a body feel now (see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct FeltIn {
    /// How hard they are pulled, in g: about 1 at rest, about 0 falling freely.
    pub(super) pull_g: f64,
    /// (Almost) nothing pulls: under `floating.room_water_min_g`. Water and grains then stay as they lie in the hull.
    pub(super) weightless: bool,
    /// How far the pull leans from the planet's down (radians, clockwise + as a roll); None: the body's own push
    /// doesn't count (it is at rest, or only bobbing).
    pub(super) lean: Option<f64>,
}

/// "Down" in the picture for a roll, as whole numbers (×256): every copy of the game lays the water out alike.
pub(crate) fn down_of(roll: f64) -> (i32, i32) {
    let (s, c) = roll.sin_cos();
    ((s * 256.0).round() as i32, (c * 256.0).round() as i32)
}

/// One tick of the slosh lag: the roll `lag` moves `share` (0–1) of the way toward `angle`, the SHORT way round. WHY:
/// Rapier reports angles in −π..π, so a boat rolling past upside down jumps from +3.1 to −3.1 rad; blending the raw
/// difference swung the water the long way round the hold, on the wrong side exactly when a capsizing boat needs it
/// right. The result is kept in −π..π too.
pub(crate) fn step_lag(lag: f64, angle: f64, share: f64) -> f64 {
    let diff = wrap_angle(angle - lag);
    wrap_angle(lag + diff * share)
}

/// An angle brought into −π..π (radians). WHY untouched when already inside: `+ π − π` rounds, and every room
/// water script's numbers should stay what they were where nothing wraps.
pub(crate) fn wrap_angle(a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    if a > -PI && a <= PI {
        return a;
    }
    let r = (a + PI).rem_euclid(TAU) - PI;
    if r <= -PI { r + TAU } else { r }
}

/// How much of an acceleration of size `a` counts: nothing up to `min`, all of it from twice `min`, evenly between.
fn fade_in(a: f64, min: f64) -> f64 {
    ((a - min) / min).clamp(0.0, 1.0)
}

/// `from` moved `share` (0–1) of the way to `to`.
fn blend(from: (f64, f64), to: (f64, f64), share: f64) -> (f64, f64) {
    (
        from.0 + (to.0 - from.0) * share,
        from.1 + (to.1 - from.1) * share,
    )
}

/// A direction in the world along the axes of a picture turned by `angle`: straight down is (sin, cos) there, as
/// [`down_of`] has it.
fn into_picture(angle: f64, (x, y): (f64, f64)) -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    (x * c + y * s, y * c - x * s)
}

/// Counts how often a leaning pull turns back by [`SWING_DEG`] or more: water thrown to and fro with nobody steering
/// would mean the water's weight and the pull it feels are driving each other.
#[derive(Clone, Debug, Default, PartialEq)]
struct SwingWatch {
    /// The furthest lean since the last turn, and which way it was going (+1, −1; 0 = not known yet).
    furthest: f64,
    way: i8,
    turns: VecDeque<u64>,
}

impl SwingWatch {
    /// This tick's lean (degrees); returns the turns in the last [`SWING_TICKS`].
    fn see(&mut self, tick: u64, deg: f64) -> u32 {
        while self.turns.front().is_some_and(|&t| t + SWING_TICKS < tick) {
            self.turns.pop_front();
        }
        let back = wrap_angle((deg - self.furthest).to_radians()).to_degrees();
        if self.way == 0 {
            if back.abs() >= SWING_DEG {
                (self.way, self.furthest) = (back.signum() as i8, deg);
            }
        } else if back * self.way as f64 >= 0.0 {
            self.furthest = deg;
        } else if back.abs() >= SWING_DEG {
            (self.way, self.furthest) = (-self.way, deg);
            self.turns.push_back(tick);
        }
        self.turns.len() as u32
    }
}

impl FloatingState {
    /// The whole-number "down" body `id`'s room water lies along (its own floor's while it has no roll).
    pub(crate) fn room_down(&self, id: u32) -> (i32, i32) {
        self.downs.get(&id).map_or((0, 256), |d| down_of(d.roll))
    }

    /// The roll body `id`'s water or cargo lies under, if it has one.
    pub(crate) fn room_roll(&self, id: u32) -> Option<f64> {
        self.downs.get(&id).map(|d| d.roll)
    }

    /// Set body `id`'s roll (a load; water a body closed round).
    pub(crate) fn set_room_roll(&mut self, id: u32, roll: f64) {
        self.downs.entry(id).or_default().roll = roll;
    }

    /// Push ship `ship` at `g` × the gravity where it is (x right, y down) for `ticks` ticks from the next one ([`TestPush`]).
    pub(crate) fn push_ship(&mut self, ship: u32, g: (f64, f64), ticks: u32) {
        let fine = g.0.is_finite() && g.1.is_finite() && ticks > 0;
        self.test_push = fine.then_some(TestPush { ship, g, ticks });
    }

    /// Body `id` gets its first room water, lying under `roll`, unless its cargo already lies under one.
    pub(crate) fn first_water_roll(&mut self, id: u32, roll: f64) {
        if self.cargo_grid(id).is_none() || !self.downs.contains_key(&id) {
            self.set_room_roll(id, roll);
        }
    }
}

impl Server {
    /// Before physics, first: every body's contents move toward the pull they feel (see the file header).
    pub(crate) fn room_water_lag(&mut self) {
        let f = self.tuning.floating;
        self.room_downs_wanted(f.thrust_share() > 0.0);
        let mut st = RoomDownStats::default();
        let ids: Vec<u32> = self.floating.downs.keys().copied().collect();
        for id in ids {
            let Some(pose) = self.crumble.pieces().get(&id).map(|p| p.pose) else {
                continue;
            };
            let felt = self.felt_in(id, pose);
            // With (almost) no pull there's no down to find: the water turns with the hull instead of sloshing.
            if felt.weightless {
                st.weightless += 1;
                continue;
            }
            // The lag × 1/√g where the body is: water runs across a hold slower on a light planet.
            let here = self.tuning.gravity_here(pose.x, pose.y);
            let share = (crate::TICK_DT / f.slosh_lag_here(&here).max(crate::TICK_DT)).min(1.0);
            // WHY the hull's roll itself while nothing pushes: a boat at rest lies as it did before, to the last digit.
            let target = (felt.lean).map_or(pose.angle, |l| wrap_angle(pose.angle + l));
            let lean_deg = felt.lean.unwrap_or(0.0).to_degrees();
            let down = self.floating.downs.get_mut(&id).expect("listed above");
            down.roll = step_lag(down.roll, target, share);
            st.swings = st.swings.max(down.swings.see(self.tick, lean_deg));
            if felt.lean.is_some() {
                st.pushed += 1;
                if felt.pull_g > st.pull_g {
                    (st.body, st.pull_g, st.lean_deg) = (id, felt.pull_g, lean_deg);
                }
            }
        }
        self.floating.down_stats = st;
    }

    /// Keep a roll for exactly the bodies that need one: those with a room water record, and, while the thrust is felt
    /// (`feels`), those holding cargo (a new one lies under the hull's own roll).
    fn room_downs_wanted(&mut self, feels: bool) {
        let cargo = match feels {
            true => self.floating.cargo.holders(),
            false => Default::default(),
        };
        let fl = &mut self.floating;
        let water = &fl.water;
        (fl.downs).retain(|id, _| water.contains_key(id) || cargo.contains(id));
        for id in cargo {
            if let Some(p) = self.crumble.pieces().get(&id) {
                let roll = p.pose.angle;
                fl.downs.entry(id).or_insert(RoomDown {
                    roll,
                    ..RoomDown::default()
                });
            }
        }
    }

    /// After physics (`floating_after_physics`): how each body holding water or cargo moved this tick, as its contents
    /// feel it (see the file header). A body with no frame of its own (nobody could stand on it) feels its roll only.
    pub(super) fn room_pulls_after_physics(&mut self) {
        let feels = self.tuning.floating.thrust_share() > 0.0;
        let tau = self.tuning.floating.aboard.feel_smoothing_s;
        let share = match tau > 0.0 {
            true => (crate::TICK_DT / tau).min(1.0),
            false => 1.0,
        };
        let ids: Vec<u32> = self.floating.downs.keys().copied().collect();
        for id in ids {
            let frame = self.crumble.places().frame(id).copied();
            let motion = frame.filter(|_| feels).and_then(|f| {
                let own = self.own_share(id, f.pose);
                let accel = (f.felt_push.0 * own, f.felt_push.1 * own);
                let g = self.tuning.gravity_here(f.pose.x, f.pose.y).px;
                let pull = into_picture(f.pose.angle, (0.0 - accel.0, g - accel.1));
                let now = match self.floating.downs[&id].motion {
                    Some(old) => RoomMotion {
                        accel: blend(old.accel, accel, share),
                        pull: blend(old.pull, pull, share),
                    },
                    None => RoomMotion { accel, pull },
                };
                let fine = [now.accel.0, now.accel.1, now.pull.0, now.pull.1];
                fine.iter().all(|v| v.is_finite()).then_some(now)
            });
            if let Some(d) = self.floating.downs.get_mut(&id) {
                d.motion = motion;
            }
        }
    }

    /// What the things inside body `id` feel now (see the file header).
    pub(super) fn felt_in(&self, id: u32, pose: Pose) -> FeltIn {
        let f = &self.tuning.floating;
        let here = self.tuning.gravity_here(pose.x, pose.y);
        let share = f.thrust_share();
        if share <= 0.0 {
            let a = self.floating.felt_accel(id);
            let pull_g = (0.0 - a.0).hypot(here.px - a.1) / ONE_G_PX;
            return FeltIn {
                pull_g,
                weightless: pull_g < f.room_water_min_g,
                lean: None,
            };
        }
        let min = (f.feel_min_here(&here) * ONE_G_PX).max(NOISE_PX_S2);
        let motion = (self.floating.downs.get(&id))
            .and_then(|d| d.motion)
            .map(|m| (m, fade_in(m.accel.0.hypot(m.accel.1), min)))
            .filter(|(_, counts)| *counts > 0.0);
        let Some((m, counts)) = motion else {
            let pull_g = here.px / ONE_G_PX;
            return FeltIn {
                pull_g,
                weightless: pull_g < f.room_water_min_g,
                lean: None,
            };
        };
        let gravity = into_picture(pose.angle, (0.0, here.px));
        let whole = blend(gravity, m.pull, counts);
        let felt = blend(gravity, m.pull, counts * share);
        let pull_g = whole.0.hypot(whole.1) / ONE_G_PX;
        FeltIn {
            pull_g,
            weightless: pull_g < f.room_water_min_g || felt.0.hypot(felt.1) < NOISE_PX_S2,
            lean: Some(wrap_angle(felt.0.atan2(felt.1) - pose.angle)),
        }
    }

    /// Body `id`'s own mass ÷ (its mass + everything it carries).
    ///
    /// WHY its acceleration is multiplied by this: room water and cargo pull on their ship as a force, not as mass, so
    /// a loaded ship in free fall drops faster than the planet pulls (by the load's share) and its contents would seem
    /// to be pulled UP. The ship and its load together fall at exactly the planet's pull.
    fn own_share(&self, id: u32, pose: Pose) -> f64 {
        let mass = (self.crumble.physics())
            .and_then(|p| p.piece_motion(id))
            .map_or(0.0, |m| m.mass);
        match mass + self.load_in(id, pose) {
            all if all > 0.0 && mass > 0.0 => mass / all,
            _ => 1.0,
        }
    }

    /// Everything that pulls on body `id` without being part of its mass, kg: room water, cargo, and players standing
    /// aboard.
    fn load_in(&self, id: u32, pose: Pose) -> f64 {
        let f = &self.tuning.floating;
        let water = match self.floating.water.get(&id) {
            Some(w) if f.rooms_on() && f.room_water_weight => {
                w.counts.iter().sum::<u32>() as f64
                    * super::room_water::kg_per_water_px(&self.materials)
            }
            _ => 0.0,
        };
        let standing = (self.players.iter())
            .filter(|p| p.place == Place::Ship(id) && p.on_ground)
            .count() as f64;
        let players = match standing > 0.0 {
            true => standing * aboard_weight_kg(&self.tuning, pose.y),
            false => 0.0,
        };
        water + self.cargo_load_kg(id) + players
    }

    /// The "down" body `id`'s openings are judged by (which face up, which down). A dry body has no roll yet: with the
    /// share above 0 its own roll stands in, so a dry ship lying upside down takes in the rain through its floor; at 0
    /// its picture's own down, as before.
    pub(crate) fn openings_down(&self, id: u32) -> (i32, i32) {
        match self.floating.room_roll(id) {
            None if self.tuning.floating.thrust_share() > 0.0 => {
                (self.crumble.pieces().get(&id)).map_or((0, 256), |p| down_of(p.pose.angle))
            }
            _ => self.floating.room_down(id),
        }
    }

    /// Body `id`'s contents' roll (radians, clockwise +) and the whole-number "down" they lie along (×256), or None
    /// while it holds nothing that has one. The windows' picture, the harness and the guests' news read it.
    pub fn room_water_down(&self, id: u32) -> Option<(f64, (i32, i32))> {
        self.floating.room_roll(id).map(|r| (r, down_of(r)))
    }

    /// The save's `room_pull` section: the motion each body's water and cargo feel (empty with the share at 0, or
    /// while no room holds anything).
    pub(crate) fn room_pull_to_save(&self) -> RoomPullSection {
        let bodies = (self.floating.downs.iter())
            .filter_map(|(&id, d)| {
                d.motion.map(|m| RoomPullSave {
                    id,
                    accel: m.accel,
                    pull: m.pull,
                })
            })
            .collect();
        RoomPullSection { bodies }
    }

    /// Put the saved motions back (after the rooms, the cargo and the players aboard). An entry for a body with nothing
    /// in its rooms does nothing. Every frame is measured from the restored pieces first (`aboard_from_save` did it
    /// already if anyone was aboard), so the first tick knows how the body's speed changed.
    pub(crate) fn room_pull_from_save(&mut self, save: &RoomPullSection) {
        if save.bodies.is_empty() {
            return;
        }
        if self.crumble.places().frames().next().is_none() {
            self.refresh_walk_aboard();
            self.crumble.update_places(crate::TICK_DT);
        }
        for b in &save.bodies {
            let fine = [b.accel.0, b.accel.1, b.pull.0, b.pull.1];
            let holds =
                self.floating.water.contains_key(&b.id) || self.floating.cargo_grid(b.id).is_some();
            if holds && fine.iter().all(|v| v.is_finite()) {
                self.floating.downs.entry(b.id).or_default().motion = Some(RoomMotion {
                    accel: b.accel,
                    pull: b.pull,
                });
            }
        }
    }

    /// The harness's steady push (`SpaceCmd::ShipAccel`): add this tick's to `plans`: the whole ship and its load speed up
    /// as one, turning nothing. Room water and cargo pull on their ship at the spot where they lie, so their weight is
    /// lifted off there and put on at the ship's middle of mass with the push. Loose things aboard aren't pushed: the
    /// hull has to take them along.
    pub(super) fn add_test_push(&mut self, plans: &mut BTreeMap<u32, FloatPlan>) {
        let Some(push) = &mut self.floating.test_push else {
            return;
        };
        let (id, g) = (push.ship, push.g);
        push.ticks = push.ticks.saturating_sub(1);
        if push.ticks == 0 {
            self.floating.test_push = None;
        }
        let (Some(middle), Some(mass)) = (
            self.middle_of_mass(id),
            (self.crumble.physics())
                .and_then(|p| p.piece_motion(id))
                .map(|m| m.mass),
        ) else {
            return;
        };
        let one = self.tuning.gravity_here(middle.0, middle.1).px / PX_PER_M; // m/s²
        let plan = plans.entry(id).or_insert(FloatPlan {
            centre: middle,
            ..FloatPlan::default()
        });
        let newtons = |kg: f64, x: f64, y: f64| (kg * x * one, kg * y * one);
        let load = plan.load_kg.max(0.0);
        let (own, theirs) = (newtons(mass, g.0, g.1), newtons(load, g.0, g.1 + 1.0));
        plan.extra.push(PointForce {
            at: middle,
            force_n: (own.0 + theirs.0, own.1 + theirs.1),
        });
        if load > 0.0 {
            plan.extra.push(PointForce {
                at: plan.load_at,
                force_n: newtons(load, 0.0, -1.0),
            });
        }
        plan.wake = true;
    }

    /// The middle of body `id`'s mass in the world, from its pixels' densities.
    fn middle_of_mass(&self, id: u32) -> Option<(f64, f64)> {
        let p = self.crumble.pieces().get(&id)?;
        let (w, h) = (p.bitmap.w, p.bitmap.h);
        let (mut m, mut su, mut sv) = (0.0, 0.0, 0.0);
        for (i, &c) in (p.bitmap.cells.iter().enumerate()).filter(|(_, c)| **c != 0) {
            let d = self.materials.density(c) as f64;
            let (x, y) = (i as i64 % w, i as i64 / w);
            (m, su, sv) = (
                m + d,
                su + d * (x as f64 + 0.5 - w as f64 / 2.0),
                sv + d * (y as f64 + 0.5 - h as f64 / 2.0),
            );
        }
        (m > 0.0).then(|| to_world(p.pose, (su / m, sv / m)))
    }
}

#[cfg(test)]
mod tests;
