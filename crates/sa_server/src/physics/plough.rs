//! # Grains give way: soft blocks a body may move into (I-0161 run 2, slice S1; plan G-0058)
//!
//! **What it's for.** The terrain colliders count loose sand, gravel and crumbs as solid (`physics.rs` header), so to
//! a body a heap of sand, or even sand falling through the air, was a wall: a ship rammed into one bounced off, and a
//! pile on a ship's roof pinned it to the ground. This file decides, once a tick BEFORE the physics step, which of
//! those blocks a body may move into, and it pays for the grains a body met last tick:
//!
//! ```text
//!   before the step, for every body:
//!     faster than the plough speed ──► SOFT blocks in its look-ahead box (where it can get to this tick) switched OFF
//!     awake, any speed (pin rule)  ──► SOFT blocks in the one-block band on top of it switched OFF
//!     everything ploughed that no body wants any more ──► counted from its pixels again (a covered one stays off,
//!                                                         carved, exactly as `sync_chunks` would: V-0010 M8)
//!   in the step: last tick's debts (the grains met, `crumble/plough.rs`) paid as an impulse at the middle of the
//!                met pixels, and noted as EXPECTED for the landing check (ploughing is never a hit that chips)
//! ```
//!
//! **Words.** A *loose grain* is a pixel of a powder (sand, gravel; held generated sand too) or a crumb (the LOOSE
//! flag); packed crumbs are firm dirt. A *soft block* is solid for physics only because of loose grains: its counting
//! pixels reach the hold line, its firm pixels alone don't. Slow bodies still rest on soft blocks (a crate on a beach,
//! a ship landing slowly on a heap): only a fast body's look-ahead and the band on top of a body are switched off.
//!
//! WHY switch voxels off rather than drop contacts in a physics hook: the voxels are already edited in place block by
//! block (`set_block`), and the plan's probe budget allows it; Rapier's `PhysicsHooks::modify_solver_contacts` stays
//! the fallback if the churn ever costs too much.
//!
//! WHY the impulse one tick late: which pixels were met is only known after the step (at 400 px/s that's 6.7 px of
//! travel). The ledger (`crumble/plough.rs`) stays exact: every debt is paid, or written to the world if the body
//! has gone.

use super::{PX_PER_M, Physics};
use rapier2d::prelude::*;
use sa_world::{BLOCK_PX, Behaviour, Material, MaterialTable, World, is_held};
use std::collections::{BTreeMap, BTreeSet};

/// One body the plough pass looks at before the step: its id and the bounds of its footprint (world px, x not
/// wrapped, ends excluded: `Piece::bounds`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PloughBody {
    pub id: u32,
    pub bounds: (i64, i64, i64, i64),
}

/// The plough pass's rule for one tick (from `Tuning.bodies`): `on` = the plough rule runs at all; a body starts
/// ploughing faster than `speed` (px/s, × √g already) and, once ploughing, keeps on while faster than `speed` ×
/// `keep` and while it hasn't turned (since last tick) by more than the angle whose cosine is `keep_cos`, for
/// `keep_ticks` ticks after it was last that fast; later only while it is still being slowed (it lost at least
/// `keep_slowing` px/s since last tick); `pin` = the pin rule runs.
///
/// ```text
///   speed ──400──311──278──231──191──143── 86 ──  ram into a heap: slowing, same way  ──► keeps ploughing ✓
///          ▲ last fast  1    3    5    7   12 ticks after (keep_ticks 20)
///   speed ──450──(-162,73)                        bounced off: turned 66°           ──► grains ground again
///   speed ──340──230──230──230─ … ─230──          sinking steadily: past 20 ticks and ──► grains ground again
///                                                 no longer slowing
/// ```
/// WHY (main agent's review): with the share alone a body that hit sand fast kept ploughing for as long as it moved
/// faster than 75 px/s, so debris that fell onto a harbour replay's seabed burrowed into it at 140-230 px/s for 47
/// ticks. Sand gives way to momentum being spent, not to a steady push (a slow body rests on it). WHY "still
/// slowing" past the window: a ram through a long heap is still paying for grains when the window ends (the
/// proptest's body at 136 px/s, 21 ticks in); stopping it there met the rest of the heap as a wall at that speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PloughRule {
    pub on: bool,
    pub speed: f64,
    pub keep: f64,
    pub keep_ticks: u32,
    pub keep_cos: f64,
    pub keep_slowing: f64,
    pub pin: bool,
}

/// What the keep rule remembers of a body that ploughed last tick: ticks since it was last faster than the plough
/// speed (0 = it was, last tick), the way it was moving last tick (a unit vector, y DOWN), and its speed then.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeepMemory {
    pub since_fast: u32,
    pub dir: (f64, f64),
    pub last_speed: f64,
}

impl PloughRule {
    /// Is a body moving at `v` (px/s) ploughing this tick, given what it was doing last tick (`was`: None = it wasn't
    /// ploughing)? Returns its memory for next tick when it is.
    pub fn ploughs_at(&self, v: (f64, f64), was: Option<&KeepMemory>) -> Option<KeepMemory> {
        let now = v.0.hypot(v.1);
        if now > self.speed {
            let dir = (v.0 / now, v.1 / now);
            return Some(KeepMemory {
                since_fast: 0,
                dir,
                last_speed: now,
            });
        }
        let m = was?;
        let since_fast = m.since_fast + 1;
        // The turn since LAST tick: a bounce turns at once; a path curving under gravity turns a little each tick.
        let same_way = now > 0.0 && (v.0 * m.dir.0 + v.1 * m.dir.1) / now >= self.keep_cos;
        // In the window after its last fast tick; past it, only while still being slowed (spending momentum).
        let in_time = since_fast <= self.keep_ticks || now <= m.last_speed - self.keep_slowing;
        (in_time && now > self.speed * self.keep && same_way).then_some(KeepMemory {
            since_fast,
            dir: (v.0 / now, v.1 / now),
            last_speed: now,
        })
    }
}

/// The bodies ploughing this tick, with what the keep rule remembers of each (`Crumble::ploughing`).
pub type Ploughing = BTreeMap<u32, KeepMemory>;

/// What the plough pass did (F5, the flight log, the harness). Counts since the start unless they say "tick".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PloughStats {
    /// Blocks switched off for physics right now (ploughed or pinned).
    pub ploughed: usize,
    /// Blocks switched off this tick: by fast bodies' look-ahead, and by the pin rule.
    pub offs_tick: usize,
    pub pin_offs_tick: usize,
    /// Blocks switched off since the start, and given back.
    pub offs: u64,
    pub released: u64,
    /// The most blocks switched off in one tick so far.
    pub max_offs_tick: usize,
    /// Bodies faster than the plough speed this tick.
    pub fast_bodies: usize,
    /// Momentum paid by bodies this tick for the grains they met last tick (kg·px/s, y DOWN), and debts whose body had
    /// gone (they go to the world: `crumble/plough.rs`'s ledger).
    pub paid: (f64, f64),
    pub dropped: (f64, f64),
}

/// What a body owes for the grains it met: the summed impulse (kg·px/s, y DOWN) and where to push (world px, the
/// middle of the met pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Debt {
    pub impulse: (f64, f64),
    pub at: (f64, f64),
}

/// Is this pixel byte a LOOSE GRAIN: a powder (sand, gravel), a crumb (LOOSE), or held generated sand (a powder
/// held in place until disturbed)? Placed sand fixed for good (FIXED alone) and packed crumbs are firm.
pub fn is_loose_grain(table: &MaterialTable, cell: u8) -> bool {
    cell != 0
        && (table.kind(cell) == Behaviour::Powder
            || (is_held(cell) && table.get(Material::from_u8(cell)).behaviour == Behaviour::Powder))
}

/// [`is_loose_grain`] for every byte, once (`Physics::grains`).
pub(super) fn grain_table(table: &MaterialTable) -> [bool; 256] {
    let mut out = [false; 256];
    for byte in 0..=255u8 {
        out[byte as usize] = is_loose_grain(table, byte);
    }
    out
}

/// The blocks (inclusive ranges bx0..=bx1, by0..=by1) a world-pixel box (x0, y0)..(x1, y1), ends excluded, overlaps.
fn blocks_of(x0: f64, y0: f64, x1: f64, y1: f64) -> (i64, i64, i64, i64) {
    let b = BLOCK_PX as f64;
    (
        (x0 / b).floor() as i64,
        (y0 / b).floor() as i64,
        ((x1 - 1e-6) / b).floor() as i64,
        ((y1 - 1e-6) / b).floor() as i64,
    )
}

/// A body's look-ahead box: its footprint's bounds joined with themselves moved by `v` × `dt` (px), plus 1 px all
/// round. Not a setting: it is the geometry of one tick.
pub(crate) fn look_ahead(
    bounds: (i64, i64, i64, i64),
    v: (f64, f64),
    dt: f64,
) -> (f64, f64, f64, f64) {
    let (x0, y0, x1, y1) = (
        bounds.0 as f64,
        bounds.1 as f64,
        bounds.2 as f64,
        bounds.3 as f64,
    );
    let (dx, dy) = (v.0 * dt, v.1 * dt);
    (
        x0 + dx.min(0.0) - 1.0,
        y0 + dy.min(0.0) - 1.0,
        x1 + dx.max(0.0) + 1.0,
        y1 + dy.max(0.0) + 1.0,
    )
}

impl Physics {
    /// Is block (bx, by) soft right now (solid for physics only because of loose grains)? Planet rows only.
    fn is_soft(&self, bx: i64, by: i64) -> bool {
        by >= 0 && by < self.size.height_blocks() && self.soft[self.block_index(bx, by)]
    }

    /// The plough pass, before the step (see the file header). `rule` (off: every ploughed block is given back and
    /// nothing else happens, so `bodies.grains: today` is exactly the old world); `was` = the bodies that ploughed
    /// last tick, with the keep rule's memory of each ([`PloughRule::ploughs_at`]). `covered(bx, by)`: does a
    /// footprint cover the block (such a block never switches on). Returns the bodies ploughing this tick (they meet
    /// the grains they cover), with their memory for next tick.
    pub fn plough_before_step(
        &mut self,
        world: &World,
        bodies: &[PloughBody],
        rule: PloughRule,
        was: &Ploughing,
        dt: f64,
        covered: impl Fn(i64, i64) -> bool,
    ) -> Ploughing {
        let mut want: BTreeSet<(i64, i64)> = BTreeSet::new();
        let mut fast = Ploughing::new();
        let mut pin_want = 0;
        if rule.on {
            for b in bodies {
                let Some((v, awake)) = self.body_speed(b.id) else {
                    continue;
                };
                if let Some(m) = rule.ploughs_at(v, was.get(&b.id)) {
                    fast.insert(b.id, m);
                    let (x0, y0, x1, y1) = look_ahead(b.bounds, v, dt);
                    self.soft_blocks_in(blocks_of(x0, y0, x1, y1), &mut want);
                }
                if rule.pin && awake {
                    let before = want.len();
                    self.soft_blocks_in(self.pin_band(b.bounds), &mut want);
                    pin_want += want.len() - before;
                }
            }
        }
        self.release_ploughed(world, &want, &covered);
        let mut offs = 0;
        for &(bx, by) in &want {
            if self.solid_at(bx, by) {
                self.set_block(bx, by, false);
                self.stats.terrain_edits += 1;
                offs += 1;
            }
            self.ploughed
                .insert((bx.rem_euclid(self.size.width_blocks()), by));
        }
        let s = &mut self.stats.plough;
        s.offs_tick = offs;
        s.pin_offs_tick = pin_want.min(offs);
        s.offs += offs as u64;
        s.max_offs_tick = s.max_offs_tick.max(offs);
        s.ploughed = self.ploughed.len();
        s.fast_bodies = fast.len();
        fast
    }

    /// The one-block band on top of a body's footprint bounds (the block row holding the pixel row just above it),
    /// as block ranges: the pin rule's band. WHY up = smaller y: gravity pulls towards +y everywhere in the world's
    /// strip, so "on top of" is always the row above.
    fn pin_band(&self, (x0, y0, x1, _): (i64, i64, i64, i64)) -> (i64, i64, i64, i64) {
        let row = (y0 - 1).div_euclid(BLOCK_PX);
        (
            x0.div_euclid(BLOCK_PX),
            row,
            (x1 - 1).div_euclid(BLOCK_PX),
            row,
        )
    }

    /// Add every soft block in these block ranges (wrapped x) that is solid now, or already ploughed, to `out`.
    fn soft_blocks_in(
        &self,
        (bx0, by0, bx1, by1): (i64, i64, i64, i64),
        out: &mut BTreeSet<(i64, i64)>,
    ) {
        let wb = self.size.width_blocks();
        for by in by0.max(0)..=by1.min(self.size.height_blocks() - 1) {
            for bx in bx0..=bx1 {
                let w = bx.rem_euclid(wb);
                let in_play = self.solid_at(w, by) || self.ploughed.contains(&(w, by));
                if in_play && self.is_soft(w, by) {
                    out.insert((w, by));
                }
            }
        }
    }

    /// Body `id`'s speed in world px/s (y DOWN) and whether it is awake; None for a piece that isn't a moving
    /// (dynamic) body.
    fn body_speed(&self, id: u32) -> Option<((f64, f64), bool)> {
        let rb = self.world.bodies.get(*self.pieces.get(&id)?)?;
        if !rb.is_dynamic() {
            return None;
        }
        let v = rb.linvel();
        Some((
            (v.x as f64 * PX_PER_M, -(v.y as f64) * PX_PER_M),
            !rb.is_sleeping(),
        ))
    }

    /// Give back every ploughed block no body wants this tick: covered by a footprint, it is carved instead (it comes
    /// back with `release_carved`, never around a body: V-0010 M8); otherwise it is counted from its pixels again and
    /// switched on if it still holds enough.
    fn release_ploughed(
        &mut self,
        world: &World,
        want: &BTreeSet<(i64, i64)>,
        covered: &impl Fn(i64, i64) -> bool,
    ) {
        if self.ploughed.is_empty() {
            return;
        }
        let free: Vec<(i64, i64)> = (self.ploughed.iter())
            .copied()
            .filter(|b| !want.contains(b))
            .collect();
        for (bx, by) in free {
            self.ploughed.remove(&(bx, by));
            self.stats.plough.released += 1;
            if covered(bx, by) {
                self.carved.insert((bx, by));
                continue;
            }
            if self.count_and_note_soft(world, bx, by) && !self.solid_at(bx, by) {
                self.set_block(bx, by, true);
                self.stats.terrain_edits += 1;
            }
        }
        self.stats.carved = self.carved.len();
    }

    /// Note what body `id` owes for the grains it met this tick (added to anything it already owes): paid at the
    /// start of the next step (see the file header).
    pub fn owe(&mut self, id: u32, debt: Debt) {
        let d = self.debts.entry(id).or_default();
        let total = (d.impulse.0 + debt.impulse.0, d.impulse.1 + debt.impulse.1);
        // The push point: the two debts' points weighted by their size (the same point when there's one).
        let (w0, w1) = (
            d.impulse.0.hypot(d.impulse.1),
            debt.impulse.0.hypot(debt.impulse.1),
        );
        d.at = if w0 + w1 > 0.0 {
            (
                (d.at.0 * w0 + debt.at.0 * w1) / (w0 + w1),
                (d.at.1 * w0 + debt.at.1 * w1) / (w0 + w1),
            )
        } else {
            debt.at
        };
        d.impulse = total;
    }

    /// Pay (or drop) every debt now, without a step: the crumble step calls this when no piece is left to step, so a
    /// debt never waits past its tick and the ledger's `due` always meets its `paid` + `dropped` the next tick.
    pub fn settle_debts(&mut self) {
        (self.stats.plough.paid, self.stats.plough.dropped) = ((0.0, 0.0), (0.0, 0.0));
        self.pay_debts();
    }

    /// Pay every debt (in `step_in`, after the force pass): an impulse at the middle of the met pixels, noted as
    /// expected so the landing check doesn't read ploughing as a hit. A debt whose body has gone is dropped into the
    /// ledger's world column (`PloughStats::dropped`).
    pub(super) fn pay_debts(&mut self) {
        let debts = std::mem::take(&mut self.debts);
        let (mut paid, mut dropped) = ((0.0, 0.0), (0.0, 0.0));
        for (id, d) in debts {
            let at = self.to_rapier(d.at.0, d.at.1);
            let body = (self.pieces.get(&id))
                .and_then(|h| self.world.bodies.get_mut(*h))
                .filter(|rb| rb.is_dynamic() && rb.mass() > 0.0);
            let Some(rb) = body else {
                dropped = (dropped.0 + d.impulse.0, dropped.1 + d.impulse.1);
                continue;
            };
            // Rapier: metres and y UP; the debt: px and y DOWN.
            let j = Vector::new(
                (d.impulse.0 / PX_PER_M) as f32,
                (-d.impulse.1 / PX_PER_M) as f32,
            );
            rb.apply_impulse_at_point(j, at, true);
            let m = rb.mass() as f64;
            paid = (paid.0 + d.impulse.0, paid.1 + d.impulse.1);
            self.ring
                .add_expected(id, (d.impulse.0 / m, d.impulse.1 / m));
        }
        // Added up, not set: with `physics/apart.rs` each group pays its own (`step_in` starts both at nothing).
        let s = &mut self.stats.plough;
        s.paid = (s.paid.0 + paid.0, s.paid.1 + paid.1);
        s.dropped = (s.dropped.0 + dropped.0, s.dropped.1 + dropped.1);
    }

    /// The blocks switched off for ploughing now (tests).
    #[cfg(test)]
    pub(crate) fn ploughed_blocks(&self) -> &BTreeSet<(i64, i64)> {
        &self.ploughed
    }

    /// Set body `id`'s velocity, world px/s with y DOWN (tests: throw a body).
    #[cfg(test)]
    pub(crate) fn set_velocity_px(&mut self, id: u32, (vx, vy): (f64, f64)) {
        let h = self.pieces[&id];
        let v = Vector::new((vx / PX_PER_M) as f32, (-vy / PX_PER_M) as f32);
        self.world.bodies[h].set_linvel(v, true);
    }

    /// Is block (bx, by) solid for physics AND soft (tests: the proptest's "no soft block switched on inside a
    /// footprint")?
    #[cfg(test)]
    pub(crate) fn soft_and_solid(&self, bx: i64, by: i64) -> bool {
        let bx = bx.rem_euclid(self.size.width_blocks());
        self.is_solid_block(bx, by) && self.is_soft(bx, by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::{Bitmap, Pose as PiecePose};
    use sa_world::WorldSize;

    /// A small world (4 × 4 chunks): stone below row 192, a sand heap 24 px tall on it (x 120..200), air above.
    fn heap() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 192..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        for y in 168..192 {
            for x in 120..200 {
                w.set(x, y, Material::Sand);
            }
        }
        w
    }

    fn stone_block(w: i64, h: i64) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                b.set(x, y, Material::Stone as u8);
            }
        }
        b
    }

    /// The keep rule on speeds measured in the scripts (I-0161 run 2 S1, main agent's review). A ram into a heap
    /// (ram-sand-heap's ship: last fast at 304 px/s, then 13 ticks slowing to 75, the same way) keeps ploughing; a
    /// boat that bounced off the harbour's seabed (450 px/s down, then (-162, 73)) and one sinking steadily at
    /// 230 px/s after its fall stop ploughing: they rest on the sand. Fail-first: with the old rule (any time, any way)
    /// the sinking boat ploughed for all 47 ticks.
    #[test]
    fn the_keep_rule_keeps_a_ram_but_not_a_burrowing_boat() {
        let rule = |keep_ticks, keep_cos| PloughRule {
            on: true,
            speed: 300.0,
            keep: 0.25,
            keep_ticks,
            keep_cos,
            keep_slowing: 1.0,
            pin: true,
        };
        // How many ticks of `vs` the body ploughs, in a row from the first.
        let ploughs = |r: PloughRule, vs: &[(f64, f64)]| {
            let mut was = None;
            let mut n = 0;
            for &v in vs {
                was = r.ploughs_at(v, was.as_ref());
                if was.is_none() {
                    break;
                }
                n += 1;
            }
            n
        };
        let ram: Vec<(f64, f64)> = [
            400.0, 311.0, 304.0, 278.0, 255.0, 231.0, 209.0, 191.0, 178.0, 168.0, 156.0,
        ]
        .iter()
        .chain(&[143.0, 131.0, 102.0, 86.0, 76.0])
        .map(|&x| (x, 0.0))
        .collect();
        let bounce = [(0.0, 450.0), (-162.0, 73.0), (-170.0, 92.0)];
        let mut sink = vec![(0.0, 340.0), (0.0, 332.0)];
        sink.extend(std::iter::repeat_n((0.0, 230.0), 47));
        let new = rule(20, 45f64.to_radians().cos());
        assert_eq!(ploughs(new, &ram), ram.len(), "the ram ploughs through");
        assert_eq!(ploughs(new, &bounce), 1, "bounced off: ground again");
        assert_eq!(
            ploughs(new, &sink),
            2 + 20,
            "sinking: 20 ticks after its last fast tick, ground again"
        );
        let old = rule(u32::MAX, -1.0);
        assert_eq!(
            ploughs(old, &sink),
            sink.len(),
            "the old rule: burrowed all the way"
        );
        assert_eq!(ploughs(old, &bounce), bounce.len());
        // A ram through a long heap, still slowing 4 px/s a tick when the window ends (the proptest's find: 136 px/s,
        // 21 ticks in), keeps on down to the share; one that stops slowing after the window is ground again.
        let long: Vec<(f64, f64)> = std::iter::once(310.0)
            .chain((0..45).map(|k| 296.0 - 4.0 * k as f64))
            .map(|x| (x, 0.0))
            .collect();
        assert_eq!(
            ploughs(new, &long),
            long.len(),
            "still paying for grains: keeps ploughing"
        );
        // 1 fast tick, 24 slowing (4 past the window), one more drop to 196, then level: ground at the first level.
        let mut levels: Vec<(f64, f64)> = long[..25].to_vec();
        levels.extend(std::iter::repeat_n((196.0, 0.0), 10));
        assert_eq!(
            ploughs(new, &levels),
            26,
            "past the window and no longer slowing: ground"
        );
    }

    /// The table and words: sand, gravel, a dirt crumb and held sand are loose grains; stone, packed dirt, placed
    /// sand fixed for good and water aren't.
    #[test]
    fn loose_grains_are_powders_crumbs_and_held_sand() {
        let t = MaterialTable::builtin();
        let sand = Material::Sand as u8;
        assert!(is_loose_grain(&t, sand));
        assert!(is_loose_grain(&t, Material::Gravel as u8));
        assert!(is_loose_grain(&t, Material::Dirt as u8 | sa_world::LOOSE));
        assert!(is_loose_grain(&t, sand | sa_world::HELD));
        assert!(!is_loose_grain(&t, Material::Stone as u8));
        assert!(!is_loose_grain(&t, Material::Dirt as u8));
        assert!(!is_loose_grain(&t, sand | sa_world::FIXED));
        assert!(!is_loose_grain(&t, Material::Water as u8));
        assert!(!is_loose_grain(&t, 0));
    }

    /// Sand blocks are soft, stone ones aren't, and a block of half stone, half sand is soft (its firm pixels alone
    /// don't reach the hold line).
    #[test]
    fn soft_blocks_are_solid_only_because_of_grains() {
        let mut w = heap();
        for y in 192..196 {
            for x in 120..128 {
                w.set(x, y, Material::Sand); // block (15, 24): 32 stone + 32 sand
            }
        }
        let p = Physics::new(&w, &MaterialTable::builtin(), 32);
        assert!(
            p.is_solid_block(16, 22) && p.is_soft(16, 22),
            "a sand block"
        );
        assert!(
            p.is_solid_block(16, 25) && !p.is_soft(16, 25),
            "a stone block"
        );
        assert!(
            p.is_solid_block(15, 24) && !p.is_soft(15, 24),
            "32 stone reach the line"
        );
        assert!(!p.is_soft(5, 5), "air");
    }

    /// A fast body's look-ahead switches the soft blocks it can reach this tick off, never stone; once it has
    /// gone (slow, far) they come back on from their pixels. With the rule off nothing is switched.
    #[test]
    fn the_look_ahead_switches_soft_blocks_off_and_gives_them_back() {
        let w = heap();
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let pose = PiecePose {
            x: 108.0,
            y: 182.0,
            angle: 0.0,
        };
        p.add_piece(1, &stone_block(16, 16), pose, 32, 10.0);
        let rb = p.pieces[&1];
        p.world.bodies[rb].set_linvel(Vector::new(400.0 / 16.0, 0.0), true);
        let body = PloughBody {
            id: 1,
            bounds: (100, 174, 116, 190),
        };
        let off = |p: &mut Physics, on: bool| {
            let rule = PloughRule {
                on,
                speed: 300.0,
                keep: 0.25,
                keep_ticks: 20,
                keep_cos: 0.7,
                keep_slowing: 1.0,
                pin: true,
            };
            p.plough_before_step(&w, &[body], rule, &Ploughing::new(), 1.0 / 60.0, |_, _| {
                false
            })
        };
        assert!(off(&mut p, false).is_empty());
        assert!(p.ploughed.is_empty() && p.is_solid_block(15, 22));
        // Moving down into the stone too: the look-ahead reaches row 24 (stone), which must never be switched off.
        p.world.bodies[rb].set_linvel(Vector::new(400.0 / 16.0, -400.0 / 16.0), true);
        off(&mut p, true);
        assert!(
            (12..17).all(|bx| p.is_solid_block(bx, 24)),
            "firm blocks never ploughed"
        );
        p.world.bodies[rb].set_linvel(Vector::new(400.0 / 16.0, 0.0), true);
        let fast = off(&mut p, true);
        assert_eq!(fast.keys().copied().collect::<Vec<_>>(), vec![1]);
        assert!(
            !p.is_solid_block(15, 22) && !p.is_solid_block(15, 23),
            "the heap's edge ahead"
        );
        assert!(p.is_solid_block(16, 22), "beyond this tick's reach");
        assert!(p.is_solid_block(14, 24), "stone below stays");
        p.world.bodies[rb].set_linvel(Vector::ZERO, true);
        let fast = off(&mut p, true);
        assert!(fast.is_empty());
        assert!(
            p.ploughed.is_empty() && p.is_solid_block(15, 22),
            "given back"
        );
    }

    /// The pin rule: an awake body with sand on its top has the sand's blocks switched off at any speed; a covered
    /// block given back stays off (carved), never on round a body.
    #[test]
    fn the_pin_rule_frees_a_body_under_sand_and_covered_blocks_stay_off() {
        let mut w = heap();
        for y in 140..168 {
            for x in 40..72 {
                w.set(x, y, Material::Sand); // a pile on top of a body at y 168..184 (x 40..72)
            }
        }
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let pose = PiecePose {
            x: 56.0,
            y: 176.0,
            angle: 0.0,
        };
        p.add_piece(1, &stone_block(32, 16), pose, 32, 10.0);
        let body = PloughBody {
            id: 1,
            bounds: (40, 168, 72, 184),
        };
        let rule = |pin| PloughRule {
            on: true,
            speed: 300.0,
            keep: 0.25,
            keep_ticks: 20,
            keep_cos: 0.7,
            keep_slowing: 1.0,
            pin,
        };
        let none = Ploughing::new();
        p.plough_before_step(&w, &[body], rule(true), &none, 1.0 / 60.0, |_, _| false);
        assert!(
            (5..9).all(|bx| !p.is_solid_block(bx, 20)),
            "the band on top is off"
        );
        assert!(
            (5..9).all(|bx| p.is_solid_block(bx, 19)),
            "only one block deep"
        );
        p.plough_before_step(&w, &[body], rule(false), &none, 1.0 / 60.0, |_, by| {
            by == 20
        });
        assert!(
            (5..9).all(|bx| !p.is_solid_block(bx, 20)),
            "covered: carved, not on"
        );
        assert!(p.ploughed.is_empty() && p.carved.len() == 4);
    }

    /// A debt is paid next step as an impulse: the body's momentum changes by exactly the debt (to f32 precision), the
    /// stats say so, and a debt whose body has gone is dropped (counted), not lost.
    #[test]
    fn debts_are_paid_as_an_impulse_next_step() {
        let w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let pose = PiecePose {
            x: 100.0,
            y: 100.0,
            angle: 0.0,
        };
        p.add_piece(1, &stone_block(16, 16), pose, 32, 10.0);
        p.step(1.0 / 60.0, 0.0);
        let m = p.piece_motion(1).unwrap().mass;
        p.owe(
            1,
            Debt {
                impulse: (-m * 100.0, 0.0),
                at: (100.0, 100.0),
            },
        );
        p.owe(
            7,
            Debt {
                impulse: (5.0, 0.0),
                at: (0.0, 0.0),
            },
        );
        p.step(1.0 / 60.0, 0.0);
        let v = p.piece_motion(1).unwrap();
        assert!((v.vx + 100.0).abs() < 1e-3, "slowed by 100 px/s: {}", v.vx);
        assert!(v.spin.abs() < 1e-3, "pushed through its middle: no turn");
        assert_eq!(p.stats.plough.paid, (-m * 100.0, 0.0));
        assert_eq!(p.stats.plough.dropped, (5.0, 0.0));
        p.step(1.0 / 60.0, 0.0);
        assert_eq!(p.stats.plough.paid, (0.0, 0.0), "paid once");
    }
}
