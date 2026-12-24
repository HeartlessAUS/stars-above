//! # The sky in a session (Spike 1 bridge, plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is stored world (`sa_world`'s `sky.rs`):
//! chunks up there exist once something is written into them. This file is the session's window on that for the
//! harness's sky checks (`sa_harness`'s `sky_checks.rs`) and the F3 overlay, and (bridge run 3, L4) it makes a
//! scenario's loose `rocks` when a world starts.
//!
//! ```text
//!   harness SkyChunks / OrbitingPieces / SupportBand, F3's sky line
//!       ──► sky_chunks_stored, orbiting_pieces, support_band_rows, sky_chunks_awake
//!       ──► host: the built-in server · guest: its own copy of the world (the rest read 0: only the host knows)
//!   scenario.rocks (blocks from the start corner) ──► add_scenario_rocks ──► Server::add_rock (one falling piece)
//! ```
//!
//! A child of `session.rs`, so the hooks there stay one line each.

use super::ServerRead;
use super::Session;
use sa_scenarios::Scenario;
use sa_server::Server;
use sa_world::{Material, wrap_x};

/// Make every loose rock the scenario places (bridge run 3, L4), measured from the start corner `origin` (world
/// pixels) like its structures: each one falling piece of its material. Returns a problem line for each one that
/// couldn't be made (an unknown material, or a size of 0).
pub(crate) fn add_scenario_rocks(
    server: &mut Server,
    scenario: &Scenario,
    origin: (i64, i64),
) -> Vec<String> {
    let width = server.world().size().width_px();
    let mut problems = Vec::new();
    for (i, r) in scenario.rocks.iter().enumerate() {
        let (x0, y0, x1, y1) = r.rect_px();
        let Some(m) = Material::from_name(&r.material).filter(|m| *m != Material::Air) else {
            problems.push(format!("rock {}: '{}' isn't a material", i + 1, r.material));
            continue;
        };
        if x1 <= x0 || y1 <= y0 {
            problems.push(format!("rock {}: it has no size", i + 1));
            continue;
        }
        let top_left = (wrap_x(origin.0 + x0, width), origin.1 + y0);
        server.add_rock(top_left, x1 - x0, y1 - y0, m as u8);
    }
    problems
}

impl Session {
    /// How many sky chunks are stored now: the built-in server's, or a guest's own copy of the world.
    pub fn sky_chunks_stored(&self) -> usize {
        self.srv()
            .map_or_else(|| self.world.sky().len(), |s| s.sky_chunk_count())
    }

    /// How many pieces are orbiting now (above the edge of space, fast sideways: `sa_server`'s `sky/wreck.rs`). A
    /// guest: 0.
    pub fn orbiting_pieces(&self) -> usize {
        self.srv().map_or(0, ServerRead::orbiting_pieces)
    }

    /// How many block rows above y = 0 support's band covers now (0 = no band). A guest: 0.
    pub fn support_band_rows(&self) -> i64 {
        self.srv().map_or(0, ServerRead::support_band_rows)
    }

    /// How many stored sky chunks the sand simulation steps next tick. A guest: 0.
    pub fn sky_chunks_awake(&self) -> usize {
        self.srv().map_or(0, ServerRead::sky_awake_count)
    }

    /// F3's sky line (bridge run 3, L5): sky chunks stored and awake, orbiting pieces, the support band's rows.
    pub fn sky_f3_line(&self) -> String {
        format!(
            "Sky: {} chunks stored, {} awake | {} pieces orbiting | support band {} rows",
            self.sky_chunks_stored(),
            self.sky_chunks_awake(),
            self.orbiting_pieces(),
            self.support_band_rows()
        )
    }

    /// F3's piece budget line (M3 run 5b, finding 3): pieces now of the limit, and the "permanent" ones (afloat,
    /// orbiting, or a raft a closed room keeps) of their own budget, e.g. "Pieces: 12 / 200 | permanent (floating,
    /// orbiting, rafts) 3 / 100". None on a guest's window (its server is the host's).
    pub fn piece_budget_f3_line(&self) -> Option<String> {
        let s = self.srv()?;
        let t = s.tuning();
        Some(format!(
            "Pieces: {} / {} | permanent (floating, orbiting, rafts) {} / {}",
            s.pieces().len(),
            t.max_pieces,
            s.permanent_pieces(),
            t.max_permanent_pieces
        ))
    }
}
