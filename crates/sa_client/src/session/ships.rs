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

use super::ServerRead;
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
        let (x0, y0, x1, y1) = lp.rect_px();
        let at = (wrap_x(origin.0 + x0, width), origin.1 + y0);
        // Plan G-0045 slice 2: a piece drawn in ship letters (a raft, half a boat) is made from its layout.
        if !lp.layout.is_empty() {
            if let Err(e) = server.add_loose_layout(&lp.layout, at) {
                problems.push(format!("piece {}: {e}", i + 1));
            }
            continue;
        }
        let Some(m) = sa_world::Material::from_name(&lp.material) else {
            problems.push(format!(
                "piece {}: '{}' isn't a material",
                i + 1,
                lp.material
            ));
            continue;
        };
        if let Err(e) = server.add_loose_piece(m, at, x1 - x0, y1 - y0) {
            problems.push(format!("piece {}: {e}", i + 1));
        }
    }
    problems
}

impl Session {
    /// The ships' numbers on the built-in server (F5 Ship tab, harness). A guest: zeros.
    pub fn ship_stats(&self) -> ShipStats {
        self.srv().map(ServerRead::ship_stats).unwrap_or_default()
    }

    /// Every ship on the built-in server (piece id, seat, thruster). A guest: none.
    pub fn server_ships(&self) -> Vec<Ship> {
        self.srv().map(ServerRead::ships).unwrap_or_default()
    }

    /// Plan G-0045: every body with rooms on the built-in server, in id order (slice 1: the ships). A guest: none.
    pub fn bodies_with_rooms(&self) -> Vec<u32> {
        self.srv()
            .map(ServerRead::bodies_with_rooms)
            .unwrap_or_default()
    }

    /// Plan G-0045: every body walked aboard in its own frame on the built-in server (the ships, and since slice 3 any
    /// big body by shape). A guest:
    /// none.
    pub fn walk_aboard_bodies(&self) -> Vec<u32> {
        self.srv()
            .map(ServerRead::walk_aboard_bodies)
            .unwrap_or_default()
    }

    /// Every ship's seat: (ship piece id, the seat's middle in the ship's own frame), for drawing. Hosting or alone:
    /// the server's ships; a guest: as the host last sent them (`ServerMsg::Seats`, M5 + M7 merge).
    pub fn seats(&self) -> Vec<(u32, f64, f64)> {
        match (self.srv(), self.guest.as_ref()) {
            (Some(s), _) => (s.ships().iter())
                .filter(|sh| sh.has_seat) // run 5a (E1): a boat has no seat to draw
                .map(|sh| (sh.id, sh.seat.0, sh.seat.1))
                .collect(),
            (None, Some(g)) => g.seats.clone(),
            (None, None) => Vec::new(),
        }
    }

    /// The loose crates' piece ids on the built-in server. A guest: none.
    pub fn server_crates(&self) -> Vec<u32> {
        self.srv().map(ServerRead::crates).unwrap_or_default()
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
        self.srv()
            .map(ServerRead::floating_stats)
            .unwrap_or_default()
    }

    /// Spike 1 M3 (D3): ship `id`'s water per room on the built-in server (index = room id − 1; a guest: none).
    pub fn room_water(&self, id: u32) -> Vec<u32> {
        self.srv().map_or(Vec::new(), |s| s.room_water(id))
    }

    /// Spike 1 M3 run 4: ship `id`'s room water's lagged roll (radians) and its whole-number "down" on the built-in
    /// server (None: no room water record, or a guest).
    pub fn room_water_down(&self, id: u32) -> Option<(f64, (i32, i32))> {
        self.srv().and_then(|s| s.room_water_down(id))
    }

    /// Spike 1 M3 run 4 (D4): ship `id`'s rooms this tick on the built-in server: water, pixels in and out, openings
    /// (the flight log; a guest: none).
    pub fn room_flows(&self, id: u32) -> Vec<sa_server::RoomFlow> {
        self.srv().map_or(Vec::new(), |s| s.room_flows(id))
    }

    /// Spike 1 M3 run 4 (D4): flooding's work numbers on the built-in server (a guest: zeros).
    pub fn flood_stats(&self) -> sa_server::FloodStats {
        self.srv().map(ServerRead::flood_stats).unwrap_or_default()
    }

    /// Spike 1 M3 run 5a (E0): digging ships' numbers on the built-in server (a guest: zeros).
    pub fn ship_dig_stats(&self) -> sa_server::ShipDigStats {
        self.srv()
            .map(ServerRead::ship_dig_stats)
            .unwrap_or_default()
    }

    /// Room cargo (plan G-0056): its numbers on the built-in server (a guest: zeros; guests see cargo in slice 4).
    pub fn cargo_stats(&self) -> sa_server::CargoStats {
        self.srv().map(ServerRead::cargo_stats).unwrap_or_default()
    }

    /// Room cargo slice 4 (plan G-0056): the cargo news this host has sent its guests (`RoomCargo` messages, bytes,
    /// this tick's bytes per body). Hosting always runs the server on this thread, so a threaded or guest window
    /// reads zeros.
    pub fn cargo_news_stats(&self) -> sa_server::CargoNewsStats {
        (self.server.as_deref()).map_or_else(Default::default, |s| s.cargo_news_stats())
    }

    /// Room cargo (plan G-0056): body `id`'s cargo as this window knows it (None: none). Slice 4: a guest's from the
    /// host's `RoomCargo` news (`room_view.rs`), so every window draws the grains.
    pub fn body_cargo(&self, id: u32) -> Option<sa_server::BodyCargo> {
        self.body_cargo_seen(id)
    }

    /// Room cargo (plan G-0056): grains lying on a pixel that isn't a room pixel now (should be 0; a guest: 0).
    pub fn cargo_misplaced(&self) -> u32 {
        self.srv().map_or(0, ServerRead::cargo_misplaced)
    }

    /// Room cargo (plan G-0056): the bug report's line, e.g. "room cargo (rooms take grains): 64 px in 1 body;
    /// since the start 64 fell in, 0 dug in, 0 by tool, 0 left with a body; 0 misplaced". Slice 4: a guest's line
    /// says what it was told instead (the host's counts aren't sent).
    pub fn cargo_report_line(&self) -> String {
        if let Some((px, bodies, tick, news, broken)) = self.guest_cargo_seen() {
            return format!(
                "room cargo (a guest's view): {px} px in {bodies} bodies as last told (host tick {tick}); {news} \
                 cargo messages applied, {broken} ignored as broken"
            );
        }
        let model = match self.tuning().cargo.model {
            sa_server::CargoModel::RoomsTakeGrains => "rooms take grains",
            sa_server::CargoModel::Today => "today: grains bounce off rooms",
        };
        let st = self.cargo_stats();
        format!(
            "room cargo ({model}): {} px in {} bodies; since the start {} fell in, {} dug in, {} by tool, {} pushed \
             in from a player's body, {} left with a body ({} of them lost: no free cell); room water swapped out {} \
             px, {} px over-full now; {} misplaced",
            st.total_px,
            st.bodies,
            st.entered,
            st.dug_in,
            st.filled,
            st.pushed_in,
            st.left_with_body,
            st.released_no_room,
            st.water_swapped + st.water_pushed_out + st.crossing_swaps,
            st.over_full_px + st.over_full_body_px,
            st.misplaced
        )
    }

    /// Spike 1 M3 run 5a (E2): is ship `id` sunk now (its highest pixel under the waterline beside it)? None: no
    /// such ship, or a guest.
    pub fn ship_sunk(&self, id: u32) -> Option<bool> {
        self.srv().and_then(|s| s.ship_sunk(id))
    }

    /// Spike 1 M3 run 4 (the water detector): the built-in server's water balance (`Server::water_balance`: 0 = no
    /// water made or lost; a guest: 0).
    pub fn water_balance(&self) -> i64 {
        self.srv().map_or(0, ServerRead::water_balance)
    }

    /// Spike 1 M3 run 4: all the water in every roomed body's rooms on the built-in server (pixels; a guest: 0).
    pub fn room_water_total(&self) -> u64 {
        let ids = self.bodies_with_rooms(); // plan G-0045 (slice 1: the ships)
        ids.iter()
            .flat_map(|&id| self.room_water(id))
            .map(|c| c as u64)
            .sum()
    }

    /// Fix run 4 (E-0011): which pixels of ship `id`'s picture are in a room (its holds and cabin), row by row, for
    /// the window's underlay (`look/underlay.rs`): the world keeps water out of them. None: not a ship (or, for a
    /// guest, a ship whose room map hasn't arrived). Run 4 (D6): a guest reads the room map the host sent.
    pub fn ship_room_pixels(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        let Some(srv) = self.srv() else {
            let m = self.guest_room_map(id)?;
            let mut mask: Vec<bool> = m.map.iter().map(|&r| r > 0).collect();
            // Background walls (G-0039): a mined back-wall pixel isn't backdrop: the world behind shows through.
            let holes = (self.guest.as_ref()).and_then(|g| g.rooms.back_holes.get(&id));
            for &(x, y) in holes.into_iter().flatten() {
                if let Some(b) = mask.get_mut(y as usize * m.w as usize + x as usize) {
                    *b = false;
                }
            }
            return Some((m.w, m.h, mask));
        };
        srv.ship_room_mask(id) // G-0037: the mask itself is made in `sim_thread.rs` (`ServerRead`)
    }
}
