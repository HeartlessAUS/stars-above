//! # Falling pieces in a save (M6, plan G-0018)
//!
//! Turns the pieces and what break-off remembers between ticks into a [`PiecesSection`] and back:
//! - every piece: its own pixels (so nothing is made or lost), where it came from, its pose, whether it was resting,
//!   and its physics body exactly as Rapier held it (`physics/snapshot.rs`), so a piece caught mid-fall is loaded
//!   mid-fall, moving as fast; and the lost-piece safety net's memory of it (its last pose inside the world, frozen or
//!   not; review V-0010, H1);
//! - blocks waiting out the grace time (they break off on time after loading), blocks left unsupported by the world as
//!   loaded (they keep waiting for something to change next to them), the next piece id, and the physics seam;
//! - the blocks carved out of the physics terrain because a piece covers them (review V-0010, H2). WHY saved: the
//!   terrain is rebuilt from the pixels, and a carved block whose leftover sand reaches the hold line would come back
//!   solid with the piece inside it (the bug carving fixed). A save from before carving (pieces section version 1)
//!   carves what break-off would have: each piece's source blocks that a piece still covers.
//! - M4 slices 3–4 (pieces section version 3): each piece's `keep_body` flag and its motion and rest check (speed,
//!   spin, ticks slow, the tick it broke off), so it settles and chips exactly when it would have. Older saves take
//!   the speed from the body and count the rest from 0. Crumble's own tick count (the dice of chips, splashes and
//!   clashes) is the server's tick, set at load.
//!
//! Rebuilt rather than saved: the physics terrain (from the loaded pixels), the footprints and the mask (from the
//! poses). After loading, break-off looks at every unsupported block once (as when it's switched on), so nothing that
//! changed in the last tick before saving is missed. Not saved because they're empty between ticks: the pixels pieces
//! disturbed this tick (`disturbed`, handed to `held.rs` at the end of every tick), the outbox, the particles made
//! this tick (`spawns`, taken by the server in the same tick) and the chunks settled pieces went into
//! (`settled_chunks`, taken by the outboxes). Not saved because it's only a shortcut: `full_state` (with the piece
//! limit reached, regrouping the same waiting islands once more after loading gives the same waiting blocks).
//!
//! A child of `crumble.rs` (so it can see the private fields) to keep the hook there to one line.

use super::{
    BodyKind, Crumble, MASS_PER_DENSITY, Motion, Piece, area_fingerprint, average_density,
    bitmap_blocks,
};
use crate::physics::Physics;
use crate::piece::{Bitmap, Pose, footprint};
use crate::tuning::Tuning;
use sa_save::{MotionSave, PieceSave, PiecesSection};
use sa_sim::{Sim, Support};
use sa_world::{BLOCK_PX, MaterialTable, World};

/// The biggest piece a save may hold (pixels): the whole Spike 0 planet. Anything bigger is a damaged save.
const MAX_PIECE_PX: i64 = 8192 * 2048;

impl Crumble {
    /// The pieces and break-off's memory, for a save.
    pub(crate) fn to_save(&self) -> PiecesSection {
        let physics = self.physics.as_ref();
        PiecesSection {
            next_id: self.next_id,
            broken_off: self.stats.broken_off,
            pieces: self
                .pieces
                .values()
                .map(|p| PieceSave {
                    id: p.id,
                    w: p.bitmap.w,
                    h: p.bitmap.h,
                    cells: p.bitmap.cells.clone(),
                    origin: p.origin,
                    x: p.pose.x,
                    y: p.pose.y,
                    angle: p.pose.angle,
                    asleep: p.asleep,
                    body: physics.and_then(|ph| ph.body_save(p.id)),
                    last_good: (p.last_good.x, p.last_good.y, p.last_good.angle),
                    frozen: p.frozen,
                    keep_body: p.kind.keep_body(), // Spike 1 M3 A4: the kind, as the flag it always was
                    motion: Some(MotionSave {
                        vx: p.motion.vx,
                        vy: p.motion.vy,
                        spin: p.motion.spin,
                        slow_ticks: p.motion.slow_ticks,
                        born: p.motion.born,
                    }),
                })
                .collect(),
            waiting: self
                .waiting
                .iter()
                .map(|(&(bx, by), &n)| (bx, by, n))
                .collect(),
            dormant: self
                .dormant
                .iter()
                .map(|(&(bx, by), &print)| (bx, by, print))
                .collect(),
            looked: self.looked,
            seam_col: physics.map_or(0, |ph| ph.seam_col()),
            carved: Some(physics.map_or(Vec::new(), |ph| ph.carved_blocks())),
            lost_pieces: self.stats.lost_pieces,
        }
    }

    /// Put the pieces and break-off's memory back from a save. `world` must already hold the saved pixels (the
    /// physics terrain is counted from it); `tick` is the save's server tick. Returns a sentence for each piece that
    /// couldn't be loaded (a damaged save); the rest load.
    pub(crate) fn restore(
        &mut self,
        s: &PiecesSection,
        world: &World,
        table: &MaterialTable,
        t: &Tuning,
        sim: &mut Sim,
        tick: u64,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        // WHY the server's tick: crumble counts its own ticks alongside the server's (one `begin_tick` each), and
        // they seed the dice of chips, splashes and settle clashes (M4 slices 3–4). Not saved separately: it is
        // always the server's tick, so a loaded world throws the same particles the saved one would have.
        self.ticks = tick;
        self.next_id = s.next_id.max(1);
        self.stats.broken_off = s.broken_off;
        self.stats.lost_pieces = s.lost_pieces;
        self.waiting = s.waiting.iter().map(|&(x, y, n)| ((x, y), n)).collect();
        self.dormant = s.dormant.iter().map(|&(x, y, p)| ((x, y), p)).collect();
        self.looked = s.looked;
        // Look at every unsupported block once on the first tick (as when break-off is switched on).
        self.was_on = false;
        self.pieces.clear();
        self.prepare_physics(s, world, table, t);
        for ps in &s.pieces {
            match self.restore_piece(ps, table, t) {
                Ok(()) => {}
                Err(why) => problems.push(format!("piece {}: {why}; left out", ps.id)),
            }
        }
        self.rebuild_mask();
        if s.carved.is_none() {
            self.carve_like_break_off(world);
        }
        sim.set_pieces(self.mask.clone());
        self.stats.pieces = self.pieces.len();
        self.stats.awake = self.pieces.values().filter(|p| !p.asleep).count();
        problems
    }

    /// The save was made by an older world generator, so the untouched ground round it was generated again by this
    /// one and may differ. With `break_off_at_load` off, every unsupported block that isn't already waiting to break
    /// off is left dormant against the world as loaded now (as a new world's first look does), so the regenerated
    /// ground doesn't collapse just because it was generated differently. With it on, nothing to do: those blocks
    /// break off, as they would in a new world.
    pub(crate) fn keep_regenerated_ground_still(
        &mut self,
        world: &World,
        support: Option<&Support>,
        t: &Tuning,
    ) {
        let Some(support) = support.filter(|_| !t.break_off_at_load) else {
            return;
        };
        for b in support.unsupported() {
            if !self.waiting.contains_key(&b) {
                self.dormant.insert(b, area_fingerprint(world, b));
            }
        }
    }

    /// A save from before carving (pieces section version 1): carve what break-off would have carved, each piece's
    /// source blocks (`Physics::carve`), then give back at once those no piece covers any more.
    fn carve_like_break_off(&mut self, world: &World) {
        let Some(ph) = self.physics.as_mut() else {
            return;
        };
        for p in self.pieces.values() {
            ph.carve(bitmap_blocks(&p.bitmap, p.origin));
        }
        let mask = &self.mask;
        ph.release_carved(world, |bx, by| {
            mask.any_in(
                bx * BLOCK_PX,
                by * BLOCK_PX,
                (bx + 1) * BLOCK_PX,
                (by + 1) * BLOCK_PX,
            )
        });
        self.stats.physics = ph.stats;
    }

    /// The physics world for a loaded save: built if pieces need it (or break-off is on), counted with the save's
    /// hold line, and with its seam where the save had it (the bodies' saved positions are measured from it).
    fn prepare_physics(
        &mut self,
        s: &PiecesSection,
        world: &World,
        table: &MaterialTable,
        t: &Tuning,
    ) {
        let wanted = !s.pieces.is_empty() || (t.support.on && t.break_off);
        if self.physics.is_none() && wanted {
            self.physics = Some(Physics::new(world, table, t.support.hold_px));
        }
        if let Some(ph) = self.physics.as_mut() {
            if ph.hold_px() != t.support.hold_px {
                ph.rebuild_terrain(world, t.support.hold_px);
            }
            ph.move_seam(s.seam_col.rem_euclid(self.size.chunks_x as i64));
            // The blocks pieces had carved out stay out (a version 2 save; version 1: see `carve_like_break_off`).
            if let Some(carved) = &s.carved {
                ph.carve(carved.iter().copied());
            }
            self.stats.physics = ph.stats;
        }
    }

    /// Put one saved piece back: its pixels, its body, its footprint.
    fn restore_piece(
        &mut self,
        ps: &PieceSave,
        table: &MaterialTable,
        t: &Tuning,
    ) -> Result<(), String> {
        let sane = ps.w > 0 && ps.h > 0 && ps.w * ps.h <= MAX_PIECE_PX;
        if !sane || ps.cells.len() as i64 != ps.w * ps.h {
            return Err(format!(
                "its pixels don't fit its size ({} × {})",
                ps.w, ps.h
            ));
        }
        if !(ps.x.is_finite() && ps.y.is_finite() && ps.angle.is_finite()) {
            return Err("its position isn't a number".into());
        }
        if self.pieces.contains_key(&ps.id) {
            return Err("the id is used twice".into());
        }
        let bitmap = Bitmap {
            w: ps.w,
            h: ps.h,
            cells: ps.cells.clone(),
        };
        let pose = Pose {
            x: ps.x,
            y: ps.y,
            angle: ps.angle,
        };
        let last_good = Pose {
            x: ps.last_good.0,
            y: ps.last_good.1,
            angle: ps.last_good.2,
        };
        if let Some(ph) = self.physics.as_mut() {
            let density = average_density(table, &bitmap) * MASS_PER_DENSITY;
            ph.add_piece(ps.id, &bitmap, pose, t.support.hold_px, density);
            // Spike 1 M3 (C1): the same mass from its pixels as when it was made, so a load carries on exactly.
            ph.use_pixel_mass(ps.id, &bitmap, table, t.floating.per_material());
            match (&ps.body, ps.frozen) {
                (Some(body), frozen) => {
                    ph.set_body(ps.id, body, ps.asleep);
                    if frozen {
                        ph.fix_in_place(ps.id); // the safety net had frozen it: it stays put (V-0010, H1)
                    }
                }
                (None, true) => ph.freeze_piece(ps.id, pose),
                (None, false) => {}
            }
        }
        self.next_id = self.next_id.max(ps.id.saturating_add(1));
        // M4 slices 3–4: how it moves and its rest check. A save from before them (pieces version 1 or 2) has no
        // motion: take the speed from the body as loaded (what the last physics step left) and start the rest count
        // afresh, so it settles at most `rest_ticks` later than it would have.
        let motion = match ps.motion {
            Some(m) => Motion {
                vx: m.vx,
                vy: m.vy,
                spin: m.spin,
                slow_ticks: m.slow_ticks,
                born: m.born,
            },
            None => {
                let body = self.physics.as_ref().and_then(|ph| ph.piece_motion(ps.id));
                Motion {
                    vx: body.map_or(0.0, |m| m.vx),
                    vy: body.map_or(0.0, |m| m.vy),
                    spin: body.map_or(0.0, |m| m.spin),
                    slow_ticks: 0,
                    born: self.ticks,
                }
            }
        };
        let mut piece = Piece {
            id: ps.id,
            footprint: Vec::new(),
            footprint_bounds: (0, 0, 0, 0),
            bitmap,
            origin: ps.origin,
            pose,
            asleep: ps.asleep,
            moved: false,
            last_good,
            frozen: ps.frozen,
            // Spike 1 M3 A4: a kept body is `Lost` until the ships section names it a ship or a crate
            // (`ship/snapshot.rs`; `crumble/kind.rs` explains).
            kind: BodyKind::from_keep_body(ps.keep_body),
            motion,
            authors: super::Authors::default(), // HS-0: named by the `authors` section, if there is one
        };
        piece.set_footprint(footprint(&piece.bitmap, pose));
        self.pieces.insert(ps.id, piece);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::tests::flat_world;
    use sa_save::SaveFile;
    use sa_world::{Material, MaterialTable};

    /// What the M4 fixes (review V-0010) keep between ticks survives a save: the blocks carved out of the physics
    /// terrain (H2), a piece the lost-piece safety net froze (H1: it stays frozen, with the same last good pose) and
    /// the lost-piece count.
    #[test]
    fn carved_blocks_and_a_frozen_piece_come_back_from_a_save() {
        let mut world = flat_world();
        for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11)] {
            world.fill_block(bx, by, Material::Stone);
        }
        let base = world.clone();
        let mut s = Server::new(world);
        for _ in 0..20 {
            s.tick(); // breaks off after the grace time and starts to fall
        }
        let id = *s.pieces().keys().next().expect("a piece");
        // Pretend the safety net fired: freeze the piece where it is now.
        let pose = s.crumble.pieces[&id].pose;
        let physics = s.crumble.physics.as_mut().unwrap();
        physics.freeze_piece(id, pose);
        // And carve a block of solid ground, so the test can see it stay out of the terrain after loading.
        physics.carve([(5, 30)]);
        let piece = s.crumble.pieces.get_mut(&id).unwrap();
        (piece.frozen, piece.last_good) = (true, pose);
        s.crumble.stats.lost_pieces = 1;
        // Merge note (M4 slices 3–4): a frozen piece counts as resting, so with settling on it becomes pixels after
        // `rest_ticks` (settle.rs). This test is about the save keeping it frozen, so settling is off (saved with the
        // F5 numbers, so the loaded server has it off too).
        s.tuning.particles.settle = false;

        let bytes = s.snapshot(false).to_bytes().unwrap();
        let (file, _) = SaveFile::from_bytes(&bytes).unwrap();
        let (mut loaded, warnings) =
            Server::restore(base, MaterialTable::builtin(), &file).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (a, b) = (
            s.crumble.physics().unwrap(),
            loaded.crumble.physics().unwrap(),
        );
        assert_eq!(a.carved_blocks(), b.carved_blocks());
        assert!(
            b.carved_blocks().contains(&(5, 30)) && !b.is_solid_block(5, 30),
            "a carved block stays out of the terrain, whatever its pixels say"
        );
        let p = &loaded.crumble.pieces[&id];
        assert!(p.frozen && p.last_good == pose, "still frozen");
        assert_eq!(loaded.crumble_stats().lost_pieces, 1);
        assert_eq!(loaded.fingerprint(), s.fingerprint());
        for _ in 0..60 {
            loaded.tick();
        }
        assert_eq!(loaded.pieces()[&id].pose, pose, "frozen: it never moves");
    }
}
