//! # Meeting grains: what a fast body pays for the loose grains it ploughs into (I-0161 run 2, slice S1)
//!
//! **What it's for.** `physics/plough.rs` lets a body faster than the plough speed move into loose sand, gravel and
//! crumbs. This file is the other half: every loose grain such a body NEWLY covers this tick (`push_aside` already
//! visits each one) is a *met pixel*. The body pays for it with its own momentum, and the grain flies off like an
//! impact or is pushed aside as before. The shared meet rule (plan G-0058; S3 reuses it for water):
//!
//! ```text
//!   each met pixel, one at a time (a perfectly inelastic meet with the body as it is now):
//!     the body slows  v_now = v_now × M ÷ (M + carry × m_px)   M = the body's mass; v_now starts at its speed
//!     and pays         impulse = − carry × m_px × v_now         exactly what it lost; carry 1 = carried along
//!                      m_px = density ÷ 64 kg (sand 0.025, a dirt crumb 0.023)     (never more than it has)
//!     the pixel        flies as a Plough particle (fling share, up to plough_max_px per body per tick)
//!                      or is pushed aside as today
//!     the ledger       taken = Σ m × u of the flung + the rest (into the world: the heap, the ground)
//!   the summed impulse is paid at the start of the next step, at the middle of the met pixels (physics/plough.rs)
//! ```
//!
//! **Where a flung grain goes** ([`impact_fling`]): carried along at carry × the body's speed, plus only the
//! sideways part of today's splash back fan (0.6 × the speed, turned 20-70° to its side), so it slides off the hull
//! and the body never catches it again. (The plan's back fan and crown sent grains slower than the body or back into
//! it, so it met and paid for the same grain again a tick later: see `impact_fling`.)
//!
//! **The ledger** ([`PloughLedger`], every tick, kg·px/s with y DOWN): `owed` = what met grains took from bodies
//! this tick; `flung` + `world` = where it went, each added up on its own path; `due` = last tick's `owed`, which
//! must equal what the bodies `paid` this tick plus what was `dropped` (a body that had gone). Its error is the sum
//! of both mismatches: 0 up to floating-point rounding, checked by the harness's `MomentumLedger`.
//!
//! **Water too (slice S3, `meet.rs`).** A body faster than the meet speed pays for the water it newly covers by the same
//! rule, in the same meeting (so sand and water met in one tick are paid one after the other from the same speed) and
//! the same ledger. The plain water drag's pull this tick counts towards the water's price (`by_drag`).
//!
//! A child of `crumble.rs`: its hooks there are the pre-step call, one branch in `push_aside` and one call after it.

use super::Crumble;
use crate::meet::{Thrown, against_water, left_to_pay};
use crate::particles::{Particle, dice};
use crate::physics::{Debt, Physics, PloughBody};
use crate::splash::SplashRule;
use crate::tuning::Tuning;
use sa_world::{ID_MASK, MaterialTable, World, is_held};
use std::collections::BTreeMap;

/// Salt for the plough's dice (which grains fly, their fan).
const PLOUGH_SALT: u64 = 0x9_10a6_0000;

/// The meet rule's numbers for one tick, from `Tuning.bodies` (and the splash fan's from `Tuning.particles`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct MeetRule {
    /// How much speed each met grain takes: 1 = carried along (`bodies.meet_carry`).
    pub carry: f64,
    /// Share of met grains flung (`bodies.fling_share`).
    pub fling_share: f64,
    /// The most grains one body flings a tick (`bodies.plough_max_px`).
    pub max_px: u32,
    /// The back fan's numbers and dice (`splash.rs`'s, seeded apart from the splash's own).
    pub fan: SplashRule,
}

impl MeetRule {
    /// The rule for this tick (`ticks` seeds the dice).
    pub(crate) fn new(t: &Tuning, ticks: u64) -> MeetRule {
        MeetRule {
            carry: t.bodies.meet_carry,
            fling_share: t.bodies.fling_share,
            max_px: t.bodies.plough_max_px,
            fan: SplashRule::new(&t.particles, ticks ^ PLOUGH_SALT),
        }
    }
}

/// The momentum ledger for one tick (kg·px/s, y DOWN; see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PloughLedger {
    /// Taken from bodies by the grains and water they met this tick (to be paid next tick).
    pub owed: (f64, f64),
    /// S3: the part of this tick's water bill the plain water drag had already taken (`meet.rs` `left_to_pay`): it
    /// went into that same water, so it stands on the bodies' side of the sum beside `owed`. 0 without water.
    pub by_drag: (f64, f64),
    /// Given to the flung grains (their mass × their speed), and to the thrown water (× the speed it gained).
    pub flung: (f64, f64),
    /// Given to the world: grains pushed aside, and what a flung grain's speed didn't carry (the heap, the ground).
    pub world: (f64, f64),
    /// Last tick's `owed`, paid this tick: by the bodies (`paid`) or, for a body that had gone, `dropped` to the world.
    pub due: (f64, f64),
    pub paid: (f64, f64),
    pub dropped: (f64, f64),
    /// |owed + by_drag − flung − world| + |due − paid − dropped| (both components): 0 up to rounding.
    pub err: f64,
}

/// One plough event for the flight log: body `body` met `met` grains this tick (flung `flung`) at `speed` px/s and
/// will lose `lost` px/s for them next tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PloughEvent {
    pub body: u32,
    pub met: u32,
    pub flung: u32,
    pub speed: f64,
    pub lost: f64,
}

/// What ploughing did (F5, harness, flight log). Counts since the start; `ledger` and `event` are this tick's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PloughCounts {
    /// Grains met, flung and pushed aside (met but not flung) since the start.
    pub met_px: u64,
    pub flung_px: u64,
    pub pushed_px: u64,
    /// Ticks in which some body met grains (the flight log notes each new one).
    pub events: u64,
    /// This tick's biggest event (by grains met), if any.
    pub event: Option<PloughEvent>,
    /// This tick's ledger, and the worst ledger error of any tick so far.
    pub ledger: PloughLedger,
    pub worst_err: f64,
    /// S3 (`meet.rs`): water pixels met by bodies faster than the meet speed, and thrown by them, since the start; the
    /// ticks in which some body met water; and this tick's biggest water event (`lost` = what the body still has to
    /// pay, after what the drag took).
    pub water_px: u64,
    pub water_thrown_px: u64,
    pub water_events: u64,
    pub water_event: Option<PloughEvent>,
    /// S3: the thrown water by where it was hit, since the start: out of the air (a falling column) and out of a pool.
    pub water_from_air: ThrownSum,
    pub water_from_pool: ThrownSum,
}

/// S3: thrown water added up, for its average speed (`SplashMean` in the harness, the flight log): how many pixels, and
/// the sums of their speeds (px/s, y DOWN).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThrownSum {
    pub px: u64,
    pub vx: f64,
    pub vy: f64,
}

impl ThrownSum {
    /// This and `more` together.
    fn plus(self, more: ThrownSum) -> ThrownSum {
        ThrownSum {
            px: self.px + more.px,
            vx: self.vx + more.vx,
            vy: self.vy + more.vy,
        }
    }
}

/// One body's meeting this tick.
#[derive(Clone, Copy, Debug, Default)]
struct BodyMeet {
    impulse: (f64, f64),
    sum: (f64, f64),
    met: u32,
    flung: u32,
    v: (f64, f64),
    /// The body's speed now as a share of its speed at the tick's start (1 until it meets a grain; see `meet`), plus
    /// (S3) what met water took from it, px/s: a body moves at `left × v + slowed`.
    left: f64,
    slowed: (f64, f64),
    /// S3: water pixels met and thrown, and their bill (an impulse, as `impulse` is the grains').
    water: u32,
    thrown: u32,
    bill: (f64, f64),
}

impl BodyMeet {
    /// The body's speed after everything it has met so far this tick (px/s).
    fn now(&self) -> (f64, f64) {
        let v = (self.v.0 * self.left, self.v.1 * self.left);
        if self.water == 0 {
            v // WHY not simply + 0: a body that met no water keeps S1's very bits
        } else {
            (v.0 + self.slowed.0, v.1 + self.slowed.1)
        }
    }
}

/// The body meeting a grain: its piece id, its velocity at the tick's start (px/s, y DOWN), its mass (kg; 0 =
/// unknown: then it pays as if it were very heavy) and its centre on the same side of the wrap seam as the pixel.
pub(crate) struct MeetBody {
    pub id: u32,
    pub v: (f64, f64),
    pub mass: f64,
    pub centre: (f64, f64),
}

/// What happened to a met grain.
pub(crate) enum Met {
    /// It flies: the caller clears its cell and adds the particle.
    Flung(Particle),
    /// It stays a world pixel, as this byte (held sand let go): the caller pushes it aside as before.
    Pushed(u8),
}

/// This tick's meetings (built before `push_aside`, finished after it).
pub(crate) struct Meeting {
    rule: MeetRule,
    bodies: BTreeMap<u32, BodyMeet>,
    flung: (f64, f64),
    world: (f64, f64),
    /// S3: the water thrown so far this tick, out of the air and out of pools.
    air: ThrownSum,
    pool: ThrownSum,
}

impl Meeting {
    pub(crate) fn new(rule: MeetRule) -> Meeting {
        Meeting {
            rule,
            bodies: BTreeMap::new(),
            flung: (0.0, 0.0),
            world: (0.0, 0.0),
            air: ThrownSum::default(),
            pool: ThrownSum::default(),
        }
    }

    /// A body newly covers loose grain `cell` at (x, y). It pays for it; the grain flies or is pushed aside (see the
    /// file header).
    ///
    /// WHY one grain at a time (main's review of `pillar-by-sinking-ship`): each grain is a perfectly inelastic meet
    /// with the body as it is NOW, so a body of mass M at speed v that has already met grains moves at `left × v`,
    /// and this grain (mass m, carry c) slows it to `left × v × M / (M + c·m)`; the grain takes exactly what the body
    /// lost, c·m × the new speed. Added up, a tick's grains take M·v·(1 − Π M/(M + c·mᵢ)): never more than the body
    /// has. Before, every grain took c·m·v, so a light chip meeting more sand than its own mass in one tick was thrown
    /// BACKWARDS.
    pub(crate) fn meet(
        &mut self,
        table: &MaterialTable,
        body: MeetBody,
        (x, y): (i64, i64),
        cell: u8,
    ) -> Met {
        let MeetBody {
            id,
            v,
            mass,
            centre,
        } = body;
        // Held generated sand a body ploughs into is disturbed: it goes as plain sand (Q-0019's "until disturbed").
        let cell = if is_held(cell) { cell & ID_MASK } else { cell };
        let m = table.density(cell) as f64 / 64.0;
        let c = self.rule.carry;
        let b = body_meet(&mut self.bodies, id, v);
        if mass > 0.0 {
            let k = mass / (mass + c * m);
            b.left *= k;
            b.slowed = (b.slowed.0 * k, b.slowed.1 * k);
        }
        let now = b.now(); // the body's speed after this grain
        let take = (c * m * now.0, c * m * now.1);
        b.impulse = (b.impulse.0 - take.0, b.impulse.1 - take.1);
        b.sum = (b.sum.0 + x as f64 + 0.5, b.sum.1 + y as f64 + 0.5);
        b.met += 1;
        let flies = b.flung < self.rule.max_px
            && dice(self.rule.fan.seed, PLOUGH_SALT, x, y, 0) < self.rule.fling_share;
        if !flies {
            self.world = (self.world.0 + take.0, self.world.1 + take.1);
            return Met::Pushed(cell);
        }
        let i = b.flung as usize;
        b.flung += 1;
        let u = impact_fling(&self.rule.fan, (now, c), centre, (x, y), i);
        self.flung = (self.flung.0 + m * u.0, self.flung.1 + m * u.1);
        self.world = (
            self.world.0 + take.0 - m * u.0,
            self.world.1 + take.1 - m * u.1,
        );
        Met::Flung(Particle::new(
            cell,
            x as f64 + 0.5,
            y as f64 + 0.5,
            u.0,
            u.1,
        ))
    }

    /// S3 (`meet.rs`): a body faster than the meet speed newly covers the water pixel `cell` at (x, y), which falls at
    /// `fall` px/s (0 = still). It is billed exactly as for a grain, one perfectly inelastic meet at a time, but for
    /// its speed AGAINST that water ([`against_water`]). Only the bill is made here: the water itself is thrown
    /// ([`Meeting::throw_water`]) or pushed aside by the caller.
    pub(crate) fn meet_water(
        &mut self,
        table: &MaterialTable,
        body: &MeetBody,
        (x, y): (i64, i64),
        cell: u8,
        fall: f64,
    ) {
        let m = table.density(cell) as f64 / 64.0;
        let c = self.rule.carry;
        let b = body_meet(&mut self.bodies, body.id, body.v);
        let rel = against_water(b.now(), fall);
        let k = if body.mass > 0.0 {
            body.mass / (body.mass + c * m)
        } else {
            1.0
        };
        b.slowed = (
            b.slowed.0 + rel.0 * (k - 1.0),
            b.slowed.1 + rel.1 * (k - 1.0),
        );
        let take = (c * m * rel.0 * k, c * m * rel.1 * k);
        b.bill = (b.bill.0 - take.0, b.bill.1 - take.1);
        b.sum = (b.sum.0 + x as f64 + 0.5, b.sum.1 + y as f64 + 0.5);
        b.water += 1;
        self.world = (self.world.0 + take.0, self.world.1 + take.1);
    }

    /// S3: body `id`'s speed once everything it has met this tick is paid for (None: it met nothing).
    pub(crate) fn speed_after(&self, id: u32) -> Option<(f64, f64)> {
        self.bodies.get(&id).map(|b| b.now())
    }

    /// S3: a water pixel body `id` was billed for (`d`, of mass `m`) flies at `u` px/s: the speed it GAINED moves from
    /// the ledger's world column to its flung one.
    pub(crate) fn throw_water(&mut self, id: u32, d: &Thrown, m: f64, u: (f64, f64)) {
        let gained = (m * u.0, m * (u.1 - d.fall));
        self.flung = (self.flung.0 + gained.0, self.flung.1 + gained.1);
        self.world = (self.world.0 - gained.0, self.world.1 - gained.1);
        if let Some(b) = self.bodies.get_mut(&id) {
            b.thrown += 1;
        }
        let from = if d.air { &mut self.air } else { &mut self.pool };
        *from = from.plus(ThrownSum {
            px: 1,
            vx: u.0,
            vy: u.1,
        });
    }

    /// After `push_aside`: every body's debt goes to the physics (paid next step). Returns this tick's owed, flung
    /// and world momentum, and what was met.
    fn finish(self, physics: &mut Physics) -> (PloughLedger, Tallies) {
        let mut ledger = PloughLedger {
            flung: self.flung,
            world: self.world,
            ..PloughLedger::default()
        };
        let mut seen = Tallies::default();
        for (id, b) in self.bodies {
            let n = (b.met + b.water).max(1) as f64;
            // S3: the drag has taken its part of the water's price already this tick (`meet.rs`).
            let (water, by_drag) = left_to_pay(b.bill, physics.drag_taken(id));
            ledger.by_drag = (ledger.by_drag.0 - by_drag.0, ledger.by_drag.1 - by_drag.1);
            let impulse = (b.impulse.0 + water.0, b.impulse.1 + water.1);
            let debt = Debt {
                impulse,
                at: (b.sum.0 / n, b.sum.1 / n),
            };
            ledger.owed = (ledger.owed.0 - impulse.0, ledger.owed.1 - impulse.1);
            let mass = physics.piece_motion(id).map_or(0.0, |m| m.mass);
            physics.owe(id, debt);
            let event = |met: u32, flung: u32, j: (f64, f64)| PloughEvent {
                body: id,
                met,
                flung,
                speed: b.v.0.hypot(b.v.1),
                lost: if mass > 0.0 {
                    j.0.hypot(j.1) / mass
                } else {
                    0.0
                },
            };
            seen.grains.add(event(b.met, b.flung, b.impulse));
            seen.water.add(event(b.water, b.thrown, water));
        }
        (ledger, seen)
    }
}

/// What a tick's bodies met, added up for the counts: pixels met, pixels that flew, and the biggest event.
#[derive(Clone, Copy, Debug, Default)]
struct Tally {
    met: u64,
    flung: u64,
    event: Option<PloughEvent>,
}

impl Tally {
    /// Count one body's event (nothing if it met none of this kind).
    fn add(&mut self, e: PloughEvent) {
        if e.met == 0 {
            return;
        }
        (self.met, self.flung) = (self.met + e.met as u64, self.flung + e.flung as u64);
        if self.event.is_none_or(|old| e.met > old.met) {
            self.event = Some(e);
        }
    }
}

/// A tick's two tallies: loose grains (S1) and water (S3).
#[derive(Clone, Copy, Debug, Default)]
struct Tallies {
    grains: Tally,
    water: Tally,
}

/// Body `id`'s meeting this tick, begun at speed `v` if this is the first thing it meets.
fn body_meet(bodies: &mut BTreeMap<u32, BodyMeet>, id: u32, v: (f64, f64)) -> &mut BodyMeet {
    bodies.entry(id).or_insert_with(|| BodyMeet {
        left: 1.0,
        v,
        ..BodyMeet::default()
    })
}

/// A flung grain's world speed (px/s, y DOWN; see the file header): carried along at `carry × v` (v = the body's
/// speed just after meeting it) plus only the SIDEWAYS part of the splash back fan, so it slides off the hull. `i`
/// numbers the grains of one body's tick for the dice.
///
/// WHY no backwards part (main's review of `ram-sand-stream-through-holes`): a grain cannot move INTO the face that
/// pushes it. With the plan's back fan (free grains) or crown (back against the motion, for grains with more beyond
/// them) a grain flew slower than the body or straight back at it; the body met it again a tick later and paid
/// again. The tiny ship crossing a stream with about 120-180 px of sand in its path met 346 grains and kept 83.8% of
/// its speed, against the 91-94% the masses give. `carry` = 1 already says "carried along at the body's speed".
pub(crate) fn impact_fling(
    fan: &SplashRule,
    (v, carry): ((f64, f64), f64),
    centre: (f64, f64),
    at: (i64, i64),
    i: usize,
) -> (f64, f64) {
    let f = fan.velocity(v, centre, at, i);
    let s2 = v.0 * v.0 + v.1 * v.1;
    let along = if s2 > 0.0 {
        (f.0 * v.0 + f.1 * v.1) / s2
    } else {
        0.0
    };
    let side = (f.0 - along * v.0, f.1 - along * v.1);
    (carry * v.0 + side.0, carry * v.1 + side.1)
}

impl Crumble {
    /// The plough pass before the physics step (`physics/plough.rs`): which bodies are fast enough to meet grains
    /// this tick, with their look-ahead and the pin rule's band switched off. Notes them for `push_aside`.
    pub(super) fn plough_pass(&mut self, world: &World, t: &Tuning) {
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        let bodies: Vec<PloughBody> = (self.pieces.values())
            .filter(|p| !p.frozen && !p.footprint.is_empty())
            .map(|p| PloughBody {
                id: p.id,
                bounds: p.bounds(),
            })
            .collect();
        let mask = &self.mask;
        let covered = |bx: i64, by: i64| {
            use sa_world::BLOCK_PX as B;
            mask.any_in(bx * B, by * B, (bx + 1) * B, (by + 1) * B)
        };
        let rule = crate::physics::PloughRule {
            on: t.bodies.ploughs(),
            speed: t.plough_speed_here(),
            keep: t.bodies.plough_keep_share,
            keep_ticks: t.bodies.plough_keep_ticks,
            keep_slowing: t.bodies.plough_keep_slowing,
            keep_cos: t
                .bodies
                .plough_keep_turn_deg
                .clamp(0.0, 180.0)
                .to_radians()
                .cos(),
            pin: t.bodies.pin_rule(),
        };
        let was = std::mem::take(&mut self.ploughing);
        self.ploughing =
            physics.plough_before_step(world, &bodies, rule, &was, crate::TICK_DT, covered);
    }

    /// This tick's meeting, if any body is ploughing or (S3) faster than the meet speed, which decides who meets water
    /// (`self.wading`; `floating.water_meet`). WHY a set of its own: S1's says who may move through loose GRAINS, and
    /// is empty with `bodies.grains: today`; water is met at 120 px/s, grains only from 300. Read after the physics
    /// step, with the speed the footprint has just moved at.
    pub(super) fn meeting(&mut self, t: &Tuning) -> Option<Meeting> {
        self.wading.clear();
        if t.floating.meets_water() {
            let fast = |p: &&super::Piece| {
                p.moved
                    && p.motion.vx.hypot(p.motion.vy) > t.water_meet_speed_at(p.pose.x, p.pose.y)
            };
            self.wading
                .extend(self.pieces.values().filter(fast).map(|p| p.id));
        }
        (!self.ploughing.is_empty() || !self.wading.is_empty())
            .then(|| Meeting::new(MeetRule::new(t, self.ticks)))
    }

    /// After `push_aside`: debts to the physics, counts, and the ledger closed for the tick (also called with no
    /// meeting, so the ledger notes what was paid). Every tick the physics stepped or settled its debts.
    pub(super) fn close_plough(&mut self, meeting: Option<Meeting>) {
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        let (air, pool) = (meeting.as_ref()).map_or_else(Default::default, |m| (m.air, m.pool));
        let (mut ledger, seen) = match meeting {
            Some(m) => m.finish(physics),
            None => (PloughLedger::default(), Tallies::default()),
        };
        let paid = physics.stats.plough;
        ledger.due = self.plough_due;
        // The physics counts impulses given to bodies (slowing = against the motion); the ledger counts momentum
        // TAKEN from them, the other way round.
        ledger.paid = (-paid.paid.0, -paid.paid.1);
        ledger.dropped = (-paid.dropped.0, -paid.dropped.1);
        let gap = |a: (f64, f64)| a.0.abs() + a.1.abs();
        ledger.err = gap((
            ledger.owed.0 + ledger.by_drag.0 - ledger.flung.0 - ledger.world.0,
            ledger.owed.1 + ledger.by_drag.1 - ledger.flung.1 - ledger.world.1,
        )) + gap((
            ledger.due.0 - ledger.paid.0 - ledger.dropped.0,
            ledger.due.1 - ledger.paid.1 - ledger.dropped.1,
        ));
        self.plough_due = ledger.owed;
        let c = &mut self.stats.plough;
        c.met_px += seen.grains.met;
        c.flung_px += seen.grains.flung;
        c.pushed_px += seen.grains.met - seen.grains.flung;
        c.events += seen.grains.event.is_some() as u64;
        c.event = seen.grains.event;
        c.water_px += seen.water.met;
        c.water_thrown_px += seen.water.flung;
        c.water_events += seen.water.event.is_some() as u64;
        c.water_event = seen.water.event;
        c.water_from_air = c.water_from_air.plus(air);
        c.water_from_pool = c.water_from_pool.plus(pool);
        c.ledger = ledger;
        c.worst_err = c.worst_err.max(ledger.err);
    }
}

/// The bodies ploughing this tick (`Crumble::ploughing`), with the keep rule's memory of each.
pub(super) type Ploughing = crate::physics::Ploughing;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particle_tuning::ParticleTuning;
    use sa_world::Material;

    fn fan() -> SplashRule {
        SplashRule::new(&ParticleTuning::default(), 7)
    }

    /// A met grain is carried along at carry × the body's speed and slides off sideways, so the body never catches it
    /// again (a grain can't move into the face that pushes it: main's review of the stream script).
    #[test]
    fn a_flung_grain_is_carried_along_and_slides_off_sideways() {
        let v = (400.0, 0.0);
        let mut sideways = 0;
        for i in 0..50 {
            let at = (10, -3 + i as i64 % 7);
            let full = impact_fling(&fan(), (v, 1.0), (0.0, 0.0), at, i);
            assert!((full.0 - 400.0).abs() < 1e-9, "carry 1: {full:?}");
            sideways += (full.1.abs() > 1.0) as u32;
            let half = impact_fling(&fan(), (v, 0.5), (0.0, 0.0), at, i);
            assert!((half.0 - 200.0).abs() < 1e-9, "carry 0.5: {half:?}");
        }
        assert!(sideways > 40, "the fan's sideways part stays: {sideways}");
    }

    /// Main's review (`pillar-by-sinking-ship`), fail-first against the old linear rule: a 1 kg chip at 400 px/s
    /// meeting 200 sand grains (5 kg) in one tick pays exactly what perfectly inelastic meets take, which is less than
    /// its own momentum, so it keeps going the same way (the old rule took 200 × 0.025 × 400 = 2000 kg·px/s from a
    /// body holding 400: thrown back at 1600 px/s). Where every grain went still adds up to what it paid.
    #[test]
    fn a_light_body_meeting_more_sand_than_itself_slows_but_never_bounces_back() {
        let table = MaterialTable::builtin();
        let mut t = Tuning::default();
        t.bodies.fling_share = 0.5;
        let mut meeting = Meeting::new(MeetRule::new(&t, 1));
        let (mass, v) = (1.0, (400.0, 0.0));
        for i in 0..200 {
            let body = MeetBody {
                id: 7,
                v,
                mass,
                centre: (100.0, 100.0),
            };
            meeting.meet(
                &table,
                body,
                (110 + i % 20, 90 + i / 20),
                Material::Sand as u8,
            );
        }
        let taken = -meeting.bodies[&7].impulse.0;
        let m = table.density(Material::Sand as u8) as f64 / 64.0;
        let exact = mass * v.0 * (1.0 - (mass / (mass + m)).powi(200));
        assert!((taken - exact).abs() < 1e-9, "taken {taken}, exact {exact}");
        assert!(taken < mass * v.0, "never more than it has: {taken}");
        let gone = meeting.flung.0 + meeting.world.0;
        assert!(
            (gone - taken).abs() < 1e-9,
            "where it went {gone} vs taken {taken}"
        );
    }

    /// The plan's proptest (G-0058 S1): a random sand heap on the ground (and sometimes a falling stream), a stone
    /// body thrown into it at a random speed and angle. After EVERY tick: no soft block solid for physics inside any
    /// footprint (V-0010 M8 for ploughed blocks), every material's count exact, and the momentum ledger balanced.
    /// Mutation-checked by hand (S1, 23 Dec): dropping the impulse fails `debts_are_paid_as_an_impulse_next_step`;
    /// letting a firm block into the ploughed set fails `the_look_ahead_…` and this proptest; skipping the release
    /// rule fails `the_look_ahead_…` and `the_pin_rule_…`.
    mod props {
        use crate::Server;
        use crate::crumble::BodyKind;
        use proptest::prelude::*;
        use sa_world::{BLOCK_PX, Material};

        /// Build the world, throw the body, and check every tick; returns the first broken rule, if any, or the
        /// grains met.
        fn ploughs_cleanly(
            heap: (i64, i64, i64),
            stream: bool,
            size: i64,
            v: (f64, f64),
        ) -> Result<u64, String> {
            let mut s = Server::new(crate::tests::flat_world());
            let (hx, hw, hh) = heap; // the ground's top is y 200
            for y in 200 - hh..200 {
                for x in hx..hx + hw {
                    s.world.set(x, y, Material::Sand);
                }
            }
            if stream {
                for y in 60..150 {
                    for x in hx + hw / 2..hx + hw / 2 + 6 {
                        s.world.set(x, y, Material::Sand);
                    }
                }
            }
            let mut b = crate::piece::Bitmap::new(size, size);
            for y in 0..size {
                for x in 0..size {
                    b.set(x, y, Material::Stone as u8);
                }
            }
            let t = s.tuning;
            let at = (hx - size - 24, 200 - size - 2); // skimming the ground: the heap is in its path
            let id = (s.crumble).add_body(b, at, BodyKind::Debris, &s.materials, &t, &s.world);
            if let Some(p) = s.crumble.physics.as_mut() {
                p.set_velocity_px(id, v);
            }
            for tick in 0..45 {
                let was_ploughed = (s.crumble.physics.as_ref())
                    .map(|p| p.ploughed_blocks().clone())
                    .unwrap_or_default();
                s.tick();
                let report = s.conservation();
                if let Some(m) = report.mismatches.first() {
                    return Err(format!("tick {tick}: {} made or lost", m.material.name()));
                }
                let err = s.crumble_stats().plough.ledger.err;
                if err > 1e-6 {
                    return Err(format!("tick {tick}: ledger off by {err}"));
                }
                let physics = s.crumble.physics.as_ref().expect("bodies made the physics");
                // Two checks, both about what S1 changes (V-0010 M8 for ploughed blocks), each allowing one edge row
                // (8 px) of a block inside a footprint:
                // 1. a block S1 had switched off at this tick's start is never solid again deep inside a footprint;
                // 2. a PLOUGHING body never has a soft solid block deep inside it.
                // WHY the edge row: Rapier's contact allowance lets a body overlap a block it touches by a pixel row,
                // before S1 too (the proptest's first finds, at 150 and 200 px/s, were identical with `bodies.grains:
                // today`); a block given back as the body slides along it touches it the same way. Deeper than a row
                // is a block switched on round a body, the bug V-0010 M8 guards against.
                for p in s.crumble.pieces.values() {
                    let ploughing = s.crumble.ploughing.contains_key(&p.id);
                    let mut inside: std::collections::BTreeMap<(i64, i64), i64> =
                        Default::default();
                    for &(x, y) in &p.footprint {
                        let (bx, by) = (x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX));
                        if physics.soft_and_solid(bx, by) {
                            let wrapped = (bx.rem_euclid(s.world.size().width_blocks()), by);
                            *inside.entry(wrapped).or_default() += 1;
                        }
                    }
                    for (b, &n) in &inside {
                        if n > BLOCK_PX && was_ploughed.contains(b) {
                            let id = p.id;
                            let v = physics.piece_motion(id).map(|m| (m.vx, m.vy)); // its speed says why
                            return Err(format!(
                                "tick {tick}: ploughed block {b:?} back on, {n} px in body {id} v {v:?}"
                            ));
                        }
                        if n > BLOCK_PX && ploughing {
                            let id = p.id;
                            return Err(format!(
                                "tick {tick}: {n} px of ploughing body {id} in soft block {b:?}"
                            ));
                        }
                    }
                }
            }
            Ok(s.crumble_stats().plough.met_px)
        }

        /// The proptest's world really ploughs (so its checks aren't empty): a 16 px stone block thrown at 500 px/s
        /// into a 64 × 32 px heap meets grains, and the whole run stays clean.
        #[test]
        fn the_proptest_world_really_ploughs() {
            let met = ploughs_cleanly((300, 64, 32), false, 16, (500.0, 0.0)).unwrap();
            assert!(met > 50, "met {met}");
        }

        proptest! {
            #![proptest_config(ProptestConfig { cases: 12, ..ProptestConfig::default() })]
            #[test]
            fn ploughing_keeps_bodies_clear_counts_exact_and_the_ledger_balanced(
                hx in 200i64..600,
                hw in 16i64..96,
                hh in 8i64..40,
                stream in any::<bool>(),
                size in 8i64..24,
                speed in 150.0f64..700.0,
                angle in -0.6f64..0.6,
            ) {
                let v = (speed * angle.cos(), speed * angle.sin());
                let r = ploughs_cleanly((hx, hw, hh), stream, size, v);
                prop_assert!(r.is_ok(), "{:?}", r);
            }
        }
    }
}
