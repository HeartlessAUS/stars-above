//! # Mining crumbs as this window sees them: our collected tally, the F3 line and the bug report's line (G-0039 part B)
//!
//! **What it's for.** Every mined pixel drops a crumb; a block's worth near a player is pulled in and counted in that
//! player's collected tally (`sa_server` `collect.rs`). Bug reporting is a living feature (Hearty), so the F3 line
//! and every F9 report say what this player has collected and how many crumbs mining has dropped, by material:
//!
//! ```text
//!   F3:  "Crumbs: collected dirt 3 blocks (192 px) | dropped 412 (dirt 380, stone 32), 0 flying in | search 0.02 ms"
//!   F9:  "mining crumbs: collected dirt 3 blocks (192 px); dropped 412 (dirt 380, stone 32), 32 from back walls ..."
//! ```
//!
//! A guest sees its own tally (the host sends it, `ServerMsg::Collected`); the dropped numbers are the host's, so a
//! guest shows only its tally.

use super::Session;
use super::sim_thread::ServerRead;
use sa_net::Tally;
use sa_server::CrumbStats;
use sa_world::Material;

/// A material byte's name ("dirt").
fn name(m: u8) -> String {
    Material::from_u8(m).name().to_string()
}

/// "412 (dirt 380, stone 32)": a total and each material that has any.
fn by_material(total: u64, per: &[u64]) -> String {
    let parts: Vec<String> = (per.iter().enumerate())
        .filter(|&(_, &n)| n > 0)
        .map(|(m, n)| format!("{} {n}", name(m as u8)))
        .collect();
    if parts.is_empty() {
        format!("{total}")
    } else {
        format!("{total} ({})", parts.join(", "))
    }
}

impl Session {
    /// Our own collected tally: the host's window reads its server; a guest's is the last the host sent.
    pub fn collected(&self) -> Tally {
        if let Some(g) = self.guest.as_ref() {
            return g.collected.clone();
        }
        (self.srv())
            .map(|s| s.collected_of(self.me_id()))
            .unwrap_or_default()
    }

    /// The mining crumbs' numbers (a guest: zeros; its server is the host's).
    pub fn crumb_stats(&self) -> CrumbStats {
        self.srv().map(ServerRead::crumb_stats).unwrap_or_default()
    }

    /// The F3 line (see the file header). I-0162: ends with the rumble's last shake (crumbs moved of those looked at)
    /// and its total so far.
    pub fn crumbs_f3_line(&self) -> String {
        let s = self.crumb_stats();
        format!(
            "Crumbs: collected {} | dropped {}, {} flying in | search {} px, {:.2} ms | rumble {}/{} last shake, {} \
             moved",
            self.collected().words(name),
            by_material(s.dropped_total(), &s.dropped),
            s.pulling,
            s.searched_px,
            s.search_us as f64 / 1000.0,
            s.rumble_moved,
            s.rumble_looked,
            s.rumbled
        )
    }

    /// The bug report's line (see the file header). I-0162: plus the rumble's numbers (strays should be 0).
    pub fn crumbs_report_line(&self) -> String {
        let s = self.crumb_stats();
        format!(
            "mining crumbs: we collected {}; since the start: dropped {}, {} from back walls, {} back-wall px with no \
             room for a crumb; collected {} blocks, {} px; rumble: {} shakes moved {} crumbs ({} px), {} stray mining \
             points",
            self.collected().words(name),
            by_material(s.dropped_total(), &s.dropped),
            s.dropped_back,
            s.back_no_room,
            s.collected_blocks,
            by_material(s.collected_total(), &s.collected_px),
            s.rumble_shakes,
            s.rumbled,
            s.rumbled_px,
            s.rumble_strays
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_name_each_material_that_has_any() {
        let mut per = [0u64; 64];
        assert_eq!(by_material(0, &per), "0");
        per[Material::Dirt as usize] = 3;
        per[Material::Stone as usize] = 1;
        assert_eq!(by_material(4, &per), "4 (dirt 3, stone 1)");
    }
}
