//! # Drawing a player aboard a ship on our own copy of its deck (Spike 1 M3 B4; outside review GP-05)
//!
//! **What it's for.** The server tells every window where each player is in the world AND, for one standing aboard a
//! ship, where their feet are in that ship's own frame (`PlayerState::aboard`). Each window blends ships and other
//! players on its own timing (ships: between their last two poses; other players: over the gap between position
//! messages, `net_play.rs`), so a player drawn at their blended WORLD spot jitters against a deck drawn at its
//! blended pose: on a ship sliding at 300 px/s, a blend one tick apart is 5 px. So a player aboard is drawn by their
//! feet on OUR drawn pose of their ship:
//!
//! ```text
//!   Players msg ─► Others (net_play.rs): blends the feet (u, v) in the ship's frame, like the world spot
//!   others_draw ─► aboard_draw_spot (here): feet → world by the ship's DRAWN pose (`piece_draw_pose`)
//!               ─► the upright box's top-left = feet − (5, 22): the figure stands on the deck we draw
//! ```
//!
//! If we don't know the ship (not sent to us yet, or just gone) the world spot from the server is used, as before.

use super::Session;
use sa_server::{PLAYER_H, PLAYER_W, PieceAt, to_world};

impl Session {
    /// Where to draw a player whose feet are at `(u, v)` aboard ship `ship` (its own pixels): the top-left of their
    /// upright box, standing on our drawn pose of that ship. None if we don't have that ship.
    pub(super) fn aboard_draw_spot(&self, (ship, u, v): (u32, f64, f64)) -> Option<(f64, f64)> {
        let piece = self.pieces.get(&ship)?;
        let p = self.piece_draw_pose(piece);
        let pose = PieceAt {
            x: p.x,
            y: p.y,
            angle: p.angle,
        };
        let (fx, fy) = to_world(pose, (u, v));
        let width = self.world.size().width_px() as f64;
        Some((
            (fx - PLAYER_W as f64 / 2.0).rem_euclid(width),
            fy - PLAYER_H as f64,
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::session::{ClientPiece, Session};
    use sa_net::{PiecePose, PlayerState};
    use sa_server::{PLAYER_H, PLAYER_W, PieceAt, to_world};
    use std::path::PathBuf;

    /// A player aboard is drawn standing on the ship as WE draw it: their feet are the ship-frame feet turned into the
    /// world by our drawn pose, whatever world spot the server sent; with an unknown ship there's no aboard spot.
    #[test]
    fn a_player_aboard_stands_on_our_drawn_deck() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let mut s = Session::start(dir, "default").0;
        let pose = PiecePose {
            id: 4,
            x: 300.0,
            y: 200.0,
            angle: 0.3,
        };
        let piece = ClientPiece {
            id: 4,
            w: 8,
            h: 8,
            cells: vec![1; 64],
            origin: (0, 0),
            pose,
            prev: pose,
            version: 0,
        };
        s.pieces.insert(4, piece);
        let at = s
            .aboard_draw_spot((4, 2.5, -20.0))
            .expect("ship 4 is known");
        let ship = PieceAt {
            x: 300.0,
            y: 200.0,
            angle: 0.3,
        };
        let want = to_world(ship, (2.5, -20.0));
        let feet = (at.0 + PLAYER_W as f64 / 2.0, at.1 + PLAYER_H as f64);
        assert!((feet.0 - want.0).abs() < 1e-9 && (feet.1 - want.1).abs() < 1e-9);
        assert_eq!(s.aboard_draw_spot((9, 0.0, 0.0)), None, "unknown ship");
        // Through others_draw: another player aboard ship 4 is drawn there, not at the world spot the server sent.
        let me = s.me().id;
        let other = PlayerState {
            id: me + 1,
            x: 999.0,
            y: 999.0,
            aboard: Some((4, 2.5, -20.0)),
            ..PlayerState::default()
        };
        let width = s.world.size().width_px() as f64;
        s.others.arrived(1, vec![other], me, width);
        let (_, x, y, _) = s.others_draw()[0];
        assert!(
            (x - at.0).abs() < 1e-9 && (y - at.1).abs() < 1e-9,
            "{x}, {y}"
        );
    }
}
