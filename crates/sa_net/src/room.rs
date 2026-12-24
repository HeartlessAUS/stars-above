//! # Room left on a player's link, as two numbers (server groundwork HS-0, row 5)
//!
//! **What it's for.** The outbox may only send what the link can still hold: a world lane over its limit gets the guest
//! disconnected. It used to ask the link before every message, a call back into the network library in the middle of a
//! planet's work, so a planet and the network could never sit on different threads. Now whoever holds the link reads two
//! numbers once, hands them over, and the outbox counts down by itself.
//!
//! WHY counting down matters: the old question didn't know what the outbox had already chosen this tick, as nothing of
//! it had reached the link yet. A tick's messages together could go over a nearly full lane. Now they can't.

use crate::Channel;

/// Bytes each lane of one player's link can still take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub world: usize,
    pub fast: usize,
}

impl Room {
    /// A link that never fills up: the player on the server's own PC, the load bench, tests.
    pub const fn plenty() -> Room {
        Room {
            world: usize::MAX,
            fast: usize::MAX,
        }
    }

    /// Is there room for `bytes` on `channel`? If so, they are taken.
    pub fn take(&mut self, channel: Channel, bytes: usize) -> bool {
        let left = match channel {
            Channel::World => &mut self.world,
            Channel::Fast => &mut self.fast,
        };
        match left.checked_sub(bytes) {
            Some(rest) => {
                *left = rest;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_lane_counts_down_by_itself() {
        let mut r = Room {
            world: 100,
            fast: 10,
        };
        assert!(r.take(Channel::World, 60));
        assert!(!r.take(Channel::World, 41), "40 left");
        assert!(r.take(Channel::World, 40), "a refusal takes nothing");
        assert!(r.take(Channel::Fast, 10));
        assert_eq!(r, Room::default());
        assert!(Room::plenty().take(Channel::World, 1 << 30));
    }
}
