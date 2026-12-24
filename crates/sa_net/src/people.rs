//! # Whose number is it: one person, one player number, for good (server groundwork HS-0, row 3)
//!
//! **What it's for.** Everything a player leaves in a world is filed under their player number: what they collected,
//! the blocks they placed, the bodies they made. Numbers used to be handed out like seats, the lowest free one first, so
//! the next stranger to join got the last person's things. Now a world keeps a list, and a number belongs to one person
//! for as long as the world exists:
//!
//! ```text
//!   Hello { …, person: key } ──► in the list?  yes ──► the number they had before
//!                                              no  ──► the next number nobody has ever had, written into the list
//! ```
//!
//! **The key** is a random number each settings file of the game makes once and shows every host it joins. 0 = no key:
//! such a guest is a new stranger every time. Two windows with the same key in one game: the first is the person, the
//! second plays as a stranger, so that nobody is ever in two places.
//!
//! **What the key is NOT:** a password anyone should trust on a public server. Hosts see it, it travels unencrypted, and
//! the world's save holds it, so whoever has one of those could pass for that person. A public server needs accounts or
//! signatures; this list then holds what those say instead, and nothing else changes.
//!
//! The list lives with the world (`sa_server`) and in its save (section `people`). The link borrows it while it reads
//! `Hello`s (`sa_link/src/host.rs`).

use crate::PlayerId;
use std::collections::{BTreeMap, BTreeSet};

/// A person's key (see the file header). 0 = none.
pub type PersonKey = u128;

/// Every person who has ever joined a world, and their player numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct People {
    known: BTreeMap<PersonKey, PlayerId>,
    /// The highest number anyone has ever had (0: only the host's own player).
    highest: PlayerId,
}

impl People {
    /// The number for the person with `key`, who joins now while the numbers in `here` are playing: their own, or a new
    /// one. None when every number there is has been used.
    pub fn number_for(&mut self, key: PersonKey, here: &BTreeSet<PlayerId>) -> Option<PlayerId> {
        let known = self.known.get(&key).copied();
        if let Some(theirs) = known.filter(|n| !here.contains(n)) {
            return Some(theirs);
        }
        let new = self.highest.max(here.last().copied().unwrap_or(0));
        let new = new.checked_add(1)?;
        self.highest = new;
        if key != 0 && known.is_none() {
            self.known.insert(key, new);
        }
        Some(new)
    }

    /// Player `number` has things in this world already (a save from before the list): nobody new gets it.
    pub fn used(&mut self, number: PlayerId) {
        self.highest = self.highest.max(number);
    }

    /// The highest number ever used, and everyone's key and number (for a save).
    pub fn parts(&self) -> (PlayerId, impl Iterator<Item = (PersonKey, PlayerId)> + '_) {
        (self.highest, self.known.iter().map(|(&k, &n)| (k, n)))
    }

    /// Put back what [`People::parts`] gave. An entry that can't be right (no key, the host's number, a number someone
    /// else has) is left out: that person is a stranger next time, and nobody gets another's things.
    pub fn from_parts(
        highest: PlayerId,
        everyone: impl IntoIterator<Item = (PersonKey, PlayerId)>,
    ) -> People {
        let mut p = People {
            known: BTreeMap::new(),
            highest,
        };
        let mut taken = BTreeSet::from([0]);
        for (key, number) in everyone {
            if key != 0 && taken.insert(number) {
                p.known.insert(key, number);
                p.used(number);
            }
        }
        p
    }

    /// Nobody has ever joined (then a save has no `people` section).
    pub fn is_empty(&self) -> bool {
        self.highest == 0
    }

    /// How many people the list knows.
    pub fn len(&self) -> usize {
        self.known.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_theirs_for_good() {
        let mut p = People::default();
        let nobody = BTreeSet::new();
        assert_eq!(p.number_for(11, &nobody), Some(1));
        // They leave, a stranger comes, they come back: each their own.
        assert_eq!(p.number_for(22, &nobody), Some(2));
        assert_eq!(p.number_for(11, &BTreeSet::from([2])), Some(1));
        assert_eq!(p.number_for(22, &nobody), Some(2));
        // The same over a save.
        let (highest, all) = p.parts();
        let mut q = People::from_parts(highest, all);
        assert_eq!(p, q);
        assert_eq!(q.number_for(11, &nobody), Some(1));
        assert_eq!(q.number_for(33, &nobody), Some(3));
    }

    #[test]
    fn no_key_or_a_second_window_plays_as_a_stranger() {
        let mut p = People::default();
        let nobody = BTreeSet::new();
        assert_eq!(p.number_for(0, &nobody), Some(1));
        assert_eq!(p.number_for(0, &nobody), Some(2), "never the same twice");
        assert_eq!(p.number_for(7, &nobody), Some(3));
        assert_eq!(p.number_for(7, &BTreeSet::from([3])), Some(4));
        assert_eq!(p.number_for(7, &nobody), Some(3), "still the person's own");
        assert_eq!(p.len(), 1);
    }

    #[test]
    fn an_old_saves_numbers_and_a_damaged_list_never_give_things_away() {
        let mut p = People::default();
        p.used(4);
        assert_eq!(p.number_for(9, &BTreeSet::new()), Some(5));
        let mut p = People::from_parts(1, [(0, 3), (5, 0), (6, 2), (7, 2)]);
        assert_eq!(p.len(), 1);
        assert_eq!(p.number_for(6, &BTreeSet::new()), Some(2));
        assert_eq!(p.number_for(7, &BTreeSet::new()), Some(3));
        let mut full = People::from_parts(PlayerId::MAX, []);
        assert_eq!(full.number_for(1, &BTreeSet::new()), None);
    }
}
