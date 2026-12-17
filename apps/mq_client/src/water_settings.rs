//! # Spike 1 M2 water settings in the game window (plan G-0023)
//!
//! Two small jobs, kept out of `main.rs`:
//! - **Settings → server.** The `water.*` settings are the server's choices, so when a world starts (a new world, a
//!   load, a scenario) they're sent as F5 commands (`DebugCmd::Water`), exactly as if you'd changed them in the F5
//!   Water tab. Not for a guest (the host decides) and not in agent mode (a test script sets what it needs itself,
//!   so the window plays exactly like the headless run).
//! - **The F3 line.** Which water rules run, bodies, levelling and falling in the last tick; run 2 adds waves and
//!   currents.

use sa_client::session::{Role, Session};
use sa_net::{CurrentPush, DebugCmd, LevellingSpeed, WaterCmd, WaterModel, WavesPreset};
use sa_settings::Settings;

/// What this window remembers between frames.
#[derive(Default)]
pub struct WaterSettings {
    /// The world (session generation) the settings were last sent for.
    sent_for: Option<u32>,
}

impl WaterSettings {
    /// Once per frame, before the tick: send the water settings if this is a new world (see the file header).
    pub fn frame(&mut self, settings: &Settings, session: &mut Session, agent: bool) {
        if agent || session.role() == Role::Guest || self.sent_for == Some(session.generation) {
            return;
        }
        self.sent_for = Some(session.generation);
        for cmd in server_commands(settings) {
            session.debug(DebugCmd::Water(cmd));
        }
    }

    /// The F3 overlay's water line.
    pub fn f3_line(session: &Session) -> String {
        let w = session.tuning().water;
        let st = session.water_stats();
        format!(
            "Water: {} rules, levelling {} | {} bodies, re-checked {} areas ({} waiting) | levelled {} px | {} falling, fastest {} px/s | waves {} ({} springs here) | currents {} ({} blocks)",
            w.model.name(),
            w.levelling.name(),
            st.bodies,
            st.rescans,
            st.waiting_chunks,
            st.levelled_px,
            st.falling,
            st.fall_speed_px_s,
            w.waves.name(),
            session.waves.springs.len(),
            if w.currents { "on" } else { "off" },
            st.current_blocks
        )
    }
}

/// The water settings as server commands (unknown words fall back to the defaults).
fn server_commands(settings: &Settings) -> [WaterCmd; 9] {
    let model = settings.choice("water.model");
    let level = settings.choice("water.levelling_speed");
    let waves = settings.choice("water.waves");
    let push = settings.choice("water.currents_push");
    [
        WaterCmd::Model(
            (WaterModel::ALL.into_iter())
                .find(|m| m.name() == model)
                .unwrap_or_default(),
        ),
        WaterCmd::Levelling(
            (LevellingSpeed::ALL.into_iter())
                .find(|l| l.name() == level)
                .unwrap_or_default(),
        ),
        WaterCmd::RescansPerTick(settings.int("water.rescans_per_tick")),
        WaterCmd::LevelTolerancePx(settings.int("water.level_tolerance_px")),
        WaterCmd::FallingSpeedsUp(settings.choice("water.falling_speeds_up") == "on"),
        WaterCmd::FallTopSpeed(settings.int("water.fall_top_speed")),
        // Run 2: waves and currents.
        WaterCmd::Waves(
            (WavesPreset::ALL.into_iter())
                .find(|w| w.name() == waves)
                .unwrap_or_default(),
        ),
        WaterCmd::Currents(settings.choice("water.currents") != "off"),
        WaterCmd::CurrentsPush(
            (CurrentPush::ALL.into_iter())
                .find(|p| p.name() == push)
                .unwrap_or_default(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every choice word in the settings names a server choice, and the defaults become the server's defaults.
    #[test]
    fn every_setting_word_names_a_server_choice() {
        let defs = sa_settings::spike0_defs();
        let def = |k: &str| defs.iter().find(|d| d.key == k).unwrap().choices.to_vec();
        let models: Vec<&str> = WaterModel::ALL.iter().map(|m| m.name()).collect();
        let speeds: Vec<&str> = LevellingSpeed::ALL.iter().map(|l| l.name()).collect();
        let waves: Vec<&str> = WavesPreset::ALL.iter().map(|w| w.name()).collect();
        let pushes: Vec<&str> = CurrentPush::ALL.iter().map(|p| p.name()).collect();
        assert_eq!(def("water.model"), models);
        assert_eq!(def("water.levelling_speed"), speeds);
        assert_eq!(def("water.waves"), waves);
        assert_eq!(def("water.currents_push"), pushes);
        let mut t = sa_server::WaterTuning::default();
        for c in server_commands(&Settings::new(defs.clone())) {
            t.apply(c);
        }
        assert_eq!(
            t,
            sa_server::WaterTuning::default(),
            "the settings' defaults are the server's"
        );
    }
}
