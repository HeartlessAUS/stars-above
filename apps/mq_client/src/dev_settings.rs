//! # The Developer settings, turned into what the report key's code uses (report key, plan G-0026 step 3)
//!
//! `sa_settings`'s `dev.rs` describes the settings (category Developer); `sa_client` has the engine-free structs the
//! recorder, the gameplay log and the detectors read. This file is the bridge: it reads the settings by name and
//! fills those structs. Run 1 uses it in the agent window (`agent.rs`): the script's detectors and log, and how long
//! a `Record(true)` recording may get. Step 4 will use the same functions for the game itself.

use sa_client::detectors::DetectorSettings;
use sa_client::flight_log::FlightLogSettings;
use sa_client::recorder::RecorderSettings;
use sa_settings::Settings;

/// `dev.suspicious_ticks` and `dev.teleport_px`; the detectors' other numbers stay at their built-in defaults.
pub fn detectors(s: &Settings) -> DetectorSettings {
    DetectorSettings {
        suspicious_ticks: s.int("dev.suspicious_ticks").max(1) as u32,
        teleport_px: s.float("dev.teleport_px"),
        ..DetectorSettings::default()
    }
}

/// `dev.flight_log_seconds` and `dev.flight_log_events`.
pub fn flight_log(s: &Settings) -> FlightLogSettings {
    FlightLogSettings {
        seconds: s.int("dev.flight_log_seconds").max(1) as u32,
        events: s.int("dev.flight_log_events").max(1) as usize,
    }
}

/// `dev.recorder_max_minutes`, as ticks (60 a second).
pub fn recorder(s: &Settings) -> RecorderSettings {
    RecorderSettings {
        max_ticks: s.int("dev.recorder_max_minutes").max(1) as u64 * 60 * 60,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings' defaults are exactly the engine-free code's defaults (so a headless harness run and the agent
    /// window with no `settings.ron` behave the same).
    #[test]
    fn the_settings_defaults_match_the_code_defaults() {
        let s = Settings::new(sa_settings::spike0_defs());
        assert_eq!(detectors(&s), DetectorSettings::default());
        assert_eq!(flight_log(&s), FlightLogSettings::default());
        assert_eq!(recorder(&s), RecorderSettings::default());
    }
}
