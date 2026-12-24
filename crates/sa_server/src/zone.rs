//! # The simulation zone: full speed near players, slower far away (Spike 1 M0, part D2; idea I-0075)
//!
//! **What it's for.** Before Spike 1 the sand and water simulation stepped EVERY awake chunk every tick, wherever it
//! was on the planet. Sand nobody can see doesn't need full speed, so now chunks near any player step every tick and
//! the rest step less often (the `performance.far_chunks` setting: every tick, every 2nd, every 4th = default, or
//! not at all until someone comes near). The rule itself lives in `sa_sim` ([`sa_sim::Zone`]); this file only says,
//! each tick, where the players are and whether far chunks are due.
//!
//! ```text
//!   every tick:  players (walking AND riding ships; guests too) ──► their chunks = the zone's centres
//!                zone radius (render tiles × 8 chunks) ──► near: within it of SOME player across (wrapped x), at any
//!                height: the whole column (Spike 1 M1, outside review P-01: `sa_sim::Zone::near` says why)
//!                far chunks due? tick % every == 0 (never, for "asleep")
//! ```
//!
//! WHY a far chunk that isn't due stays awake: so it carries on later and never freezes half-way (with "asleep" it
//! waits until a player comes near, which is the ⚠ on that choice). Everything stays deterministic: the zone depends
//! only on the tick and where the players are.
//!
//! With nobody on the planet (unit tests, a server alone) there's no zone: every awake chunk steps, as in Spike 0.
//!
//! **Where a player is (issue E-0092).** A player walking aboard a boat keeps their spot in the boat's OWN frame (a
//! few px from its middle, `place.rs`), so their `x`, `y` aren't world pixels. The zone read them as if they were:
//! aboard, it sat near the planet's x = 0, and everything round the boat (the whole harbour) stepped only every 4th
//! tick, while the sea's body waited for a rescan on each of those ticks and so never levelled. The hole a rising
//! hull left in the sea then took ~30 s to fill on the Moon, and the water it had pushed aside stood 26 px high round
//! the boat. Now every player counts where they are in the world (`Player::world_centre`): on the planet that's the
//! same number exactly (riders are always on the planet), so only players aboard a body change anything.
//!
//! **Flooding bodies far away (issue E-0100, fix run 18).** A holed boat outside every player's zone flooded more
//! slowly: flooding only flows through an opening with world water against it, and as the hull bobs the hole's world
//! pixels must be refilled by the simulation, which far away happens every 4th tick. So a body that moved water to or
//! from the world in the last `zone.flooding_near_ticks` ticks (60; 0 = off, as before) and isn't already wholly in a
//! player's zone becomes a centre too, with the players' radius. Measured on the harbour (bow hold 20 s after the dig,
//! the same 9 runs): far 960 px on average before, 1,047 px with it, 1,043 px with the player standing near.
//!
//! ```text
//!   flooding (floating/flooding.rs) ──► last tick each ship moved water to/from the world
//!   sim_zone_noted ──► players' centres + far flooding bodies' centres ──► FloodStats::kept_near (flight log)
//! ```

use crate::Server;
use sa_world::CHUNK_PX;

impl Server {
    /// This tick's simulation zone (see the file header); None = every awake chunk steps. (The tick itself uses
    /// [`Server::sim_zone_noted`], which also keeps the numbers; this read-only twin is for tests.)
    #[cfg(test)]
    pub(crate) fn sim_zone(&self) -> Option<sa_sim::Zone> {
        self.zone_and_bodies().map(|(zone, _)| zone)
    }

    /// [`Server::sim_zone`] for the tick itself: also notes how many flooding bodies it took in (fix run 18,
    /// `FloodStats::kept_near`) and forgets bodies that stopped flooding long ago or have gone.
    pub(crate) fn sim_zone_noted(&mut self) -> Option<sa_sim::Zone> {
        let out = self.zone_and_bodies();
        let kept = out.as_ref().map_or(0, |(_, n)| *n);
        // WHY 600: the setting's top; an older flow can never count again.
        self.note_flooding_kept_near(kept, 600);
        out.map(|(zone, _)| zone)
    }

    /// The zone (players' centres, then any flooding bodies' centres) and how many bodies it took in.
    fn zone_and_bodies(&self) -> Option<(sa_sim::Zone, u32)> {
        let z = self.tuning.zone;
        let every = z.far.every();
        if every == Some(1) {
            return None; // "full speed": the Spike 0 behaviour, exactly
        }
        // E-0092: world pixels, wherever the player is (aboard a body, `x`/`y` are in its own frame).
        let places = self.crumble.places();
        let centres: Vec<(i64, i64)> = (self.players.iter())
            .chain(self.ships.rider_players())
            .map(|p| {
                let (x, y) = p.world_centre(places);
                (
                    (x.floor() as i64).div_euclid(CHUNK_PX),
                    (y.floor() as i64).div_euclid(CHUNK_PX),
                )
            })
            .collect();
        if centres.is_empty() {
            return None;
        }
        let mut zone = sa_sim::Zone {
            centres,
            radius: z.radius_chunks(),
            far_due: every.is_some_and(|n| self.tick.is_multiple_of(n)),
        };
        let bodies = self.flooding_centres(&zone);
        let kept = bodies.len() as u32;
        zone.centres.extend(bodies);
        Some((zone, kept))
    }

    /// Fix run 18 (E-0100): the middle chunk of every body that moved water to or from the world within the last
    /// `zone.flooding_near_ticks` ticks and isn't already wholly inside the players' `zone` (either end outside it).
    /// Such a body becomes a centre too, with the players' radius: the sea round it steps every tick, so its hole's
    /// world pixels refill as fast as near a player and it floods at the same speed. Bodies inside the players' zone
    /// add nothing (it changes nothing there), so near a player every tick is exactly as before.
    fn flooding_centres(&self, zone: &sa_sim::Zone) -> Vec<(i64, i64)> {
        let hold = u64::from(self.tuning.zone.flooding_near_ticks);
        if hold == 0 {
            return Vec::new();
        }
        let chunks_x = self.world.size().chunks_x as i64;
        let chunk = |x: i64, y: i64| (x.div_euclid(CHUNK_PX), y.div_euclid(CHUNK_PX));
        let pieces = self.crumble.pieces();
        (self.flooding_flowed_at().iter())
            .filter(|&(_, &t)| self.tick.saturating_sub(t) < hold)
            .filter_map(|(id, _)| pieces.get(id))
            .filter_map(|p| {
                let (x0, y0, x1, y1) = p.bounds();
                let (a, b) = (chunk(x0, y0), chunk(x1 - 1, y1 - 1));
                let inside = zone.near(a.0, a.1, chunks_x) && zone.near(b.0, b.1, chunks_x);
                (!inside).then(|| chunk((x0 + x1) / 2, (y0 + y1) / 2))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::place::Place;
    use crate::player::{PLAYER_H, PLAYER_W};
    use crate::ship::ShipPlan;
    use crate::tests::flat_world;
    use sa_net::{ClientMsg, FloatingModel, PlayerInput};
    use sa_world::CHUNK_PX;

    /// E-0092 (fail-first): a player standing on a ship's roof 700 px out is aboard, so their `x`, `y` are in the
    /// ship's frame (near 0, 0). The zone must be centred on the chunk they're really in (x 728 = chunk 11), not on
    /// the frame spot's chunk (0 or -1): before the fix it was, and everything round the ship was a far chunk.
    #[test]
    fn a_player_aboard_a_ship_centres_the_zone_where_they_are_in_the_world() {
        let mut s = Server::new(flat_world());
        s.tuning.floating.model = FloatingModel::Spike1;
        let plan = ShipPlan {
            top_left: (700, 160),
            with_crate: true,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        s.add_player(0, 728.0 - PLAYER_W as f64 / 2.0, 160.0 - PLAYER_H as f64);
        for _ in 0..30 {
            s.handle(ClientMsg::Input(0, PlayerInput::default()));
            s.tick();
        }
        assert_eq!(
            s.player_place(0),
            Some(Place::Ship(ship)),
            "the player on the roof is aboard"
        );
        let (wx, wy) = s.players[0].world_centre(s.crumble.places());
        assert!(
            (700.0..756.0).contains(&wx),
            "their world spot is over the ship: x {wx:.1}"
        );
        let here = (
            (wx.floor() as i64).div_euclid(CHUNK_PX),
            (wy.floor() as i64).div_euclid(CHUNK_PX),
        );
        assert_eq!(here.0, 11, "x {wx:.1} is in chunk column 11");
        let zone = s.sim_zone().expect("far chunks every 4th tick: a zone");
        assert_eq!(
            zone.centres,
            vec![here],
            "the zone is centred where the player is in the world (frame spot: {:.1}, {:.1})",
            s.players[0].x,
            s.players[0].y
        );
    }
}
