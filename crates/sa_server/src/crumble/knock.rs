//! # Knock it loose: a fast body breaks small settled debris free again (I-0161 run 2, slice S2; plan G-0058)
//!
//! **What it's for.** A loose piece that comes to rest turns back into pixels (`crumble/settle.rs`) and is part of the
//! planet from then on. So one settled 0.7 kg block stopped a 46 kg ship at 400 px/s dead, like a wall. Hearty's rule:
//! debris gains speed in the ship's direction and takes it from the ship by its size; a big one can stop the ship.
//!
//! ```text
//!   a piece settles whole, small enough ──► REMEMBERED: which blocks it became, and what is in them
//!   before every physics step, each body faster than the knock speed:
//!       does its path this tick touch a remembered piece?                          no ──► nothing
//!       coming down on it (steeper than 45°)?  ──► it stays ground: the body only presses it into the floor
//!       are its blocks still exactly as it left them, and nothing built onto it?   no ──► FORGOTTEN: landscape for good
//!       yes ──► it breaks off again, at rest, by the ordinary break-off path (`make_piece`)
//!   the physics step: body against body; Rapier shares the momentum by mass, `physics/bounce.rs` adds the bounce
//!   it comes to rest somewhere else ──► settles ──► remembered again
//! ```
//!
//! **What is never knocked out.** Only something that was a loose piece itself, and settled WHOLE, is remembered:
//! - the landscape never was a piece, and neither was anything a player placed (unless it broke off and fell: then it is
//!   debris like any other);
//! - a piece that settled into blocks it shares with other firm pixels, lost pixels on the way (a clash) or crumbled
//!   into rubble isn't remembered: breaking its blocks off would take the ground's pixels along;
//! - nor one that settled with cargo or room water in it (`Server::tick` says which; its hold is gone);
//! - a remembered piece is forgotten as soon as a firm pixel in its blocks changes (dug, filled) or something firm that
//!   isn't remembered debris too touches it (a wall built on it, crumbs packed into dirt against it).
//!
//! WHY the blocks' own firm pixels and not `area_fingerprint` (review V-0022): that one hashes the 8 blocks round it
//! too, loose grains and water included, so one crumb rolling past would make a piece landscape for good.
//!
//! WHY "coming down on it" is left alone: pressed between a landing ship and the floor it has nowhere to go. Broken off
//! there, a 0.7 kg block would carry a 46 kg ship as a loose piece, and every collapse would break up the pile it lands
//! on over and over. `bodies.knock_from_above` switches that on.
//!
//! WHY its own look-ahead and not the plough pass's (`physics/plough.rs`): that one does nothing with
//! `bodies.grains: today`, and it has no `Support`, which breaking off needs.
//!
//! **The memory is not saved** (question 5 of the plan, its default): after loading a save, what lay settled is
//! landscape. A recording starts from a fresh load too, so replays stay exact.
//!
//! A child of `crumble.rs`; its hooks there are two calls in `step`, and two in `settle.rs`.

use super::Crumble;
use crate::tuning::Tuning;
use sa_sim::{Sim, Support};
use sa_world::{BLOCK_PX, Behaviour, MaterialTable, World};
use std::collections::{BTreeMap, BTreeSet};

/// How far (px) round a body's path a remembered piece counts as touched. WHY 1: a footprint is whole pixels, up to half
/// a pixel off the body's real outline, and gravity adds up to a quarter in a tick. Missing one is a dead stop against
/// it; breaking off one that isn't hit after all only means it settles again where it lies. Not a setting.
const TOUCH_PX: f64 = 1.0;

/// How long (ticks) after a body was last faster than the knock speed [`KnockCounts::blocked`] still looks at it. WHY 3:
/// a hit is over in one or two ticks. Not a setting (the detector's line is one: `dev.settled_stop_keep_pct`).
const BLOCKED_LOOK_TICKS: u32 = 3;

/// A settled piece, as remembered.
#[derive(Clone, Debug, PartialEq)]
struct Settled {
    /// The blocks it became, side by side as they lay (x NOT wrapped, so one across the wrap seam stays in one piece),
    /// and the print of each block's own firm pixels ([`firm_print`]).
    blocks: Vec<((i64, i64), u64)>,
    /// The firm pixels that touched those blocks when it settled (x wrapped): the ground it lies on.
    touching: BTreeSet<(i64, i64)>,
}

/// A piece that is settling this tick, before the hold check has said whether it holds.
pub(super) struct Candidate {
    id: u32,
    /// Every pixel written: (x, y, its byte).
    written: Vec<(i64, i64, u8)>,
}

/// The remembered pieces and this tick's working lists (`Crumble::knock`).
#[derive(Default)]
pub(super) struct KnockMemory {
    /// By the order they settled in (the first is the oldest).
    pieces: BTreeMap<u64, Settled>,
    next: u64,
    /// Which remembered piece each block belongs to (x wrapped).
    at: BTreeMap<(i64, i64), u64>,
    /// The last settled piece ids and where each is remembered, so the server can take one back in the same tick
    /// ([`Crumble::forget_settled`]).
    just_settled: BTreeMap<u32, u64>,
    settling: Vec<Candidate>,
    /// Bodies lately faster than the knock speed: (speed then, how it moved, ticks since).
    fast: BTreeMap<u32, (f64, (f64, f64), u32)>,
}

/// One settled piece knocked loose (the flight log's event): by which body, how big it was, where, and how fast the body
/// was going (px/s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KnockEvent {
    pub body: u32,
    pub piece: u32,
    /// What most of it is made of (a material id).
    pub material: u8,
    pub px: u32,
    pub kg: f64,
    pub at: (i64, i64),
    pub speed: f64,
}

/// A body that was faster than the knock speed a moment ago and now has a remembered piece, and nothing else, in its
/// way: how fast it was and is (px/s). Knocking should have taken care of that piece (detector #33).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KnockBlocked {
    pub body: u32,
    pub from: f64,
    pub to: f64,
}

/// What knocking loose did (F3, F5, the flight log, the harness). Counts since the start unless they say otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KnockCounts {
    /// Settled pieces knocked loose, and their pixels.
    pub loosened: u64,
    pub loosened_px: u64,
    /// Settled pieces remembered right now.
    pub remembered: usize,
    /// Forgotten because something changed in or on them, and because the memory was full.
    pub changed: u64,
    pub crowded_out: u64,
    /// Not knocked loose because the piece limit (`max_pieces`) was reached.
    pub refused: u64,
    /// This tick: the biggest piece knocked loose, and a body stopped by one that wasn't.
    pub event: Option<KnockEvent>,
    pub blocked: Option<KnockBlocked>,
}

impl KnockMemory {
    /// Forget one remembered piece.
    fn forget(&mut self, key: u64) {
        if let Some(old) = self.pieces.remove(&key) {
            self.at.retain(|_, k| *k != key);
            debug_assert!(!old.blocks.is_empty());
        }
    }

    /// Forget everything (the rule was switched off).
    fn clear(&mut self) {
        self.pieces.clear();
        self.at.clear();
        self.just_settled.clear();
        self.settling.clear();
        self.fast.clear();
    }

    /// Remember `piece`, forgetting whatever was remembered in the same blocks.
    fn remember(&mut self, piece: Settled, width: i64) -> u64 {
        let key = self.next;
        self.next += 1;
        for &((bx, by), _) in &piece.blocks {
            let b = (bx.rem_euclid(width), by);
            if let Some(&old) = self.at.get(&b) {
                self.forget(old);
            }
            self.at.insert(b, key);
        }
        self.pieces.insert(key, piece);
        key
    }
}

/// How a body moves this tick, for the path test.
struct Path<'a> {
    footprint: &'a [(i64, i64)],
    bounds: (i64, i64, i64, i64),
    /// How far it goes this tick (px) and how far round its path counts.
    go: (f64, f64),
    margin: f64,
}

impl Path<'_> {
    /// Does the body touch one of these blocks (x either side of the wrap) anywhere on its way?
    fn touches(&self, blocks: &[((i64, i64), u64)], width: i64) -> bool {
        // Half a block at a time, so it can't step over one.
        let n = (self.go.0.hypot(self.go.1) / (BLOCK_PX as f64 / 2.0))
            .ceil()
            .max(1.0) as i64;
        let side = BLOCK_PX as f64 + 2.0 * self.margin;
        (0..=n).any(|k| {
            let f = k as f64 / n as f64;
            let (dx, dy) = (self.go.0 * f, self.go.1 * f);
            blocks.iter().any(|&((bx, by), _)| {
                let x0 = (bx * BLOCK_PX) as f64 - self.margin - dx - 1.0; // a pixel is 1 px wide: its left edge
                let y0 = (by * BLOCK_PX) as f64 - self.margin - dy - 1.0;
                self.footprint.iter().any(|&(x, y)| {
                    let (x, y) = ((x as f64 - x0).rem_euclid(width as f64), y as f64 - y0);
                    x > 0.0 && x < side + 1.0 && y > 0.0 && y < side + 1.0
                })
            })
        })
    }

    /// The remembered pieces near enough to look at properly: with a block in the box round the whole path.
    fn near(&self, memory: &KnockMemory, width_blocks: i64) -> BTreeSet<u64> {
        let (x0, y0, x1, y1) = self.bounds;
        let block = |v: f64| (v / BLOCK_PX as f64).floor() as i64;
        let (bx0, bx1) = (
            block(x0 as f64 + self.go.0.min(0.0) - self.margin),
            block(x1 as f64 + self.go.0.max(0.0) + self.margin),
        );
        let (by0, by1) = (
            block(y0 as f64 + self.go.1.min(0.0) - self.margin),
            block(y1 as f64 + self.go.1.max(0.0) + self.margin),
        );
        (memory.at.iter())
            .filter(|((bx, by), _)| {
                (by0..=by1).contains(by) && (bx - bx0).rem_euclid(width_blocks) <= bx1 - bx0
            })
            .map(|(_, &key)| key)
            .collect()
    }
}

impl Crumble {
    /// While a piece settles (`settle_one`): it may be remembered, if every one of its `px` pixels was written and it
    /// isn't `wet` (settling with its room water). Decided in [`Crumble::remember_settled`], after the hold check.
    pub(super) fn note_settling(
        &mut self,
        id: u32,
        px: usize,
        written: &[(i64, i64, u8)],
        wet: bool,
        t: &Tuning,
    ) {
        if t.bodies.knock_loose && !wet && !written.is_empty() && written.len() == px {
            self.knock.settling.push(Candidate {
                id,
                written: written.to_vec(),
            });
        }
    }

    /// After the hold check: remember the pieces that settled whole this tick (see the file header).
    pub(super) fn remember_settled(&mut self, world: &World, table: &MaterialTable, t: &Tuning) {
        self.knock.just_settled.clear();
        let width = self.size.width_blocks();
        for c in std::mem::take(&mut self.knock.settling) {
            // Some of it became rubble (or something else is there now): not whole.
            if (c.written.iter()).any(|&(x, y, cell)| world.get_cell(x, y) != cell) {
                continue;
            }
            let mut own: BTreeMap<(i64, i64), u32> = BTreeMap::new();
            for &(x, y, _) in &c.written {
                *own.entry((x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)))
                    .or_default() += 1;
            }
            let shares = |(&b, &n): (&(i64, i64), &u32)| firm_pixels(world, table, b) != n;
            if own.len() > t.bodies.knock_max_blocks as usize || own.iter().any(shares) {
                continue; // too big, or it shares a block with other firm pixels
            }
            let blocks: Vec<(i64, i64)> = own.into_keys().collect();
            let piece = Settled {
                touching: firm_touching(world, table, &blocks),
                blocks: (blocks.into_iter())
                    .map(|b| (b, firm_print(world, table, b)))
                    .collect(),
            };
            let key = self.knock.remember(piece, width);
            self.knock.just_settled.insert(c.id, key);
        }
        while self.knock.pieces.len() > t.bodies.knock_memory as usize {
            let Some(&oldest) = self.knock.pieces.keys().next() else {
                break;
            };
            self.knock.forget(oldest);
            self.stats.knock.crowded_out += 1;
        }
        self.stats.knock.remembered = self.knock.pieces.len();
    }

    /// Piece `id`, which settled this tick, isn't to be remembered after all: it had cargo in its rooms, which lies
    /// loose in the world now (review V-0022: a loaded body must not come back as an empty one).
    pub(crate) fn forget_settled(&mut self, id: u32) {
        if let Some(key) = self.knock.just_settled.remove(&id) {
            self.knock.forget(key);
            self.stats.knock.remembered = self.knock.pieces.len();
        }
    }

    /// Before the physics step: every body faster than the knock speed breaks the remembered pieces in its path loose
    /// (see the file header).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn knock_pass(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: Option<&Support>,
        sim: &mut Sim,
        t: &Tuning,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) {
        (self.stats.knock.event, self.stats.knock.blocked) = (None, None);
        let Some(support) = support.filter(|_| t.bodies.knock_loose) else {
            self.knock.clear();
            self.stats.knock.remembered = 0;
            return;
        };
        if self.knock.pieces.is_empty() {
            self.knock.fast.clear();
            return;
        }
        for (id, v, spin) in self.fast_bodies(t) {
            let speed = v.0.hypot(v.1);
            self.knock.fast.insert(id, (speed, v, 0));
            for key in self.in_the_way(id, v, spin) {
                let pressed = v.1 > v.0.abs() && !t.bodies.knock_from_above;
                if pressed {
                    continue; // coming down on it: it stays ground
                }
                if !self.as_it_settled(world, table, key) {
                    self.knock.forget(key);
                    self.stats.knock.changed += 1;
                } else if self.counted_pieces(t) >= t.max_pieces as usize {
                    self.stats.knock.refused += 1;
                } else {
                    let by = (id, speed);
                    dirty.extend(self.break_loose(world, table, support, sim, t, key, by));
                }
            }
        }
        self.stats.knock.remembered = self.knock.pieces.len();
    }

    /// The bodies faster than the knock speed: (id, speed px/s with y DOWN, spin), in id order.
    fn fast_bodies(&self, t: &Tuning) -> Vec<(u32, (f64, f64), f64)> {
        let Some(physics) = self.physics.as_ref() else {
            return Vec::new();
        };
        let line = t.knock_speed_here();
        (self.pieces.values())
            .filter(|p| !p.frozen && !p.footprint.is_empty())
            .filter_map(|p| Some((p.id, physics.piece_motion(p.id)?)))
            .filter(|(_, m)| m.vx.hypot(m.vy) > line)
            .map(|(id, m)| (id, (m.vx, m.vy), m.spin))
            .collect()
    }

    /// The remembered pieces body `id` touches this tick, moving at `v` and turning at `spin`, oldest first.
    fn in_the_way(&self, id: u32, v: (f64, f64), spin: f64) -> Vec<u64> {
        let Some(p) = self.pieces.get(&id) else {
            return Vec::new();
        };
        let (x0, y0, x1, y1) = p.bounds();
        let reach = ((x1 - x0) as f64).hypot((y1 - y0) as f64) / 2.0;
        let path = Path {
            footprint: &p.footprint,
            bounds: p.bounds(),
            go: (v.0 * crate::TICK_DT, v.1 * crate::TICK_DT),
            margin: TOUCH_PX + spin.abs() * reach * crate::TICK_DT, // a corner swings further than the middle goes
        };
        let width = self.size.width_px();
        (path.near(&self.knock, self.size.width_blocks()).into_iter())
            .filter(|key| path.touches(&self.knock.pieces[key].blocks, width))
            .collect()
    }

    /// Is a remembered piece still exactly as it settled: the same firm pixels in its blocks, and nothing firm touching
    /// it that wasn't there, but other remembered debris?
    fn as_it_settled(&self, world: &World, table: &MaterialTable, key: u64) -> bool {
        let Some(piece) = self.knock.pieces.get(&key) else {
            return false;
        };
        let same = |&(b, print): &((i64, i64), u64)| firm_print(world, table, b) == print;
        if !piece.blocks.iter().all(same) {
            return false;
        }
        let blocks: Vec<(i64, i64)> = piece.blocks.iter().map(|b| b.0).collect();
        let debris = |&(x, y): &(i64, i64)| {
            (self.knock.at).contains_key(&(x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)))
        };
        (firm_touching(world, table, &blocks).iter())
            .all(|p| piece.touching.contains(p) || debris(p))
    }

    /// Break a remembered piece off as debris at rest (the break-off path, so not a pixel is made or lost). Returns the
    /// chunks that changed.
    #[allow(clippy::too_many_arguments)]
    fn break_loose(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: &Support,
        sim: &mut Sim,
        t: &Tuning,
        key: u64,
        (body, speed): (u32, f64),
    ) -> BTreeSet<(i64, i64)> {
        let Some(piece) = self.knock.pieces.get(&key) else {
            return BTreeSet::new();
        };
        let blocks: Vec<(i64, i64)> = piece.blocks.iter().map(|b| b.0).collect();
        self.knock.forget(key);
        let id = self.next_id;
        let chunks = self.make_piece(world, table, support, sim, t.support.hold_px, &blocks);
        self.pass_touch(body, id); // HS-0: whoever steered or loosened the body that hit it
        let Some(p) = self.pieces.get(&id) else {
            return chunks; // can't happen: its pixels were there a moment ago
        };
        let cells = || p.bitmap.cells.iter().filter(|&&c| c != 0);
        let event = KnockEvent {
            body,
            piece: id,
            material: main_material(cells()),
            px: cells().count() as u32,
            kg: cells().map(|&c| table.density(c) as f64 / 64.0).sum(),
            at: (p.pose.x as i64, p.pose.y as i64),
            speed,
        };
        let k = &mut self.stats.knock;
        k.loosened += 1;
        k.loosened_px += event.px as u64;
        if k.event.is_none_or(|old| event.px > old.px) {
            k.event = Some(event);
        }
        chunks
    }

    /// After the physics step: is a body that was fast a moment ago up against a remembered piece, with nothing else in
    /// its way ([`KnockCounts::blocked`])? The slowest of them is noted. Looks at the world as it is, not at what
    /// [`Crumble::knock_pass`] decided, so a miss there shows.
    pub(super) fn note_blocked(&mut self, world: &World, table: &MaterialTable) {
        let Some(physics) = self.physics.as_ref() else {
            return;
        };
        self.knock.fast.retain(|_, f| {
            f.2 += 1;
            f.2 <= BLOCKED_LOOK_TICKS
        });
        let mut worst: Option<KnockBlocked> = None;
        for (&id, &(from, v, _)) in &self.knock.fast {
            let Some(m) = physics.piece_motion(id) else {
                continue;
            };
            let to = m.vx.hypot(m.vy);
            if to < from / 2.0
                && v.0.abs() >= v.1.abs()
                && worst.is_none_or(|w| to < w.to)
                && self.only_debris_beside(world, table, id, v.0.signum() as i64)
            {
                worst = Some(KnockBlocked { body: id, from, to });
            }
        }
        self.stats.knock.blocked = worst;
    }

    /// Are the firm pixels just beside body `id` (up to 2 px, on the side `dir` it was moving to) all remembered
    /// debris, and is there at least one?
    fn only_debris_beside(&self, world: &World, table: &MaterialTable, id: u32, dir: i64) -> bool {
        let Some(p) = self.pieces.get(&id) else {
            return false;
        };
        let width = self.size.width_blocks();
        let mut some = false;
        for &(x, y) in &p.footprint {
            for d in 1..=2 {
                let x = x + dir * d;
                if !is_firm(table, world.get_cell(x, y)) {
                    continue;
                }
                let b = (
                    x.div_euclid(BLOCK_PX).rem_euclid(width),
                    y.div_euclid(BLOCK_PX),
                );
                if !self.knock.at.contains_key(&b) {
                    return false;
                }
                some = true;
            }
        }
        some
    }
}

/// The material most of these pixels are (the lowest id wins a tie; 0 if there are none).
fn main_material<'a>(cells: impl Iterator<Item = &'a u8>) -> u8 {
    let mut n = [0u32; 256];
    for &c in cells {
        n[(c & sa_world::ID_MASK) as usize] += 1;
    }
    (0..=255u8)
        .rev()
        .max_by_key(|&m| n[m as usize])
        .unwrap_or(0)
}

/// Is this pixel byte FIRM: anything that stays put (rock, packed dirt, planks, fixed sand)? Loose grains, held sand (it
/// lets go when touched), water and air aren't.
fn is_firm(table: &MaterialTable, cell: u8) -> bool {
    cell != 0
        && table.kind(cell) == Behaviour::Static
        && !crate::physics::is_loose_grain(table, cell)
}

/// Every pixel of block `b` (x wrapped by the world itself): (x, y, its byte).
fn cells_of(world: &World, b: (i64, i64)) -> impl Iterator<Item = (i64, i64, u8)> + '_ {
    let (x0, y0) = (b.0 * BLOCK_PX, b.1 * BLOCK_PX);
    (y0..y0 + BLOCK_PX)
        .flat_map(move |y| (x0..x0 + BLOCK_PX).map(move |x| (x, y, world.get_cell(x, y))))
}

/// How many firm pixels block `b` holds.
fn firm_pixels(world: &World, table: &MaterialTable, b: (i64, i64)) -> u32 {
    cells_of(world, b)
        .filter(|&(_, _, c)| is_firm(table, c))
        .count() as u32
}

/// A print of block `b`'s own firm pixels (where they are and what they are). Loose grains and water count as nothing,
/// so sand rolling through or rain in its gaps doesn't change it.
fn firm_print(world: &World, table: &MaterialTable, b: (i64, i64)) -> u64 {
    cells_of(world, b).fold(0xcbf2_9ce4_8422_2325, |h: u64, (_, _, c)| {
        let c = if is_firm(table, c) { c } else { 0 };
        (h ^ c as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The firm pixels touching these blocks from outside, side to side (x wrapped).
fn firm_touching(
    world: &World,
    table: &MaterialTable,
    blocks: &[(i64, i64)],
) -> BTreeSet<(i64, i64)> {
    let width = world.size().width_px();
    let own = |x: i64, y: i64| blocks.contains(&(x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)));
    let mut out = BTreeSet::new();
    for &(bx, by) in blocks {
        let (x0, y0) = (bx * BLOCK_PX, by * BLOCK_PX);
        for i in 0..BLOCK_PX {
            for (x, y) in [
                (x0 + i, y0 - 1),
                (x0 + i, y0 + BLOCK_PX),
                (x0 - 1, y0 + i),
                (x0 + BLOCK_PX, y0 + i),
            ] {
                if !own(x, y) && world.holds_row(y) && is_firm(table, world.get_cell(x, y)) {
                    out.insert((x.rem_euclid(width), y));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
