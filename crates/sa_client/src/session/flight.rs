//! # What the gameplay log reads from a session (report key, plan G-0026 step 3)
//!
//! A child of `session.rs` (so the hook there stays one line): the few server numbers the flight log and the
//! detectors need that weren't readable through the session yet. Read only. A guest has no server: defaults.

use super::{ServerRead, Session};
use sa_server::{AboardStats, PlayerView};

impl Session {
    /// Walking aboard's numbers on the built-in server (handovers, refusals, the biggest handover jump). A guest:
    /// zeros.
    pub fn aboard_stats(&self) -> AboardStats {
        self.srv().map(ServerRead::aboard_stats).unwrap_or_default()
    }

    /// Our player's water and outside push on the built-in server (`sa_server`'s `report_view.rs`); None for a guest
    /// or while riding.
    pub fn player_view(&self) -> Option<PlayerView> {
        self.srv().and_then(|s| s.player_view(self.me_id))
    }
}
