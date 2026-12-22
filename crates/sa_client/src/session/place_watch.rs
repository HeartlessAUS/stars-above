//! # The place key, watched for the gameplay log (fix run 10b, E-0061)
//!
//! **What it's for.** Hearty's report E-0061 ("right click places water?"): right click's default job is mining the
//! back wall, yet a block of the selected material (water) appeared in open sky. The recording showed why: every
//! right click ended with ONE tick that placed the selected block, because a press released between two ticks
//! reached the tick with the selected block's tool (fixed in `session.rs` `latch_presses`). Nothing in the gameplay
//! log said which tool the place key used, so the report needed a probe to find it.
//!
//! This watches the input each tick sends (beside the recorder's hook) and:
//! - notes when the place key goes down and with which tool ("place key: mine the back wall");
//! - counts a press whose tool CHANGED while it stayed held ([`PlaceWatch::switches`]), and notes it. That's E-0061's
//!   exact signature (mine the back wall … then one tick of "place a water block"); the uneven way a window's frames
//!   meet the ticks must never change what a held key does. Detector #11 (`detectors/place.rs`) fires on it.
//!
//! ```text
//!   run_tick / send_live_tick ──msgs──► PlaceWatch::on_msgs ──► log notes ("place key: …") + switches counter
//!                                                                     └──► TickFacts ──► detector #11
//! ```

use sa_net::{ClientMsg, PlaceTool, PlayerInput};

impl super::Session {
    /// Fix run 10b (E-0061): presses of the place key whose tool changed while held, since the session started
    /// (detector #11 fires when it goes up).
    pub fn place_tool_switches(&self) -> u64 {
        self.place_watch.switches
    }
}

/// The place key's state between ticks (the host's own player only: player 0's input).
#[derive(Clone, Copy, Debug, Default)]
pub struct PlaceWatch {
    /// The place tool of the last tick, while the key was down (None while it's up).
    held: Option<PlaceTool>,
    /// Presses whose tool changed while held, since the session started.
    pub switches: u64,
}

impl PlaceWatch {
    /// Look at one tick's messages (`tick` = the tick they're for). Returns sentences for the gameplay log.
    pub fn on_msgs(&mut self, msgs: &[ClientMsg]) -> Vec<String> {
        let Some(input) = msgs.iter().find_map(|m| match m {
            ClientMsg::Input(id, i) if *id == super::ME => Some(*i),
            _ => None,
        }) else {
            return Vec::new();
        };
        self.on_input(&input)
    }

    /// The hook beside the recorder's (`run_tick`, `send_live_tick`, `replay_tick`): look at the tick's messages and
    /// put what it says into the gameplay log's notes at `tick`.
    pub(super) fn note(&mut self, notes: &mut Vec<(u64, String)>, tick: u64, msgs: &[ClientMsg]) {
        for what in self.on_msgs(msgs) {
            super::log_notes::push(notes, tick, what);
        }
    }

    /// [`PlaceWatch::on_msgs`] for one input.
    pub fn on_input(&mut self, input: &PlayerInput) -> Vec<String> {
        let now = input.place.then_some(input.place_tool);
        let was = std::mem::replace(&mut self.held, now);
        match (was, now) {
            (None, Some(tool)) => vec![format!("place key: {}", tool_words(tool, input))],
            (Some(a), Some(b)) if a != b => {
                self.switches += 1;
                vec![format!(
                    "place key changed tool while held: {} → {}",
                    tool_words(a, input),
                    tool_words(b, input)
                )]
            }
            _ => Vec::new(),
        }
    }
}

/// What a place tool does, in words ("place a water block").
fn tool_words(tool: PlaceTool, input: &PlayerInput) -> String {
    let m = sa_world::Material::from_u8(input.place_material).name();
    match tool {
        PlaceTool::Block => format!("place a {m} block"),
        PlaceTool::Pour => format!("pour {m}"),
        PlaceTool::MineBack => "mine the back wall".to_string(),
        PlaceTool::PlaceBack => format!("build a {m} back wall"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(place: bool, tool: PlaceTool) -> PlayerInput {
        PlayerInput {
            place,
            place_tool: tool,
            place_material: sa_world::Material::Water as u8,
            ..Default::default()
        }
    }

    /// E-0061's recorded signature (mine the back wall, then one tick placing the block) counts as a switch; a
    /// normal press and release doesn't.
    #[test]
    fn a_tool_change_inside_one_press_is_counted() {
        let mut w = PlaceWatch::default();
        assert_eq!(
            w.on_input(&input(true, PlaceTool::MineBack)),
            vec!["place key: mine the back wall".to_string()]
        );
        assert!(w.on_input(&input(true, PlaceTool::MineBack)).is_empty());
        assert!(w.on_input(&input(false, PlaceTool::Block)).is_empty());
        assert_eq!(w.switches, 0);
        w.on_input(&input(true, PlaceTool::MineBack));
        let notes = w.on_input(&input(true, PlaceTool::Block));
        assert_eq!(w.switches, 1);
        assert!(
            notes[0].contains("mine the back wall → place a water block"),
            "{notes:?}"
        );
    }
}
