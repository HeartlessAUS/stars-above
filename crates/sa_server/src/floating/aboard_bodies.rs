//! # Walking aboard any big body: handing players back when the body goes (plan G-0045 slice 3)
//!
//! **What it's for.** Since slice 3 any body big enough (`bodies.min_size_blocks` each way, `crumble/caps.rs`) gets a
//! frame to walk aboard in, not only ships: a raft, a broken boat's half, a chunk sliding off a cliff. Ships never
//! settle, but those bodies do: a chunk that comes to rest turns back into blocks (`crumble/settle.rs`) and its piece
//! is gone. A player standing aboard it must be handed back to the planet at once, where they stand:
//!
//! ```text
//!   tick ─► … crumble.step ─► update_places ─► floating_after_physics (handovers, as for ships)
//!        ─► … crumble.settle (the chunk turns into blocks; settling keeps its pixels out of every player's box)
//!        ─► hand_back_from_gone_bodies (here): anyone still aboard a body that has gone ──► the planet, same world
//!           spot and speed (the body's frame from this tick's physics step is still there to work it out)
//! ```
//!
//! WHY here and not at the next tick's handover: between settling and the next tick's `floating_after_physics`, the
//! player would be aboard a piece that doesn't exist. The next tick's movement skips them (no piece to walk on) and
//! the physics step puts their box where a missing piece's pose says (nowhere useful). Handing them back in the
//! same tick keeps both from ever happening. A body that merely stops being big enough (cut smaller) still has its
//! piece, so the ordinary handover after the next physics step moves them off it (`aboard_tick.rs` `try_leave`).

use crate::Server;
use crate::place::Place;

impl Server {
    /// After settling: every player aboard a body whose piece has gone is handed back to the planet where they stand
    /// (see the file header), counted in `AboardStats::body_gone`. Nothing to do (and no cost) while nobody is aboard.
    pub(crate) fn hand_back_from_gone_bodies(&mut self) {
        for i in 0..self.players.len() {
            let Place::Ship(id) = self.players[i].place else {
                continue;
            };
            // WHY not a ship: a ship whose piece has gone (a sunk ship settling, `floating/sinking.rs`) already has
            // its own way off, kept exactly as before (the ship code forgets it and hands its players back).
            if self.crumble.pieces().contains_key(&id) || self.ships.made_as_ship(id) {
                continue;
            }
            // `forced`: no outline test and no free-spot search: the body is gone, so the spot they stand on is free of
            // it, and settling kept its blocks out of their box.
            let before = self.players[i].world_pos(self.crumble.places());
            self.try_leave(i, id, true);
            let now = self.players[i].world_pos(self.crumble.places());
            let w = self.crumble.places().width();
            let dx = (now.0 - before.0).rem_euclid(w);
            let jump = dx.min(w - dx).hypot(now.1 - before.1);
            let st = &mut self.floating.stats;
            st.body_gone += 1;
            st.body_gone_jump_max_px = st.body_gone_jump_max_px.max(jump);
        }
    }

    /// Has body `id` turned past `bodies.aboard_max_tilt_deg` from level, so nobody may stay or come aboard it?
    /// Never for a ship (they keep you aboard at any angle, as before), nor with the setting at 180.
    pub(crate) fn tipped_past(&self, id: u32) -> bool {
        let max = self.tuning.bodies.aboard_max_tilt_deg.clamp(10.0, 180.0);
        if max >= 180.0 || self.ships.made_as_ship(id) {
            return false;
        }
        (self.crumble.pieces().get(&id)).is_some_and(|p| tilt_deg(p.pose.angle) > max)
    }

    /// Player `i` is aboard body `id`, which has turned past the limit (a rock tumbling end over end): back to the
    /// planet where they are, as walking off its edge would (`aboard_tick.rs`): on their own spot if it's free,
    /// else fix run 11's recovery (the nearest free spot, or put back if they're far from the body, or wait a tick).
    /// Counted in `AboardStats::tipped_off` once they're off.
    pub(super) fn tip_off(&mut self, i: usize, id: u32) {
        let places = self.crumble.places().clone();
        let spot = self.players[i].world_pos(&places);
        if self.free_in_world(spot) {
            self.leave_place(i, id, &places);
        } else {
            self.leave_blocked(i, id, &places, spot);
        }
        if self.players[i].place == Place::Planet {
            self.floating.stats.tipped_off += 1;
        }
    }
}

/// How far (degrees, 0 to 180) a body turned `angle` radians is from level, either way round.
fn tilt_deg(angle: f64) -> f64 {
    let a = angle.rem_euclid(std::f64::consts::TAU);
    a.min(std::f64::consts::TAU - a).to_degrees()
}

#[cfg(test)]
mod tests {
    use crate::bodies_tuning::BodyModel;
    use crate::place::Place;
    use crate::tests::flat_world;
    use crate::{BodyKind, Server};
    use sa_world::Material;

    /// A server with a 4 × 2 block stone slab lying on the flat world's ground and player 0 standing on it (not yet
    /// aboard: that is the first tick's handover). Returns (server, the slab's id).
    fn slab_with_player(model: BodyModel) -> (Server, u32) {
        let mut s = Server::new(flat_world());
        s.tuning.bodies.model = model;
        let ground = (0..400)
            .find(|&y| s.world.get(200, y) != Material::Air)
            .unwrap();
        let mut b = crate::piece::Bitmap::new(32, 16);
        for y in 0..16 {
            for x in 0..32 {
                b.set(x, y, Material::Stone as u8);
            }
        }
        let t = s.tuning;
        let slab = (s.crumble).add_body(
            b,
            (184, ground - 16),
            BodyKind::Debris,
            &s.materials,
            &t,
            &s.world,
        );
        s.add_player(0, 196.0, (ground - 16 - crate::PLAYER_H) as f64 - 0.5);
        (s, slab)
    }

    /// Player 0 isn't inside rock or a piece.
    fn free(s: &Server) -> bool {
        let p = s.players.iter().find(|p| p.id == 0).unwrap();
        let (x, y) = p.world_pos(s.crumble.places());
        s.free_in_world((x, y))
    }

    /// Standing on the slab: by shape (the default) they walk aboard it in its frame; when it settles into blocks
    /// they're handed back to the planet in that same tick, not inside a block, with no jump. With `bodies.model:
    /// today` they never go aboard.
    #[test]
    fn standing_on_a_slab_goes_aboard_and_its_settling_hands_you_back() {
        for (model, boards) in [(BodyModel::ByShape, true), (BodyModel::Today, false)] {
            let (mut s, slab) = slab_with_player(model);
            let mut aboard_ticks = 0;
            let mut settled_at = None;
            for tick in 0..600 {
                s.tick();
                if s.player_place(0) == Some(Place::Ship(slab)) {
                    aboard_ticks += 1;
                }
                if settled_at.is_none() && !s.pieces().contains_key(&slab) {
                    settled_at = Some(tick);
                    assert_eq!(
                        s.player_place(0),
                        Some(Place::Planet),
                        "handed back the same tick"
                    );
                }
            }
            assert!(settled_at.is_some(), "{model:?}: the slab settles");
            assert_eq!(
                aboard_ticks > 0,
                boards,
                "{model:?}: aboard {aboard_ticks} ticks"
            );
            let st = s.aboard_stats();
            assert_eq!(st.body_gone, boards as u64, "{model:?}");
            assert_eq!(st.boarded_bodies, boards as u64, "{model:?}");
            assert!(st.handover_jump_max_px <= 2.0, "{model:?}: {st:?}");
            assert!(st.body_gone_jump_max_px < 0.01, "{model:?}: {st:?}");
            assert!(free(&s), "{model:?}: not inside a block");
        }
    }

    /// A save made while aboard the slab loads back aboard it (the load's frame rebuild includes walk-aboard bodies,
    /// not only ships), in the same spot.
    #[test]
    fn a_save_made_aboard_a_slab_loads_back_aboard_it() {
        let (mut s, slab) = slab_with_player(BodyModel::ByShape);
        for _ in 0..5 {
            s.tick();
        }
        assert_eq!(s.player_place(0), Some(Place::Ship(slab)));
        let bytes = s.snapshot(false).to_bytes().unwrap();
        let (file, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (back, warnings) =
            Server::restore(flat_world(), sa_world::MaterialTable::builtin(), &file).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            back.player_place(0),
            Some(Place::Ship(slab)),
            "back aboard the slab"
        );
        assert_eq!(back.players(), s.players(), "the same spot and speed");
    }

    /// The slab turned 120 degrees (tumbling) with the player aboard: they're thrown off onto the planet, not inside
    /// anything, counted once. With `bodies.aboard_max_tilt_deg` at 180 they stay aboard, as on a ship.
    #[test]
    fn a_tumbling_slab_throws_you_off_unless_the_limit_is_180() {
        for (limit, thrown) in [(90.0, true), (180.0, false)] {
            let (mut s, slab) = slab_with_player(BodyModel::ByShape);
            s.tuning.bodies.aboard_max_tilt_deg = limit;
            for _ in 0..5 {
                s.tick();
            }
            assert_eq!(s.player_place(0), Some(Place::Ship(slab)));
            let pose = s.pieces()[&slab].pose;
            let turned = crate::piece::Pose {
                y: pose.y - 60.0, // up in the air, clear of the ground
                angle: 120f64.to_radians(),
                ..pose
            };
            s.crumble.place(slab, turned, (0.0, 0.0, 0.0));
            s.tick();
            let place = s.player_place(0);
            assert_eq!(
                place == Some(Place::Planet),
                thrown,
                "limit {limit}: {place:?}"
            );
            assert_eq!(s.aboard_stats().tipped_off, thrown as u64, "limit {limit}");
            // (Aboard a turned body the player's box turns with its deck, so the world test only fits the thrown case.)
            assert!(!thrown || free(&s), "limit {limit}: not inside anything");
        }
    }

    /// Tilt is measured either way round, 0 to 180 degrees.
    #[test]
    fn tilt_is_the_short_way_from_level() {
        assert!((super::tilt_deg(0.3) - 0.3f64.to_degrees()).abs() < 1e-9);
        assert!((super::tilt_deg(-0.3) - 0.3f64.to_degrees()).abs() < 1e-9);
        assert!((super::tilt_deg(std::f64::consts::PI) - 180.0).abs() < 1e-9);
        assert!(
            (super::tilt_deg(7.0) - (7.0 - std::f64::consts::TAU).abs().to_degrees()).abs() < 1e-9
        );
    }
}
