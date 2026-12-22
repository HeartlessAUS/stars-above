//! # The Developer settings, turned into what the report key's code uses (report key, plan G-0026 step 3)
//!
//! `sa_settings`'s `dev.rs` describes the settings (category Developer); `sa_client` has the engine-free structs the
//! recorder, the gameplay log and the detectors read. This file is the bridge: it reads the settings by name and
//! fills those structs. Run 1 used it in the agent window (`agent.rs`): the script's detectors and log, and how long
//! a `Record(true)` recording may get. Run 2 uses the same functions for the game itself (`report.rs`).

use sa_client::detectors::DetectorSettings;
use sa_client::flight_log::FlightLogSettings;
use sa_client::recorder::RecorderSettings;
use sa_settings::Settings;

/// `dev.suspicious_ticks`, `dev.teleport_px` and (fix run 1, E-0004) `dev.speed_limit_px_s`, `dev.exit_jump_px`,
/// `dev.push_out_px`; fix run 3 (I-0144) the last built-in numbers: `dev.deck_memory_ticks`, `dev.deck_sink_px`,
/// `dev.handover_jump_px`, `dev.aboard_lost_px`.
pub fn detectors(s: &Settings) -> DetectorSettings {
    DetectorSettings {
        suspicious_ticks: s.int("dev.suspicious_ticks").max(1) as u32,
        teleport_px: s.float("dev.teleport_px"),
        speed_limit_px_s: s.float("dev.speed_limit_px_s"),
        exit_jump_px: s.float("dev.exit_jump_px"),
        push_out_px: s.float("dev.push_out_px"),
        deck_memory_ticks: s.int("dev.deck_memory_ticks").max(1) as u64,
        deck_sink_px: s.float("dev.deck_sink_px"),
        handover_jump_px: s.float("dev.handover_jump_px"),
        aboard_lost_px: s.float("dev.aboard_lost_px"),
        // Fix run 10a (detector #12): the flight log's tower height, held this many ticks.
        water_tower_px: s.int("dev.water_tower_px").max(1) as u64,
        water_tower_ticks: s.int("dev.water_tower_ticks").max(1) as u32,
        float_spin_turns: s.float("dev.float_spin_turns").max(0.1), // fix run 10a (#13)
        follow_gravity: s.bool("dev.detectors_follow_gravity"), // gravity everywhere S2 (#12's window)
        float_depth_pts: s.float("dev.float_depth_pts").max(1.0), // gravity everywhere S1 (#15)
    }
}

/// Fix run 3 (I-0144): `dev.report_append_s`, how soon after an auto-report F9 adds to it.
pub fn report_append_s(s: &Settings) -> f64 {
    s.float("dev.report_append_s").max(0.0)
}

/// `dev.flight_log_seconds`, `dev.flight_log_events`, and (M3 run 6a, E-0025) the cap per kind of event and its
/// window (seconds → ticks, 60 a second).
pub fn flight_log(s: &Settings) -> FlightLogSettings {
    FlightLogSettings {
        seconds: s.int("dev.flight_log_seconds").max(1) as u32,
        events: s.int("dev.flight_log_events").max(1) as usize,
        kind_cap: s.int("dev.flight_log_kind_cap").max(0) as usize,
        kind_window_ticks: s.int("dev.flight_log_kind_window_s").max(1) as u64 * 60,
        water_tower_px: s.int("dev.water_tower_px").max(1) as u64, // fix run 9
        spin_turns: s.float("dev.float_spin_turns").max(0.1),      // fix run 10a (E-0058)
        ship_hang_ticks: s.int("dev.ship_hang_s").max(1) as u64 * 60, // M3 run 6b
        ship_hang_pct: s.float("dev.ship_hang_pct"),
        ship_log_hold_ticks: s.int("dev.ship_log_hold_ticks").max(0) as u64, // fix run 11 (D)
        ship_awash_pct: s.float("dev.ship_awash_pct"),                       // fix run 11 (G)
        ship_awash_flooded_pct: s.float("dev.ship_awash_flooded_pct"),
        depth_pts: s.float("dev.float_depth_pts").max(1.0), // gravity everywhere S1 (#15's line)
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
        assert_eq!(
            report_append_s(&s),
            sa_client::report::policy::APPEND_WINDOW_S
        );
    }
}
