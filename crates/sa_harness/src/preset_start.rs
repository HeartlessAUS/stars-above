//! # A preset loaded before the first tick keeps the harness's "break off at load" choice (fix run 14, E-0077)
//!
//! **What it's for.** Every script starts with F5 "break off at load" OFF (`start_session`, M4 slice 2): blocks the
//! world starts with unsupported (cave roofs, the edges a scenario's `structures` cut) wait until something changes
//! next to them, instead of collapsing in the first ticks. That switch is a queued F5 message, so it only lands on the
//! first tick. A `Preset("…")` step is a WHOLE tuning (every number, `break_off_at_load` included at the game's
//! default, on), queued too. Loaded before the first tick, it landed after the switch and turned it back on just as the
//! crumble system took its first look at the world: fall-lab then broke 13 slabs off its walls (E-0077), the very
//! same world as `Debug(BreakOffAtLoad(true))` gives (fingerprint c3d511d2ecc07c43 both ways). Loaded after the first
//! tick, the first look had already happened and nothing broke. The game itself was never wrong: it starts with the
//! switch on anyway.
//!
//! ```text
//!   start_session ──► BreakOffAtLoad(false) (queued)
//!   Preset("defaults") before tick 1 ──► SetTuning (queued; break_off_at_load = on)
//!                                    ──► BreakOffAtLoad(<the script's choice>) (queued after it: it wins)
//!   tick 1: the server handles all three in order, then the crumble system's first look sees the script's choice
//! ```
//!
//! WHY only before the first tick: the switch matters only at the first look, so a preset loaded later changes
//! nothing it could fix, and leaving those runs alone keeps every older script's fingerprint exactly as it was.

use crate::Runner;
use sa_client::session::Session;
use sa_net::{DebugCmd, TuneValue};

/// The "break off at load" value a debug command sets, if it sets that switch (the old `BreakOffAtLoad(b)` command or
/// the settings-table key `break_off_at_load`).
pub(crate) fn break_off_at_load_of(cmd: &DebugCmd) -> Option<bool> {
    match cmd {
        DebugCmd::BreakOffAtLoad(on) => Some(*on),
        DebugCmd::Set {
            key,
            value: TuneValue::Bool(on),
        } if key == "break_off_at_load" => Some(*on),
        _ => None,
    }
}

impl Runner {
    /// Before the first tick (the server's tick count is 0): the "break off at load" value the script has chosen,
    /// which the `Preset` step sends again right after the preset. After the first tick: None (nothing to keep).
    pub(crate) fn preset_keeps_break_off_at_load(&self, s: &Session) -> Option<bool> {
        (s.tick_count() == 0).then_some(self.break_off_at_load)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both ways of setting the switch are seen (old command and settings key); other commands and other keys aren't.
    #[test]
    fn both_ways_of_setting_break_off_at_load_are_seen() {
        assert_eq!(
            break_off_at_load_of(&DebugCmd::BreakOffAtLoad(true)),
            Some(true)
        );
        let set = |key: &str, value| DebugCmd::Set {
            key: key.into(),
            value,
        };
        assert_eq!(
            break_off_at_load_of(&set("break_off_at_load", TuneValue::Bool(false))),
            Some(false)
        );
        assert_eq!(
            break_off_at_load_of(&set("held_sand", TuneValue::Bool(true))),
            None
        );
        assert_eq!(break_off_at_load_of(&DebugCmd::Gravity(0.5)), None);
    }
}
