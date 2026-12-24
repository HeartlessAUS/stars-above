//! # The ring rule inside Rapier: what makes a piece orbit (Spike 1 M1, plan G-0022 part B1)
//!
//! **What it's for.** Our planet is a ring seen flat (`space/ring.rs`). Rapier knows nothing about rings: it moves
//! pieces in straight lines over a flat strip. Two ring effects have to be added by hand, or nothing ever orbits:
//! - **the ring push**: going sideways fast pushes a piece up by L² ÷ r³ (L = vx × r² ÷ R its angular momentum per
//!   unit mass, vx its speed over the ground, r its distance from the planet's middle, R the ring's radius). It's what
//!   holds an orbit up;
//! - **climbing slows you sideways** (and falling speeds you up): a coasting piece keeps L, so when its height
//!   changes its ground speed changes by (r_before ÷ r_after)².
//!
//! ```text
//!   force pass (physics.rs apply_forces), every awake piece, beside its weight:
//!     L = vx × r² ÷ R, read off the body now
//!     ring push = mass × L² ÷ r³, UP (r measured a little ahead, like the weight: "WHY a look-ahead" below)
//!     "scaled" sideways push: a ship's thrust counts only R ÷ r of itself sideways (setting space.sideways_push)
//!     air drag below the edge of space (C2); a ship and the crates in its hold share ONE drag (run 3, `DragGroups`)
//!   before every further substep (physics.rs step_in): weight and ring push again, at the piece's new height
//!   Rapier steps (1–4 substeps)
//!   once after the substeps: vx = vx × (r_before ÷ r_after)²   (in f64, written back without waking it)
//! ```
//!
//! WHY a ratio and not a stored angular momentum per piece (the plan's first design, and experiment 1's): both keep L
//! in maths, but a stored L is a second copy of every piece's velocity that thrust, drag, contacts and the top-speed
//! clamp would all have to keep in step by hand, and a save would have to carry. The ratio reads L off the body each
//! tick (whatever changed vx is already in it), so nothing is kept between ticks and nothing is saved (outside review
//! P-02). Its cost: Rapier keeps speeds in 32-bit floats, so L is rounded once a tick; B1's ten-orbit test measures it.
//!
//! WHY the forces are worked out again every substep (found by B1's test): with the ratio alone (L kept to
//! 0.00003%), the orbit still drifted 2.24% in ten laps while weight and ring push were worked out once a tick and
//! held for all the substeps. Holding a pull fixed while the piece moves under it makes Rapier's substeps gain a little
//! energy on every lap. Worked out again before each substep, the drift fell to 0.78%. Only a change is added, so with
//! constant gravity and no ring push the body's force stays the same bits, and Spike 0's results stay the same.
//!
//! WHY a look-ahead (the last 0.78%): inside one `world.step()` Rapier still takes 4 small steps (its
//! `num_solver_iterations`) with the pull held fixed. A pull measured where the piece is at the START of those small
//! steps gains energy; measured 3/8 of the way through (dt × (k − 1) ÷ 2k for k small steps, along the piece's
//! vertical speed) the gain cancels: for a pull that grows or shrinks steadily with height, each step then keeps the
//! "area" of its motion exactly, which is what keeps an orbit's size from creeping. Measured: 0.010% in ten laps,
//! mean lap 24.587 s (Kepler 24.59). `pull_y_px` and `look_ahead_s` below; both the weight and the ring push use it.
//! With constant gravity the height doesn't matter, so this too leaves Spike 0's results bit for bit the same.
//!
//! Both ring effects use the SAME r = R + h (h above the average ground), never below R: below the average ground the
//! ring is flat, so the ratio there is 1 and only the ring push (vx² ÷ R up) is felt. The ratio is applied before the
//! next tick's top-speed clamp. Sleeping and frozen pieces are skipped. Orbit maths off (`space.orbit_maths`): no
//! ring push, no ratio, and pieces fly exactly as in Spike 0.
//!
//! **The bend.** Both effects (and a push counted "scaled") change a ship's speed without anything touching it: they only
//! bend its path round the planet, and whatever is aboard is bent along in the same way. Their sum for the tick is kept
//! apart ([`Physics::path_bend_dv`]), so what's aboard isn't told it was pushed (`place.rs`, `Frame::felt_push`).
//!
//! A child of `physics.rs` (like `forces.rs`); the hooks there are a field, one call in the force pass, one before
//! each further substep and one after the substeps.

use super::{PX_PER_M, Physics};
use crate::space::flight_model::{self, Flight, FlightRule};
use crate::space::{Air, Ring};
use rapier2d::prelude::*;
use sa_net::FlightModel;
use std::collections::BTreeMap;

/// The ring rule for this step (set by `crumble.rs` from the tuning every tick; None = orbit maths off).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingRule {
    /// The planet's ring and gravity (`Tuning::ring`).
    pub ring: Ring,
    /// A sideways push (a ship's thrust) changes the ground speed by push × R ÷ r (true, "scaled", energy-consistent)
    /// or by the full push (false, "raw", as plain Rapier would).
    pub scaled: bool,
}

/// One awake piece during this step: what the force pass gave it, so later substeps can update it.
#[derive(Clone, Copy, Debug)]
struct Stepping {
    id: u32,
    /// Its distance from the planet's middle when the step started (px), for the ratio.
    r_before: f64,
    /// Its angular momentum per unit mass when the step started (px²/s; 0 with orbit maths off).
    l: f64,
    /// The upward force the pass gave it last (weight + ring push; Rapier's units and sign: N, y up).
    fy: f32,
    /// Flight track (G-0027 A): what the flight model does to it this step (ships above the edge of space only).
    flight: Flight,
}

/// One stepped piece's changes of speed this tick that nothing touching it made (px/s, y down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TickDv {
    /// Everything but contacts and gravity (`RingPass::expected`).
    all: (f64, f64),
    /// The ring rule's own part: how much its path round the planet was bent ("The bend" in the file header).
    bend: (f64, f64),
}

/// What the ring pass needs during one step. Nothing is kept from one tick to the next.
#[derive(Clone, Debug, Default)]
pub(crate) struct RingPass {
    rule: Option<RingRule>,
    /// How far ahead (s) along its vertical speed a body's pull is measured this step (see `pull_y_px`).
    pub(super) ahead_s: f64,
    /// Every awake dynamic piece the force pass looked at this step, in piece order.
    stepping: Vec<Stepping>,
    /// Pushes noted this tick by `drive_piece` (px/s², y down), by piece.
    pushes: BTreeMap<u32, (f64, f64)>,
    /// Spike 1 M1 (C2): the air (None = no air drag) and which pieces feel it on their own (`space.drag_on`: true =
    /// every piece, false = ships only).
    air: Option<Air>,
    drag_every_piece: bool,
    /// Run 3 (Q-0025's topple): each ship with the crates in its hold, slowed by the air as ONE (see `DragGroups`).
    drag_groups: DragGroups,
    /// This step's shared drag (px/s², y down) for every awake ship and its crates, worked out before the force pass
    /// (`plan_group_drag`).
    group_drag: BTreeMap<u32, (f64, f64)>,
    /// The tick's length (s), for the expected changes below.
    tick_dt: f64,
    /// The length (s) of the substeps being run (the whole tick, or a share of it), for the bend below.
    pub(super) sub_dt: f64,
    /// Spike 1 M1 (C3, V-0012 #9): each stepped piece's change of speed this tick from everything that ISN'T a
    /// contact and isn't gravity (px/s, y down): the ring push, the ratio, air drag, a ship's push. The landing check
    /// (`crumble/settle.rs`) takes it away before reading a hit, so none of these chips rock. With each, the bend.
    expected: BTreeMap<u32, TickDv>,
    /// Flight track (G-0027 A): the flight model for the next steps (None before the first `set_flight`: m1a).
    flight: Option<FlightRule>,
    /// This step's ships (and the crates in their holds) the flight model changes; every other piece is Normal.
    flights: BTreeMap<u32, Flight>,
    /// The model of the last step, to wake every ship once when it changes (`space/flight_model.rs` says why).
    last_model: FlightModel,
}

impl RingPass {
    /// Note the push `drive_piece` gives piece `id` this tick (px/s², y down), so the force pass can count its sideways
    /// part "scaled" and the landing check knows it isn't a hit.
    pub(crate) fn note_push(&mut self, id: u32, push: (f64, f64)) {
        self.pushes.insert(id, push);
    }

    /// Flight track (G-0027 D): add to the push noted for piece `id` this tick (the landing helpers' lift, on top of
    /// its drive's push).
    pub(crate) fn add_push(&mut self, id: u32, push: (f64, f64)) {
        let p = self.pushes.entry(id).or_default();
        *p = (p.0 + push.0, p.1 + push.1);
    }

    /// The start of a step of `dt` s: forget last tick's expected changes.
    pub(crate) fn begin_step(&mut self, dt: f64) {
        self.tick_dt = dt;
        self.expected.clear();
    }

    /// The force pass's part for one dynamic piece, after its `weight_y` (N, y up) was added: the ring push up, the
    /// scaled sideways push and the air's drag, what later substeps need, and the change of speed all that should
    /// make (`expected`). Asleep: skipped.
    pub(crate) fn before_step(
        &mut self,
        id: u32,
        body: &mut RigidBody,
        weight_y: f32,
        colliders: &ColliderSet,
    ) {
        if body.is_sleeping() {
            return;
        }
        let dt = self.tick_dt;
        let flight = self.flight_of(id); // flight track (G-0027 A): Normal for everything but ships in space
        let mut s = Stepping {
            id,
            r_before: 0.0,
            l: 0.0,
            fy: weight_y,
            flight,
        };
        let pushed = self.pushes.get(&id).copied().unwrap_or((0.0, 0.0));
        let mut side_share = 1.0; // how much of a sideways push counts (R ÷ r when "scaled")
        let mut expect = (0.0, 0.0);
        let mut bend = (0.0, 0.0);
        // m1b (hover): no ring push and no orbit maths at all for this ship, as with orbit maths off.
        let rule = self.rule.filter(|_| flight != Flight::NoWeight);
        if let Some(rule) = rule {
            let ring = rule.ring;
            let h_now = ring.height(-(body.translation().y as f64) * PX_PER_M);
            let vx = body.linvel().x as f64 * PX_PER_M;
            (s.r_before, s.l) = (ring.radius(h_now), ring.l_of(h_now, vx));
            let h = ring.height(pull_y_px(body, self.ahead_s)); // the ring push, like the weight, a little ahead
            // WHY a correction, not a new push: `drive_piece` already gave the full push; scaled, only R ÷ r of its
            // sideways part should count, so take the rest away.
            if rule.scaled && pushed.0 != 0.0 {
                side_share = ring.r / s.r_before;
                let side = pushed.0 * (side_share - 1.0);
                body.add_force(
                    Vector::new((side / PX_PER_M) as f32, 0.0) * body.mass(),
                    false,
                );
                bend.0 += side * dt;
            }
            let mut push_up = ring.ring_push(h, s.l);
            let mut up = Vector::new(0.0, (push_up / PX_PER_M) as f32) * body.mass();
            if flight == Flight::CapPush {
                // m1c (level hold): the push never beats the weight (`space/flight_model.rs`).
                up.y = flight_model::apply(flight, -weight_y as f64, up.y as f64).1 as f32;
                push_up = up.y as f64 / body.mass() as f64 * PX_PER_M;
            }
            body.add_force(up, false);
            s.fy = weight_y + up.y;
            expect.1 -= push_up * dt; // up is y−
            bend.1 -= push_up * self.sub_dt; // this substep's; `refresh` adds the later ones'
        }
        if flight == Flight::NoWeight {
            // m1b: the landing check adds a tick of gravity to every piece's free fall; this one had none.
            expect.1 -= self.missing_gravity(body) * dt;
        }
        expect.0 += pushed.0 * side_share * dt;
        expect.1 += pushed.1 * dt;
        let drag = self.drag_of(id, body, colliders);
        if drag != (0.0, 0.0) {
            let force = Vector::new((drag.0 / PX_PER_M) as f32, (-drag.1 / PX_PER_M) as f32);
            body.add_force(force * body.mass(), false);
            expect = (expect.0 + drag.0 * dt, expect.1 + drag.1 * dt);
        }
        self.expected.insert(id, TickDv { all: expect, bend });
        self.stepping.push(s);
    }

    /// The air's drag on piece `id` (px/s², y down) this tick, or none (no air, or it isn't one of the pieces that
    /// feel it). A ship and its crates get their group's shared drag (`plan_group_drag`); any other piece its own,
    /// with drag on every piece. See `space/air.rs`.
    fn drag_of(&self, id: u32, body: &RigidBody, colliders: &ColliderSet) -> (f64, f64) {
        let Some(air) = self.air else {
            return (0.0, 0.0);
        };
        if let Some(&shared) = self.group_drag.get(&id) {
            return shared;
        }
        if !self.drag_every_piece || self.drag_groups.member_of.contains_key(&id) {
            return (0.0, 0.0); // ships only; or a ship (or crate) whose group isn't stepping (its hull asleep)
        }
        own_drag(&air, body, colliders, body.mass() as f64, self.tick_dt)
    }

    /// Run 3 (Q-0025's topple), before the force pass: each awake ship's drag, shared with the crates in its hold.
    /// The air pushes on the hull (its speed, its width across the motion), but the push is spread over the hull's
    /// AND its crates' mass, and every one of them gets the same slowing (px/s²).
    ///
    /// WHY shared: with the drag on the hull alone, the hull was braked and its loose crate wasn't, so the crate
    /// pressed on the hold's floor (falling) or roof (coasting up) right of the ship's middle and turned it: a level
    /// ship falling 5 s through full air tipped 13° (`a_level_ship_falling_through_thick_air_stays_level`). Slowed
    /// together, the crate rests in the hold as it would with no air, and a level ship stays level. The total push is
    /// the same as before (the hull's), so a ship's terminal speed doesn't change.
    fn plan_group_drag(&mut self, bodies: &PieceBodies<'_>, colliders: &ColliderSet) {
        self.group_drag.clear();
        let Some(air) = self.air else {
            return;
        };
        for (&ship, crates) in &self.drag_groups.crates_of {
            let Some(hull) = bodies
                .get(ship)
                .filter(|b| b.is_dynamic() && !b.is_sleeping())
            else {
                continue;
            };
            let members: Vec<&RigidBody> = (crates.iter())
                .filter_map(|&c| bodies.get(c).filter(|b| b.is_dynamic()))
                .collect();
            let mass = hull.mass() as f64 + members.iter().map(|b| b.mass() as f64).sum::<f64>();
            let a = own_drag(&air, hull, colliders, mass, self.tick_dt);
            self.group_drag.insert(ship, a);
            for &c in crates {
                self.group_drag.insert(c, a);
            }
        }
    }

    /// Before a further substep: each stepping piece's weight (`weight_at(body)`, N, y up) and ring push at its height
    /// NOW; only the change from last time is added, so a pull that didn't change (constant gravity, no ring push)
    /// leaves the body's force exactly as it was.
    pub(crate) fn refresh(
        &mut self,
        bodies: &mut PieceBodies<'_>,
        weight_at: &dyn Fn(&RigidBody) -> f32,
    ) {
        for s in self.stepping.iter_mut() {
            if s.flight == Flight::NoWeight {
                continue; // m1b: no weight and no ring push, at any height (fy stays 0)
            }
            let Some(body) = bodies.body(s.id).filter(|b| b.is_dynamic()) else {
                continue;
            };
            let weight = weight_at(body);
            let mut fy = weight;
            if let Some(rule) = self.rule {
                let h = rule.ring.height(pull_y_px(body, self.ahead_s));
                let mut push =
                    Vector::new(0.0, (rule.ring.ring_push(h, s.l) / PX_PER_M) as f32) * body.mass();
                if s.flight == Flight::CapPush {
                    push.y = flight_model::apply(s.flight, -weight as f64, push.y as f64).1 as f32;
                }
                fy += push.y;
                if let Some(e) = self.expected.get_mut(&s.id) {
                    e.bend.1 -= push.y as f64 / body.mass() as f64 * PX_PER_M * self.sub_dt;
                }
            }
            if fy.to_bits() != s.fy.to_bits() {
                body.add_force(Vector::new(0.0, fy - s.fy), false);
                s.fy = fy;
            }
        }
    }

    /// After the substeps: every piece the force pass looked at keeps its angular momentum, so its ground speed
    /// becomes vx × (r_before ÷ r_after)², worked out in f64 and written back without waking it.
    pub(crate) fn after_step(&mut self, bodies: &mut PieceBodies<'_>) {
        self.pushes.clear();
        let stepping = std::mem::take(&mut self.stepping);
        let Some(rule) = self.rule else {
            return;
        };
        for s in stepping {
            if s.flight == Flight::NoWeight {
                continue; // m1b: straight flight, no "climbing slows you sideways"
            }
            let Some(body) = bodies.body(s.id).filter(|b| b.is_dynamic()) else {
                continue; // gone, or frozen by a safety net
            };
            let h = rule.ring.height(-(body.translation().y as f64) * PX_PER_M);
            let r = s.r_before / rule.ring.radius(h);
            let ratio = r * r;
            let v = body.linvel();
            let vx = (v.x as f64 * ratio) as f32;
            if vx.to_bits() != v.x.to_bits() {
                body.set_linvel(Vector::new(vx, v.y), false);
                // C3: the ratio's change of ground speed is expected too (not a hit).
                let e = self.expected.entry(s.id).or_default();
                let dv = (vx as f64 - v.x as f64) * PX_PER_M;
                e.all.0 += dv;
                e.bend.0 += dv;
            }
        }
    }

    /// Piece `id`'s change of speed this tick from everything but contacts and gravity (px/s, y down; see
    /// `expected`). (0, 0) for a piece that wasn't stepped (asleep, frozen) or had nothing but gravity.
    pub(crate) fn expected(&self, id: u32) -> (f64, f64) {
        self.expected.get(&id).map_or((0.0, 0.0), |e| e.all)
    }

    /// How much of piece `id`'s change of speed this tick was only its path bending round the planet (px/s, y down).
    fn bend(&self, id: u32) -> (f64, f64) {
        self.expected.get(&id).map_or((0.0, 0.0), |e| e.bend)
    }

    /// Spike 1 M3 (C3): add `dv` (px/s, y down) to piece `id`'s expected change this tick: water's push and drag
    /// (`physics/float.rs`), so they never read as a hit. Called after the force pass's `before_step`.
    pub(crate) fn add_expected(&mut self, id: u32, dv: (f64, f64)) {
        let e = &mut self.expected.entry(id).or_default().all;
        *e = (e.0 + dv.0, e.1 + dv.1);
    }

    /// Flight track (G-0027 A): what the flight model does to piece `id` this step (Normal unless it's a ship, or a
    /// crate in a ship's hold, above the edge of space with m1b or m1c).
    pub(crate) fn flight_of(&self, id: u32) -> Flight {
        self.flights.get(&id).copied().unwrap_or_default()
    }

    /// The weight the force pass gives piece `id` (N, y up): `weight` itself, or nothing for an m1b ship above the
    /// edge of space. Everything else gets `weight` back untouched (the same bits).
    pub(crate) fn flight_weight(&self, id: u32, weight: Vector) -> Vector {
        match self.flight_of(id) {
            Flight::NoWeight => Vector::ZERO,
            _ => weight,
        }
    }

    /// The gravity (px/s²) an m1b ship would have felt at its pull height this step: the landing check expects it,
    /// so it's taken off the ship's expected change (`before_step`).
    fn missing_gravity(&self, body: &RigidBody) -> f64 {
        (self.flight).map_or(0.0, |f| f.ring.gravity_at_y(pull_y_px(body, self.ahead_s)))
    }

    /// Flight track (G-0027 A), before the force pass: which ships (with the crates in their holds) the flight model
    /// changes this step, from each ship's height now (`space/flight_model.rs`: crates follow their ship). When the
    /// model changed since the last step, every ship and crate is woken once, so one that fell asleep weightless in
    /// space starts to fall again (gravity never wakes a body by itself).
    fn plan_flight(&mut self, bodies: &mut PieceBodies<'_>) {
        self.flights.clear();
        let Some(rule) = self.flight else {
            return;
        };
        let woken = rule.model != self.last_model;
        self.last_model = rule.model;
        for (&ship, crates) in &self.drag_groups.crates_of {
            let Some(hull) = bodies.body(ship).filter(|b| b.is_dynamic()) else {
                continue;
            };
            if woken {
                hull.wake_up(true);
            }
            let flight = rule.for_ship_at(-(hull.translation().y as f64) * PX_PER_M);
            for &id in std::iter::once(&ship).chain(crates) {
                if woken && let Some(c) = bodies.body(id) {
                    c.wake_up(true);
                }
                if flight != Flight::Normal {
                    self.flights.insert(id, flight);
                }
            }
        }
    }

    /// Each ship → the crates in its hold (the same groups the air slows together; `physics/cargo.rs` carries the
    /// crates when CCD holds their hull back).
    pub(super) fn holds(&self) -> &BTreeMap<u32, Vec<u32>> {
        &self.drag_groups.crates_of
    }
}

/// The air's own drag on one body (px/s², y down): its speed and its width across the motion, spread over `mass` kg
/// (its own mass, or a ship's and its crates' together). See `space/air.rs`.
fn own_drag(
    air: &Air,
    body: &RigidBody,
    colliders: &ColliderSet,
    mass: f64,
    dt: f64,
) -> (f64, f64) {
    let v = body.linvel();
    if v.x == 0.0 && v.y == 0.0 {
        return (0.0, 0.0);
    }
    let y = -(body.translation().y as f64) * PX_PER_M;
    let v_px = (v.x as f64 * PX_PER_M, -(v.y as f64) * PX_PER_M);
    air.drag(y, v_px, across_px(body, colliders), mass, dt)
}

/// Run 3 (Q-0025's topple): which pieces the air slows together: each ship with the loose crates in its hold
/// (`ship.rs` says which, every tick). See `RingPass::plan_group_drag` for why.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragGroups {
    /// Ship → the crates in its hold.
    pub crates_of: BTreeMap<u32, Vec<u32>>,
    /// Every ship and crate → its ship (so a member is never also slowed on its own).
    pub member_of: BTreeMap<u32, u32>,
}

impl DragGroups {
    /// The groups for these ships (ship id → its crates' ids).
    pub fn new(crates_of: BTreeMap<u32, Vec<u32>>) -> DragGroups {
        let mut member_of = BTreeMap::new();
        for (&ship, crates) in &crates_of {
            member_of.insert(ship, ship);
            for &c in crates {
                member_of.insert(c, ship);
            }
        }
        DragGroups {
            crates_of,
            member_of,
        }
    }
}

/// How wide (px) a body is ACROSS its motion: from its colliders' box in its own frame (w along its x, h along its
/// y) and the direction it moves in. Moving along its own y (a ship falling flat): w; along its own x: h.
fn across_px(body: &RigidBody, colliders: &ColliderSet) -> f64 {
    let mut lo = Vector::new(f32::MAX, f32::MAX);
    let mut hi = Vector::new(f32::MIN, f32::MIN);
    for ch in body.colliders() {
        let Some(c) = colliders.get(*ch) else {
            continue;
        };
        let local = c.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY);
        let a = c.shape().compute_aabb(&local);
        lo = lo.min(a.mins);
        hi = hi.max(a.maxs);
    }
    if lo.x > hi.x {
        return 0.0; // no collider
    }
    let (w, h) = ((hi.x - lo.x) as f64, (hi.y - lo.y) as f64);
    let v = body.linvel();
    let speed = v.length() as f64;
    let angle = body.rotation().angle() as f64;
    let (sin, cos) = angle.sin_cos();
    // The motion's direction in the body's own frame (turned back by its angle).
    let along_x = ((v.x as f64 * cos + v.y as f64 * sin) / speed).abs();
    let along_y = ((-v.x as f64 * sin + v.y as f64 * cos) / speed).abs();
    (w * along_y + h * along_x) * PX_PER_M
}

/// The piece bodies as the ring pass needs them during a step (a borrow of the physics world's pieces and bodies).
pub(crate) struct PieceBodies<'a> {
    pieces: &'a BTreeMap<u32, RigidBodyHandle>,
    bodies: &'a mut RigidBodySet,
}

impl PieceBodies<'_> {
    /// Piece `id`'s body, if it has one.
    fn body(&mut self, id: u32) -> Option<&mut RigidBody> {
        self.bodies.get_mut(*self.pieces.get(&id)?)
    }

    /// Piece `id`'s body, to read (run 3: the group drag pass).
    fn get(&self, id: u32) -> Option<&RigidBody> {
        self.bodies.get(*self.pieces.get(&id)?)
    }
}

impl Physics {
    /// The ring rule for the next steps (None = orbit maths off: pieces fly as in Spike 0). `crumble.rs` sets it from
    /// the tuning before every step.
    pub fn set_ring_rule(&mut self, rule: Option<RingRule>) {
        self.ring.rule = rule;
    }

    /// Spike 1 M1 (C2): the air for the next steps (None = no drag, Spike 0), whether every piece feels it on its own
    /// (false = ships only) and (run 3) each ship with its crates, slowed together. `crumble.rs` sets it from the
    /// tuning before every step.
    pub fn set_air(&mut self, air: Option<Air>, every_piece: bool, groups: DragGroups) {
        self.ring.air = air;
        self.ring.drag_every_piece = every_piece;
        self.ring.drag_groups = groups;
    }

    /// Run 3: the start of the force pass: every ship's drag shared with its crates (`RingPass::plan_group_drag`).
    pub(super) fn ring_plan_drag(&mut self) {
        let bodies = PieceBodies {
            pieces: &self.pieces,
            bodies: &mut self.world.bodies,
        };
        self.ring.plan_group_drag(&bodies, &self.world.colliders);
    }

    /// Flight track (G-0027 A): how ships fly above the edge of space in the next steps (`space/flight_model.rs`).
    /// `crumble.rs` sets it from the tuning before every step, after [`Physics::set_air`] (which says which pieces
    /// are ships).
    pub fn set_flight(&mut self, rule: FlightRule) {
        self.ring.flight = Some(rule);
    }

    /// Flight track (G-0027 A), the start of the force pass: which ships the flight model changes this step
    /// (`RingPass::plan_flight`).
    pub(super) fn ring_plan_flight(&mut self) {
        let mut bodies = PieceBodies {
            pieces: &self.pieces,
            bodies: &mut self.world.bodies,
        };
        self.ring.plan_flight(&mut bodies);
    }

    /// Spike 1 M1 (C3): piece `id`'s change of speed in the last step from everything but contacts and gravity (px/s,
    /// y down): the ring push and ratio, air drag, a ship's push. The landing check takes it away before reading a hit.
    pub fn expected_dv(&self, id: u32) -> (f64, f64) {
        self.ring.expected(id)
    }

    /// Piece `id`'s change of speed in the last step that only bent its path round the planet (px/s, y down): the ring
    /// push, the ratio and the "scaled" part of a sideways push. Everything aboard is bent along with it, so nothing
    /// aboard feels it. Exactly 0 with orbit maths off, and for a piece that wasn't stepped (asleep, frozen).
    pub fn path_bend_dv(&self, id: u32) -> (f64, f64) {
        self.ring.bend(id)
    }

    /// Spike 1 M1 (B3): the lost-above line's ceiling for a ridden ship: piece `id` is put back down to world height
    /// `y_px` (if it's above it) and its upward speed is removed; its sideways speed and spin stay, so the rider keeps
    /// control. Not woken: it's moving anyway.
    pub fn hold_under(&mut self, id: u32, y_px: f64) {
        let line = self.to_rapier(0.0, y_px).y;
        let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        else {
            return;
        };
        let at = rb.translation();
        if at.y > line {
            rb.set_translation(Vector::new(at.x, line), false);
        }
        let v = rb.linvel();
        rb.set_linvel(Vector::new(v.x, v.y.min(0.0)), false); // Rapier's y is up: no more climbing
    }

    /// Before each substep after the first (`step_in`): the height-dependent forces at each piece's new height (see
    /// the file header). `gravity_at(y)` is the one gravity function.
    pub(super) fn ring_refresh(&mut self, gravity_at: &dyn Fn(f64) -> f64) {
        let ahead = self.ring.ahead_s;
        let mut bodies = PieceBodies {
            pieces: &self.pieces,
            bodies: &mut self.world.bodies,
        };
        self.ring
            .refresh(&mut bodies, &|rb| weight_of(rb, gravity_at, ahead).y);
    }

    /// The ring pass's end of a step (called once after the substep loop, `step_in`).
    pub(super) fn ring_after_step(&mut self) {
        let mut bodies = PieceBodies {
            pieces: &self.pieces,
            bodies: &mut self.world.bodies,
        };
        self.ring.after_step(&mut bodies);
    }
}

/// A body's weight as a force (N, Rapier's y up): mass × `gravity_at(its pull height)`, exactly as Rapier's own
/// gravity works it out (the same f32 products in the same order, so the same pull gives the same bits).
pub(super) fn weight_of(rb: &RigidBody, gravity_at: &dyn Fn(f64) -> f64, ahead_s: f64) -> Vector {
    let g = Vector::new(0.0, -(gravity_at(pull_y_px(rb, ahead_s)) / PX_PER_M) as f32);
    g * rb.mass_properties().effective_mass() * rb.gravity_scale()
}

/// Where a body's pull is measured for one Rapier step (world y, px, down +): `ahead_s` seconds ahead along its
/// vertical speed (see "WHY a look-ahead" in the file header). With constant gravity the height doesn't matter, so
/// Spike 0's weights are the same bits.
pub(super) fn pull_y_px(rb: &RigidBody, ahead_s: f64) -> f64 {
    -(rb.translation().y as f64 + rb.linvel().y as f64 * ahead_s) * PX_PER_M
}

/// How far ahead (s) to measure the pull for a Rapier step of `dt` s split into `solver_steps` small steps:
/// dt × (k − 1) ÷ 2k (k = 4, Rapier's default: 3/8 of the step). See "WHY a look-ahead" in the file header.
pub(super) fn look_ahead_s(dt: f64, solver_steps: usize) -> f64 {
    let k = solver_steps.max(1) as f64;
    dt * (k - 1.0) / (2.0 * k)
}

#[cfg(test)]
mod tests;
