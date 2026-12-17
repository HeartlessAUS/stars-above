//! # Walking aboard, the server's side: who is aboard which ship, and moving them there and back (Spike 1 M3 B3)
//!
//! **What it's for.** `player/aboard.rs` holds the pure pieces (what a box meets in a ship's frame, the felt
//! acceleration, the handover's geometry). This file runs them in the server's tick:
//!
//! ```text
//!  tick ─► move_players_and_edit ─► step_player (here): aboard ship N? the controller on N's own cells (ShipTerrain),
//!     │                               the felt pull along the deck in `extra_accel`, into it as gravity; else as before
//!     │                          ─► edits see an aboard player at their world spot (`with_world_view`)
//!     ├─► crumble.step: Spike 1 player boxes (`player_boxes`, here): glide every substep, ignore the ship you're aboard
//!     │                 or the piece you stand on, and weigh on it (`physics/players.rs`)
//!     ├─► update_places (every ship's frame after the physics step)
//!     └─► floating_after_physics (here): each ship's felt acceleration, smoothed; then the handovers:
//!            on the planet, feet on ship N's hull or inside its outline  ──transfer──► aboard N
//!            aboard N, past its sides by the margin / above it by the reach / below it, with a free spot in the world
//!            below the edge of space  ──transfer + jump-off rule──► the planet   (else: stays aboard, counted)
//! ```
//!
//! Everything here runs only with `floating.model` = Spike 1 and `floating.aboard.frame` = the ship's own frame;
//! switching either off moves everyone aboard back to the planet at once (same spot, same world speed).

use super::FloatingState;
use crate::crumble::Crumble;
use crate::physics::{Physics, PlayerBox};
use crate::piece::Pose;
use crate::place::{Frame, Place, Places, transfer};
use crate::player::aboard::{
    Nearby, ShipMotion, ShipTerrain, felt_acceleration, has_left, should_board,
};
use crate::player::{PLAYER_H, PLAYER_W, Player, box_blocked, box_in_piece};
use crate::ship::to_world;
use crate::tuning::Tuning;
use crate::{Piece, Server, TICK_DT};
use sa_net::{AboardFrame, FloatingModel, JumpOff, PlayerInput};
use sa_save::{AboardPlayerSave, AboardSection};
use sa_world::{MaterialTable, World};
use std::collections::BTreeMap;

/// The most (px) a boarding player's box is lifted out of a ship's deck line (see `try_board`).
const BOARD_LIFT_PX: i64 = 2;

/// Work numbers for walking aboard (harness, F3 later).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AboardStats {
    /// Players aboard a ship right now.
    pub aboard: usize,
    /// Handovers so far: world → ship, ship → world.
    pub boarded: u64,
    pub left: u64,
    /// Times a player who had left a ship's outline had to stay aboard (no free spot in the world, or the ship above
    /// the edge of space).
    pub refused: u64,
    /// The biggest jump (px) in a player's world spot at a handover. A transfer keeps the spot, so this stays tiny.
    pub handover_jump_max_px: f64,
}

/// A ship's accelerations as a player aboard feels them: smoothed over `floating.aboard.feel_smoothing_s`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Felt {
    accel: (f64, f64),
    spin_accel: f64,
}

/// Is walking aboard on (Spike 1 model, ship's own frame)?
fn aboard_on(t: &Tuning) -> bool {
    t.floating.model == FloatingModel::Spike1 && t.floating.aboard.frame == AboardFrame::Ship
}

impl FloatingState {
    /// How ship `id` moves now as a player aboard feels it: its frame's angle and spin, and its smoothed accelerations.
    fn motion_of(&self, id: u32, frame: &Frame) -> ShipMotion {
        let felt = self.felt.get(&id).copied().unwrap_or_default();
        ShipMotion {
            angle: frame.pose.angle,
            spin: frame.spin,
            accel: felt.accel,
            spin_accel: felt.spin_accel,
        }
    }
}

/// One tick of movement for player `p` (from `move_players_and_edit`). Aboard a ship: on its own cells with the felt
/// acceleration (see the file header); on the planet: exactly as before, `Player::step_with`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_player(
    p: &mut Player,
    world: &mut World,
    crumble: &Crumble,
    floating: &FloatingState,
    table: &MaterialTable,
    input: &PlayerInput,
    t: &Tuning,
    others: &[(i64, i64)],
) {
    let Place::Ship(id) = p.place else {
        p.step_with(world, table, input, t, TICK_DT, others);
        return;
    };
    let (Some(piece), Some(frame)) = (crumble.pieces().get(&id), crumble.places().frame(id)) else {
        return; // its ship has just gone: the handover after the physics step moves them off it
    };
    let k = t.floating.aboard.feel.clamp(0.0, 100.0) / 100.0;
    let feet = (p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64);
    let g = t.gravity_px_at(frame.to_world(feet).1);
    let felt = felt_acceleration(&floating.motion_of(id, frame), feet, (p.vx, p.vy), g, k);
    p.extra_accel = (felt.0, 0.0); // along the deck, before the speed step (`player.rs` step 0)
    let mut terrain = ShipTerrain {
        bitmap: &piece.bitmap,
        frame: *frame,
        world,
        others: nearby(crumble.pieces(), piece),
        down: felt.1,
    };
    p.step_on(&mut terrain, table, input, t, TICK_DT, others);
}

/// The pieces near ship `ship` (its bounds and 32 px round them), never the ship itself: what a player aboard can
/// bump into besides its cells (a crate in the hold, a piece falling onto the deck).
fn nearby<'a>(pieces: &'a BTreeMap<u32, Piece>, ship: &Piece) -> Vec<Nearby<'a>> {
    let (x0, y0, x1, y1) = ship.bounds();
    let near = |q: &Piece| {
        let (a0, b0, a1, b1) = q.bounds();
        a1 > x0 - 32 && a0 < x1 + 32 && b1 > y0 - 32 && b0 < y1 + 32
    };
    (pieces.values())
        .filter(|q| q.id != ship.id && near(q))
        .map(|q| Nearby {
            pose: q.pose,
            bitmap: &q.bitmap,
        })
        .collect()
}

/// Run `f` on player `p` as if they stood at their world spot on the planet (edits, saves: anything that measures a
/// player in world pixels), then put them back where they are. On the planet: just `f(p)`.
pub(crate) fn with_world_view<R>(
    p: &mut Player,
    places: &Places,
    f: impl FnOnce(&mut Player) -> R,
) -> R {
    if p.place == Place::Planet {
        return f(p);
    }
    let kept = (p.x, p.y, p.vx, p.vy, p.place);
    let s = p.world_state(places);
    (p.x, p.y, p.vx, p.vy, p.place) = (s.x, s.y, s.vx, s.vy, Place::Planet);
    let out = f(p);
    (p.x, p.y, p.vx, p.vy, p.place) = kept;
    out
}

/// The Spike 1 player boxes for this tick's physics step (B1, B2; called by `crumble.step` before the step). On the
/// planet: the box's whole pixels, standing on whichever piece is under the feet. Aboard ship N: where N's frame will
/// be when the step ends (its body's pose now, moved on by its speed for one tick), turned with it, ignoring N, and
/// standing on it while on the ground.
pub(crate) fn player_boxes(
    players: &[Player],
    places: &Places,
    pieces: &BTreeMap<u32, Piece>,
    physics: &Physics,
    t: &Tuning,
) -> Vec<PlayerBox> {
    let weight_kg = t.floating.aboard.player_weight * crate::physics::PLAYER_MASS_KG;
    let width = places.width();
    let (hw, hh) = (PLAYER_W as f64 / 2.0, PLAYER_H as f64);
    players
        .iter()
        .map(|p| match p.place {
            Place::Ship(id) => {
                let pose = predicted_pose(physics, pieces, id);
                let stands = p
                    .on_ground
                    .then(|| (id, to_world(pose, (p.x + hw, p.y + hh))));
                PlayerBox {
                    id: p.id,
                    centre: to_world(pose, (p.x + hw, p.y + hh / 2.0)),
                    angle: pose.angle,
                    ignore: [Some(id), None],
                    stands_on: stands,
                    weight_kg,
                }
            }
            Place::Planet => {
                let (x0, y0) = p.world_box(places);
                let under = p
                    .on_ground
                    .then(|| piece_under(pieces, x0, y0 + PLAYER_H, width));
                let under = under.flatten();
                PlayerBox {
                    id: p.id,
                    centre: (x0 as f64 + hw, y0 as f64 + hh / 2.0),
                    angle: 0.0,
                    ignore: [None, under],
                    stands_on: under.map(|id| (id, (x0 as f64 + hw, (y0 + PLAYER_H) as f64))),
                    weight_kg,
                }
            }
        })
        .collect()
}

/// Where ship `id`'s body will be when this tick's step ends: its pose now (a test path may just have placed it),
/// moved on by its speed and spin for one tick. Falls back to the piece's last pose.
fn predicted_pose(physics: &Physics, pieces: &BTreeMap<u32, Piece>, id: u32) -> Pose {
    let now = physics
        .piece_pose(id)
        .map(|(pose, _)| pose)
        .or_else(|| pieces.get(&id).map(|p| p.pose))
        .unwrap_or_default();
    match physics.piece_motion(id) {
        Some(m) => Pose {
            x: now.x + m.vx * TICK_DT,
            y: now.y + m.vy * TICK_DT,
            angle: now.angle + m.spin * TICK_DT,
        },
        None => now,
    }
}

/// The piece whose pixels fill most of world row `row` under a box whose left column is `x0` (x wrapped): what a
/// player on the planet stands on, if anything. Ties go to the lowest id (repeatable).
fn piece_under(pieces: &BTreeMap<u32, Piece>, x0: i64, row: i64, width: f64) -> Option<u32> {
    let w = width as i64;
    let mut best: Option<(usize, u32)> = None;
    for p in pieces.values() {
        let (_, py0, _, py1) = p.bounds();
        if row < py0 || row >= py1 {
            continue;
        }
        let n = (p.footprint.iter())
            .filter(|(fx, fy)| *fy == row && (fx - x0).rem_euclid(w) < PLAYER_W)
            .count();
        if n > 0 && best.is_none_or(|(b, _)| n > b) {
            best = Some((n, p.id));
        }
    }
    best.map(|(_, id)| id)
}

impl Server {
    /// Spike 1 M3 (B3), after the physics step and `update_places`: every ship's felt acceleration (smoothed), then
    /// the handovers between the planet and the ships (see the file header).
    pub(crate) fn floating_after_physics(&mut self) {
        if self.tuning.floating.model == FloatingModel::Spike0
            && self.players.iter().all(|p| p.place == Place::Planet)
        {
            return; // Spike 0: nothing M3 adds runs (and nobody is aboard)
        }
        self.smooth_felt();
        let on = aboard_on(&self.tuning);
        for i in 0..self.players.len() {
            match self.players[i].place {
                Place::Planet if on => self.try_board(i),
                Place::Ship(id) => self.try_leave(i, id, !on),
                Place::Planet => {}
            }
        }
        let places = self.crumble.places();
        self.floating.last_frames = places.frames().map(|(id, f)| (id, *f)).collect();
        self.floating.stats.aboard = (self.players.iter())
            .filter(|p| p.place != Place::Planet)
            .count();
    }

    /// Each ship's accelerations, smoothed over `floating.aboard.feel_smoothing_s` (see `AboardTuning`'s WHY): an
    /// average that keeps the whole change of speed but spreads a one-tick jolt. 0 s = this tick's, as measured.
    fn smooth_felt(&mut self) {
        let tau = self.tuning.floating.aboard.feel_smoothing_s;
        let share = if tau > 0.0 {
            (TICK_DT / tau).min(1.0)
        } else {
            1.0
        };
        let mut next = BTreeMap::new();
        for (id, f) in self.crumble.places().frames() {
            let old = self.floating.felt.get(&id).copied().unwrap_or_default();
            let felt = Felt {
                accel: (
                    old.accel.0 + (f.acceleration.0 - old.accel.0) * share,
                    old.accel.1 + (f.acceleration.1 - old.accel.1) * share,
                ),
                spin_accel: old.spin_accel + (f.spin_acceleration - old.spin_accel) * share,
            };
            next.insert(id, felt);
        }
        self.floating.felt = next;
    }

    /// Player `i`, on the planet: aboard the first ship (lowest id) whose hull their feet stand on, or whose outline
    /// they're inside with room among its cells. WHY the lift: on a tilted deck the world's pixel staircase can put
    /// the feet up to a pixel or so into the ship's straight deck line; the box is lifted out (at most
    /// [`BOARD_LIFT_PX`], counted in `handover_jump_max_px`) rather than refused.
    fn try_board(&mut self, i: usize) {
        let places = self.crumble.places();
        let (x, y) = self.players[i].world_pos(places);
        let feet_w = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64);
        let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
        let ship = places.frames().find_map(|(id, f)| {
            let bitmap = &self.crumble.pieces().get(&id)?.bitmap;
            let (u, v) = f.to_local(feet_w, places.width());
            let far = u.abs() > bitmap.w as f64 + 32.0 || v.abs() > bitmap.h as f64 + 32.0;
            if far {
                return None;
            }
            let lift = (0..=BOARD_LIFT_PX)
                .map(|l| l as f64)
                .find(|l| should_board(bitmap, u - w / 2.0, v - h - l))?;
            Some((id, lift))
        });
        let Some((id, lift)) = ship else {
            return;
        };
        let before = self.players[i].world_pos(places);
        let p = &mut self.players[i];
        transfer(p, Place::Ship(id), places);
        p.y -= lift;
        self.floating.stats.boarded += 1;
        self.note_handover_jump(i, before);
    }

    /// Player `i`, aboard ship `id`: back to the planet if they've left its outline (or `forced`: the setting went
    /// off, or the ship is gone) and there's a free spot below the edge of space; otherwise they stay aboard.
    fn try_leave(&mut self, i: usize, id: u32, forced: bool) {
        let mut places = self.crumble.places().clone();
        let gone = places.frame(id).is_none();
        if gone {
            match self.floating.last_frames.get(&id) {
                Some(f) => places.set_frame(id, *f), // carried off where the ship last was
                None => {
                    self.players[i].place = Place::Planet; // no frame at all (shouldn't happen): leave as is
                    return;
                }
            }
        }
        let a = self.tuning.floating.aboard;
        let p = &self.players[i];
        let left = match self.crumble.pieces().get(&id) {
            Some(piece) => has_left(
                &piece.bitmap,
                p.x,
                p.y,
                a.leave_margin_px as f64,
                a.air_reach_px as f64,
            ),
            None => true,
        };
        if !(left || forced || gone) {
            return;
        }
        let spot = p.world_pos(&places);
        if !forced && !gone && !self.free_in_world(spot) {
            self.floating.stats.refused += 1;
            return;
        }
        self.leave_place(i, id, &places);
    }

    /// Is a player box with its top-left at world `spot` free (no rock, no piece) and below the edge of space?
    fn free_in_world(&self, spot: (f64, f64)) -> bool {
        let mask = self.crumble.mask();
        self.tuning.can_leave_at(spot.1)
            && !box_blocked(&self.world, spot.0, spot.1)
            && !box_in_piece(&mask, spot.0, spot.1)
    }

    /// Move player `i` off ship `id` onto the planet: same world spot and speed, then the jump-off rule takes away
    /// what they don't keep of the ship's own speed there (`floating.aboard.jump_off`).
    fn leave_place(&mut self, i: usize, id: u32, places: &Places) {
        let jump_off = self.tuning.floating.aboard.jump_off;
        let p = &mut self.players[i];
        let before = p.world_pos(places);
        let middle = (p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64 / 2.0);
        let ship_v =
            (places.frame(id)).map_or((0.0, 0.0), |f| f.velocity_to_world(middle, (0.0, 0.0)));
        transfer(p, Place::Planet, places);
        match jump_off {
            JumpOff::Keep => {}
            JumpOff::UpOnly => (p.vx, p.vy) = (p.vx - ship_v.0, p.vy - ship_v.1.max(0.0)),
            JumpOff::Nothing => (p.vx, p.vy) = (p.vx - ship_v.0, p.vy - ship_v.1),
        }
        p.extra_accel = (0.0, 0.0); // the deck's pull stays with the deck
        self.floating.stats.left += 1;
        self.note_handover_jump(i, before);
    }

    /// Note how far player `i`'s world spot moved at a handover (from `before`), the short way round the planet.
    fn note_handover_jump(&mut self, i: usize, before: (f64, f64)) {
        let places = self.crumble.places();
        let now = self.players[i].world_pos(places);
        let w = places.width();
        let dx = (now.0 - before.0).rem_euclid(w);
        let jump = dx.min(w - dx).hypot(now.1 - before.1);
        let st = &mut self.floating.stats;
        st.handover_jump_max_px = st.handover_jump_max_px.max(jump);
    }

    /// Walking aboard's work numbers (harness `HandoverJump`, `AboardShare`).
    pub fn aboard_stats(&self) -> AboardStats {
        self.floating.stats
    }

    /// Where player `id` is: on the planet or aboard a ship (None: no such player). For tests and the harness.
    pub fn player_place(&self, id: u32) -> Option<Place> {
        self.players.iter().find(|p| p.id == id).map(|p| p.place)
    }

    /// The save's `aboard` section (Spike 1 M3, `sa_save/src/aboard.rs`): every player aboard a ship in its frame,
    /// and each ship's smoothed felt acceleration. Empty (so not written) when nobody is aboard.
    pub(crate) fn aboard_to_save(&self) -> AboardSection {
        let players: Vec<AboardPlayerSave> = (self.players.iter())
            .filter_map(|p| match p.place {
                Place::Ship(ship) => Some(AboardPlayerSave {
                    id: p.id,
                    ship,
                    x: p.x,
                    y: p.y,
                    vx: p.vx,
                    vy: p.vy,
                    extra_accel: p.extra_accel,
                }),
                Place::Planet => None,
            })
            .collect();
        if players.is_empty() {
            return AboardSection::default(); // nobody aboard: the felt numbers are worked out afresh, as before
        }
        let felt = (self.floating.felt.iter())
            .map(|(&id, f)| (id, f.accel.0, f.accel.1, f.spin_accel))
            .collect();
        AboardSection { players, felt }
    }

    /// After a load (pieces and ships restored): put players back aboard as `aboard` says (their `players` record
    /// held their world spot), and the ships' felt accelerations. Every ship's frame is measured from the restored
    /// pieces first, so a player aboard has one on the first tick. A player whose ship is gone stays on the planet
    /// at their world spot (with a warning).
    pub(crate) fn aboard_from_save(&mut self, aboard: &AboardSection, warnings: &mut Vec<String>) {
        if aboard.is_empty() {
            return;
        }
        // Which pieces are ships (`ship.rs` tells the crumble layer this every tick before the step, crates included;
        // a fresh load hasn't had one yet), then every ship's frame from the restored pieces.
        let groups = self.ships().iter().map(|s| (s.id, Vec::new())).collect();
        self.crumble.set_ships(groups);
        self.crumble.update_places(TICK_DT);
        for a in &aboard.players {
            let ship_there = self.crumble.places().frame(a.ship).is_some();
            let Some(p) = self.players.iter_mut().find(|p| p.id == a.id) else {
                continue;
            };
            if !ship_there {
                warnings.push(format!(
                    "player {} was aboard a ship that isn't in the save",
                    a.id
                ));
                continue;
            }
            (p.place, p.x, p.y, p.vx, p.vy) = (Place::Ship(a.ship), a.x, a.y, a.vx, a.vy);
            p.extra_accel = a.extra_accel;
        }
        self.floating.felt = (aboard.felt.iter())
            .map(|&(id, x, y, spin)| {
                let f = Felt {
                    accel: (x, y),
                    spin_accel: spin,
                };
                (id, f)
            })
            .collect();
        let places = self.crumble.places();
        self.floating.last_frames = places.frames().map(|(id, f)| (id, *f)).collect();
    }
}

/// Player `p` as the `players` section saves it: aboard a ship, a copy standing on the planet at their world spot
/// with their world speed (`transfer`), so a game that ignores the `aboard` section still finds them in the right
/// place; on the planet, `p` itself.
pub(crate) fn world_copy(p: &Player, places: &Places) -> Player {
    let mut q = p.clone();
    transfer(&mut q, Place::Planet, places);
    q
}
