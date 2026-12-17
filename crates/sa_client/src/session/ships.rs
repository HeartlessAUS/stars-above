//! # Ships in a session (M5, plan G-0019)
//!
//! **What it's for.** The bridge between the front end and the server's ships (`sa_server` `ship.rs`):
//! - when a scenario starts, its `ships` are made in the new world ([`add_scenario_ships`]); a loaded save brings
//!   its own ships back instead, and a guest is sent them as pieces;
//! - the ship numbers the harness and the F5 Ship tab read ([`Session::ship_stats`], [`Session::server_ships`]…).
//!
//! ```text
//!  scenario.ships (blocks from the start corner) ──► add_scenario_ships ──► Server::add_ship (a picture → a body)
//!  harness / F5 Ship tab ──► ship_stats, server_ships, server_crates, riding
//! ```
//!
//! A child of `session.rs`, so the hook there stays one line.

use super::Session;
use sa_net::PlayerId;
use sa_scenarios::Scenario;
use sa_server::{Server, Ship, ShipPlan, ShipStats};
use sa_world::{BLOCK_PX, wrap_x};

/// Make every ship the scenario places, measured in blocks from the start corner `origin` (world pixels), like its
/// structures. Returns a problem line for each one that couldn't be made (a broken layout).
pub(crate) fn add_scenario_ships(
    server: &mut Server,
    scenario: &Scenario,
    origin: (i64, i64),
) -> Vec<String> {
    let width = server.world().size().width_px();
    let mut problems = Vec::new();
    for (i, sh) in scenario.ships.iter().enumerate() {
        let plan = ShipPlan {
            top_left: (
                wrap_x(origin.0 + sh.x * BLOCK_PX, width),
                origin.1 + sh.y * BLOCK_PX,
            ),
            with_crate: sh.with_crate,
            layout: sh.layout.clone(),
        };
        if let Err(e) = server.add_ship(&plan) {
            problems.push(format!("ship {}: {e}", i + 1));
        }
    }
    problems
}

impl Session {
    /// The ships' numbers on the built-in server (F5 Ship tab, harness). A guest: zeros.
    pub fn ship_stats(&self) -> ShipStats {
        self.srv().map(Server::ship_stats).unwrap_or_default()
    }

    /// Every ship on the built-in server (piece id, seat, thruster). A guest: none.
    pub fn server_ships(&self) -> Vec<Ship> {
        self.srv().map(Server::ships).unwrap_or_default()
    }

    /// Every ship's seat: (ship piece id, the seat's middle in the ship's own frame), for drawing. Hosting or alone:
    /// the server's ships; a guest: as the host last sent them (`ServerMsg::Seats`, M5 + M7 merge).
    pub fn seats(&self) -> Vec<(u32, f64, f64)> {
        match (self.srv(), self.guest.as_ref()) {
            (Some(s), _) => (s.ships().iter())
                .map(|sh| (sh.id, sh.seat.0, sh.seat.1))
                .collect(),
            (None, Some(g)) => g.seats.clone(),
            (None, None) => Vec::new(),
        }
    }

    /// The loose crates' piece ids on the built-in server. A guest: none.
    pub fn server_crates(&self) -> Vec<u32> {
        self.srv().map(Server::crates).unwrap_or_default()
    }

    /// The ship player `id` rides, as the built-in server knows it (a guest: from the last `Players` it got).
    pub fn riding(&self, id: PlayerId) -> Option<u32> {
        match self.srv() {
            Some(s) => s.riding(id),
            None => (self.all_players().iter())
                .find(|p| p.id == id)
                .and_then(|p| p.riding),
        }
    }

    /// Is continuous collision on for piece `id` on the built-in server? (The harness's crate check.)
    pub fn piece_ccd(&self, id: u32) -> bool {
        self.srv().is_some_and(|s| s.piece_ccd(id))
    }
}
