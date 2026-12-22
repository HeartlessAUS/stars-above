//! # What a guest gets besides the world: the host's feel numbers, materials and F3 numbers (M7 step C, G-0017)
//!
//! **What it's for.** A guest has no server, so it can't read the host's numbers the way the host's own window does.
//! The host's server sends them as messages, through each guest's outbox like everything else (so they count in the
//! byte budget):
//! - **`Tuning`**: every F5 number (gravity, mining, the byte budget…) when a guest joins and after every change, so
//!   the guest's F5 panel shows the host's numbers (read-only: the host decides how the game feels, Hearty's choice 4).
//!   WHY compare each tick instead of hooking every F5 command: one `!=` on a few hundred bytes is cheaper to keep
//!   right than a list of every place the numbers can change (F5, a scenario's gravity, a loaded save).
//! - **`Materials`**: the host's materials table as text, after the host reloads `data/materials.ron` (the `Welcome`
//!   already carries it for a new guest; the recipe is updated too, so a later guest gets the new table).
//! - **`Stats`**: the host's outbox and simulation numbers for that guest's F3 line, every `stats_every` ticks
//!   (default once a second). Fast lane: a lost one is replaced by the next.
//!
//! The player on the server's own PC never gets these: its window reads the server directly.

use crate::{Server, Tuning};
use sa_net::{HostStats, PlayerId, ServerMsg, codec};

/// What the server remembers about the extras it has sent (see the file header).
#[derive(Clone, Debug, Default)]
pub(crate) struct GuestExtras {
    /// The feel numbers the guests were last sent (None = not yet). A change goes out at the end of the tick.
    tuning_sent: Option<Tuning>,
    /// The seats the guests were last sent (M5 + M7 merge, `ServerMsg::Seats`; None = not yet).
    seats_sent: Option<Vec<(u32, f32, f32)>>,
}

impl Server {
    /// Queue a world message for every guest (not the player on this PC). It goes before anything else next tick.
    pub fn tell_guests(&mut self, m: ServerMsg) {
        for id in self.clients.ids() {
            if let Some(v) = self.clients.get_mut(id).filter(|v| !v.is_local()) {
                v.push_must(m.clone());
            }
        }
    }

    /// The host's feel numbers as a message (postcard bytes of [`Tuning`]; see `ServerMsg::Tuning`).
    pub fn tuning_message(&self) -> ServerMsg {
        ServerMsg::Tuning {
            data: codec::to_bytes(&self.tuning),
        }
    }

    /// The host reloaded its materials file (`text` = the table as RON): later guests' `Welcome` carries the new
    /// table, and every guest now is sent it.
    pub fn materials_changed(&mut self, text: String) {
        if let Some(r) = self.recipe.as_mut() {
            r.materials = text.clone();
        }
        self.tell_guests(ServerMsg::Materials(text));
    }

    /// End of a tick: if any feel number changed since the guests were last told, tell them now. WHY compare the
    /// bytes when the values differ (outside review GP-07): a NaN is never equal to itself, so with a NaN anywhere in
    /// the tuning the plain comparison sent a must-send `Tuning` message every tick for ever. The bytes of the same
    /// NaN are the same.
    pub(crate) fn send_tuning_if_changed(&mut self) {
        if self.tuning_already_sent() {
            return;
        }
        self.extras.tuning_sent = Some(self.tuning);
        let msg = self.tuning_message();
        self.tell_guests(msg);
    }

    /// Have the guests already been sent exactly this tuning (bit for bit)?
    fn tuning_already_sent(&self) -> bool {
        self.extras.tuning_sent.is_some_and(|sent| {
            sent == self.tuning || codec::to_bytes(&sent) == codec::to_bytes(&self.tuning)
        })
    }

    /// Every ship's seat for the guests (M5 + M7 merge, `ServerMsg::Seats`). WHY a message: a guest has no server, so
    /// without it a guest would draw riders and flames but no empty seat.
    fn seat_list(&self) -> Vec<(u32, f32, f32)> {
        (self.ships().iter())
            .filter(|s| s.has_seat) // run 5a (E1): a boat has no seat to draw
            .map(|s| (s.id, s.seat.0 as f32, s.seat.1 as f32))
            .collect()
    }

    /// End of a tick: if a ship was made or went (a scenario, a loaded save), tell the guests where the seats are.
    pub(crate) fn send_seats_if_changed(&mut self) {
        let list = self.seat_list();
        if self.extras.seats_sent.as_ref() == Some(&list) {
            return;
        }
        self.extras.seats_sent = Some(list.clone());
        self.tell_guests(ServerMsg::Seats(list));
    }

    /// A guest has just joined: it gets the feel numbers and the ships' seats straight after its `Welcome`.
    pub(crate) fn welcome_extras(&mut self, id: PlayerId) {
        // M5 + M7 merge: the seats, the same way as the feel numbers below.
        let seats = self.seat_list();
        if self.extras.seats_sent.as_ref() == Some(&seats) {
            if let Some(v) = self.clients.get_mut(id) {
                v.push_must(ServerMsg::Seats(seats));
            }
        } else {
            self.send_seats_if_changed(); // every guest is told now, the new one included
        }
        if !self.tuning_already_sent() {
            self.send_tuning_if_changed(); // every guest is told now, the new one included
            return;
        }
        let msg = self.tuning_message();
        if let Some(v) = self.clients.get_mut(id) {
            v.push_must(msg);
        }
    }

    /// Before building guest `id`'s messages: every `stats_every` ticks, its F3 numbers go with them.
    pub(crate) fn queue_stats(&mut self, id: PlayerId) {
        let every = self.tuning.net.stats_every.max(1) as u64;
        if !self.tick.is_multiple_of(every) {
            return;
        }
        if let Some(stats) = self.host_stats_for(id)
            && let Some(v) = self.clients.get_mut(id).filter(|v| !v.is_local())
        {
            v.push_fast_once(ServerMsg::Stats(stats));
        }
    }

    /// How many player boxes the physics world holds (M7 step D, `net-leave`: a player who left leaves none behind).
    pub fn player_boxes(&self) -> usize {
        self.crumble.physics().map_or(0, |p| p.player_boxes())
    }

    /// The numbers a guest's F3 shows about the host (see [`HostStats`]). None if `id` has no outbox.
    pub fn host_stats_for(&self, id: PlayerId) -> Option<HostStats> {
        let out = self.clients.get(id)?.stats(self.tick);
        let sim = self.sim_stats();
        let pieces = self.crumble.stats;
        Some(HostStats {
            tick: self.tick,
            sent_per_s: small(out.bytes_per_s),
            peak_per_s: small(out.peak_per_s),
            budget_per_s: self.tuning.net.budget_bytes_per_s,
            waiting_chunks: small(out.waiting_chunks as u64),
            oldest_wait: small(out.oldest_wait),
            active_chunks: small(sim.active_chunks as u64),
            sim_us: small(sim.step_us),
            moved_px: small(sim.moved_px as u64),
            pieces: small(pieces.pieces as u64),
            pieces_awake: small(pieces.awake as u64),
            // M5 merge: riders are kept out of `players` while in a seat, so count them too.
            players: small((self.players.len() + self.ships.stats.riders) as u64),
        })
    }
}

/// A count as a `u32`, held at the top instead of wrapping (these are only shown, never added up).
fn small(n: u64) -> u32 {
    n.min(u32::MAX as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{Channel, DebugCmd};
    use sa_world::{Material, World, WorldSize};

    fn server_with_a_guest() -> Server {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        };
        let mut s = Server::new(World::new_filled(size, 0, Material::Air));
        s.add_player(0, 10.0, 10.0);
        s.join_player(1, 40.0, 10.0);
        s
    }

    /// Every message guest `id` gets this tick (the link always has room).
    fn sent(s: &mut Server, id: PlayerId) -> Vec<ServerMsg> {
        s.tick();
        s.messages_for(id, &mut |_: Channel, _| true)
    }

    /// Spike 1 bridge T3 (outside review GP-07; fail-first: before the bridge `tuning_sent == Some(tuning)` was never
    /// true with a NaN inside, so every guest got a must-send `Tuning` message EVERY tick): a NaN set straight into
    /// the host's tuning goes out once, then not again until something changes.
    #[test]
    fn a_nan_in_the_tuning_is_sent_once_per_change_not_every_tick() {
        let mut s = server_with_a_guest();
        let count = |msgs: &[ServerMsg]| {
            (msgs.iter())
                .filter(|m| matches!(m, ServerMsg::Tuning { .. }))
                .count()
        };
        let _ = sent(&mut s, 1); // the join's copy
        s.tuning.planet_g = f64::NAN;
        let mut total = 0;
        for _ in 0..10 {
            total += count(&sent(&mut s, 1));
        }
        assert_eq!(total, 1, "one message for one change");
    }

    #[test]
    fn a_guest_gets_the_hosts_tuning_on_joining_and_after_every_change() {
        let mut s = server_with_a_guest();
        let first = sent(&mut s, 1);
        let tunings: Vec<&ServerMsg> = (first.iter())
            .filter(|m| matches!(m, ServerMsg::Tuning { .. }))
            .collect();
        assert!(!tunings.is_empty(), "sent on joining: {first:?}");
        for _ in 0..5 {
            let quiet = sent(&mut s, 1);
            assert!(
                !quiet.iter().any(|m| matches!(m, ServerMsg::Tuning { .. })),
                "nothing changed: not sent again"
            );
        }
        s.handle(sa_net::ClientMsg::Debug(DebugCmd::Gravity(0.38)));
        let after = sent(&mut s, 1);
        let got = after.iter().find_map(|m| match m {
            ServerMsg::Tuning { data } => codec::from_bytes::<Tuning>(data).ok(),
            _ => None,
        });
        assert_eq!(got.map(|t| t.planet_g), Some(0.38), "the new gravity");
        // The player on this PC never gets it (its window reads the server).
        s.handle(sa_net::ClientMsg::Debug(DebugCmd::Gravity(1.0)));
        assert!(
            !s.tick()
                .iter()
                .any(|m| matches!(m, ServerMsg::Tuning { .. }))
        );
    }

    #[test]
    fn a_guest_gets_stats_once_a_second_and_materials_after_a_reload() {
        let mut s = server_with_a_guest();
        let stats = (0..120)
            .flat_map(|_| sent(&mut s, 1))
            .filter(|m| matches!(m, ServerMsg::Stats(_)))
            .count();
        assert_eq!(stats, 2, "two seconds, two Stats");
        s.materials_changed("(materials: {})".into());
        let got = sent(&mut s, 1);
        assert!(got.contains(&ServerMsg::Materials("(materials: {})".into())));
        assert!(!s.tick().iter().any(|m| matches!(m, ServerMsg::Stats(_))));
    }

    /// M5 + M7 merge: a guest is told where every ship's seat is on joining and when a ship is made, and not again
    /// while nothing changes (the player on this PC never: its window reads the server).
    #[test]
    fn a_guest_gets_the_seats_on_joining_and_when_a_ship_is_made() {
        let seats = |msgs: &[ServerMsg]| -> Vec<Vec<(u32, f32, f32)>> {
            (msgs.iter())
                .filter_map(|m| match m {
                    ServerMsg::Seats(l) => Some(l.clone()),
                    _ => None,
                })
                .collect()
        };
        let mut s = server_with_a_guest();
        assert_eq!(
            seats(&sent(&mut s, 1)),
            vec![vec![]],
            "joined: no ships yet"
        );
        assert!(seats(&sent(&mut s, 1)).is_empty(), "nothing changed");
        let plan = crate::ShipPlan {
            top_left: (64, 40),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).expect("a ship in the air");
        let ship = s.ships()[0];
        assert_eq!(ship.id, id);
        let want = vec![(id, ship.seat.0 as f32, ship.seat.1 as f32)];
        assert_eq!(seats(&sent(&mut s, 1)), vec![want], "the new ship's seat");
        assert!(seats(&sent(&mut s, 1)).is_empty(), "sent once");
        assert!(seats(&s.tick()).is_empty(), "never to the local player");
    }
}
