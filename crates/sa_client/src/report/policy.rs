//! # Where reports go, and when an auto-report may be saved (report key, plan G-0026 step 4)
//!
//! **Where.** `dev.report_key` = `auto` (the default) means "on only when the project's `notes/` folder is beside
//! this build": Hearty's build has it, the public build (the code alone) doesn't, so nobody else's game ever writes
//! bug reports. `on` ⚠ writes even without `notes/`, into `reports/` next to `saves/`. `off` never writes.
//!
//! ```text
//!  report_key off ───────────────────────────────► no reports
//!  report_key auto ── notes/ missing ────────────► no reports  (the public build)
//!                  └─ notes/ there ── folder issues ─► notes/issues/incoming/
//!                                  └─ folder reports ► reports/
//!  report_key on ──── notes/ there and folder issues ► notes/issues/incoming/   else ► reports/
//! ```
//!
//! **When** ([`AutoReports`]): every suspicious detector event may save a report by itself, but a glitch that repeats
//! every second must not flood the folder: at least `dev.auto_report_cooldown_s` (120 s) apart, at most
//! `dev.auto_report_max` (5) a session. F9 within [`APPEND_WINDOW_S`] (10 s) of an auto-report adds Hearty's words to
//! that report instead of making a new one ([`AutoReports::append_target`]).
//!
//! Engine-free: times are plain seconds passed in by the caller, so tests don't wait.

use crate::detectors::SuspicionKind;
use std::path::{Path, PathBuf};

/// F9 this soon (seconds) after an auto-report adds the sentence to it.
pub const APPEND_WINDOW_S: f64 = 10.0;

/// `dev.report_key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKeyMode {
    Off,
    Auto,
    On,
}

impl ReportKeyMode {
    /// The setting's word (`off`, `auto`, `on`); anything else is `auto`, the default.
    pub fn from_choice(word: &str) -> ReportKeyMode {
        match word {
            "off" => ReportKeyMode::Off,
            "on" => ReportKeyMode::On,
            _ => ReportKeyMode::Auto,
        }
    }
}

/// The folder reports are written into, or None when reports are off (see the file header). `project_root`: where
/// `notes/` would be; `reports_dir`: `reports/` next to `saves/`; `folder_choice`: `dev.report_folder`.
pub fn report_base(
    mode: ReportKeyMode,
    folder_choice: &str,
    project_root: &Path,
    reports_dir: &Path,
) -> Option<PathBuf> {
    let notes = project_root.join("notes");
    let has_notes = notes.is_dir();
    let issues = notes.join("issues").join("incoming");
    match mode {
        ReportKeyMode::Off => None,
        ReportKeyMode::Auto if !has_notes => None,
        _ if has_notes && folder_choice == "issues" => Some(issues),
        _ => Some(reports_dir.to_path_buf()),
    }
}

/// The detector's name, as written in `trigger:` (snake case, stable: the adopter may group issues by it).
pub fn trigger_name(kind: &SuspicionKind) -> &'static str {
    match kind {
        SuspicionKind::InsideSolid => "inside_solid",
        SuspicionKind::InsidePiece => "inside_piece",
        SuspicionKind::Crushed => "crushed",
        SuspicionKind::FellThroughDeck { .. } => "fell_through_deck",
        SuspicionKind::PositionJump { .. } => "position_jump",
        SuspicionKind::HandoverJump { .. } => "handover_jump",
        SuspicionKind::NotANumber => "not_a_number",
        SuspicionKind::TooFast { .. } => "too_fast",
        SuspicionKind::ExitJump { .. } => "exit_jump",
        SuspicionKind::LostAboard { .. } => "lost_aboard",
        SuspicionKind::UnevenFrames { .. } => "uneven_frames", // fix run 5
        SuspicionKind::WaterAboard { .. } => "water_aboard",   // M3 run 4
        SuspicionKind::DumbyStuck { .. } => "dumby_stuck",     // Dumby (bench/dumby)
        SuspicionKind::PlaceToolSwitched => "place_tool_switched", // fix run 10b
        SuspicionKind::WaterAboveSea { .. } => "water_above_sea", // fix run 10a
        SuspicionKind::FloatSpin { .. } => "float_spin",       // fix run 10a
        SuspicionKind::RumbleStray { .. } => "rumble_stray",   // I-0162
        SuspicionKind::FloatDepth { .. } => "float_depth",     // gravity everywhere S1 (#15)
        SuspicionKind::LiftedAboard { .. } => "lifted_aboard", // fix run 15 (#16)
        SuspicionKind::RumbleFar { .. } => "rumble_far",       // fix run 15 (#17)
        SuspicionKind::WaterHeld { .. } => "water_held",       // fix run 15 (#18)
        SuspicionKind::CargoWaiting { .. } => "cargo_waiting", // plan G-0056 (#19)
        SuspicionKind::GuestCargoBroken { .. } => "guest_cargo_broken", // room cargo slice 4 (#20)
        SuspicionKind::StoppedByGrains { .. } => "stopped_by_grains", // I-0161 run 2 S1 (#21)
        SuspicionKind::PinnedUnderGrains { .. } => "pinned_under_grains", // I-0161 run 2 S1 (#22)
        SuspicionKind::StoppedByDebris { .. } => "stopped_by_debris", // I-0161 run 2 S2 (#33)
        SuspicionKind::BodiesRattle { .. } => "bodies_rattle", // I-0161 run 2 S2 (#34)
        SuspicionKind::WindJump { .. } => "wind_jump",         // Spike 1 M4 (#23)
        SuspicionKind::BlownPast { .. } => "blown_past",       // Spike 1 M4 slice 2 (#36)
        SuspicionKind::CargoLost { .. } => "cargo_lost",       // fix run 21 (#24)
        SuspicionKind::RoomOverFull { .. } => "room_over_full", // fix run 21 (#25)
        SuspicionKind::GrassBroke { .. } => "grass_broke",     // Spike 1 M4 slice 4 (#26)
        SuspicionKind::RoomSwings { .. } => "room_swings",     // ship tests S4 (#27)
        SuspicionKind::BouncedOffWater { .. } => "bounced_off_water", // I-0161 run 2 S3 (#30)
        SuspicionKind::MomentumLost { .. } => "momentum_lost", // I-0161 run 2 S3 (#31)
        SuspicionKind::WeatherSwing { .. } => "weather_swing", // Spike 1 M4 slice 4b (#35)
        SuspicionKind::RainInside { .. } => "rain_inside",     // Spike 1 M4 slice 4c (#37)
        SuspicionKind::WindSlide { .. } => "wind_slide",       // Spike 1 M4 slice 2b (#38)
        SuspicionKind::RaftSettled { .. } => "raft_settled",   // Spike 1 M4 slice 2b (#39)
        SuspicionKind::AuthorLost { .. } => "author_lost",     // HS-0 (#40)
        SuspicionKind::PlayerQuiet { .. } => "player_quiet",   // HS-0 (#41)
    }
}

/// A few words for the on-screen message: "Auto-report saved (fell through a deck): …".
pub fn reason_words(kind: &SuspicionKind) -> &'static str {
    match kind {
        SuspicionKind::InsideSolid => "stuck inside the ground",
        SuspicionKind::InsidePiece => "inside a piece",
        SuspicionKind::Crushed => "crushed by a piece",
        SuspicionKind::FellThroughDeck { .. } => "fell through a deck",
        SuspicionKind::PositionJump { .. } => "jumped position",
        SuspicionKind::HandoverJump { .. } => "jumped while walking aboard",
        SuspicionKind::NotANumber => "position not a number",
        SuspicionKind::TooFast { .. } => "moving impossibly fast",
        SuspicionKind::ExitJump { .. } => "got out of a ship far from its seat",
        SuspicionKind::LostAboard { .. } => "lost its place on a ship",
        SuspicionKind::UnevenFrames { .. } => "frames stayed uneven (stutter)",
        SuspicionKind::WaterAboard { .. } => "water appeared or vanished in a ship",
        SuspicionKind::DumbyStuck { .. } => "Dumby stayed in one place",
        SuspicionKind::PlaceToolSwitched => "the place key used the wrong tool",
        SuspicionKind::WaterAboveSea { .. } => "water standing above the sea",
        SuspicionKind::FloatSpin { .. } => "a floating block spinning round",
        SuspicionKind::RumbleStray { .. } => "crumbs rumbled with nobody mining",
        SuspicionKind::FloatDepth { .. } => "a floating body at the wrong depth",
        SuspicionKind::LiftedAboard { .. } => "lifted up through crumbs on a ship",
        SuspicionKind::RumbleFar { .. } => "crumbs rumbled far from the mining",
        SuspicionKind::WaterHeld { .. } => "held back water like a wall",
        SuspicionKind::CargoWaiting { .. } => "crumbs stuck on a room's opening",
        SuspicionKind::GuestCargoBroken { .. } => "the host's cargo news didn't add up",
        SuspicionKind::StoppedByGrains { .. } => "stopped dead by loose sand",
        SuspicionKind::PinnedUnderGrains { .. } => "pinned under sand on its roof",
        SuspicionKind::StoppedByDebris { .. } => "stopped dead by a small loose block",
        SuspicionKind::BodiesRattle { .. } => "loose pieces that won't come to rest",
        SuspicionKind::WindJump { .. } => "the wind changed in one jump",
        SuspicionKind::BlownPast { .. } => "something blown faster than the wind",
        SuspicionKind::CargoLost { .. } => "sand or crumbs lost with their boat",
        SuspicionKind::RoomOverFull { .. } => "a room holds more water than fits",
        SuspicionKind::GrassBroke { .. } => "a grass shoot's sums went wrong",
        SuspicionKind::RoomSwings { .. } => "a ship and its water shaking each other",
        SuspicionKind::BouncedOffWater { .. } => "bounced off water like a wall",
        SuspicionKind::MomentumLost { .. } => "a crash's push went missing",
        SuspicionKind::WeatherSwing { .. } => "the weather swung from one end to the other",
        SuspicionKind::RainInside { .. } => "rain drawn inside a ship or piece",
        SuspicionKind::WindSlide { .. } => "the wind slid someone standing still",
        SuspicionKind::RaftSettled { .. } => "a raft with a room turned into blocks",
        SuspicionKind::AuthorLost { .. } => "a body forgot who made it",
        SuspicionKind::PlayerQuiet { .. } => "another player went quiet",
    }
}

/// An agent's first guess at the area (`area:`): ships for anything about decks, handovers and getting out, pieces for
/// being inside or crushed by one, water if the player was swimming, sand for being stuck in the ground, flight for
/// jumps and flings, client for the window's own stutter (fix run 5).
pub fn area_guess(kind: &SuspicionKind, swimming: bool) -> &'static str {
    match kind {
        SuspicionKind::UnevenFrames { .. } => "client",
        SuspicionKind::DumbyStuck { .. } => "dumby", // the tester itself (or a trap it found: the report says where)
        SuspicionKind::WaterAboard { .. } => "water", // M3 run 4: room water and flooding
        SuspicionKind::PlaceToolSwitched => "input", // fix run 10b (E-0061)
        SuspicionKind::WaterAboveSea { .. } => "water", // fix run 10a: pillars and towers
        SuspicionKind::FloatSpin { .. } => "water",  // fix run 10a: the windmill (E-0058's area)
        SuspicionKind::RumbleStray { .. } => "sand", // I-0162: the crumbs rumble (crumbs fall like sand)
        SuspicionKind::FloatDepth { .. } => "ships", // gravity everywhere S1: buoyancy (boats, planks)
        SuspicionKind::LiftedAboard { .. } => "ships", // fix run 15 (#16): crumbs on a deck
        SuspicionKind::RumbleFar { .. } => "sand",   // fix run 15 (#17): the crumbs rumble
        SuspicionKind::WaterHeld { .. } => "water",  // fix run 15 (#18): water against a player
        SuspicionKind::CargoWaiting { .. } => "floating", // plan G-0056 (#19): room cargo (E-0081's area)
        SuspicionKind::GuestCargoBroken { .. } => "network", // room cargo slice 4 (#20): the host's news to a guest
        SuspicionKind::StoppedByGrains { .. } | SuspicionKind::PinnedUnderGrains { .. } => "ships", // I-0161 run 2 S1
        SuspicionKind::StoppedByDebris { .. } | SuspicionKind::BodiesRattle { .. } => "ships", // I-0161 run 2 S2
        SuspicionKind::WindJump { .. } | SuspicionKind::WeatherSwing { .. } => "wind", // Spike 1 M4 (#23, #35)
        SuspicionKind::BlownPast { .. } => "wind", // Spike 1 M4 slice 2 (#36)
        SuspicionKind::WindSlide { .. } => "wind", // Spike 1 M4 slice 2b (#38)
        SuspicionKind::RaftSettled { .. } => "floating", // Spike 1 M4 slice 2b (#39)
        SuspicionKind::CargoLost { .. } => "floating", // fix run 21 (#24): room cargo
        SuspicionKind::RoomOverFull { .. } => "floating", // fix run 21 (#25): room cargo and room water
        SuspicionKind::GrassBroke { .. } | SuspicionKind::RainInside { .. } => "wind", // Spike 1 M4 slice 4 (#26, #37)
        SuspicionKind::RoomSwings { .. } => "floating", // ship tests S4 (#27): the same two
        SuspicionKind::BouncedOffWater { .. } | SuspicionKind::MomentumLost { .. } => "ships", // I-0161 run 2 S3
        SuspicionKind::AuthorLost { .. } => "pieces", // HS-0 (#40)
        SuspicionKind::PlayerQuiet { .. } => "network", // HS-0 (#41)
        SuspicionKind::FellThroughDeck { .. }
        | SuspicionKind::HandoverJump { .. }
        | SuspicionKind::ExitJump { .. }
        | SuspicionKind::LostAboard { .. } => "ships",
        SuspicionKind::InsidePiece | SuspicionKind::Crushed => "pieces",
        _ if swimming => "water",
        SuspicionKind::InsideSolid => "sand",
        SuspicionKind::PositionJump { .. }
        | SuspicionKind::NotANumber
        | SuspicionKind::TooFast { .. } => "flight",
    }
}

/// The auto-report rules and memory for one session (see the file header).
#[derive(Clone, Debug, PartialEq)]
pub struct AutoReports {
    /// `dev.auto_report`.
    pub on: bool,
    /// `dev.auto_report_cooldown_s` and `dev.auto_report_max`.
    pub cooldown_s: f64,
    pub max: u32,
    /// Auto-reports saved this session, and when the last one was (seconds, the caller's clock) and where.
    pub saved: u32,
    last: Option<(f64, PathBuf)>,
    /// Fix run 5: auto-reports that FAILED to write this session. They count toward `max`, and a failed try starts
    /// the cooldown too (`last_try`), so a full disk or a locked folder doesn't retry the whole write (screenshot,
    /// end save) every frame.
    pub failed: u32,
    last_try: Option<f64>,
    /// Fix run 3 (I-0144): `dev.report_append_s`, how soon (s) after an auto-report F9 adds to it (default
    /// [`APPEND_WINDOW_S`]).
    pub append_s: f64,
}

impl AutoReports {
    /// The rules, with nothing saved yet (F9 adds to an auto-report within [`APPEND_WINDOW_S`]; see
    /// [`AutoReports::with_append_s`]).
    pub fn new(on: bool, cooldown_s: f64, max: u32) -> AutoReports {
        AutoReports {
            on,
            cooldown_s,
            max,
            saved: 0,
            last: None,
            failed: 0,
            last_try: None,
            append_s: APPEND_WINDOW_S,
        }
    }

    /// The same rules with F9 adding to an auto-report within `s` seconds (`dev.report_append_s`).
    pub fn with_append_s(self, s: f64) -> AutoReports {
        AutoReports {
            append_s: s.max(0.0),
            ..self
        }
    }

    /// May an auto-report be saved at `now`? (On, saved plus failed under the maximum, and the cooldown has passed
    /// since the last try, saved or failed.)
    pub fn allowed(&self, now: f64) -> bool {
        let cooled = self.last_try.is_none_or(|at| now - at >= self.cooldown_s);
        self.on && self.saved + self.failed < self.max && cooled
    }

    /// An auto-report was saved into `folder` at `now`.
    pub fn note_saved(&mut self, folder: PathBuf, now: f64) {
        self.saved += 1;
        self.last = Some((now, folder));
        self.last_try = Some(now);
    }

    /// Fix run 5: writing an auto-report failed at `now` (it counts toward the maximum and starts the cooldown).
    pub fn note_failed(&mut self, now: f64) {
        self.failed += 1;
        self.last_try = Some(now);
    }

    /// F9 at `now`: the auto-report to add the words to (saved within `append_s`) and how long ago, if any.
    pub fn append_target(&self, now: f64) -> Option<(PathBuf, f64)> {
        let (at, folder) = self.last.as_ref()?;
        let ago = now - at;
        (0.0..=self.append_s)
            .contains(&ago)
            .then(|| (folder.clone(), ago))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder under the target dir (never in notes/).
    fn temp(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/tmp/report-policy")
            .join(name);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// auto → off when notes/ is missing (the public build); on → reports/ then; issues when notes/ is there.
    #[test]
    fn auto_is_off_without_notes_and_on_falls_back_to_reports() {
        let bare = temp("bare");
        let reports = bare.join("reports");
        assert_eq!(
            report_base(ReportKeyMode::Auto, "issues", &bare, &reports),
            None
        );
        assert_eq!(
            report_base(ReportKeyMode::Off, "issues", &bare, &reports),
            None
        );
        assert_eq!(
            report_base(ReportKeyMode::On, "issues", &bare, &reports),
            Some(reports.clone())
        );
        let with = temp("with-notes");
        let _ = std::fs::create_dir_all(with.join("notes"));
        let issues = with.join("notes").join("issues").join("incoming");
        assert_eq!(
            report_base(ReportKeyMode::Auto, "issues", &with, &reports),
            Some(issues.clone())
        );
        assert_eq!(
            report_base(ReportKeyMode::Auto, "reports", &with, &reports),
            Some(reports.clone())
        );
        assert_eq!(
            report_base(ReportKeyMode::Off, "issues", &with, &reports),
            None
        );
        assert_eq!(ReportKeyMode::from_choice("banana"), ReportKeyMode::Auto);
    }

    /// Cooldown and maximum: 120 s apart, at most 5; off means none.
    #[test]
    fn auto_reports_keep_their_cooldown_and_maximum() {
        let mut a = AutoReports::new(true, 120.0, 2);
        assert!(a.allowed(0.0));
        a.note_saved("one".into(), 0.0);
        assert!(!a.allowed(119.9), "inside the cooldown");
        assert!(a.allowed(120.0));
        a.note_saved("two".into(), 120.0);
        assert!(!a.allowed(10_000.0), "the maximum reached");
        assert!(!AutoReports::new(false, 10.0, 5).allowed(0.0), "off");
        assert!(!AutoReports::new(true, 10.0, 0).allowed(0.0), "max 0");
    }

    /// Fix run 5: a failed write counts toward the maximum and waits out the cooldown (no retry every frame).
    #[test]
    fn failed_auto_reports_count_and_cool_down() {
        let mut a = AutoReports::new(true, 120.0, 2);
        a.note_failed(0.0);
        assert!(!a.allowed(1.0 / 60.0), "not again on the next frame");
        assert!(a.allowed(120.0));
        a.note_failed(120.0);
        assert!(!a.allowed(10_000.0), "two failures use up a maximum of 2");
        assert_eq!(a.append_target(121.0), None, "nothing to add F9's words to");
    }

    /// F9 within 10 s of an auto-report adds to it; later it's a new report.
    #[test]
    fn f9_within_ten_seconds_appends() {
        let mut a = AutoReports::new(true, 120.0, 5);
        assert_eq!(a.append_target(5.0), None, "nothing saved yet");
        a.note_saved("auto-folder".into(), 100.0);
        assert_eq!(a.append_target(106.0), Some(("auto-folder".into(), 6.0)));
        assert_eq!(a.append_target(110.5), None);
        // Fix run 3 (I-0144): `dev.report_append_s` widens (or closes) the window.
        let wide = a.clone().with_append_s(30.0);
        assert_eq!(
            wide.append_target(125.0),
            Some(("auto-folder".into(), 25.0))
        );
        assert_eq!(a.with_append_s(0.0).append_target(106.0), None);
    }

    /// Every detector has a stable trigger name and an area.
    #[test]
    fn triggers_and_areas() {
        let deck = SuspicionKind::FellThroughDeck { ship: 3 };
        assert_eq!(
            (trigger_name(&deck), area_guess(&deck, true)),
            ("fell_through_deck", "ships")
        );
        let solid = SuspicionKind::InsideSolid;
        assert_eq!(
            (area_guess(&solid, false), area_guess(&solid, true)),
            ("sand", "water")
        );
        assert_eq!(area_guess(&SuspicionKind::Crushed, false), "pieces");
        // Fix run 5: a stutter is the window's own, even while swimming.
        let frames = SuspicionKind::UnevenFrames {
            spread_ms: 12.0,
            seconds: 10,
        };
        assert_eq!(
            (trigger_name(&frames), area_guess(&frames, true)),
            ("uneven_frames", "client")
        );
    }
}
