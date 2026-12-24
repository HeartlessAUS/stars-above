//! # Settling: a resting piece turns back into pixels (M4 slice 3, G-0015)
//!
//! **What it's for.** A piece that broke off, fell and came to rest becomes ground again: its pixels are written
//! back into the world grid, where they can be dug like any other. Nothing is made or lost on the way.
//!
//! ```text
//!        piece moving ──► slow for rest_ticks? (moving < rest_speed AND turning < rest_spin, or Rapier asleep)
//!                        │ no: keep counting          │ yes
//!                        ▼                            ▼
//!                                      any of it above the sky's ceiling? ── yes ──► stays a piece
//!                                                     │ no                      (Spike 1 bridge K5: the sky is world,
//!                                                     ▼                          so up there it settles into sky cells)
//!                                      a kind that can't settle (`crumble/kind.rs`: M5 ship or crate, lost
//!                                      above the world), or one with a closed room (a raft; Spike 1 M4 slice 2b,
//!                                      `floating/body_settle.rs`)? ── yes ──► stays a body
//!                                                     │ no
//!                                                     ▼
//!        settle pose: within snap_angle_deg of a quarter turn → that quarter turn exactly;
//!                     square to the grid and snap_to_blocks on → slide ≤ 4 px onto the block grid, if that spot
//!                     overlaps no rock, piece or player (nearest spot first; if none fits, onto the grid one way only)
//!                                                     ▼
//!        three shears (`shear.rs`): every bitmap pixel → exactly one world cell (none lost, none doubled)
//!                                                     ▼
//!        each target cell: air ──► write the pixel
//!                          sand / water / crumb ──► push it aside (`find_room`), then write
//!                          rock, another piece, a player, or no room ──► CLASH: the pixel flies as a particle
//!                                                     ▼
//!        hold check, same tick (support search on the blocks it touched):
//!            block strong AND grounded ──► stays ground (or, Spike 1 bridge L2, above the edge of space: `sky.rs`)
//!            otherwise ──► its settled pixels become RUBBLE: loose pixels that fall like sand, pack by the crumbs
//!                          rule and never fade (`sa_sim/src/crumbs.rs`, only mining crumbs fade)
//! ```
//!
//! WHY rubble instead of "it stays a piece": every landing ends in a stable state (no piece breaking off and
//! landing again for ever), the world stays diggable, and `max_pieces` can't fill up with pieces that never settle.
//! WHY snap to the block grid: a piece settling between grid lines splits every block into part-blocks under the
//! 32-pixel hold line, which the support rule ignores: they'd all turn to rubble. Snapped, its blocks stay whole.
//!
//! **Two pieces that overlap** (stacked pieces can share a pixel row or two; review V-0010, M6): a cell already
//! covered by another piece's footprint is a clash, so the pixel has ONE owner and the other one flies.
//!
//! **Held generated sand** (Q-0019): every pixel written and every pixel pushed aside is a change, so held sand
//! within `disturb_px` lets go (the `disturbed` list, `held.rs`).

use super::{Crumble, Piece, find_room, movable};
use crate::TICK_DT;
use crate::particle_tuning::ParticleTuning;
use crate::particles::{BurstKind, Particle, Spawn, dice};
use crate::physics::{PX_PER_M, PieceMotion};
use crate::player::{PLAYER_H, PLAYER_W, Player};
use crate::shear::{self, SettledAt, Turned};
use crate::tuning::Tuning;
use sa_net::ServerMsg;
use sa_sim::{PixelMask, Sim, Support, SupportKind};
use sa_world::{BLOCK_PX, ID_MASK, LOOSE, MaterialTable, World};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::FRAC_PI_2;

/// Salt for the clash particles' random spread (so it doesn't line up with other random choices).
const CLASH_SALT: u64 = 0xc1a5_4000;

/// How far (px, along each axis) the block-grid snap may slide a settling piece (A-0017: "up to 4 px"). Half a block:
/// further than that, the other grid line is nearer. Not a setting: it IS the meaning of "the nearest grid position".
const SNAP_REACH_PX: i64 = BLOCK_PX / 2;

/// How a piece moved last tick, and how long it has been slow (the rest check; chips and splashes use the speed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Motion {
    /// Speed (px/s, y down) and spin (radians/s, clockwise) after the last physics step.
    pub vx: f64,
    pub vy: f64,
    pub spin: f64,
    /// Ticks in a row it has been slow.
    pub slow_ticks: u32,
    /// The tick it broke off (Crumble's own tick count), for "time from break-off to settled".
    pub born: u64,
}

/// What happened to one settled pixel's target cell.
enum Placed {
    /// Written into the world (maybe after pushing sand or water aside).
    Written,
    /// Couldn't go there: it flies as a particle instead.
    Clash,
}

/// A hard landing found by [`Crumble::after_physics`]: which piece, how hard (kg·m/s), the change of speed this tick
/// beyond what gravity added (px/s, y down; it points AWAY from whatever it hit), and the speed it lost (px/s).
pub(super) struct Impact {
    pub id: u32,
    pub impulse: f64,
    pub dv: (f64, f64),
    pub lost: f64,
}

impl Crumble {
    /// After the physics step: note how every piece moves, count how long each has been slow (the rest check), and
    /// collect hard landings for chips (`chips.rs`). Returns true if a chip took pixels off a piece (its footprint
    /// changed).
    pub(super) fn after_physics(&mut self, table: &MaterialTable, t: &Tuning) -> bool {
        let Some(physics) = self.physics.as_ref() else {
            return false;
        };
        let p = &t.particles;
        let mut impacts = Vec::new();
        for piece in self.pieces.values_mut() {
            if piece.frozen {
                piece.motion.slow_ticks += 1; // frozen by the lost-piece safety net: it isn't going anywhere
                continue;
            }
            let Some(m) = physics.piece_motion(piece.id) else {
                continue;
            };
            // The pull where this piece is: the one gravity function (Spike 1 M0).
            let gravity = t.gravity_px_at(piece.pose.y);
            // Spike 1 M1 (C3, V-0012 #9): everything else that changed its speed without touching anything (the ring
            // push and ratio, air drag, a ship's push), as the physics step worked it out. Its speed without a hit is
            // last tick's plus this (gravity is added below, as before). (0, 0) in Spike 0, so nothing changes there.
            let expected = physics.expected_dv(piece.id);
            let free = (piece.motion.vx + expected.0, piece.motion.vy + expected.1);
            // A LANDING: the speed it lost this tick (only if it was moving, so a resting piece's jitter never
            // counts), times its mass. WHY not the whole change of speed: a piece lying still is "stopped" from
            // gravity's pull every tick, which looked like a landing of a few kg·m/s per tick, for ever.
            let before = piece.motion.vx.hypot(piece.motion.vy);
            let lost = (free.0.hypot(free.1) - m.vx.hypot(m.vy)).max(0.0);
            let impulse = if before > p.rest_speed {
                m.mass * lost / PX_PER_M
            } else {
                0.0
            };
            // Which way the hit pushed it: the change of speed gravity (and C3's expected change) didn't cause.
            let dv = (m.vx - free.0, m.vy - (free.1 + gravity * TICK_DT));
            self.stats.max_impulse = self.stats.max_impulse.max(impulse);
            if impulse > p.chip_impulse && p.chip_max_px > 0 && dv.0.hypot(dv.1) > 0.0 {
                impacts.push(Impact {
                    id: piece.id,
                    impulse,
                    dv,
                    lost,
                });
            }
            let slow_ticks = rest_count(piece.motion.slow_ticks, piece.asleep, &m, p);
            piece.motion = Motion {
                vx: m.vx,
                vy: m.vy,
                spin: m.spin,
                slow_ticks,
                born: piece.motion.born,
            };
        }
        self.chip(impacts, table, t)
    }

    /// Turn every piece that has rested long enough back into pixels (see the file header), then the hold check.
    /// `support` is None while F5 "crumble" is off: then settled pixels simply stay as ground.
    /// **The settle budget** (`settle_px_per_tick`): the pieces at rest go lowest first, then nearest a player
    /// (`ready_to_settle`), and once this tick's settled pixels would pass the budget the rest wait, still
    /// pieces, for the next ticks (the first piece always goes, however big, so nothing waits for ever). WHY: a pile of
    /// 300 islands used to settle dozens of pieces in one tick (37 ms, over the 16.7 ms tick), each settle jostling
    /// the pieces resting against it into sub-pixel creeping whose poses filled a guest's budget
    /// (`net-many-pieces`; the outbox's side of it is `WEIGHT_POSE_CREEP` in `clients.rs`).
    ///
    /// Returns where each settled piece went (fix run 21): the server puts its cargo into the world there.
    #[allow(clippy::too_many_arguments)]
    pub fn settle(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: Option<&mut Support>,
        sim: &mut Sim,
        players: &[Player],
        t: &Tuning,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) -> Vec<SettledAt> {
        let p = &t.particles;
        self.stats.settle_waiting = 0;
        let mut went = Vec::new();
        if !p.settle {
            return went;
        }
        let ready = self.ready_to_settle(players, p, t.floating.settle_on_ships);
        if ready.is_empty() {
            return went;
        }
        let started = std::time::Instant::now();
        let boxes: Vec<(i64, i64)> = players
            .iter()
            .map(|pl| pl.world_box(&self.places))
            .collect();
        let mut written = Vec::new();
        let budget = p.settle_px_per_tick as usize;
        let mut used = 0;
        for (i, &id) in ready.iter().enumerate() {
            let px = self.pieces.get(&id).map_or(0, |pc| pc.bitmap.count());
            if budget > 0 && used > 0 && used + px > budget {
                self.stats.settle_waiting = ready.len() - i;
                break;
            }
            used += px;
            written.extend(self.settle_one(id, world, table, sim, &boxes, t, dirty, &mut went));
        }
        self.stats.max_settle_waiting =
            self.stats.max_settle_waiting.max(self.stats.settle_waiting);
        self.rebuild_mask();
        sim.set_pieces(self.mask.clone());
        if let Some(support) = support {
            self.hold_check(world, table, support, sim, &written, t, dirty);
        }
        self.remember_settled(world, table, t); // I-0161 run 2 S2: what settled whole can be knocked loose again
        self.stats.pieces = self.pieces.len();
        self.stats.awake = self.pieces.values().filter(|pc| !pc.asleep).count();
        let us = started.elapsed().as_micros() as u64;
        self.stats.max_settle_us = self.stats.max_settle_us.max(us);
        went
    }

    /// The pieces at rest long enough to settle (and allowed to: only debris, `BodyKind::can_settle`; slice A passes
    /// "not afloat" for all of them), in the order the settle budget takes them: **lowest first** (the bottom of its
    /// footprint), then **nearest a player** (the larger of
    /// across, the short way round the planet, and up/down, from the piece's centre to the nearest player's centre,
    /// in whole pixels), then by id, so runs repeat exactly.
    /// WHY lowest first: a piece resting on another piece must not settle before it. Settled on top of a piece, its
    /// blocks aren't grounded (pieces aren't ground), so the hold check turns them to rubble. Measured on
    /// `net-many-pieces` with a budget of 256 px a tick: nearest first alone made 60,083 px of rubble (the islands
    /// on top of each pile settled first), lowest first 5,418 (no budget: 8,088). WHY nearest next: among pieces at
    /// the same height, what players can see becomes ground first.
    fn ready_to_settle(&self, players: &[Player], p: &ParticleTuning, on_ships: bool) -> Vec<u32> {
        let width = self.size.width_px();
        let centres: Vec<(f64, f64)> = players
            .iter()
            .map(|pl| pl.world_centre(&self.places))
            .collect();
        let mut keepers: Option<std::collections::HashSet<(i64, i64)>> = None;
        let mut ready: Vec<(std::cmp::Reverse<i64>, i64, u32)> = self
            .pieces
            .values()
            .filter(|pc| {
                // Spike 1 M3 (C4): a piece floating on water doesn't settle (`crumble/kind.rs`).
                pc.kind.can_settle(self.is_afloat(pc.id)) && pc.motion.slow_ticks >= p.rest_ticks
            })
            // Plan G-0045 slice 2: nor one holding room water with `bodies.wet_settle: stay a body` ⚠. Spike 1 M4 slice
            // 2b: nor one with a closed room (`floating/body_settle.rs`).
            .filter(|pc| !self.wet_keep.contains(&pc.id))
            // Spike 1 bridge K5: the sky is world, so a piece resting up there settles into sky cells (M0's "never
            // above the top edge" filter is gone). Only a piece poking above the sky's ceiling stays a piece (it can
            // only get there past the lost-above line, which freezes it anyway).
            .filter(|pc| pc.bounds().1 >= crate::sky::CEILING_Y)
            // Spike 1 M3 run 4 (wrap-up finding 2): nor one resting on a ship or crate (`rests_on_keeper`).
            .filter(|pc| {
                on_ships || {
                    let k = keepers.get_or_insert_with(|| self.keeper_pixels());
                    !rests_on_keeper(pc, k, width)
                }
            })
            .map(|pc| {
                let near = nearest_player(&centres, (pc.pose.x, pc.pose.y), width);
                (std::cmp::Reverse(pc.bounds().3), near, pc.id)
            })
            .collect();
        ready.sort_unstable();
        ready.into_iter().map(|(_, _, id)| id).collect()
    }

    /// Run 4 (finding 2): every world pixel covered by a body that never settles (a ship, a crate, a frozen body; slice
    /// 2b: a raft with a closed room), x wrapped onto the planet.
    fn keeper_pixels(&self) -> std::collections::HashSet<(i64, i64)> {
        let width = self.size.width_px();
        (self.pieces.values())
            .filter(|pc| !pc.kind.can_settle(false) || self.wet_keep.contains(&pc.id))
            .flat_map(|pc| pc.footprint.iter())
            .map(|&(x, y)| (x.rem_euclid(width), y))
            .collect()
    }

    /// Settle one piece: take it out of the physics world, pick its pose, turn its bitmap into world cells with three
    /// shears and write them (pushing sand and water aside; clashes fly). Returns the pixels written.
    #[allow(clippy::too_many_arguments)]
    fn settle_one(
        &mut self,
        id: u32,
        world: &mut World,
        table: &MaterialTable,
        sim: &mut Sim,
        boxes: &[(i64, i64)],
        t: &Tuning,
        dirty: &mut BTreeSet<(i64, i64)>,
        went: &mut Vec<SettledAt>,
    ) -> Vec<(i64, i64, u8)> {
        let Some(piece) = self.pieces.remove(&id) else {
            return Vec::new();
        };
        if let Some(physics) = self.physics.as_mut() {
            physics.remove_piece(id);
        }
        self.outbox.push(ServerMsg::PieceRemoved { id });
        self.rebuild_mask(); // now only the OTHER pieces: a cell they cover is a clash
        let angle = settle_angle(piece.pose.angle, t.particles.snap_angle_deg);
        // Plan G-0045 slice 2 (wet settling): a body holding room water settles WITH it: its wet room pixels join the
        // picture as water, so the same three shears put each one in exactly one world cell beside the hull's.
        let wet = self.wet.remove(&id);
        let picture = with_room_water(&piece.bitmap, wet.as_deref());
        let turned = shear::turn(&picture, angle);
        let mut centre = (piece.pose.x, piece.pose.y);
        let (k, rest) = shear::quarter_turns(angle);
        if rest == 0.0 && t.particles.snap_to_blocks {
            let size = shear::turned_size(piece.bitmap.w, piece.bitmap.h, k);
            if let Some((sx, sy)) = self.grid_snap(world, table, boxes, &turned, centre, size) {
                centre = (centre.0 + sx as f64, centre.1 + sy as f64);
                self.stats.grid_snaps += 1;
            }
        }
        went.push(SettledAt { id, angle, centre }); // fix run 21: its cargo follows it there
        let targets: Vec<(i64, i64, u8)> = turned
            .iter()
            .map(|&tp| {
                let (x, y) = shear::world_pixel(tp, centre);
                (x, y, tp.cell)
            })
            .collect();
        // What pushed sand and water must stay out of: the other pieces AND this piece's own target cells.
        let mut taken = (*self.mask).clone();
        for &(x, y, _) in &targets {
            taken.insert(x, y);
        }
        let mut written = Vec::new();
        let mut clashes = Vec::new();
        let mut water_px = 0u64;
        for (i, &(x, y, cell)) in targets.iter().enumerate() {
            let water = wet.is_some() && is_room_water(cell);
            water_px += water as u64;
            match self.place_pixel(world, table, sim, &taken, boxes, (x, y, cell), dirty) {
                // WHY water stays out of `written`: the hold check turns settled pixels it can't hold into rubble,
                // and water isn't held up by blocks anyway (it flows where it is now).
                Placed::Written if water => {}
                Placed::Written => written.push((x, y, cell)),
                Placed::Clash => clashes.push(self.clash_particle(t, centre, (x, y, cell), i)),
            }
        }
        if wet.is_some() {
            self.wet_settled.push((id, water_px));
        }
        let (x0, y0, x1, y1) = piece.bounds();
        sim.wake_rect(x0 - 2, y0 - 2, x1 + 2, y1 + 2); // rubble and anything resting on the piece may move now
        self.stats.settled += 1;
        self.stats.settled_px += written.len() as u64;
        self.stats.clash_px += clashes.len() as u64;
        // Fix run 17: a big piece settling (a raft, a ship) is counted apart (`CrumbleStats::big_settled`).
        let piece_px = (written.len() + clashes.len()) as u64 + water_px;
        self.stats.big_settled += u64::from(piece_px >= super::BIG_SETTLE_PX);
        self.stats.last_settle_deg = angle.to_degrees();
        self.stats.last_settle_ticks = self.ticks - piece.motion.born;
        self.stats.max_settle_ticks = self
            .stats
            .max_settle_ticks
            .max(self.stats.last_settle_ticks);
        if !clashes.is_empty() {
            self.spawns.push(Spawn {
                kind: BurstKind::Clash,
                particles: clashes,
            });
        }
        let chunks: BTreeSet<(i64, i64)> = written
            .iter()
            .map(|&(x, y, _)| world.chunk_of(x, y))
            .collect();
        self.settled_chunks.push((id, chunks.into_iter().collect()));
        self.authors_settled(piece.authors, &written); // HS-0: the ground remembers whose it was (`authors.rs`)
        self.note_settling(id, piece.bitmap.count(), &written, wet.is_some(), t); // I-0161 run 2 S2 (`knock.rs`)
        written
    }

    /// Write one settled pixel (x, y, its byte) into the world, if it can go there (see the file header). `taken` is
    /// every cell pushed sand mustn't go to; `boxes` every player's box.
    #[allow(clippy::too_many_arguments)]
    fn place_pixel(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        sim: &mut Sim,
        taken: &PixelMask,
        boxes: &[(i64, i64)],
        (x, y, cell): (i64, i64, u8),
        dirty: &mut BTreeSet<(i64, i64)>,
    ) -> Placed {
        let in_world = world.holds_row(y); // the sky included (Spike 1 bridge K5)
        if !in_world || self.mask.contains(x, y) || in_a_box(world, boxes, x, y) {
            return Placed::Clash;
        }
        let here = world.get_cell(x, y);
        if here != 0 {
            if !movable(table, here) {
                return Placed::Clash; // rock, bedrock, fixed or held sand
            }
            let Some((tx, ty)) = find_room(world, table, taken, boxes, x, y) else {
                return Placed::Clash;
            };
            world.set_cell(tx, ty, here);
            sim.wake_around(tx, ty);
            dirty.insert(world.chunk_of(tx, ty));
            self.disturbed.push((tx, ty));
        }
        world.set_cell(x, y, cell);
        sim.wake_around(x, y);
        dirty.insert(world.chunk_of(x, y));
        self.disturbed.push((x, y)); // a change: held generated sand near it lets go (Q-0019)
        Placed::Written
    }

    /// A settled pixel that had nowhere to go, as a particle thrown up and out a little (away from the piece's
    /// centre). Rock flies as a loose crumb of itself: debris.
    fn clash_particle(
        &self,
        t: &Tuning,
        centre: (f64, f64),
        (x, y, cell): (i64, i64, u8),
        i: usize,
    ) -> Particle {
        let speed = t.particles.clash_speed;
        let side = if x as f64 + 0.5 < centre.0 { -1.0 } else { 1.0 };
        let (r1, r2) = (
            dice(self.ticks, CLASH_SALT, x, y, i),
            dice(self.ticks, CLASH_SALT ^ 1, x, y, i),
        );
        // Plan G-0045 slice 2: a settling body's room water that can't go where it lay flies as a drop of water.
        let byte = if is_room_water(cell) {
            cell
        } else {
            debris_byte(cell)
        };
        Particle::new(
            byte,
            x as f64 + 0.5,
            y as f64 + 0.5,
            side * speed * (0.3 + 0.7 * r1),
            -speed * (0.6 + 0.4 * r2),
        )
    }

    /// The block-grid snap (see the file header): of the block-grid positions at most [`SNAP_REACH_PX`] away along
    /// each axis, nearest first, the first where no turned pixel lands on rock, another piece or a player; failing
    /// that, the same for snapping one axis only. Returns the slide (px), or None if none fits. `size` is the turned
    /// bitmap's width and height.
    fn grid_snap(
        &self,
        world: &World,
        table: &MaterialTable,
        boxes: &[(i64, i64)],
        turned: &[Turned],
        centre: (f64, f64),
        size: (i64, i64),
    ) -> Option<(i64, i64)> {
        // The turned bitmap's top-left pixel (its block cells are measured from there).
        let corner = |c: f64, len: i64| (c + (1 - len) as f64 / 2.0).floor() as i64;
        let (cx, cy) = (corner(centre.0, size.0), corner(centre.1, size.1));
        let options = |c: i64| -> Vec<i64> {
            let r = c.rem_euclid(BLOCK_PX);
            let mut v = vec![-r];
            if r != 0 {
                v.push(BLOCK_PX - r);
            }
            v.retain(|s| s.abs() <= SNAP_REACH_PX);
            v
        };
        let mut slides: Vec<(i64, i64)> = options(cy)
            .into_iter()
            .flat_map(|sy| options(cx).into_iter().map(move |sx| (sx, sy)))
            .collect();
        let near = |&(sx, sy): &(i64, i64)| (sx * sx + sy * sy, sy.abs(), sy, sx);
        slides.sort_by_key(near);
        // If no spot on the grid fits, snap ONE way only (the other stays where it is): a tower standing on a
        // one-pixel stub can't move down onto the grid, but it can still slide sideways onto the block columns, so
        // only one row of part-blocks is left, not a whole column of them.
        let mut one_way: Vec<(i64, i64)> = options(cx)
            .into_iter()
            .map(|sx| (sx, 0))
            .chain(options(cy).into_iter().map(|sy| (0, sy)))
            .filter(|s| *s != (0, 0) && !slides.contains(s))
            .collect();
        one_way.sort_by_key(near);
        slides.extend(one_way);
        slides.into_iter().find(|&(sx, sy)| {
            turned.iter().all(|&tp| {
                let (x, y) = shear::world_pixel(tp, (centre.0 + sx as f64, centre.1 + sy as f64));
                let here = world.get_cell(x, y);
                world.holds_row(y) // the sky included (Spike 1 bridge K5)
                    && !self.mask.contains(x, y)
                    && !in_a_box(world, boxes, x, y)
                    && (here == 0 || movable(table, here))
            })
        })
    }

    /// The hold check (see the file header): bring the support state up to date with the settled pixels, then every
    /// block they're in that isn't strong and grounded has ITS settled pixels turned into rubble.
    #[allow(clippy::too_many_arguments)]
    fn hold_check(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: &mut Support,
        sim: &mut Sim,
        written: &[(i64, i64, u8)],
        t: &Tuning,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) {
        if written.is_empty() {
            return;
        }
        support.update(world, table, &t.support);
        let width = world.size().width_blocks();
        let mut by_block: BTreeMap<(i64, i64), Vec<Written>> = BTreeMap::new();
        for &(x, y, cell) in written {
            let b = (
                x.div_euclid(BLOCK_PX).rem_euclid(width),
                y.div_euclid(BLOCK_PX),
            );
            by_block.entry(b).or_default().push((x, y, cell));
        }
        let mut rubble = 0;
        for ((bx, by), pixels) in by_block {
            // Above the edge of space a sky block holds itself; below it, the support band decides like the ground
            // (Spike 1 bridge L2, `sky.rs`).
            let held = crate::sky::holds_itself(by, t)
                || matches!(
                    support.kind(bx, by),
                    SupportKind::Strong | SupportKind::Anchor
                ) && support.is_grounded(bx, by);
            if held {
                continue;
            }
            for (x, y, cell) in pixels {
                if world.get_cell(x, y) != cell {
                    continue; // something else is there now (it can't be, but never overwrite)
                }
                world.set_cell(x, y, debris_byte(cell));
                sim.add_crumb(x, y);
                dirty.insert(world.chunk_of(x, y));
                rubble += 1;
            }
        }
        if rubble > 0 {
            // So break-off (next, this tick) sees the rubble as loose heap, not as unsupported rock.
            support.update(world, table, &t.support);
        }
        self.stats.rubble_px += rubble;
    }
}

/// One pixel a settling piece wrote: (x, y, the byte written).
type Written = (i64, i64, u8);

/// The rest check: how many ticks in a row a piece has been slow, after this tick. Slow = Rapier has put it to sleep,
/// or it moves slower than `rest_speed` AND turns slower than `rest_spin`. Any faster tick starts the count again.
pub(super) fn rest_count(before: u32, asleep: bool, m: &PieceMotion, p: &ParticleTuning) -> u32 {
    let slow = asleep || (m.vx.hypot(m.vy) < p.rest_speed && m.spin.abs() < p.rest_spin);
    if slow { before + 1 } else { 0 }
}

/// The settle angle: `angle` turned to the nearest quarter turn if it's within `snap_deg` degrees of it (0 = never).
pub(super) fn settle_angle(angle: f64, snap_deg: f64) -> f64 {
    let (k, rest) = shear::quarter_turns(angle);
    if snap_deg > 0.0 && rest.abs() <= snap_deg.to_radians() {
        k as f64 * FRAC_PI_2
    } else {
        angle
    }
}

/// A piece's pixel byte as loose debris (rubble, a clash or a chip): the same material as a crumb (LOOSE), so it falls
/// like sand and packs. Flags other than LOOSE are dropped. WHY: FIXED stone with LOOSE added would read as HELD sand
/// (both bits), which stays put. Liquids (never in a piece today) stay as they are.
pub(super) fn debris_byte(cell: u8) -> u8 {
    (cell & ID_MASK) | LOOSE
}

/// Plan G-0045 slice 2 (wet settling): is this settling pixel a room's water (not the body's own pixels)? A body's
/// picture never holds water (break-off moves rock only), so a water byte in a settling picture is room water.
fn is_room_water(cell: u8) -> bool {
    cell & ID_MASK == sa_world::Material::Water as u8
}

/// Plan G-0045 slice 2 (wet settling): the body's picture with its room water's pixels (`wet`, picture px; None: dry)
/// filled with water, so settling writes both. Without water: the picture as it is.
fn with_room_water(
    bitmap: &crate::piece::Bitmap,
    wet: Option<&[(i64, i64)]>,
) -> crate::piece::Bitmap {
    let mut picture = bitmap.clone();
    for &(x, y) in wet.unwrap_or_default() {
        if picture.get(x, y) == 0 {
            picture.set(x, y, sa_world::Material::Water as u8);
        }
    }
    picture
}

/// Run 4 (wrap-up finding 2): does piece `pc` rest on a body that never settles (`keepers`: their world pixels, x
/// wrapped)? Yes if a pixel of a keeper lies 1 or 2 px under any of its own (2: a footprint's rounding can leave a
/// pixel's gap). WHY it matters: settled onto a ship or crate, its blocks would hang in the air over a body that
/// isn't ground, fail the hold check and fall as rubble (into the sea, from a boat's deck).
fn rests_on_keeper(
    pc: &Piece,
    keepers: &std::collections::HashSet<(i64, i64)>,
    width: i64,
) -> bool {
    !keepers.is_empty()
        && pc.footprint.iter().any(|&(x, y)| {
            let x = x.rem_euclid(width);
            keepers.contains(&(x, y + 1)) || keepers.contains(&(x, y + 2))
        })
}

/// How far (whole pixels) `at` is from the nearest of `players` (centres): the larger of across (the short way round
/// a planet `width` px wide) and up/down. 0 with no players (then every piece is equally near).
fn nearest_player(players: &[(f64, f64)], at: (f64, f64), width: i64) -> i64 {
    let w = width as f64;
    players
        .iter()
        .map(|&(px, py)| {
            let dx = (at.0 - px).rem_euclid(w);
            let across = dx.min(w - dx);
            across.max((at.1 - py).abs()) as i64
        })
        .min()
        .unwrap_or(0)
}

/// Is (x, y) inside one of the players' boxes (top-left pixels)?
fn in_a_box(world: &World, boxes: &[(i64, i64)], x: i64, y: i64) -> bool {
    let width = world.size().width_px();
    boxes
        .iter()
        .any(|&(bx, by)| (x - bx).rem_euclid(width) < PLAYER_W && y >= by && y < by + PLAYER_H)
}

/// Is this pixel byte something that stays put (rock, bedrock, fixed or held powder)? Used by the tests.
#[cfg(test)]
fn is_static(table: &MaterialTable, cell: u8) -> bool {
    cell != 0 && table.kind(cell) == sa_world::Behaviour::Static
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::Material;

    /// Spike 1 bridge K5 (rewrites M0's `a_piece_above_the_top_edge_never_settles`): a rock piece held still 300 px
    /// ABOVE y = 0 (gravity off) settles once it has rested: the sky is world now, so its pixels are written into sky
    /// cells and stay rock. M0 kept it a piece for ever, because the sky had no cells. Nothing is made or lost.
    /// Bridge run 3 (L2): it stays rock because it's ABOVE the edge of space (moved to 100 px above y = 0 here); below
    /// the edge the normal rule now applies, and an unsupported block there becomes rubble (the next test).
    #[test]
    fn a_piece_resting_in_the_sky_settles_into_sky_cells() {
        let mut s = crate::Server::new(flat_world());
        s.tuning.gravity = 0.0;
        s.tuning.space.atmosphere_top_px = s.tuning.planet.ground_y_px + 100.0;
        let mut rock = crate::piece::Bitmap::new(16, 16);
        for y in 0..16 {
            for x in 0..16 {
                rock.set(x, y, Material::Stone as u8);
            }
        }
        let t = s.tuning;
        let id = (s.crumble).add_body(
            rock,
            (200, -300),
            crate::BodyKind::Debris,
            &s.materials,
            &t,
            &s.world,
        );
        let before = s.material_totals();
        for _ in 0..60 {
            s.tick();
        }
        assert!(s.crumble.pieces().get(&id).is_none(), "it settled");
        // Within 4 px of where it rested (settling slides it onto the 8 px block grid: y −300 isn't on it).
        let stone = (-308..-276)
            .flat_map(|y| (196..220).map(move |x| (x, y)))
            .filter(|&(x, y)| s.world().get_cell(x, y) == Material::Stone as u8)
            .count();
        assert_eq!(
            stone, 256,
            "every pixel is rock in the sky, where it rested"
        );
        assert_eq!(
            s.material_totals()[1..],
            before[1..],
            "nothing made or lost"
        );
    }

    /// The spec's rest-check test (G-0015): a piece must be slow for `rest_ticks` in a row; one fast tick (moving or
    /// turning) starts the count again; Rapier's sleep counts as slow.
    #[test]
    fn the_rest_check_counts_slow_ticks_and_starts_again_on_a_fast_one() {
        let p = ParticleTuning::default(); // slow = under 8 px/s and under 0.2 rad/s
        let still = PieceMotion {
            vx: 3.0,
            vy: -4.0, // 5 px/s
            spin: 0.1,
            mass: 10.0,
        };
        let sliding = PieceMotion { vx: 9.0, ..still };
        let turning = PieceMotion {
            spin: -0.3,
            ..still
        };
        let mut n = 0;
        for _ in 0..29 {
            n = rest_count(n, false, &still, &p);
        }
        assert_eq!(n, 29, "not yet: rest_ticks is 30");
        assert!(n < p.rest_ticks);
        assert_eq!(
            rest_count(n, false, &still, &p),
            30,
            "the 30th slow tick: it may settle"
        );
        assert_eq!(
            rest_count(n, false, &sliding, &p),
            0,
            "moving too fast: start again"
        );
        assert_eq!(
            rest_count(n, false, &turning, &p),
            0,
            "turning too fast: start again"
        );
        assert_eq!(
            rest_count(n, true, &sliding, &p),
            30,
            "Rapier asleep counts as slow"
        );
    }

    /// A solid 8 × 8 bitmap of stone, unturned (a whole block).
    fn block_turned() -> Vec<Turned> {
        let mut b = crate::piece::Bitmap::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                b.set(x, y, Material::Stone as u8);
            }
        }
        shear::turn(&b, 0.0)
    }

    /// The spec's snap test (G-0015): the block-grid snap takes the nearest grid spot, and never one that would put
    /// a pixel into rock (then the other way, or no snap at all).
    #[test]
    fn the_grid_snap_takes_the_nearest_free_spot_and_never_moves_into_rock() {
        let world = flat_world(); // ground from row 200
        let table = MaterialTable::builtin();
        let c = Crumble::new(&world, &table, &Tuning::default());
        let turned = block_turned();
        // A block resting on the ground 2 px right of the grid (x 162..170, rows 192..200): slide 2 px left.
        let centre = (166.0, 196.0);
        assert_eq!(
            c.grid_snap(&world, &table, &[], &turned, centre, (8, 8)),
            Some((-2, 0))
        );
        // 3 px into the ground (rows 195..203; px 161..169): the grid spots are 3 px up (free) or 5 px down (too
        // far, and rock): up it goes.
        let centre = (165.0, 199.0);
        assert_eq!(
            c.grid_snap(&world, &table, &[], &turned, centre, (8, 8)),
            Some((-1, -3))
        );
        // 1 px above the grid row (x 162..170, rows 191..199): the grid spot is 2 left and 1 down. With a rock pixel at
        // (160, 195) that spot would cover it, and so would sliding 2 left alone: it may only go 1 down (snapped one
        // way). With a second rock pixel at (163, 199) every spot is blocked: no snap at all.
        let mut rocky = flat_world();
        rocky.set(160, 195, Material::Stone);
        let centre = (166.0, 195.0);
        assert_eq!(
            c.grid_snap(&world, &table, &[], &turned, centre, (8, 8)),
            Some((-2, 1))
        );
        assert_eq!(
            c.grid_snap(&rocky, &table, &[], &turned, centre, (8, 8)),
            Some((0, 1))
        );
        rocky.set(163, 199, Material::Stone);
        assert_eq!(
            c.grid_snap(&rocky, &table, &[], &turned, centre, (8, 8)),
            None
        );
        // A player standing there blocks a spot just like rock.
        let boxes = [(158, 180)]; // a box covering x 158..167, rows 180..201
        assert_eq!(
            c.grid_snap(&world, &table, &boxes, &turned, centre, (8, 8)),
            None
        );
        // Sand is no obstacle: it's pushed aside when the piece is written.
        let mut sandy = flat_world();
        sandy.set(160, 195, Material::Sand);
        assert_eq!(
            c.grid_snap(&sandy, &table, &[], &turned, centre, (8, 8)),
            Some((-2, 1))
        );
    }

    #[test]
    fn the_settle_angle_snaps_to_a_quarter_turn_only_when_close() {
        let d = |deg: f64| deg.to_radians();
        assert_eq!(settle_angle(d(10.0), 15.0), 0.0);
        assert_eq!(settle_angle(d(-14.0), 15.0), 0.0);
        assert_eq!(settle_angle(d(80.0), 15.0), FRAC_PI_2);
        assert_eq!(settle_angle(d(185.0), 15.0), 2.0 * FRAC_PI_2);
        assert_eq!(
            settle_angle(d(30.0), 15.0),
            d(30.0),
            "too far: settles as it lies"
        );
        assert_eq!(settle_angle(d(10.0), 0.0), d(10.0), "0 = never snap");
    }

    #[test]
    fn debris_is_a_loose_crumb_of_the_same_material_never_held() {
        let stone = sa_world::Material::Stone as u8;
        assert_eq!(debris_byte(stone), stone | LOOSE);
        assert!(!sa_world::is_held(debris_byte(stone | sa_world::FIXED)));
        assert!(sa_world::is_loose(debris_byte(stone | sa_world::FIXED)));
        let table = MaterialTable::builtin();
        assert!(is_static(&table, stone) && !is_static(&table, debris_byte(stone)));
    }
}
