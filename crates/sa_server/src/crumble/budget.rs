//! # The piece budget for floating and orbiting pieces (Spike 1 M3 run 5b; wrap-up finding 3, Q-0032 option 1)
//!
//! **What it's for.** Break-off makes at most `max_pieces` (200) pieces at once; past that, unsupported blocks wait
//! in place (red in F6) until a piece is gone. Two kinds of piece never go: debris afloat on water (it may not settle
//! there, C4) and wreckage in orbit (it orbits for ever, Hearty's Q-0030). Enough of them and every collapse in the
//! world stalls for good. Hearty's pick (Q-0032, 18 Dec): give them a budget of their own.
//!
//! ```text
//!   pieces now ─┬─ "permanent": afloat (buoyancy's C4 test), orbiting (`sky/wreck.rs`), or kept a body by a closed
//!               │    room (a raft ashore, Spike 1 M4 slice 2b, `floating/body_settle.rs`)
//!               └─ the rest
//!   counted toward max_pieces = all pieces − min(permanent, max_permanent_pieces)
//!   e.g. 200 limit, 150 floating planks, budget 100: 200 − 100 = 100 counted → 100 more can still break off
//! ```
//!
//! More permanent pieces than the budget count as ordinary pieces again (so the total stays bounded at
//! `max_pieces + max_permanent_pieces`). `max_permanent_pieces` 0 = every piece counts, the old way.
//!
//! WHY only counted when the limit is near: the count looks at every piece (a float test reading and the orbit test),
//! and below the limit it can't change anything, so ordinary ticks don't pay for it and no fingerprint moves.
//!
//! Not built (Q-0032's option 2, later and off by default): floating debris slowly waterlogging and sinking
//! (I-0116) and wreckage parking on rails (I-0088).

use super::Crumble;
use crate::Server;
use crate::tuning::Tuning;

impl Crumble {
    /// Note how many pieces are permanent now (the server counts them before break-off, [`Server::note_permanent`]).
    pub(crate) fn set_permanent(&mut self, n: usize) {
        self.permanent = n;
        self.stats.permanent = n;
    }

    /// The pieces that count toward `max_pieces`: all of them but the permanent ones within their own budget.
    pub(super) fn counted_pieces(&self, t: &Tuning) -> usize {
        let excused = self.permanent.min(t.max_permanent_pieces as usize);
        self.pieces.len().saturating_sub(excused)
    }
}

impl Server {
    /// Before break-off: count the permanent pieces (afloat, orbiting, rafts ashore), but only when the piece limit is
    /// in reach (see the file header); otherwise 0, which changes nothing below the limit.
    pub(crate) fn note_permanent(&mut self) {
        let near = self.crumble.pieces().len() >= self.tuning.max_pieces as usize;
        let n = if near && self.tuning.max_permanent_pieces > 0 {
            self.permanent_pieces()
        } else {
            0
        };
        self.crumble.set_permanent(n);
    }

    /// HS-0: how many blocks of the ground players placed (F3, `crumble/authors.rs`).
    pub fn placed_blocks(&self) -> usize {
        self.crumble.placed_blocks()
    }

    /// How many pieces are permanent now: afloat on water (buoyancy's C4 test), orbiting (`sky/wreck.rs`), or kept by a
    /// closed room (slice 2b).
    pub fn permanent_pieces(&self) -> usize {
        let orbiting = self.orbiting_ids();
        let kept = self.kept_by_rooms();
        (self.crumble.pieces().keys())
            .filter(|&&id| {
                self.float_info(id).is_some_and(|f| f.afloat)
                    || orbiting.contains(&id)
                    || kept.contains(&id)
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use sa_world::{Material, World, WorldSize};

    /// A basin of still water 192 px wide, 48 deep, its surface at y 160, in a stone floor.
    fn basin() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 160..256 {
            for x in 0..256 {
                let water = (32..224).contains(&x) && y < 208;
                w.set(
                    x,
                    y,
                    if water {
                        Material::Water
                    } else {
                        Material::Stone
                    },
                );
            }
        }
        w
    }

    /// Fail-first (finding 3): with the piece limit (2) full of planks afloat, a loose stone block (unsupported in the
    /// world as loaded) breaks off with the budget on (default 100), and waits for ever with it off (0, the old way).
    #[test]
    fn floating_pieces_dont_stall_collapses() {
        for budget in [100, 0] {
            let mut w = basin();
            for (x, y) in (8..16).flat_map(|x| (96..104).map(move |y| (x, y))) {
                w.set(x, y, Material::Stone); // block (1, 12): in the air over the left quay
            }
            let mut s = Server::new(w);
            s.tuning.max_pieces = 2;
            s.tuning.max_permanent_pieces = budget;
            for x in [60, 120] {
                s.add_rock((x, 148), 16, 8, Material::Crate as u8); // planks: they float
            }
            for _ in 0..240 {
                s.tick();
            }
            assert_eq!(
                s.permanent_pieces(),
                2,
                "budget {budget}: both planks afloat"
            );
            let broke = s.crumble.stats.broken_off;
            if budget == 0 {
                assert_eq!(broke, 0, "the old way: the limit is full, the block waits");
                assert!(s.crumble.stats.waiting > 0, "the block waits (red in F6)");
            } else {
                assert_eq!(broke, 1, "the loose block broke off");
                assert_eq!(s.crumble.stats.permanent, 2);
            }
        }
    }
}
