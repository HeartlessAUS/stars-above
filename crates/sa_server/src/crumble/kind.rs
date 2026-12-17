//! # Body kinds: what a piece IS, and what it may do (Spike 1 M3 A4; outside review PH-07 item 1)
//!
//! **What it's for.** Before M3 one flag, `keep_body`, said "this piece never settles back into pixels", and three
//! places (settling, chips, crushing) each read it to make their own rule. M3 adds more rules (only ships have rooms;
//! a floating plank shouldn't settle on the water), so the rules now live here, in one place, as questions asked of a
//! piece's kind:
//!
//! ```text
//!                     can_settle(afloat)   can_chip   can_crush   floats*   has_rooms*
//!   Debris (broke off)   yes, unless afloat     yes         yes         yes       no
//!   Ship  (M5 hull)      no                     no          no          yes       yes
//!   Crate (in a hold)    no                     no          no          yes       no
//!   Lost  (frozen high)  no                     no          no          no        no
//!   * read by M3 slices B–E; nothing reads them yet
//! ```
//!
//! **Saving.** The save format doesn't change (no new section): a piece still saves `keep_body = kind != Debris`.
//! Loading reads `keep_body` as `Lost` (a kept body we know nothing more about), then the ships section names the
//! ships and crates (`ship/snapshot.rs` calls [`Crumble::set_kind`] for each). That gives every piece back the kind
//! it had, and the same rules as before for every kind.
//!
//! WHY a fourth kind (`Lost`, not in plan G-0024's list): the lost-above safety net (Spike 1 M1, B3) froze a piece
//! and set `keep_body` so settling never wrote its pixels far outside the world. Calling such a piece a crate would
//! be wrong (slice C would make it float), and calling it debris would let it settle. `Lost` keeps exactly today's
//! rules for it.

use super::{Crumble, Piece};

/// What a falling piece is (see the file header for what each may do).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyKind {
    /// Broke off the ground (or was spawned loose): settles back into pixels once it rests.
    #[default]
    Debris,
    /// A ship's hull (M5): stays a body for ever.
    Ship,
    /// A loose crate in a ship's hold (M5): stays a body for ever.
    Crate,
    /// Frozen by the lost-above safety net (Spike 1 M1, B3), or a kept body a save doesn't name: stays a body,
    /// never moves again.
    Lost,
}

impl BodyKind {
    /// May it settle back into pixels once it rests? Only debris, and (M3 slice C) not while it floats on water
    /// (`afloat`: touching water with nothing solid under it; the server's floating step decides, `floating/
    /// buoyancy.rs`).
    pub fn can_settle(self, afloat: bool) -> bool {
        self == BodyKind::Debris && !afloat
    }

    /// May hard knocks chip pixels off it? Only debris. WHY not ships: a ship's thruster changes its speed in a way
    /// gravity didn't, which `chips.rs` would read as a hit, and a hull worn away on every landing isn't Hearty's plan
    /// (damage is I-0012, later).
    pub fn can_chip(self) -> bool {
        self == BodyKind::Debris
    }

    /// May a player trapped inside it crush its pixels into crumbs? Only debris (a ship's or crate's pixels never
    /// leave it; a player wedged against one is left to `unstick` and Rapier's push).
    pub fn can_crush(self) -> bool {
        self == BodyKind::Debris
    }

    /// Does water hold it up (M3 slice C)? Everything that can still move.
    pub fn floats(self) -> bool {
        self != BodyKind::Lost
    }

    /// Does it have rooms that hold air and can flood (M3 slice D)? Only ships.
    pub fn has_rooms(self) -> bool {
        self == BodyKind::Ship
    }

    /// What the save's `keep_body` flag says (no format change: everything but debris was a kept body).
    pub fn keep_body(self) -> bool {
        self != BodyKind::Debris
    }

    /// The kind a loaded `keep_body` flag gives before the ships section names ships and crates.
    pub fn from_keep_body(keep_body: bool) -> BodyKind {
        if keep_body {
            BodyKind::Lost
        } else {
            BodyKind::Debris
        }
    }
}

impl Crumble {
    /// Set piece `id`'s kind (a new ship or crate, a loaded one named by the save's ships section). Returns false if
    /// there's no such piece.
    pub fn set_kind(&mut self, id: u32, kind: BodyKind) -> bool {
        match self.pieces.get_mut(&id) {
            Some(p) => {
                p.kind = kind;
                true
            }
            None => false,
        }
    }

    /// Spike 1 M3 (C4): the pieces afloat this tick (touching water, nothing solid under them): they may not settle
    /// into blocks ([`BodyKind::can_settle`] with `afloat` true). The server's floating step sets it every tick,
    /// empty with ⚠ `floating.settle_afloat` on or in Spike 0.
    pub(crate) fn set_afloat(&mut self, ids: std::collections::BTreeSet<u32>) {
        self.afloat = ids;
    }

    /// Is piece `id` afloat this tick (see [`Crumble::set_afloat`])?
    pub(crate) fn is_afloat(&self, id: u32) -> bool {
        self.afloat.contains(&id)
    }
}

impl Piece {
    /// What this piece is (see `crumble/kind.rs`).
    pub fn kind(&self) -> BodyKind {
        self.kind
    }
}

#[cfg(test)]
mod tests {
    use super::BodyKind::{self, *};

    /// Every kind gives the same answers `keep_body` gave before (settle, chip, crush: only when it was false), and
    /// the save flag goes out and comes back the same.
    #[test]
    fn the_kinds_keep_the_old_keep_body_rules() {
        for k in [Debris, Ship, Crate, Lost] {
            let kept = k.keep_body();
            assert_eq!(k.can_settle(false), !kept, "{k:?} settle");
            assert_eq!(k.can_chip(), !kept, "{k:?} chip");
            assert_eq!(k.can_crush(), !kept, "{k:?} crush");
            assert_eq!(
                BodyKind::from_keep_body(kept).keep_body(),
                kept,
                "{k:?} save"
            );
        }
        assert!(
            !Debris.can_settle(true),
            "a floating plank doesn't settle on the water"
        );
        assert!(Ship.has_rooms() && !Crate.has_rooms() && !Debris.has_rooms());
        assert!(Debris.floats() && Ship.floats() && Crate.floats() && !Lost.floats());
    }
}
