//! # Spike 1 M0 "Groundwork" in the game window (plan G-0020)
//!
//! Three small jobs, kept out of `main.rs`:
//! - **Settings → server.** `editing.place_into_liquid`, `performance.zone_radius` and `performance.far_chunks` are
//!   the server's choices, so when a world starts (a new world, a load, a scenario) they're sent as F5 commands
//!   (`DebugCmd`), exactly as if you'd changed them in the F5 Groundwork tab. Not for a guest (the host decides) and
//!   not in agent mode (a test script sets what it needs itself, so the window plays exactly like the headless run).
//! - **F3 lines.** What the simulation zone did (chunks moved near and far, and far ones waiting), and the picture
//!   budget (pictures rebuilt this frame, and waiting).
//! - **Nothing made or lost** (`debug.conservation_check` = F3 warning): every frame the server's totals are checked
//!   against the tools' ledger (cheap), and every 10 s the world's running counts against a count of every pixel
//!   (a few ms). Anything wrong shows as a red line.

use macroquad::prelude::*;
use sa_client::picture_queue::PictureStats;
use sa_client::session::{Role, Session};
use sa_net::{DebugCmd, FarChunks, PlaceIntoLiquid};
use sa_settings::Settings;
use std::time::{Duration, Instant};

/// How often the slow full count of every pixel runs for the F3 warning. WHY 10 s: it reads every pixel of the planet
/// (16.8 MB on Spike 0, a few ms), too slow for every frame; the cheap ledger check runs every frame anyway.
const FULL_SCAN_EVERY: Duration = Duration::from_secs(10);

/// What this window remembers between frames.
#[derive(Default)]
pub struct Groundwork {
    /// The world (session generation) the settings were last sent for.
    sent_for: Option<u32>,
    /// When the slow full count last ran, and whether it agreed.
    last_scan: Option<(Instant, bool)>,
}

impl Groundwork {
    /// Once per frame, before the tick: send the server settings if this is a new world (see the file header).
    pub fn frame(&mut self, settings: &Settings, session: &mut Session, agent: bool) {
        if agent || session.role() == Role::Guest || self.sent_for == Some(session.generation) {
            return;
        }
        self.sent_for = Some(session.generation);
        for cmd in server_commands(settings) {
            session.debug(cmd);
        }
    }

    /// The F3 overlay's lines: the zone, the pictures, and (with the check on and all well) "nothing made or lost".
    pub fn f3_lines(&self, session: &Session, pictures: PictureStats) -> Vec<String> {
        let st = session.sim_stats();
        let z = session.tuning().zone;
        vec![format!(
            "Zone: {} tiles, far {} | moved {} chunks ({} far), {} far waiting | pictures: {} rebuilt, {} waiting (oldest {} frames)",
            z.radius_tiles,
            z.far.name(),
            st.active_chunks,
            st.far_chunks,
            st.waiting_chunks,
            pictures.rebuilt,
            pictures.waiting,
            pictures.oldest_wait
        )]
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

/// The three server settings as F5 commands (unknown words fall back to the defaults).
fn server_commands(settings: &Settings) -> [DebugCmd; 3] {
    let place = settings.choice("editing.place_into_liquid");
    let far = settings.choice("performance.far_chunks");
    [
        DebugCmd::PlaceIntoLiquid(
            (PlaceIntoLiquid::ALL.into_iter())
                .find(|p| p.name() == place)
                .unwrap_or_default(),
        ),
        DebugCmd::ZoneRadius(settings.int("performance.zone_radius")),
        DebugCmd::FarChunks(
            (FarChunks::ALL.into_iter())
                .find(|f| f.name() == far)
                .unwrap_or_default(),
        ),
    ]
}

/// The red line colour (the same as the overlay's other warnings).
pub const WARNING: Color = Color::new(1.0, 0.45, 0.45, 1.0);

#[cfg(test)]
mod tests {
    use super::*;

    /// Every choice word in the settings matches a server choice's name, so no setting is silently ignored.
    #[test]
    fn every_setting_word_names_a_server_choice() {
        let defs = sa_settings::spike0_defs();
        let def = |k: &str| defs.iter().find(|d| d.key == k).unwrap().choices.to_vec();
        let place: Vec<&str> = PlaceIntoLiquid::ALL.iter().map(|p| p.name()).collect();
        let far: Vec<&str> = FarChunks::ALL.iter().map(|f| f.name()).collect();
        assert_eq!(def("editing.place_into_liquid"), place);
        assert_eq!(def("performance.far_chunks"), far);
        let cmds = server_commands(&Settings::new(defs.clone()));
        assert!(matches!(
            cmds,
            [
                DebugCmd::PlaceIntoLiquid(PlaceIntoLiquid::PushAside),
                DebugCmd::ZoneRadius(4),
                DebugCmd::FarChunks(FarChunks::Every4th)
            ]
        ));
    }
}
