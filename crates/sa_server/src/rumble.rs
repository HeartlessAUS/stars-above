//! # Crumbs rumble: the server's side (idea I-0162)
//!
//! **What it's for.** Hearty: with every mined pixel a crumb, a cut stays full of crumbs and mining is hard
//! to see. While a player mines, the loose crumbs near the mining point shuffle sideways a few pixels, slide off
//! ledges and out of the cut (`sa_sim` `rumble.rs` does the moving). This file decides WHEN and WHERE:
//!
//! ```text
//!   each player's tools ran (lib.rs `move_players_and_edit`) ──► Edits.mining_at: their aim, if mining
//!        ▼  note_mining_spot(): this tick's spots (collect.rs `CrumbState.rumble_spots`)
//!   rumble_crumbs(), right after the crumb check, every `crumbs.rumble_every_ticks` (4) ticks:
//!        drop any spot whose player isn't mining now (counted: `rumble_strays`, detector #14), then shake
//!        ▼
//!   Sim::rumble(): loose crumbs within `crumbs.rumble_radius_px` move up to `crumbs.rumble_px` into air
//!        ▼
//!   changed chunks go to every window (the moves are not "changes near held sand": see `rumble_crumbs`)
//! ```
//!
//! **It stops the tick mining stops**: spots are only ever this tick's, and are used up here. Paused (F5) it doesn't
//! shake either, since nothing would fall. Its numbers are in `CrumbStats` (F3, the flight log, F9 reports).

use crate::{Server, obstacle_of};
use sa_net::{PlayerId, RemoveTool};
use sa_sim::{Obstacle, RumbleRule};

impl Server {
    /// Player `id`'s tools ran: if they mined (`at` = their mining point), the rumble shakes round it this tick.
    pub(crate) fn note_mining_spot(&mut self, id: PlayerId, at: Option<(f64, f64)>) {
        if let Some((x, y)) = at {
            self.crumbs.rumble_spots.push((id, x, y));
        }
    }

    /// Once a tick, after the crumb check: shake the crumbs round this tick's mining points (see the file header).
    pub(crate) fn rumble_crumbs(&mut self) {
        let spots = std::mem::take(&mut self.crumbs.rumble_spots);
        let c = self.tuning.crumbs;
        // WHY only with mining crumbs on: the rumble is part of mining crumbs (every mined pixel a crumb filling the
        // cut); `mining.drops_crumbs` off is the old mining, which had no rumble either.
        if !c.rumble || !self.tuning.mining.drops_crumbs || spots.is_empty() {
            return;
        }
        let mut live = Vec::with_capacity(spots.len());
        for (id, x, y) in spots {
            if self.is_mining(id) {
                live.push((x, y));
            } else {
                self.crumbs.stats.rumble_strays += 1; // a bug: never shake for a player who isn't mining
            }
        }
        let due = self.tick.is_multiple_of(c.rumble_every_ticks.max(1) as u64);
        if live.is_empty() || self.tuning.sim_paused || !due {
            return;
        }
        let places = self.crumble.places();
        let boxes: Vec<Obstacle> = (self.players.iter())
            .map(|p| obstacle_of(p, places))
            .collect();
        let rule = RumbleRule {
            step_px: c.rumble_px as i64,
            radius_px: c.rumble_radius_px.max(0.0),
        };
        let r = (self.sim).rumble(&mut self.world, &live, &rule, &boxes, self.tick);
        // WHY the moves are NOT changes near held sand (`held_changes`): held (generated) sand lets go only near
        // what was dug (Q-0019, `disturb_px`); crumbs shaken along a hole's edge would otherwise keep releasing the
        // ceiling round it, far wider than the dig (held.rs's sand-ceiling test caught it).
        self.dirty.extend(r.changed);
        let s = &mut self.crumbs.stats;
        s.rumble_shakes += 1;
        s.rumbled += r.moved as u64;
        s.rumbled_px += r.px as u64;
        s.rumble_looked = r.looked;
        s.rumble_moved = r.moved;
        s.rumble_far_px = s.rumble_far_px.max(r.far_px.ceil() as u64); // fix run 15 (E-0082)
    }

    /// Is player `id` holding a mining tool this tick (dig, not the vacuum; or mining a back wall)?
    fn is_mining(&self, id: PlayerId) -> bool {
        self.inputs
            .get(&id)
            .is_some_and(|i| (i.dig && i.remove_tool != RemoveTool::Vacuum) || i.mine_back())
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use sa_net::{ClientMsg, PlayerInput};
    use sa_world::{LOOSE, Material, World, WorldSize};

    /// A small world: air with a stone floor from row 100; a heap of 40 dirt crumbs on it; one player standing
    /// beside the heap.
    fn heap_server() -> Server {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 100..128 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        for y in 96..100 {
            for x in 120..130 {
                w.set_cell(x, y, Material::Dirt as u8 | LOOSE);
            }
        }
        let mut s = Server::new(w);
        s.add_player(0, 100.0, 78.0);
        for y in 96..100 {
            for x in 120..130 {
                s.sim.pixel_written(x, y, Material::Dirt as u8 | LOOSE);
            }
        }
        s
    }

    /// Dig held, aimed at the heap from the player's centre.
    fn mining() -> PlayerInput {
        PlayerInput {
            dig: true,
            aim_x: 125.0,
            aim_y: 98.0,
            ..PlayerInput::default()
        }
    }

    /// I-0162: while the player mines next to it, the heap shuffles (spread wider); a spot noted for a player who
    /// isn't mining is never shaken and is counted as a stray (detector #14's number).
    #[test]
    fn crumbs_rumble_while_mining_and_never_for_a_player_who_is_not() {
        let mut s = heap_server();
        s.tuning.crumbs.collect_px = 0; // keep the heap: this test is about the rumble, not collecting
        s.handle(ClientMsg::Input(0, mining()));
        for _ in 0..40 {
            s.tick();
        }
        let st = s.crumb_stats();
        assert_eq!(st.rumble_shakes, 10, "a shake every 4 ticks");
        assert!(st.rumbled > 0, "crumbs moved: {st:?}");
        assert_eq!(st.rumble_strays, 0);
        s.handle(ClientMsg::Input(0, PlayerInput::default()));
        s.crumbs.rumble_spots.push((0, 125.0, 98.0)); // a stale spot: the player has stopped
        let moved = s.crumb_stats().rumbled;
        for _ in 0..8 {
            s.tick();
        }
        let st = s.crumb_stats();
        assert_eq!(st.rumbled, moved, "nobody mining: nothing shaken");
        assert_eq!(st.rumble_strays, 1);
    }

    /// With `crumbs.rumble` off, or `mining.drops_crumbs` off (the old mining), mining shakes nothing.
    #[test]
    fn the_switch_turns_it_off() {
        for (rumble, drops) in [(false, true), (true, false)] {
            let mut s = heap_server();
            s.tuning.crumbs.collect_px = 0;
            s.tuning.crumbs.rumble = rumble;
            s.tuning.mining.drops_crumbs = drops;
            s.handle(ClientMsg::Input(0, mining()));
            for _ in 0..40 {
                s.tick();
            }
            assert_eq!(s.crumb_stats().rumbled, 0, "rumble {rumble}, drops {drops}");
        }
    }
}
