//! # Ships in a session (M5, plan G-0019)
//!
//! **What it's for.** The bridge between the front end and the server's ships (`sa_server` `ship.rs`):
//! - when a scenario starts, its `ships` are made in the new world ([`add_scenario_ships`]); a loaded save brings
//!   its own ships back instead, and a guest is sent them as pieces; Spike 1 M3 (C0): so are its loose `pieces`
//!   ([`add_scenario_pieces`]: blocks that fall as bodies, to float or sink);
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

/// Spike 1 M3 (C0): make every loose piece the scenario lists (`pieces`), measured from the start corner `origin`
/// (world pixels) like its structures, after its ships. Returns a problem line for each one that couldn't be made
/// (an unknown or non-solid material, an empty size).
pub(crate) fn add_scenario_pieces(
    server: &mut Server,
    scenario: &Scenario,
    origin: (i64, i64),
) -> Vec<String> {
    let width = server.world().size().width_px();
    let mut problems = Vec::new();
    for (i, lp) in scenario.pieces.iter().enumerate() {
        let Some(m) = sa_world::Material::from_name(&lp.material) else {
            problems.push(format!(
                "piece {}: '{}' isn't a material",
                i + 1,
                lp.material
            ));
            continue;
        };
        let (x0, y0, x1, y1) = lp.rect_px();
        let at = (wrap_x(origin.0 + x0, width), origin.1 + y0);
        if let Err(e) = server.add_loose_piece(m, at, x1 - x0, y1 - y0) {
            problems.push(format!("piece {}: {e}", i + 1));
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

    /// Spike 1 M3 (C0): the scenario's loose pieces' ids on the built-in server, in the order it listed them (the
    /// harness's `Body::Piece(n)`). A guest: none.
    pub fn loose_pieces(&self) -> Vec<u32> {
        self.srv().map_or(Vec::new(), |s| s.loose_pieces().to_vec())
    }

    /// Spike 1 M3 (C3): what the server's floating step found for piece `id` this tick (None: not touching water, or
    /// a guest).
    pub fn float_info(&self, id: u32) -> Option<sa_server::FloatInfo> {
        self.srv().and_then(|s| s.float_info(id))
    }

    /// Spike 1 M3 (C3): the floating step's work numbers (a guest: zeros).
    pub fn floating_stats(&self) -> sa_server::FloatingStats {
        self.srv().map(Server::floating_stats).unwrap_or_default()
    }

    /// Spike 1 M3 (D3): ship `id`'s water per room on the built-in server (index = room id − 1; a guest: none).
    pub fn room_water(&self, id: u32) -> Vec<u32> {
        self.srv().map_or(Vec::new(), |s| s.room_water(id))
    }
}
