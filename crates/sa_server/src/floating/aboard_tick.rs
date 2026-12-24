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
//!            (fix run 7, E-0032: or at an opening of one of N's rooms, from any side: a hole, a doorway)
//!            aboard N, past its sides by the margin / above it by the reach / below it, with a free spot in the world
//!            below the edge of space  ──transfer + jump-off rule──► the planet   (else: stays aboard, counted)
//! ```
//!
//! Everything here runs only with `floating.model` = Spike 1 and `floating.aboard.frame` = the ship's own frame;
//! switching either off moves everyone aboard back to the planet at once (same spot, same world speed).

use super::FloatingState;
use super::aboard_cargo::{AboardPush, RoomDrop};
use super::aboard_crumbs::{PushRule, push_crumbs_out};
use crate::crumble::Crumble;
use crate::physics::{Physics, PlayerBox};
use crate::piece::Pose;
use crate::place::{Frame, Place, Places, transfer};
use crate::player::aboard::{
    Nearby, ShipMotion, ShipTerrain, at_room_opening, felt_acceleration, has_left, should_board,
    world_box_corner,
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
    /// Fix run 1 (G-0031): times the test bench put player 0 on a deck (`PutOnDeck`, a teleport on purpose), so the
    /// detectors excuse that tick's jump as they excuse a handover's.
    pub put_on_deck: u64,
    /// Fix run 7 (E-0032): of `boarded`, the handovers through an opening of a room (a hole, a doorway), from any
    /// side, rather than by standing on the hull (the flight log notes them).
    pub through_opening: u64,
    /// Fix run 9 (E-0046/E-0052): the biggest handover jump (px) less the part a rule lifted on purpose beyond the
    /// deck's [`BOARD_LIFT_PX`] (the opening rule lifts a box under a ship's bottom edge up to `enter_reach_px` + 0.5
    /// px). This is what detector #5 judges against its 2 px; `handover_jump_max_px` stays the raw number for the log.
    pub handover_check_max_px: f64,
    /// Fix run 11 (E-0072): of `left`, the times a player who had left a ship's outline with their world spot blocked
    /// stepped off onto the nearest free spot (`floating.aboard.leave_search_px`; the flight log notes them).
    pub stepped_to_free: u64,
    /// Fix run 11 (E-0072): of `left`, the times a player far outside their ship's picture (`floating.aboard.lost_px`)
    /// with nowhere free near was put back on the planet anyway. Each one means something carried a player away from
    /// their ship: the flight log notes it, so a report shows it.
    pub lost_put_back: u64,
    /// Plan G-0045 slice 3: of `left`, the times the body a player stood aboard settled back into blocks (or went)
    /// under them, so they were handed back to the planet where they stood, in the same tick
    /// (`floating/aboard_bodies.rs`; the flight log notes them).
    pub body_gone: u64,
    /// Plan G-0045 slice 3: the biggest jump (px) in a player's world spot at one of those hand-backs (a transfer keeps
    /// the spot, so this stays 0; harness `BodyHandBack`).
    pub body_gone_jump_max_px: f64,
    /// Plan G-0045 slice 3: of `boarded`, the times the body walked aboard wasn't made as a ship (a raft, a chunk).
    pub boarded_bodies: u64,
    /// Plan G-0045 slice 3: of `left`, the times a body (not a ship) turned past `bodies.aboard_max_tilt_deg` threw
    /// its player off (`floating/aboard_bodies.rs`; the flight log notes them).
    pub tipped_off: u64,
    /// Fix run 15 (E-0084, `floating/aboard_crumbs.rs`): crumbs a ship's motion carried into a player aboard (above
    /// their feet) that were pushed out of the body, and those that had nowhere to go (the player was lifted).
    pub crumbs_pushed: u64,
    pub crumbs_stuck: u64,
}

/// A ship's accelerations as a player aboard feels them (`place.rs` `Frame::felt_push`, and its spin's): smoothed over
/// `floating.aboard.feel_smoothing_s`.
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
    /// Run 5a (design gap 8(3), `room_water.rs`): ship `id`'s smoothed acceleration (px/s², y down; 0 before it has
    /// one).
    pub(crate) fn felt_accel(&self, id: u32) -> (f64, f64) {
        self.felt.get(&id).map_or((0.0, 0.0), |f| f.accel)
    }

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
/// acceleration (see the file header); on the planet: exactly as before, `Player::step_with`. Returns what fix run
/// 15's crumb push did for a player aboard (nothing on the planet), with any crumbs it put into the ship's rooms.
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
) -> AboardPush {
    let Place::Ship(id) = p.place else {
        p.step_with(world, table, input, t, TICK_DT, others);
        return AboardPush::default();
    };
    let (Some(piece), Some(frame)) = (crumble.pieces().get(&id), crumble.places().frame(id)) else {
        return AboardPush::default(); // its ship has just gone: the handover after the physics step moves them off it
    };
    let k = t.floating.aboard.feel.clamp(0.0, 100.0) / 100.0;
    let feet = (p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64);
    let g = t.gravity_px_at(frame.to_world(feet).1);
    let felt = felt_acceleration(&floating.motion_of(id, frame), feet, (p.vx, p.vy), g, k);
    p.extra_accel = (felt.0, 0.0); // along the deck, before the speed step (`player.rs` step 0)
    // Fix run 3 (E-0008): the world water rules aboard see what they see on the planet: the fall counters round the
    // box (taken out of the player while the terrain borrows them, as `Player::step_with` does) and the pieces' mask.
    let pieces = p.pieces.clone();
    let falling = p.falling_near.take();
    let room_water = floating.room_water_cells(id); // run 4 (D5): swum in like any water
    let width = world.size().width_px() as f64;
    // Run 4 (E-0018): where the body was, for the push. Fix run 11: the box the world sees (`push_box_corner`).
    let push_box = |p: &Player| push_box_corner(frame, width, p.x, p.y, t);
    let start = push_box(p);
    // Fix run 15 (E-0084): crumbs the ship carried into the body go out of it before the controller's unstick looks.
    // Room cargo (plan G-0056, `aboard_cargo.rs`): with cargo on, a free pixel of this ship's rooms may take them.
    let drop = RoomDrop::of(id, piece, floating, t, world.size().width_px());
    let crumbs = push_crumbs_aboard(p, world, frame, t, others, drop);
    let mut terrain = ShipTerrain {
        bitmap: &piece.bitmap,
        frame: *frame,
        world,
        others: nearby(crumble.pieces(), piece),
        down: felt.1,
        water_near: crate::water_fall::Nearby {
            falling: falling.as_ref(),
            pieces: pieces.as_deref(),
            rule: crate::water_fall::FallRule::of(t), // fix run 3 (I-0144)
        },
        room_water: room_water.as_ref(),
        unstick_px: t.floating.aboard.unstick_px,
        unstick_world_up: t.floating.aboard.unstick_world_up, // fix run 11 (E-0072)
        unstick_not_into_hull: t.floating.aboard.unstick_not_into_hull, // fix run 15 (E-0084)
        // Room cargo slice 2 (plan G-0056): piles in the ship's rooms are ground (`cargo.stand`).
        cargo: t
            .cargo
            .stand_on()
            .then(|| floating.cargo_grid(id))
            .flatten(),
    };
    p.step_on(&mut terrain, table, input, t, TICK_DT, others);
    p.falling_near = falling;
    if t.floating.aboard.snap_to_deck {
        snap_feet_to_deck(p);
    }
    if t.floating.aboard.push_water && t.sim.water_displace {
        let now = push_box(p);
        push_world_water_aboard(p, world, table, t, (start, now), others);
    }
    crumbs
}

/// Fix run 15 (E-0084, `floating/aboard_crumbs.rs`): before a player aboard steps, push the world crumbs the ship's
/// motion carried into their body (above their feet) out of it, so the unstick doesn't lift them up through the
/// crumbs on their head. The boxes: the one the controller collides with (round the box's middle) and the one the
/// rest of the world sees (on the feet); on a level deck they're the same. `drop`: room cargo's free room pixels of
/// this ship (None: rooms are no destination).
fn push_crumbs_aboard(
    p: &mut Player,
    world: &mut World,
    frame: &Frame,
    t: &Tuning,
    others: &[(i64, i64)],
    drop: Option<RoomDrop<'_>>,
) -> AboardPush {
    let a = &t.floating.aboard;
    if !a.push_crumbs {
        return AboardPush::default();
    }
    let width = world.size().width_px() as f64;
    let floor = |(x, y): (f64, f64)| (x.floor() as i64, y.floor() as i64);
    let collide = floor(world_box_corner(frame, width, p.x, p.y));
    let seen = {
        // As `Player::world_pos` works it out: the upright box standing on the world spot of the feet.
        let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
        let (fx, fy) = frame.to_world((p.x + w / 2.0, p.y + h));
        floor((fx.rem_euclid(width) - w / 2.0, fy - h))
    };
    let boxes = if seen == collide {
        vec![collide]
    } else {
        vec![collide, seen]
    };
    // Room cargo: the drop books room pixels as the push asks (a RefCell: the push only holds a shared look).
    let drop = drop.map(std::cell::RefCell::new);
    let take =
        |at: (i64, i64), cell: u8| drop.as_ref().is_some_and(|d| d.borrow_mut().take(at, cell));
    let rule = PushRule {
        lift_px: a.crumbs_lift_px,
        reach_px: a.crumb_push_px.max(1),
        pieces: p.pieces.as_deref(),
        others,
        sand: a.push_sand,
        into_water: a.push_crumbs_into_water,
        headroom: a.lift_headroom,
        rooms: drop
            .is_some()
            .then_some(&take as &dyn Fn((i64, i64), u8) -> bool),
    };
    let push = push_crumbs_out(world, &rule, &boxes, &mut p.touched);
    let into_rooms = drop.map(|d| d.into_inner().into_booked());
    AboardPush { push, into_rooms }
}

/// Fix run 11 (the 43 px water pillar in E-0072's session): the top-left (world px, x wrapped) of the box a player
/// aboard pushes the world's water out of, for the ship-frame box at (x, y). With `floating.aboard.push_world_box`
/// on, the box the rest of the world sees them in (`Player::world_pos`: upright, standing on the world spot of their
/// feet); off, run 4's upright box round the box's middle (`world_box_corner`).
///
/// WHY: on a tilted ship the two boxes differ by about 11 × sin(tilt) px sideways (3 px at 17°). The water saw the
/// player in the first box and flowed into the strip of the second one beside it; the push then cleared that strip
/// upward every tick, onto the water it had put there before: a 1-2 px wide pillar 43-60 px tall beside a player
/// standing on the sinking sealed boat.
pub(crate) fn push_box_corner(frame: &Frame, width: f64, x: f64, y: f64, t: &Tuning) -> (f64, f64) {
    if !t.floating.aboard.push_world_box {
        return world_box_corner(frame, width, x, y);
    }
    let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
    let (fx, fy) = frame.to_world((x + w / 2.0, y + h));
    (fx.rem_euclid(width) - w / 2.0, fy - h) // as `Player::world_pos` works it out
}

/// Run 5a (E-0022): a player standing on a deck (on the ground, not rising) sits exactly on the pixel grid of the
/// ship's frame, as a landing does (`player.rs` `move_y`: "sit exactly on the pixel grid"). WHY: the controller
/// counts the box's rows from its top floored, so a box whose top is anywhere in a 1 px band counts as standing on
/// the same floor row; a landing snaps it to the band's top, but standing in shallow room water nothing lands (the
/// water holds the player up a hair), so the feet rested up to a pixel INTO the deck, and the upright box the world
/// sees overlapped the hull for a pixel row (E-0022: getting out of the seat in a cabin with 5 px of water). Snapping
/// keeps the same rows, so it can never put the box into anything.
fn snap_feet_to_deck(p: &mut Player) {
    if p.on_ground && p.vy >= 0.0 {
        p.y = p.y.floor();
    }
}

/// Run 4 (E-0018): a player aboard pushes the world's water out of the space their body fills, as on the planet
/// (`water::displace`, `player.rs` step 6): the upright world box round their ship-frame box, `moved` from `start` to
/// `now` (world top-left corners). The ship's own hull and rooms are in the pieces' mask, so no water is pushed into
/// them. WHY after the step, like the planet's push: water is never pushed ahead of a moving body. Before run 4 a pour
/// onto a deck filled the box's space and a held jump swam up through it (about 50 px in 3 s).
fn push_world_water_aboard(
    p: &mut Player,
    world: &mut World,
    table: &MaterialTable,
    t: &Tuning,
    (start, now): ((f64, f64), (f64, f64)),
    others: &[(i64, i64)],
) {
    let width = world.size().width_px();
    let (x0, y0) = (start.0.floor() as i64, start.1.floor() as i64);
    let (x1, y1) = (now.0.floor() as i64, now.1.floor() as i64);
    let mut dx = x1 - x0;
    if dx.abs() > width / 2 {
        dx -= width * dx.signum(); // across the wrap seam: the short way round
    }
    let body = crate::water::Body {
        corner: (x1, y1),
        moved: (dx, y1 - y0),
        reach: t.displace_lift_px,
        others,
        pieces: p.pieces.as_deref(),
        flows_past: t.water.flows_past,
        flows_past_px: t.water.flows_past_px.max(0),
        // Fix run 10a (E-0065): standing on a sunk ship, never a pillar on the sea over you (`water::sea_ceiling`).
        sea_ceiling: crate::water::sea_ceiling(
            world,
            table,
            p.pieces.as_deref(),
            (x1, y1),
            (t.water.push_rise_px(), t.displace_lift_px),
        ),
    };
    let pushed = crate::water::displace(world, table, &body, &mut p.touched);
    p.water_pushed += pushed as u32;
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
                    weight_kg: aboard_weight_kg(t, pose.y),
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

/// Fix run 3 (E-0013): how heavy (kg) a player aboard a ship whose middle is at world y is on its deck. Below the edge
/// of space: `floating.aboard.player_weight` × 3.44 kg, as before. Above it, only `floating.aboard.player_weight_space`
/// of that (default 0.05).
///
/// WHY (Hearty, E-0013: "the ship should hardly rotate at all for weight difference, only in space"; and 21 Dec:
/// "about 5% of today's tilt"): the weight is pushed into the deck at the player's feet, so standing at one end turns
/// the ship. On water and on the ground that list is wanted (a crew at one end lists a boat). In space nothing holds
/// the ship still for the player to lean on; the pull keeping them on the deck is the game's arcade "down" aboard
/// (`player/aboard.rs`), so their full weight there turned a ship about 15° (E-0013's picture).
pub(crate) fn aboard_weight_kg(t: &Tuning, ship_y: f64) -> f64 {
    let a = &t.floating.aboard;
    let share = if in_space(t, ship_y) {
        a.player_weight_space
    } else {
        1.0
    };
    a.player_weight * share * crate::physics::PLAYER_MASS_KG
}

/// Is world height `y` (px, down +) above the edge of space (`space.atmosphere_top_px`), as the flight model reads
/// a ship's height (`space/flight_model.rs`)?
pub(crate) fn in_space(t: &Tuning, y: f64) -> bool {
    t.ring().height(y) > t.space.atmosphere_top_px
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
        self.room_pulls_after_physics(); // ship tests S4: the same for what lies in their rooms (`room_down.rs`)
        let on = aboard_on(&self.tuning);
        for i in 0..self.players.len() {
            match self.players[i].place {
                Place::Planet if on => self.try_board(i),
                // Plan G-0045 slice 3: a tumbling body that isn't a ship throws you off (`floating/aboard_bodies.rs`).
                Place::Ship(id) if on && self.tipped_past(id) => self.tip_off(i, id),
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
                    old.accel.0 + (f.felt_push.0 - old.accel.0) * share,
                    old.accel.1 + (f.felt_push.1 - old.accel.1) * share,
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
    /// Fix run 7 (E-0032): or whose room they've reached through an opening (a dug hole, a doorway), from any side,
    /// swimming or walking (`floating.aboard.enter_reach_px`, `player/aboard.rs` `at_room_opening`).
    fn try_board(&mut self, i: usize) {
        let places = self.crumble.places();
        let (x, y) = self.players[i].world_pos(places);
        let feet_w = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64);
        let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
        let reach = self.tuning.floating.aboard.enter_reach_px;
        let pid = self.players[i].id;
        let just_left = self.floating.left_through.get(&pid).copied();
        let mut still_near_left = false;
        let ship = places.frames().find_map(|(id, f)| {
            let bitmap = &self.crumble.pieces().get(&id)?.bitmap;
            let (u, v) = f.to_local(feet_w, places.width());
            // Plan G-0045 slice 3: nor a body (not a ship) turned past `bodies.aboard_max_tilt_deg`.
            let far = u.abs() > bitmap.w as f64 + 32.0 || v.abs() > bitmap.h as f64 + 32.0;
            if far || self.tipped_past(id) {
                return None;
            }
            let lift = (0..=BOARD_LIFT_PX)
                .map(|l| l as f64)
                .find(|l| should_board(bitmap, u - w / 2.0, v - h - l));
            let opening = (self.crumble.room_cells(id))
                .and_then(|rooms| at_room_opening(bitmap, rooms, u - w / 2.0, v - h, reach));
            // The hysteresis: someone who has just left this ship isn't handed back through the same opening until
            // they've moved out of its reach.
            let opening = match opening {
                Some(_) if just_left == Some(id) => {
                    still_near_left = true;
                    None
                }
                o => o,
            };
            let deck = lift.map(|l| (id, l, false));
            deck.or(opening.map(|l| (id, l, true)))
        });
        if !still_near_left {
            self.floating.left_through.remove(&pid);
        }
        let Some((id, lift, via_opening)) = ship else {
            return;
        };
        let before = self.players[i].world_pos(places);
        let p = &mut self.players[i];
        transfer(p, Place::Ship(id), places);
        p.y -= lift;
        self.floating.stats.boarded += 1;
        // Plan G-0045 slice 3: a raft or a chunk rather than a ship (the flight log names the body).
        self.floating.stats.boarded_bodies += !self.ships.made_as_ship(id) as u64;
        self.floating.stats.through_opening += via_opening as u64;
        // Fix run 9 (E-0046/E-0052): the opening rule's lift past the deck's 2 px is on purpose (see AboardStats).
        self.note_handover_jump(i, before, (lift - BOARD_LIFT_PX as f64).max(0.0));
    }

    /// Player `i`, aboard ship `id`: back to the planet if they've left its outline (or `forced`: the setting went
    /// off, or the ship is gone) and there's a free spot below the edge of space; otherwise they stay aboard.
    pub(super) fn try_leave(&mut self, i: usize, id: u32, forced: bool) {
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
            self.leave_blocked(i, id, &places, spot);
            return;
        }
        self.leave_place(i, id, &places);
    }

    /// Fix run 11 (E-0072): player `i` has left ship `id`'s outline but their spot in the world (`spot`) is blocked.
    /// Before fix run 11 they simply stayed aboard (counted as refused), however far away they got: Hearty, aboard a
    /// sunk boat lying on a slope, was carried through the hill and kept aboard 456 px from it until they fell through
    /// the floor. Now, in order:
    ///
    /// ```text
    ///   a free spot within floating.aboard.leave_search_px?  ──► step off onto the nearest one (logged)
    ///   else more than floating.aboard.lost_px outside the ship's picture?  ──► put back on the planet where they are
    ///                                                              (the planet's unstick lifts them out; logged)
    ///   else  ──► stay aboard, counted as refused (as before: room may open up next tick)
    /// ```
    pub(super) fn leave_blocked(&mut self, i: usize, id: u32, places: &Places, spot: (f64, f64)) {
        let a = self.tuning.floating.aboard;
        if let Some(free) = self.nearest_free_spot(spot, a.leave_search_px) {
            let before = self.players[i].world_pos(places);
            self.leave_place(i, id, places);
            let p = &mut self.players[i];
            (p.x, p.y) = free;
            let moved = (free.0 - spot.0).hypot(free.1 - spot.1);
            self.floating.stats.stepped_to_free += 1;
            // The move to the free spot is on purpose: detector #5 judges only the rest (`AboardStats`).
            self.note_handover_jump(i, before, moved);
            return;
        }
        let outside = self.outside_picture_px(i, id);
        if a.lost_px > 0 && outside > a.lost_px as f64 {
            self.leave_place(i, id, places);
            self.floating.stats.lost_put_back += 1;
            return;
        }
        self.floating.stats.refused += 1;
    }

    /// Fix run 11 (E-0072): the nearest spot (a box's top-left, world px) within `reach` px of `spot`, in whole-pixel
    /// steps, where a player box is free ([`Server::free_in_world`]). Nearest first; at the same distance the higher
    /// spot, then the left one (so it always picks the same). None: nothing free that close, or `reach` 0 (off).
    fn nearest_free_spot(&self, spot: (f64, f64), reach: i64) -> Option<(f64, f64)> {
        if reach <= 0 {
            return None;
        }
        let mut offsets: Vec<(i64, i64)> = (-reach..=reach)
            .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
            .filter(|&(dx, dy)| dx * dx + dy * dy <= reach * reach && (dx, dy) != (0, 0))
            .collect();
        offsets.sort_by_key(|&(dx, dy)| (dx * dx + dy * dy, dy, dx));
        let width = self.world.size().width_px() as f64;
        offsets.into_iter().find_map(|(dx, dy)| {
            let at = ((spot.0 + dx as f64).rem_euclid(width), spot.1 + dy as f64);
            self.free_in_world(at).then_some(at)
        })
    }

    /// Fix run 11 (E-0072): how far (px) player `i`'s box (aboard ship `id`, in its frame) is outside the ship's
    /// picture: 0 inside or touching it. (0 when the ship's piece is gone: a gone ship is handled by `try_leave`.)
    fn outside_picture_px(&self, i: usize, id: u32) -> f64 {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return 0.0;
        };
        let p = &self.players[i];
        let (hw, hh) = (piece.bitmap.w as f64 / 2.0, piece.bitmap.h as f64 / 2.0);
        let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
        let dx = (-hw - (p.x + w)).max(p.x - hw).max(0.0);
        let dy = (-hh - (p.y + h)).max(p.y - hh).max(0.0);
        dx.hypot(dy)
    }

    /// Is a player box with its top-left at world `spot` free (no rock, no piece) and below the edge of space?
    pub(super) fn free_in_world(&self, spot: (f64, f64)) -> bool {
        let mask = self.crumble.mask();
        self.tuning.can_leave_at(spot.1)
            && !box_blocked(&self.world, spot.0, spot.1)
            && !box_in_piece(&mask, spot.0, spot.1)
    }

    /// Move player `i` off ship `id` onto the planet: same world spot and speed, then the jump-off rule takes away
    /// what they don't keep of the ship's own speed there (`floating.aboard.jump_off`).
    pub(super) fn leave_place(&mut self, i: usize, id: u32, places: &Places) {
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
        // Fix run 7 (E-0032): not handed straight back through the opening they've just left by (`try_board`).
        self.floating.left_through.insert(p.id, id);
        self.floating.stats.left += 1;
        self.note_handover_jump(i, before, 0.0);
    }

    /// Note how far player `i`'s world spot moved at a handover (from `before`), the short way round the planet.
    /// `on_purpose`: px of it a rule lifted deliberately beyond the deck's lift (fix run 9: not judged by detector #5).
    fn note_handover_jump(&mut self, i: usize, before: (f64, f64), on_purpose: f64) {
        let places = self.crumble.places();
        let now = self.players[i].world_pos(places);
        let w = places.width();
        let dx = (now.0 - before.0).rem_euclid(w);
        let jump = dx.min(w - dx).hypot(now.1 - before.1);
        let st = &mut self.floating.stats;
        st.handover_jump_max_px = st.handover_jump_max_px.max(jump);
        st.handover_check_max_px = st.handover_check_max_px.max((jump - on_purpose).max(0.0));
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
        // Which bodies have a frame to walk aboard in (`ship.rs` refreshes this every tick before the step; a fresh
        // load hasn't had one yet; plan G-0045 `crumble/caps.rs` decides), then every frame from the restored pieces.
        self.refresh_walk_aboard();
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
