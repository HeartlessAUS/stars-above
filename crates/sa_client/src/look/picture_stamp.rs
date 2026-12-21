//! # When the window's cached piece pictures must all be redrawn (fix run 6, plan G-0036, issue E-0019)
//!
//! **What went wrong.** The window keeps each falling piece's and ship's pictures on the graphics card (its texture,
//! its underlay, the pixel styles' turned copies), found again by the piece's id and pixel `version`. But piece ids
//! start again at 1 in every world (a scenario loaded from the menu, a save loaded, joining a game), and the caches
//! were only emptied when the materials or the `look.ship_gaps` setting changed. So after float-lab (its crate is
//! piece 1), float-boat's boat (also piece 1, same version) was drawn with the crate's old picture, stretched to the
//! boat's size: big blurry blocks, with the real boat (the underlay) showing at the edges where the stretched
//! crate's see-through corners were. Hearty saw it in the pixel-perfect look, but every look had it. The other way
//! round (float-boat, then float-lab: E-0020) the crate was drawn as the boat, shrunk to 16 × 16, with the world's
//! dark air pocket round the real crate showing as a black staircase behind it.
//!
//! ```text
//!   world A: piece 1 = crate ──picture cached under "piece 1, version 0"
//!   load world B (generation + 1): piece 1 = boat ──cache hit on "piece 1, version 0"──► the crate, stretched ✗
//!   now: the stamp (world, materials, rooms filled) changed ──► every cached picture dropped ──► the boat ✓
//! ```
//!
//! **The rule.** A cached piece picture belongs to one world: it is reused only while the world (the session's
//! `generation`), the materials file and the rooms setting are all unchanged. [`PictureStamp`] holds those three;
//! when it changes, the window drops every cached picture before drawing. Drawing only: nothing here reaches the
//! world, the server or a fingerprint.

use crate::session::Session;

/// Everything a cached piece picture depends on besides the piece's own id and version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureStamp {
    /// The session's world generation: it goes up whenever a new world replaces this one (piece ids restart then).
    pub world: u32,
    /// The materials file's version (colours).
    pub materials: u32,
    /// `look.ship_gaps` is "filled": ships' rooms painted dark (fix run 4, E-0011).
    pub rooms_filled: bool,
}

impl PictureStamp {
    /// The stamp for `session` right now, with the rooms setting `rooms_filled`.
    pub fn of(session: &Session, rooms_filled: bool) -> PictureStamp {
        PictureStamp {
            world: session.generation,
            materials: session.materials_version,
            rooms_filled,
        }
    }

    /// Should every cached picture made under `built` (None: nothing made yet) be dropped before drawing with `now`?
    pub fn must_redraw(built: Option<PictureStamp>, now: PictureStamp) -> bool {
        built != Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::PlayerInput;

    fn scenarios() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
    }

    /// The ids of the pieces the session has drawn pictures for, with their versions, after `ticks` ticks.
    fn pieces_after(s: &mut Session, ticks: usize) -> Vec<(u32, u32)> {
        for _ in 0..ticks {
            s.step(PlayerInput::default());
        }
        s.pieces.values().map(|p| (p.id, p.version)).collect()
    }

    /// E-0019: float-lab's crate and float-boat's boat are both piece 1 with the same version, so a picture cache
    /// keyed by (id, version) alone hands the boat the crate's picture. The stamp changes with the world, so the
    /// window drops that cache first.
    #[test]
    fn a_new_world_reuses_piece_ids_so_its_pictures_are_redrawn() {
        let (mut s, problem) = Session::start(scenarios(), "float-lab");
        assert!(problem.is_none(), "{problem:?}");
        let before = pieces_after(&mut s, 5);
        let built = PictureStamp::of(&s, true);
        assert!(
            !PictureStamp::must_redraw(Some(built), built),
            "same world: keep the pictures"
        );

        s.load_named("float-boat").expect("float-boat loads");
        let after = pieces_after(&mut s, 5);
        // WHY this matters: the same (id, version) names a different piece in the new world.
        assert!(
            after.iter().any(|p| before.contains(p)),
            "ids restart in a new world: {before:?} vs {after:?}"
        );
        let now = PictureStamp::of(&s, true);
        assert!(
            PictureStamp::must_redraw(Some(built), now),
            "a new world drops every picture"
        );
    }

    /// The other two reasons to redraw (they were the only ones before fix run 6), and the first frame.
    #[test]
    fn materials_rooms_and_the_first_frame_redraw_too() {
        let base = PictureStamp {
            world: 3,
            materials: 2,
            rooms_filled: true,
        };
        assert!(PictureStamp::must_redraw(None, base));
        for changed in [
            PictureStamp {
                materials: 3,
                ..base
            },
            PictureStamp {
                rooms_filled: false,
                ..base
            },
            PictureStamp { world: 4, ..base },
        ] {
            assert!(
                PictureStamp::must_redraw(Some(base), changed),
                "{changed:?}"
            );
        }
    }
}
