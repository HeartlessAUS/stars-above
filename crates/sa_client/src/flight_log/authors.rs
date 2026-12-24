//! # Flight log and F3: who made and touched the bodies (server groundwork HS-0, row 2)
//!
//! **What it's for.** The server knows which player made each body and who touched it last
//! (`sa_server/src/crumble/authors.rs`). This file shows it:
//!
//! ```text
//!   a body someone made or touched breaks off ──► event "body 12 (384 px) came loose: made by player 1, dug by player 0 …"
//!   F3 ──► "Authors: body beside you: 12, made by player 1, dug by player 0 3 s ago | 58 placed blocks known"
//!   every tick ──► the facts detector #40 reads (`detectors/authors.rs`)
//! ```
//!
//! A guest's window has none of it: its server is the host's.

use super::FlightLog;
use crate::detectors::AuthorFact;
use crate::session::Session;
use sa_server::Piece;

/// How far (px) a body's middle may be from the player for F3's line to name it.
const F3_REACH_PX: f64 = 400.0;

/// What detector #40 reads: every body in id order, but nothing at all while no body has a maker or a touch.
pub fn author_facts(s: &Session) -> Vec<AuthorFact> {
    let Some(server) = s.srv() else {
        return Vec::new();
    };
    if server.pieces().values().all(|p| p.authors.is_nobody()) {
        return Vec::new();
    }
    (server.pieces().values())
        .map(|p| AuthorFact {
            body: p.id,
            made_by: p.authors.made_by,
            touched: p.authors.touched.map(|t| t.tick),
        })
        .collect()
}

impl FlightLog {
    /// Note the biggest body with an author that broke off this tick.
    pub(super) fn authors_events(&mut self, s: &Session, tick: u64) {
        if let Some(c) = s.crumble_stats().came_loose {
            let who = c.authors.text(tick);
            self.note(
                tick,
                format!("body {} ({} px) came loose: {who}", c.id, c.px),
            );
        }
    }
}

impl Session {
    /// F3's line about the body nearest the player. None on a guest's window, and while nothing has an author.
    pub fn authors_f3_line(&self) -> Option<String> {
        let s = self.srv()?;
        let placed = s.placed_blocks();
        if placed == 0 && s.pieces().values().all(|p| p.authors.is_nobody()) {
            return None;
        }
        let me = self.me();
        let width = self.world.size().width_px() as f64;
        let far = |p: &Piece| {
            let dx = (p.pose.x - me.x + width / 2.0).rem_euclid(width) - width / 2.0;
            dx.hypot(p.pose.y - me.y)
        };
        let near = (s.pieces().values())
            .filter(|p| far(p) < F3_REACH_PX)
            .min_by(|a, b| far(a).total_cmp(&far(b)));
        let body = match near {
            Some(p) => format!(
                "body beside you: {}, {}",
                p.id,
                p.authors.text(s.tick_count())
            ),
            None => "no body near you".into(),
        };
        Some(format!("Authors: {body} | {placed} placed blocks known"))
    }
}
