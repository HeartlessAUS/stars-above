//! # The bug report's "one kind of body" line (plan G-0045 slice 5)
//!
//! **What it's for.** Since G-0045 a raft, half a broken boat or a chunk off a cliff can have rooms, be walked aboard
//! and be dug, just like a ship. A bug report about any of those should say so without anyone opening the flight log:
//! which rule set is on, how many bodies have rooms (ships vs by shape) and how much water they hold, what the player
//! stands aboard (a ship, or a body that isn't one), and what digging bodies has done so far. The F9/auto report puts
//! this one line under "Where and when" (`report/gather.rs`).
//!
//! ```text
//!   Session (built-in server's numbers) ──► bodies_report_line() ──► report.md "Where and when"
//!     tuning().bodies (rules in force), bodies_with_rooms + server_ships, room_water,
//!     me().aboard, floating_stats().rooms (room finder), ship_dig_stats() (digging bodies)
//! ```
//!
//! A guest has no built-in server: its numbers read as zeros, and the line says "aboard" from its own player state.

use super::Session;
use sa_server::BodyModel;

impl Session {
    /// The bug report's line (see the file header), e.g. "bodies (rules by shape): 3 with rooms (1 ship, 2 by shape),
    /// 43 px room water in bodies that aren't ships; aboard: body 1 (not a ship); …".
    pub fn bodies_report_line(&self) -> String {
        let rules = match self.tuning().bodies.model {
            BodyModel::ByShape => "by shape",
            BodyModel::Today => "today (ships only)",
        };
        let ships: Vec<u32> = self.server_ships().iter().map(|s| s.id).collect();
        let with_rooms = self.bodies_with_rooms();
        let shaped: Vec<u32> = (with_rooms.iter().copied())
            .filter(|id| !ships.contains(id))
            .collect();
        let shaped_water: u64 = (shaped.iter())
            .flat_map(|&id| self.room_water(id))
            .map(u64::from)
            .sum();
        let r = self.floating_stats().rooms;
        let d = self.ship_dig_stats();
        format!(
            "bodies (rules {rules}): {} with rooms ({} ships, {} by shape), {shaped_water} px room water in bodies that \
             aren't ships; aboard: {}; room finder since the start: {} pre-checked, {} built, {} refused, {} waiting; \
             dug from bodies that aren't ships: {} px, {} dug away, {} cut into parts; {} settled with their water; \
             {} stay bodies for a closed room",
            with_rooms.len(),
            with_rooms.len() - shaped.len(),
            shaped.len(),
            aboard_words(self.me().aboard.map(|a| a.0), &ships),
            r.prechecks,
            r.builds,
            r.refused,
            r.queued,
            d.body_px,
            d.dug_away,
            d.split_cuts,
            r.wet_settled,
            r.kept
        )
    }
}

/// "nothing", "ship 3" or "body 7 (not a ship)": what the player stands aboard, if anything.
fn aboard_words(aboard: Option<u32>, ships: &[u32]) -> String {
    match aboard {
        None => "nothing".into(),
        Some(id) if ships.contains(&id) => format!("ship {id}"),
        Some(id) => format!("body {id} (not a ship)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that isn't in the ships list is named as one, so a report shows the player was on a raft.
    #[test]
    fn aboard_says_whether_the_body_is_a_ship() {
        assert_eq!(aboard_words(None, &[3]), "nothing");
        assert_eq!(aboard_words(Some(3), &[3]), "ship 3");
        assert_eq!(aboard_words(Some(7), &[3]), "body 7 (not a ship)");
    }
}
