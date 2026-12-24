//! # The in-memory pair: a host and its guests in one process, no sockets (M7, G-0017)
//!
//! **What it's for.** The test harness runs a host session and a guest session side by side (`clients: 2` in a
//! script) and needs their link to behave exactly like the real one, but repeat exactly. renet has this built in: a
//! "local client" whose packets are handed across in memory. renet only sees the durations we give it, so the same
//! script sends the same bytes on every run (checked by the planning probe and by the harness's repeat test).
//!
//! One harness tick, always in this order (G-0017 "Proof"): the guest sends its input → [`exchange`] → the host
//! handles messages, ticks and sends → [`exchange`] → the guest applies what arrived.

use crate::{NetHost, NetJoin};

impl NetHost {
    /// A new guest connected in memory (no socket). It says `Hello` with `build` on its first update. A stranger every
    /// time unless the caller says whose window it is ([`NetJoin::as_person`], HS-0).
    pub fn add_memory_guest(&mut self, build: &str) -> NetJoin {
        let id = self.next_memory_id;
        self.next_memory_id += 1;
        let client = self.server.new_local_client(id);
        NetJoin::new(client, id, build)
    }
}

/// Move the packets waiting in both directions between the host and an in-memory guest. If the host has dropped
/// the connection, the guest finds out here (it's disconnected).
pub fn exchange(host: &mut NetHost, guest: &mut NetJoin) {
    if guest.client.is_disconnected() {
        return;
    }
    if host
        .server
        .process_local_client(guest.id, &mut guest.client)
        .is_err()
    {
        guest.client.disconnect(); // the host no longer knows this connection
    }
}

/// The guest closes its window: both ends find out at once, as renet's local disconnect does.
pub fn leave(host: &mut NetHost, guest: &mut NetJoin) {
    host.server
        .disconnect_local_client(guest.id, &mut guest.client);
}
