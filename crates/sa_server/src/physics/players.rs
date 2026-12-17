//! # Player boxes in the physics world, the Spike 1 way (M3 slice B: B1 and B2; outside review PH-02)
//!
//! **What it's for.** Every walking player has a box in Rapier (10 × 22 px) so falling pieces stop on them instead of
//! passing through. Rapier doesn't move it: `player.rs` does, and the box is told where the player went. Until M3 the
//! box was told once a tick (`Physics::set_players`, kept for the ⚠ Spike 0 model), which had two faults:
//! - **The kick (PH-02 item 3).** A tick's physics can be split into substeps (fast pieces anywhere). The box was told
//!   its whole tick's move at once, so it covered it in the FIRST substep, at n times its real speed, and stood still
//!   for the rest: a crate beside a walking player was shoved n times harder whenever something unrelated fell fast.
//! - **The lost target (PH-02 item 4).** Moving the seam window (`keep_seam_clear`, after the boxes were told) put the
//!   box back where it was, so for that tick it didn't move at all.
//!
//! Now ([`Physics::set_player_boxes`]) each box remembers where it should END the tick (its middle, in world pixels,
//! and its turn), and the step moves it there a fraction at a time, one fraction per substep, worked out in Rapier's
//! frame only when the step starts (after any seam move):
//!
//! ```text
//!  crumble.step ── set_player_boxes(targets) ── keep_seam_clear (may move the seam) ── step_in:
//!     substep k of n:  box ─► start + (target − start) × (k + 1) ÷ n     (turn the same way), then Rapier's step
//! ```
//!
//! WHY a target in world pixels, not in Rapier's metres: Rapier's x depends on where the seam is, and the seam can move
//! between telling and stepping; world pixels don't.
//!
//! A child of `physics.rs` (like `cargo.rs` and `forces.rs`), so it can see the body handles; its hooks there are one
//! field and two calls in the substep loop.

use super::{PX_PER_M, Physics, TELEPORT_PX};
use rapier2d::prelude::*;
use std::collections::BTreeMap;

/// What a player weighs on what they stand on, kg: their 10 × 22 px box full of water. WHY water: a body is about as
/// dense as water; and with `MASS_PER_DENSITY` (`crumble.rs`: 4 kg per m² per unit of density, so an 8 × 8 px block
/// of water weighs 1 kg) a 220 px box of it is 220 ÷ 64 = 3.4375 kg. Only the weight is added, as a force at the
/// feet: the player's inertia isn't (they aren't a Rapier body).
pub const PLAYER_MASS_KG: f64 = (crate::PLAYER_W * crate::PLAYER_H) as f64 / 64.0;

/// One player's box for the coming physics step (built by the server from each player; see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerBox {
    /// The player's id.
    pub id: u32,
    /// Where the box's middle should be when this tick's step ends (world pixels, x wrapped or not).
    pub centre: (f64, f64),
    /// How far the box is turned (radians, clockwise on screen like a piece's pose): an aboard player's box turns
    /// with the deck; 0 for everyone on the planet.
    pub angle: f64,
    /// B2: the pieces this box never touches in Rapier: the ship the player is aboard and the piece they stand on.
    /// (Other pieces, a crate in the hold say, still bump into it.)
    pub ignore: [Option<u32>; 2],
    /// B2: standing on piece `.0`, feet at world point `.1`: the player's weight pushes down there.
    pub stands_on: Option<(u32, (f64, f64))>,
    /// B2: how heavy the player is on what they stand on (kg; `aboard.player_weight` × [`PLAYER_MASS_KG`]).
    pub weight_kg: f64,
}

/// What the step needs to know about one box (kept from `set_player_boxes` to the step).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BoxPlan {
    /// The box (its target).
    pub(super) wanted: PlayerBox,
    /// True: move it a fraction per substep. False: it was just put there (new, or a jump), nothing to move.
    pub(super) glide: bool,
    /// Where it started this step in Rapier's frame, and its angle there (read at the first substep).
    start: Option<(Vector, f32)>,
}

/// Every box's plan for the coming step (empty when the Spike 0 way, `set_players`, told the boxes).
pub(super) type BoxPlans = BTreeMap<u32, BoxPlan>;

impl Physics {
    /// Tell the physics world where every player's box should be at the END of the coming step (see the file
    /// header). New players get a box, players who left lose theirs. A box further than anyone moves in a tick (or
    /// across the seam) jumps there at once instead of sweeping through whatever is between.
    pub fn set_player_boxes(&mut self, boxes: &[PlayerBox], w: f64, h: f64) {
        let old_stand: BTreeMap<u32, Option<u32>> = (self.box_plans.iter())
            .map(|(id, p)| (*id, p.wanted.stands_on.map(|s| s.0)))
            .collect();
        let gone: Vec<u32> = (self.players.keys())
            .filter(|id| !boxes.iter().any(|b| b.id == **id))
            .copied()
            .collect();
        for id in gone {
            if let Some(handle) = self.players.remove(&id) {
                self.world.remove_body(handle);
            }
        }
        self.box_plans.clear();
        for b in boxes {
            let glide = self.place_box(b, w, h);
            self.filter_contacts_of(b);
            if let Some((piece, _)) = b.stands_on
                && old_stand.get(&b.id) != Some(&Some(piece))
            {
                self.wake_piece(piece); // someone landed on it: it may move (their weight keeps it no longer awake)
            }
            let plan = BoxPlan {
                wanted: *b,
                glide,
                start: None,
            };
            self.box_plans.insert(b.id, plan);
        }
    }

    /// B2: switch Rapier's contact filter on for box `b`'s collider when it ignores something, off when not. WHY only
    /// then: a collider without it has every contact worked out exactly as before M3.
    fn filter_contacts_of(&mut self, b: &PlayerBox) {
        let hooks = if b.ignore.iter().any(Option::is_some) {
            ActiveHooks::FILTER_CONTACT_PAIRS
        } else {
            ActiveHooks::empty()
        };
        let Some(rb) = self
            .players
            .get(&b.id)
            .and_then(|h| self.world.bodies.get(*h))
        else {
            return;
        };
        for c in rb.colliders().to_vec() {
            if let Some(c) = self.world.colliders.get_mut(c)
                && c.active_hooks() != hooks
            {
                c.set_active_hooks(hooks);
            }
        }
    }

    /// Wake piece `id`'s body (a player just stood on it).
    fn wake_piece(&mut self, id: u32) {
        if let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        {
            rb.wake_up(true);
        }
    }

    /// One Rapier substep (`world.step()`), with the contact filter when any box ignores something (B2).
    pub(super) fn step_world(&mut self) {
        let drop: Vec<(ColliderHandle, [Option<RigidBodyHandle>; 2])> = (self.box_plans.values())
            .filter(|p| p.wanted.ignore.iter().any(Option::is_some))
            .filter_map(|p| {
                let rb = self.world.bodies.get(*self.players.get(&p.wanted.id)?)?;
                let body = |id: Option<u32>| id.and_then(|id| self.pieces.get(&id).copied());
                let ignore = [body(p.wanted.ignore[0]), body(p.wanted.ignore[1])];
                Some((*rb.colliders().first()?, ignore))
            })
            .collect();
        if drop.is_empty() {
            self.world.step();
        } else {
            self.world.step_with_events(&PlayerContacts { drop }, &());
        }
    }

    /// B2, the force pass's part for players: each player standing on a dynamic piece pushes down on it with their
    /// weight, `weight_kg` × the pull at their feet, AT their feet (off the middle it turns the piece too: a crew at
    /// one end lists a boat). Not woken: a resting piece stays asleep under a standing player.
    ///
    /// WHY the hit check (`crumble/settle.rs`, C3's expected change of speed) isn't told: the weight slows a piece by
    /// at most a player's weight × 1 tick (3.44 kg × 900 px/s² ÷ 60 ≈ 3 kg·m/s of "lost" momentum, far under the
    /// 150 kg·m/s a chip needs).
    pub(super) fn add_player_weights(&mut self, gravity_at: &dyn Fn(f64) -> f64) {
        let pushes: Vec<(u32, Vector, Vector)> = (self.box_plans.values())
            .filter(|p| p.wanted.weight_kg > 0.0)
            .filter_map(|p| {
                let (piece, feet) = p.wanted.stands_on?;
                let down = p.wanted.weight_kg * gravity_at(feet.1) / PX_PER_M; // N, y down
                let force = Vector::new(0.0, -(down as f32)); // Rapier's y is up
                Some((piece, force, self.to_rapier(feet.0, feet.1)))
            })
            .collect();
        for (piece, force, at) in pushes {
            if let Some(rb) = self
                .pieces
                .get(&piece)
                .and_then(|h| self.world.bodies.get_mut(*h))
                && rb.is_dynamic()
            {
                rb.add_force_at_point(force, at, false);
            }
        }
    }

    /// Put box `b` in the physics world: a new box straight at its target; an existing one further away than anyone
    /// moves in a tick (or across the seam) jumped there. Returns true if it still has to glide there in the step.
    fn place_box(&mut self, b: &PlayerBox, w: f64, h: f64) -> bool {
        let at = self.to_rapier(b.centre.0, b.centre.1);
        let turn = rapier_rotation(b.angle);
        let half_width = self.width_m() / 2.0;
        let teleport_m = (TELEPORT_PX / PX_PER_M) as f32;
        let Some(rb) = (self.players.get(&b.id)).and_then(|h| self.world.bodies.get_mut(*h)) else {
            let body = RigidBodyBuilder::kinematic_position_based()
                .translation(at)
                .rotation(-b.angle as f32);
            // No friction: a piece landing on a player slides off as they walk away (as `set_players`).
            let shape =
                ColliderBuilder::cuboid((w / 2.0 / PX_PER_M) as f32, (h / 2.0 / PX_PER_M) as f32)
                    .friction(0.0);
            let (handle, _) = self.world.insert(body, shape);
            self.players.insert(b.id, handle);
            return false;
        };
        let gap = rb.translation() - at;
        if gap.x.abs() > half_width || gap.x.abs().max(gap.y.abs()) > teleport_m {
            // Walked across the seam, moved out of a piece, or stale: jump, don't sweep (as `set_players`).
            rb.set_translation(at, true);
            rb.set_rotation(turn, true);
            return false;
        }
        true
    }

    /// Before substep `k` of `n` (Spike 1 boxes only): each gliding box's next position, a `(k + 1) ÷ n` share of
    /// the way from where it started this step to its target (and its turn likewise). At `k` = 0 the start is read
    /// from the body: that is after any seam move, and the target is turned into Rapier's frame here, after it too.
    pub(super) fn glide_boxes(&mut self, k: u32, n: u32) {
        if self.box_plans.is_empty() {
            return; // the Spike 0 way told the boxes (`set_players`): nothing glides
        }
        let share = (k + 1) as f32 / n.max(1) as f32;
        let ids: Vec<u32> = self.box_plans.keys().copied().collect();
        for id in ids {
            let Some(plan) = self.box_plans.get(&id).copied().filter(|p| p.glide) else {
                continue;
            };
            let target = self.to_rapier(plan.wanted.centre.0, plan.wanted.centre.1);
            let Some(rb) = (self.players.get(&id)).and_then(|h| self.world.bodies.get_mut(*h))
            else {
                continue;
            };
            let (start, start_angle) = match plan.start {
                Some(s) if k > 0 => s,
                _ => (rb.translation(), rb.rotation().angle()),
            };
            let end_angle = -(plan.wanted.angle as f32);
            // WHY the last substep goes exactly to the target: start + (target − start) × 1 can be a rounding away from
            // it in f32, and with one substep that would move every box a hair from where it was before M3.
            let next = if k + 1 >= n {
                target
            } else {
                start + (target - start) * share
            };
            rb.set_next_kinematic_translation(next);
            if end_angle != 0.0 || start_angle != 0.0 {
                let angle = start_angle + short_turn(end_angle - start_angle) * share;
                rb.set_next_kinematic_rotation(Rotation::new(angle));
            }
            if let Some(p) = self.box_plans.get_mut(&id) {
                p.start = Some((start, start_angle));
            }
        }
    }

    /// Where player `id`'s box's middle is now, in world pixels (tests).
    #[cfg(test)]
    pub fn player_box_centre(&self, id: u32) -> Option<(f64, f64)> {
        let rb = self.world.bodies.get(*self.players.get(&id)?)?;
        Some(self.to_world(rb.translation()))
    }
}

/// Rapier's rotation for a turn of `angle` radians clockwise on screen (Rapier turns anticlockwise with y up).
pub(super) fn rapier_rotation(angle: f64) -> Rotation {
    Rotation::new(-(angle as f32))
}

/// B2's contact filter (outside review PH-02 item 1): Rapier asks it about every pair that touches a player box
/// whose collider has the filter switched on. It drops the pair when the other body is one that box ignores (the ship
/// the player is aboard, the piece they stand on); every other pair gets Rapier's own answer.
///
/// WHY `SolverFlags::default()` for the rest: that is exactly what Rapier 0.36.1 uses for a pair when no filter is
/// switched on (`narrow_phase/pair_update.rs`), and its "two bodies that aren't dynamic never touch" rule runs before
/// the filter, so it still applies. Checked: Rapier's CCD asks the same filter (`ccd/sweeps.rs`), so a fast ship
/// isn't stopped by the box of the player aboard it either.
struct PlayerContacts {
    /// Each filtered player box's collider, and the (up to two) bodies it ignores.
    drop: Vec<(ColliderHandle, [Option<RigidBodyHandle>; 2])>,
}

impl PhysicsHooks for PlayerContacts {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        for (collider, ignore) in &self.drop {
            let other = if c.collider1 == *collider {
                c.rigid_body2
            } else if c.collider2 == *collider {
                c.rigid_body1
            } else {
                continue;
            };
            if other.is_some() && ignore.contains(&other) {
                return None;
            }
        }
        Some(SolverFlags::default())
    }
}

/// A change of angle the short way round: into −π..π (a box turning from 179° to −179° turns 2°, not 358°).
fn short_turn(d: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (d + PI).rem_euclid(TAU) - PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::SeamBody;
    use crate::piece::{Bitmap, Pose as PiecePose};
    use sa_world::{Material, MaterialTable, World, WorldSize};

    const DT: f64 = 1.0 / 60.0;
    const G: f64 = 900.0;

    /// A planet `chunks_x` chunks round and 4 tall, air above row 192, stone below.
    fn ground(chunks_x: u32) -> World {
        let size = WorldSize {
            chunks_x,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 192..256 {
            for x in 0..size.width_px() {
                w.set(x, y, Material::Stone);
            }
        }
        w
    }

    /// A stone bitmap `w` × `h` px.
    fn stone(w: i64, h: i64) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                b.set(x, y, Material::Stone as u8);
            }
        }
        b
    }

    /// A box for player 0 with its top-left at (x, y), upright.
    fn box_at(x: f64, y: f64) -> PlayerBox {
        PlayerBox {
            id: 0,
            centre: (x + 5.0, y + 11.0),
            ..PlayerBox::default()
        }
    }

    /// PH-02's probe (outside review, `probes/PH/…physics.rs__mod_zz_ph.rs`), made a test: a 32 × 16 px stone body on
    /// the ground, pushed up at 1.3 × its weight for 60 ticks, alone or with a player standing on its top (the box put
    /// on the body's top every tick, as the server does). Returns the rise (px) and the body's mass (kg).
    fn lift(with_player: bool) -> (f64, f64) {
        use crate::physics::Drive;
        let w = ground(4);
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        p.add_piece(
            1,
            &stone(32, 16),
            PiecePose {
                x: 100.0,
                y: 184.0,
                angle: 0.0,
            },
            32,
            10.4,
        );
        let boxes = |p: &Physics| -> Vec<PlayerBox> {
            if !with_player {
                return Vec::new();
            }
            let top = p.piece_pose(1).unwrap().0.y - 8.0; // the body's top edge
            vec![PlayerBox {
                id: 0,
                centre: (100.0, top - 11.0),
                ignore: [Some(1), None],
                stands_on: Some((1, (100.0, top))),
                weight_kg: PLAYER_MASS_KG,
                ..PlayerBox::default()
            }]
        };
        for _ in 0..60 {
            let b = boxes(&p);
            p.set_player_boxes(&b, 10.0, 22.0);
            p.step(DT, G);
        }
        let start = p.piece_pose(1).unwrap().0.y;
        for _ in 0..60 {
            let b = boxes(&p);
            p.set_player_boxes(&b, 10.0, 22.0);
            let at = p.piece_pose(1).unwrap().0;
            p.drive_piece(
                1,
                Drive {
                    push: (0.0, -1.3 * G),
                    at: (at.x, at.y),
                    turn: 0.0,
                },
            );
            p.step(DT, G);
        }
        let end = p.piece_pose(1).unwrap().0.y;
        (start - end, p.piece_motion(1).unwrap().mass)
    }

    /// PH-02 (fail-first): standing on a body no longer pins it. Pushed up at 1.3 × its weight it rises as a body
    /// carrying the player's WEIGHT would: (1.3 m − m − m_player) g ÷ m, within 5% (the weight is a force; the
    /// player's inertia isn't added). Measured against the same body alone (whose push leaves 0.3 g), so the
    /// integration's own error cancels. Before: 0.34 px with the player, 134.14 alone.
    #[test]
    fn a_player_standing_on_a_body_weighs_on_it_instead_of_pinning_it() {
        let (alone, m) = lift(false);
        let (carrying, _) = lift(true);
        let expected = alone * (0.3 * m - PLAYER_MASS_KG) / (0.3 * m);
        eprintln!(
            "PH-02: alone {alone:.2} px, carrying {carrying:.2} px, expected {expected:.2} px ({m:.2} kg)"
        );
        assert!(alone > 100.0, "alone it rose {alone:.2} px");
        assert!(
            (carrying - expected).abs() <= 0.05 * expected,
            "with a player it rose {carrying:.2} px; a {m:.2} kg body carrying {PLAYER_MASS_KG} kg should rise \
             {expected:.2} px (alone: {alone:.2} px)"
        );
    }

    /// B2's edge case: the box ignores only what it's told to. A crate dropped on a player who stands on a DIFFERENT
    /// piece still stops on their head.
    #[test]
    fn other_pieces_still_stop_on_a_player() {
        let w = ground(4);
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let at = |x, y| PiecePose { x, y, angle: 0.0 };
        p.add_piece(1, &stone(32, 8), at(100.0, 188.0), 32, 10.4); // a slab on the ground (top at row 184)
        p.add_piece(2, &stone(16, 16), at(100.0, 100.0), 32, 10.4); // a crate above the player
        let b = PlayerBox {
            id: 0,
            centre: (100.0, 184.0 - 11.0),
            ignore: [Some(1), None],
            stands_on: Some((1, (100.0, 184.0))),
            weight_kg: PLAYER_MASS_KG,
            ..PlayerBox::default()
        };
        for _ in 0..90 {
            p.set_player_boxes(&[b], 10.0, 22.0);
            p.step(DT, G);
        }
        let (crate_pose, _) = p.piece_pose(2).unwrap();
        assert!(
            (crate_pose.y - (162.0 - 8.0)).abs() < 1.0,
            "the crate rests on the player's head (row 162): centre {}",
            crate_pose.y
        );
        let (slab, _) = p.piece_pose(1).unwrap();
        assert!((slab.y - 188.0).abs() < 0.5, "the slab stays put: {slab:?}");
    }

    /// A one-block crate resting on the ground just right of a player who walks into it at 120 px/s (2 px a tick)
    /// for 40 ticks, with `max_substeps` allowed; far away a block is held falling at 900 px/s, so the old rule (the
    /// fastest piece anywhere) splits every tick into 4 substeps when allowed. Returns the crate's fastest speed
    /// (px/s) and the most substeps any tick used.
    fn crate_kick(max_substeps: u32) -> (f64, u32) {
        let w = ground(16);
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        p.set_max_substeps(max_substeps);
        p.set_substeps_by_reach(false);
        let crate_at = PiecePose {
            x: 124.0,
            y: 188.0,
            angle: 0.0,
        };
        p.add_piece(1, &stone(8, 8), crate_at, 32, 10.4);
        let far = PiecePose {
            x: 700.0,
            y: 40.0,
            angle: 0.0,
        };
        p.add_piece(2, &stone(8, 8), far, 32, 10.4);
        let (mut fastest, mut most) = (0.0f64, 0);
        for i in 0..40 {
            p.place_piece(2, far, (0.0, 900.0, 0.0));
            p.set_player_boxes(&[box_at(100.0 + 2.0 * i as f64, 170.0)], 10.0, 22.0);
            p.step(DT, G);
            most = most.max(p.stats.substeps);
            let m = p.piece_motion(1).unwrap();
            fastest = fastest.max(m.vx.hypot(m.vy));
        }
        (fastest, most)
    }

    /// PH-02 item 3: the crate beside a walking player is pushed the same with 4 substeps as with 1 (its fastest
    /// speed within 10%), because the box now moves at its real speed in every substep.
    #[test]
    fn a_crate_beside_a_walking_player_moves_the_same_with_4_substeps() {
        let (one, n1) = crate_kick(1);
        let (four, n4) = crate_kick(4);
        assert_eq!((n1, n4), (1, 4), "the set-up really used 1 and 4 substeps");
        assert!(one > 60.0, "the walk pushed the crate: {one:.1} px/s");
        assert!(
            (four - one).abs() <= 0.1 * one,
            "crate's fastest speed with 4 substeps {four:.1} px/s vs 1 substep {one:.1} px/s"
        );
    }

    /// PH-02 item 4: a box told its target, then the seam moves across it before the step (the window keeps clear of
    /// a body near the seam): after the step the box is at its target, not where it was.
    #[test]
    fn the_box_follows_its_player_across_a_seam_move() {
        let w = ground(16);
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        p.set_player_boxes(&[box_at(100.0, 170.0)], 10.0, 22.0);
        p.step(DT, G);
        let seam_before = p.seam_col();
        let target = box_at(102.0, 170.0);
        p.set_player_boxes(&[target], 10.0, 22.0);
        // Something right at the seam (x 2..12) makes the window move; the walking box needs its room too.
        let bodies = [
            SeamBody {
                x0: 2.0,
                x1: 12.0,
                awake: true,
            },
            SeamBody {
                x0: 102.0,
                x1: 112.0,
                awake: true,
            },
        ];
        assert!(p.keep_seam_clear(&bodies, 32.0), "the seam moved");
        assert!(
            p.seam_col() * 64 > 112,
            "...past the box (it moved round the planet)"
        );
        assert_ne!(p.seam_col(), seam_before);
        p.step(DT, G);
        let (x, y) = p.player_box_centre(0).unwrap();
        let (dx, dy) = (x - target.centre.0, y - target.centre.1);
        assert!(
            dx.abs().max(dy.abs()) < 0.01,
            "box middle ({x:.3}, {y:.3}), wanted {:?}",
            target.centre
        );
    }
}
