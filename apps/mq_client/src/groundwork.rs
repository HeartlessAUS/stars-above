//! # Spike 1 M0 "Groundwork" in the game window (plan G-0020)
//!
//! Two small jobs, kept out of `main.rs`:
//! - **F3 lines.** What the simulation zone did (chunks moved near and far, and far ones waiting), and the picture
//!   budget (pictures rebuilt this frame, and waiting).
//! - **Nothing made or lost** (`debug.conservation_check` = F3 warning): every frame the server's totals are checked
//!   against the tools' ledger (cheap), and every 10 s the world's running counts against a count of every pixel
//!   (a few ms). Anything wrong shows as a red line.
//!
//! (Before the Spike 1 bridge this file also sent `editing.place_into_liquid`, `performance.zone_radius` and
//! `performance.far_chunks` to the server when a world started; that is now one loop for every seeding setting,
//! `seed_world.rs`.)

use macroquad::prelude::*;
use sa_client::picture_queue::PictureStats;
use sa_client::session::Session;
use sa_settings::Settings;
use std::time::{Duration, Instant};

/// How often the slow full count of every pixel runs for the F3 warning. WHY 10 s: it reads every pixel of the planet
/// (16.8 MB on Spike 0, a few ms), too slow for every frame; the cheap ledger check runs every frame anyway.
const FULL_SCAN_EVERY: Duration = Duration::from_secs(10);

/// What this window remembers between frames.
#[derive(Default)]
pub struct Groundwork {
    /// When the slow full count last ran, and whether it agreed.
    last_scan: Option<(Instant, bool)>,
}

impl Groundwork {
    /// The F3 overlay's lines: the zone, the pictures, and (with the check on and all well) "nothing made or lost".
    pub fn f3_lines(&self, session: &Session, pictures: PictureStats) -> Vec<String> {
        let st = session.sim_stats();
        let z = session.tuning().zone;
        vec![
            format!(
                "Zone: {} tiles, far {} | moved {} chunks ({} far), {} far waiting | pictures: {} rebuilt, {} waiting (oldest {} frames)",
                z.radius_tiles,
                z.far.name(),
                st.active_chunks,
                st.far_chunks,
                st.waiting_chunks,
                pictures.rebuilt,
                pictures.waiting,
                pictures.oldest_wait
            ),
            // I-0161 run 2 S1: what ploughing did (`sa_client` `flight_log/plough.rs`).
            sa_client::flight_log::plough::plough_line(&session.crumble_stats()),
            // I-0161 run 2 S2: settled debris knocked loose (`sa_client` `flight_log/knock.rs`).
            sa_client::flight_log::knock::knock_line(&session.crumble_stats()),
            // I-0161 run 2 S3: the water fast bodies met (`flight_log/water_meet.rs`).
            sa_client::flight_log::water_meet::water_line(&session.crumble_stats()),
        ]
    }

    /// With `debug.conservation_check` on: None if nothing was made or lost (and the running counts agree with the
    /// last full count), else the red warning line. A guest has no ledger: nothing to check.
    pub fn conservation_warning(
        &mut self,
        settings: &Settings,
        session: &Session,
    ) -> Option<String> {
        if settings.choice("debug.conservation_check") != "F3 warning" {
            return None;
        }
        let report = session.conservation()?;
        let due = self
            .last_scan
            .is_none_or(|(at, _)| at.elapsed() >= FULL_SCAN_EVERY);
        if due {
            self.last_scan = Some((Instant::now(), session.counts_match_full_scan()));
        }
        if let Some(m) = report.mismatches.first() {
            return Some(format!(
                "Made or lost by mistake: {} expected {} (start + tools), now {} ({} materials wrong)",
                m.material.name(),
                m.expected,
                m.actual,
                report.mismatches.len()
            ));
        }
        match self.last_scan {
            Some((_, false)) => Some(
                "Made or lost by mistake: the world's running material counts differ from a full count".into(),
            ),
            _ => None,
        }
    }
}

/// The red line colour (the same as the overlay's other warnings).
pub const WARNING: Color = Color::new(1.0, 0.45, 0.45, 1.0);
