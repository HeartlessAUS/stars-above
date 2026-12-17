//! # A player in a save (M6, plan G-0018)
//!
//! Turns a [`Player`] into a [`PlayerSave`] and back, field by field, so a loaded player carries on exactly where
//! they were: mid-jump, half sunk in sand, half way through mining a block, with the exit jump armed or spent.
//!
//! It lives in its own file (a child of `player.rs`, so it can see the player's private fields) to keep the hook in
//! `player.rs` to one line. **Adding a field to `Player` that should survive a save?** Add it to `PlayerSave` in
//! `sa_save` as a new section version (see `sa_save/src/format.rs`), then copy it here both ways.

use super::Player;
use sa_net::{PlaceTool, PlayerInput, RemoveTool};
use sa_save::PlayerSave;

impl Player {
    /// Everything a save keeps about this player. `input` is their latest input, for the block and tools they had
    /// chosen (those live with the input, not the player).
    pub(crate) fn to_save(&self, input: Option<&PlayerInput>) -> PlayerSave {
        let input = input.copied().unwrap_or_default();
        PlayerSave {
            id: self.id,
            x: self.x,
            y: self.y,
            vx: self.vx,
            vy: self.vy,
            on_ground: self.on_ground,
            facing: self.facing,
            coyote: self.coyote,
            buffered_jump: self.buffered_jump,
            jump_was_held: self.jump_was_held,
            dig_wait: self.dig_wait,
            place_wait: self.place_wait,
            mining_cell: self.mining_cell,
            mining_budget: self.mining_budget,
            pour_budget: self.pour_budget,
            vacuum_budget: self.vacuum_budget,
            sunk_px: self.sunk_px,
            sink_progress: self.sink_progress,
            struggle_wait: self.struggle_wait,
            struggle_count: self.struggle_count,
            struggled: self.struggled,
            exit_armed: self.exit_armed,
            swam_up: self.swam_up,
            place_material: input.place_material,
            place_tool: (input.place_tool == PlaceTool::Pour) as u8,
            remove_tool: (input.remove_tool == RemoveTool::Vacuum) as u8,
        }
    }

    /// The player exactly as saved (falling pieces are set again by the server before the next step).
    pub(crate) fn from_save(s: &PlayerSave) -> Player {
        let mut p = Player::new(s.id, s.x, s.y);
        p.vx = s.vx;
        p.vy = s.vy;
        p.on_ground = s.on_ground;
        p.facing = s.facing;
        p.coyote = s.coyote;
        p.buffered_jump = s.buffered_jump;
        p.jump_was_held = s.jump_was_held;
        p.dig_wait = s.dig_wait;
        p.place_wait = s.place_wait;
        p.mining_cell = s.mining_cell;
        p.mining_budget = s.mining_budget;
        p.pour_budget = s.pour_budget;
        p.vacuum_budget = s.vacuum_budget;
        p.sunk_px = s.sunk_px;
        p.sink_progress = s.sink_progress;
        p.struggle_wait = s.struggle_wait;
        p.struggle_count = s.struggle_count;
        p.struggled = s.struggled;
        p.exit_armed = s.exit_armed;
        p.swam_up = s.swam_up;
        p
    }
}

/// The block and tools a saved player had chosen, as an input with no buttons held (for the front end to show and
/// use again).
pub fn saved_choices(s: &PlayerSave) -> PlayerInput {
    PlayerInput {
        place_material: s.place_material,
        place_tool: if s.place_tool == 1 {
            PlaceTool::Pour
        } else {
            PlaceTool::Block
        },
        remove_tool: if s.remove_tool == 1 {
            RemoveTool::Vacuum
        } else {
            RemoveTool::Dig
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_saved_field_comes_back() {
        let mut p = Player::new(3, 10.5, 20.25);
        p.vx = 1.0;
        p.vy = -2.0;
        p.on_ground = true;
        p.facing = -1;
        p.coyote = 0.03;
        p.buffered_jump = 0.05;
        p.jump_was_held = true;
        p.dig_wait = 2;
        p.place_wait = 3;
        p.mining_cell = Some(((1, 2), (2, 2)));
        p.mining_budget = 0.7;
        p.pour_budget = 0.2;
        p.vacuum_budget = 0.4;
        p.sunk_px = 2;
        p.sink_progress = 0.6;
        p.struggle_wait = 4;
        p.struggle_count = 11;
        p.struggled = true;
        p.exit_armed = false;
        p.swam_up = true;
        let input = PlayerInput {
            place_material: 4,
            place_tool: PlaceTool::Pour,
            remove_tool: RemoveTool::Vacuum,
            ..Default::default()
        };
        let saved = p.to_save(Some(&input));
        let back = Player::from_save(&saved);
        // Saving the copy gives exactly the same record: nothing was dropped on the way back.
        assert_eq!(back.to_save(Some(&input)), saved);
        assert_eq!(back.state(), p.state());
        let choices = saved_choices(&saved);
        assert_eq!(
            (
                choices.place_material,
                choices.place_tool,
                choices.remove_tool
            ),
            (4, PlaceTool::Pour, RemoveTool::Vacuum)
        );
    }
}
