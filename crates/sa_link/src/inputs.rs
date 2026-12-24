//! # A guest's input history: every tick applied once, no click lost (M7 step C, G-0017)
//!
//! **What it's for.** A guest's input goes on the fast lane, which is unreliable: a lost packet would lose whatever
//! was pressed in that tick. So each message carries the last few ticks' inputs (`ClientMsg::Inputs`, setting
//! `net.inputs_per_message`, default 3): when one packet is lost, the next still has that tick. The host must not
//! press anything twice either, so [`InputMerge`] remembers the newest guest tick it applied for each player and
//! folds only the ticks it hasn't seen into ONE input for the server:
//! - the presses (jump, dig, place) of every unseen tick count, so a one-tick click in a lost packet still happens,
//!   one tick late;
//! - movement, aim, block and tools come from the newest tick (that's where the player is pointing now).
//!
//! A message that arrives after a newer one (packets can overtake each other) changes nothing.

use sa_net::{PlayerId, PlayerInput};
use std::collections::BTreeMap;

/// The newest guest tick applied, per player (see the file header).
#[derive(Clone, Debug, Default)]
pub struct InputMerge {
    applied: BTreeMap<PlayerId, u64>,
}

impl InputMerge {
    /// `inputs` are guest ticks `tick - len + 1 ..= tick`, oldest first. Returns the one input the server should
    /// use now, or None if every tick in it was applied already.
    pub fn merge(
        &mut self,
        player: PlayerId,
        tick: u64,
        inputs: &[PlayerInput],
    ) -> Option<PlayerInput> {
        let newest = *inputs.last()?;
        let first = (tick + 1).saturating_sub(inputs.len() as u64);
        let seen = self.applied.get(&player).copied();
        let unseen: Vec<&PlayerInput> = (inputs.iter().enumerate())
            .filter(|&(i, _)| seen.is_none_or(|s| first + i as u64 > s))
            .map(|(_, input)| input)
            .collect();
        if unseen.is_empty() {
            return None;
        }
        self.applied.insert(player, tick);
        Some(PlayerInput {
            jump: unseen.iter().any(|i| i.jump),
            dig: unseen.iter().any(|i| i.dig),
            place: unseen.iter().any(|i| i.place),
            ..newest
        })
    }

    /// The player left (or joined afresh): its next guest starts counting ticks from the beginning again.
    pub fn forget(&mut self, player: PlayerId) {
        self.applied.remove(&player);
    }

    /// The same guests under other numbers (another world was loaded, HS-0): what each has applied goes with them, so a
    /// click that was in the last message isn't done twice.
    pub fn renumber(&mut self, old_and_new: &[(PlayerId, PlayerId)]) {
        let was = std::mem::take(&mut self.applied);
        self.applied = (old_and_new.iter())
            .filter_map(|(old, new)| Some((*new, *was.get(old)?)))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(dig: bool, aim_x: f64) -> PlayerInput {
        PlayerInput {
            dig,
            aim_x,
            ..PlayerInput::default()
        }
    }

    #[test]
    fn a_click_in_a_lost_packet_still_happens_once() {
        let mut m = InputMerge::default();
        // Tick 10 arrives: nothing pressed.
        let first = m.merge(
            1,
            10,
            &[input(false, 1.0), input(false, 2.0), input(false, 3.0)],
        );
        assert_eq!(first.map(|i| (i.dig, i.aim_x)), Some((false, 3.0)));
        // Tick 11 (a one-tick click) is lost; tick 12 carries it.
        let got = m.merge(
            1,
            12,
            &[input(false, 3.0), input(true, 4.0), input(false, 5.0)],
        );
        assert_eq!(
            got.map(|i| (i.dig, i.aim_x)),
            Some((true, 5.0)),
            "the click counts, the newest aim wins"
        );
        // The lost packet turns up late: already applied, nothing happens.
        let late = m.merge(
            1,
            11,
            &[input(false, 2.0), input(false, 3.0), input(true, 4.0)],
        );
        assert_eq!(late, None);
        // Tick 13: only tick 13 is new, so the click (tick 11) isn't pressed a second time.
        let next = m.merge(
            1,
            13,
            &[input(true, 4.0), input(false, 5.0), input(false, 6.0)],
        );
        assert_eq!(next.map(|i| i.dig), Some(false));
    }

    #[test]
    fn players_are_counted_separately_and_forgetting_starts_again() {
        let mut m = InputMerge::default();
        assert!(m.merge(1, 50, &[input(false, 0.0)]).is_some());
        assert!(
            m.merge(2, 3, &[input(false, 0.0)]).is_some(),
            "another player's own ticks"
        );
        assert!(
            m.merge(1, 3, &[input(false, 0.0)]).is_none(),
            "old for player 1"
        );
        m.forget(1);
        assert!(
            m.merge(1, 3, &[input(false, 0.0)]).is_some(),
            "a new guest as player 1"
        );
        assert_eq!(m.merge(1, 4, &[]), None, "an empty message is nothing");
    }
}
