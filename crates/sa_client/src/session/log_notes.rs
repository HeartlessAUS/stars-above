//! # Notes for the gameplay log, and the game's watched update (report key run 2, plan G-0026 step 4)
//!
//! **What it's for.** Run 1's gameplay log (`flight_log.rs`) finds most events from the server's counters, but a few
//! things reach the server without changing a counter: an F5 change, a preset, a save, a load, a materials reload.
//! The session notes them here as they happen (one line at each place, beside the recorder's hooks), and whoever
//! keeps a gameplay log takes them each tick ([`Session::take_log_notes`]): the game's report key and the harness.
//! At most [`KEEP`] wait, oldest dropped, so a session nobody watches can't grow.
//!
//! [`Session::update_watched`] is the game's per-frame update with a look after EVERY tick: the window runs 0–15
//! ticks a frame, and the detectors must see each one (a glitch can last a single tick).

use super::Session;
use crate::recorder::RecEvent;
use sa_net::ClientMsg;

/// The most notes kept waiting.
pub const KEEP: usize = 256;

impl Session {
    /// Like [`Session::update`], but after each tick our copy takes in the news and `watch(session, tick µs)` runs
    /// (the window's detectors and gameplay log). The world plays exactly as with `update`.
    pub fn update_watched(
        &mut self,
        dt: f64,
        input: sa_net::PlayerInput,
        watch: &mut dyn FnMut(&Session, u64),
    ) -> u32 {
        self.update_with(dt, input, Some(watch))
    }

    /// The notes since the last call (tick, sentence), oldest first.
    pub fn take_log_notes(&mut self) -> Vec<(u64, String)> {
        std::mem::take(&mut self.log_notes)
    }

    /// Note something for the gameplay log at the current tick.
    pub(super) fn log_note(&mut self, what: String) {
        let tick = self.tick_count();
        push(&mut self.log_notes, tick, what);
    }

    /// Hook beside the recorder's events (`rec_event`): a save, a materials reload, particles landed, driftmail.
    pub(super) fn note_event(&mut self, e: &RecEvent) {
        let what = match e {
            RecEvent::LandParticles => "every flying particle landed".to_string(),
            RecEvent::Saved => "the world was saved (flying particles landed first)".to_string(),
            RecEvent::MaterialsReloaded { .. } => "data/materials.ron was reloaded".to_string(),
            RecEvent::Driftmail(on) => format!("driftmail {}", if *on { "on" } else { "off" }),
            RecEvent::View(v) => v.words(), // fix run 10c
        };
        self.log_note(what);
    }
}

/// Hook in `run_tick`: the tick's F5 changes and feel-number sets (a preset), in words. Inputs aren't noted.
pub(super) fn from_msgs(notes: &mut Vec<(u64, String)>, tick: u64, msgs: &[ClientMsg]) {
    for m in msgs {
        let what = match m {
            ClientMsg::Debug(cmd) => format!("F5 change: {cmd:?}"),
            ClientMsg::SetTuning { .. } => {
                "feel numbers set (an F5 preset or seeded settings)".to_string()
            }
            _ => continue,
        };
        push(notes, tick, crate::report::cut_at_word(&what, 160));
    }
}

/// Add a note, dropping the oldest past [`KEEP`]. (Fix run 10b: also used by `place_watch.rs`.)
pub(super) fn push(notes: &mut Vec<(u64, String)>, tick: u64, what: String) {
    if notes.len() >= KEEP {
        notes.remove(0);
    }
    notes.push((tick, what));
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{DebugCmd, PlayerInput};
    use std::path::PathBuf;

    /// An F5 change and a save are noted; inputs aren't; taking empties the list; the watched update looks at every
    /// tick and ends where `update` would.
    #[test]
    fn f5_changes_and_saves_are_noted_and_every_tick_is_watched() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir.clone(), "default");
        let (mut plain, _) = Session::start(dir, "default");
        s.take_log_notes(); // the load's own notes
        s.debug(DebugCmd::Gravity(0.5));
        plain.debug(DebugCmd::Gravity(0.5));
        let mut seen = Vec::new();
        let input = PlayerInput {
            move_x: 1,
            ..Default::default()
        };
        let ran = s.update_watched(0.1, input, &mut |s, _| seen.push(s.tick_count()));
        plain.update(0.1, input);
        assert_eq!(ran as usize, seen.len());
        assert_eq!(
            seen,
            (1..=ran as u64).collect::<Vec<_>>(),
            "one look per tick, in order"
        );
        assert_eq!(
            (s.me().x, s.me().y),
            (plain.me().x, plain.me().y),
            "same play as update"
        );
        let _ = s.save_file(&Default::default());
        let notes: Vec<String> = s.take_log_notes().into_iter().map(|n| n.1).collect();
        assert!(notes[0].starts_with("F5 change: Gravity(0.5)"), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("saved")), "{notes:?}");
        assert!(s.take_log_notes().is_empty());
    }
}
