//! # The byte budget's three tools: a meter, a token bucket and a priority accumulator (M7, M4 slice 5)
//!
//! **What it's for.** Each player has an outbox on the server (`sa_server/src/clients.rs`). A guest's outbox may
//! only send about 90 KB a second (the Spike 0 target is 100 KB/s, less room for packet headers), so it must choose
//! what goes now and what waits. These three small tools do the counting; the outbox decides with them:
//! - [`ByteMeter`]: bytes sent in each of the last 60 ticks, so "bytes per second" is an exact 1 s window (renet's
//!   own number averages over up to 6 s, which hides peaks; G-0017).
//! - [`TokenBucket`]: the budget itself. Every tick adds budget ÷ 60 bytes; sending spends them. It may go below
//!   zero by one message (a message bigger than what's left still goes, and the next ticks pay it back), and it
//!   never saves up more than one tick's worth, so any 1 s window stays under budget + one message.
//! - [`Accumulator`]: waiting items gain priority every tick (near and important things faster), and the outbox
//!   sends the highest first. Nothing waits for ever: a far item keeps climbing until it wins.
//!
//! Pure: no world, no network. Unit tests below check the window bound and the ordering rules.

use std::collections::BTreeMap;

/// Ticks in the meter's window: one second at 60 Hz.
pub const WINDOW_TICKS: usize = 60;

/// Bytes sent per tick over the last second (see the file header).
#[derive(Clone, Debug)]
pub struct ByteMeter {
    /// Bytes in each slot; slot = tick % 60.
    bytes: [u64; WINDOW_TICKS],
    /// The tick each slot holds (`u64::MAX` = never used).
    ticks: [u64; WINDOW_TICKS],
    /// The newest tick recorded.
    now: u64,
    total: u64,
    peak: u64,
}

impl Default for ByteMeter {
    fn default() -> Self {
        ByteMeter {
            bytes: [0; WINDOW_TICKS],
            ticks: [u64::MAX; WINDOW_TICKS],
            now: 0,
            total: 0,
            peak: 0,
        }
    }
}

impl ByteMeter {
    /// Count `bytes` as sent in `tick`. Call it every tick, with 0 when nothing went, so the window slides.
    pub fn add(&mut self, tick: u64, bytes: usize) {
        let slot = (tick % WINDOW_TICKS as u64) as usize;
        if self.ticks[slot] != tick {
            self.ticks[slot] = tick;
            self.bytes[slot] = 0;
        }
        self.bytes[slot] += bytes as u64;
        self.total += bytes as u64;
        self.now = self.now.max(tick);
        self.peak = self.peak.max(self.per_second());
    }

    /// Bytes sent in the last 60 ticks (up to and including the newest one recorded).
    pub fn per_second(&self) -> u64 {
        (0..WINDOW_TICKS)
            .filter(|&s| {
                self.ticks[s] != u64::MAX && self.ticks[s] + WINDOW_TICKS as u64 > self.now
            })
            .map(|s| self.bytes[s])
            .sum()
    }

    /// Bytes sent in the newest tick recorded.
    pub fn last_tick(&self) -> u64 {
        let slot = (self.now % WINDOW_TICKS as u64) as usize;
        if self.ticks[slot] == self.now {
            self.bytes[slot]
        } else {
            0
        }
    }

    /// The highest [`ByteMeter::per_second`] seen since the start (or the last [`ByteMeter::reset_peak`]).
    pub fn peak(&self) -> u64 {
        self.peak
    }

    /// Forget the peak (start measuring a new stretch).
    pub fn reset_peak(&mut self) {
        self.peak = self.per_second();
    }

    /// Every byte ever counted.
    pub fn total(&self) -> u64 {
        self.total
    }
}

/// A byte budget per second, spent message by message (see the file header). WHY the tokens are counted in
/// sixtieths of a byte: then one tick's refill is exactly `budget` units, with no rounding, for any budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenBucket {
    /// Bytes × 60 that may still be sent this tick (may be below zero after a big message).
    units: i64,
}

impl TokenBucket {
    /// A new tick: add budget ÷ 60 bytes, but never hold more than one tick's worth (no saving up for a burst).
    pub fn refill(&mut self, budget_bytes_per_s: u32) {
        let b = budget_bytes_per_s as i64;
        self.units = (self.units + b).min(b);
    }

    /// Is there anything left to spend this tick? (A message may still go when only a byte is left.)
    pub fn has_room(&self) -> bool {
        self.units > 0
    }

    /// Spend `bytes`. The tokens may go below zero; the next ticks pay it back.
    pub fn spend(&mut self, bytes: usize) {
        self.units -= bytes as i64 * WINDOW_TICKS as i64;
    }

    /// Bytes left this tick (negative = owed).
    pub fn bytes_left(&self) -> f64 {
        self.units as f64 / WINDOW_TICKS as f64
    }
}

/// Waiting items and their priority (see the file header). `K` is the item's key; ties go by key, so the same
/// input always gives the same order.
#[derive(Clone, Debug, Default)]
pub struct Accumulator<K: Ord + Clone> {
    items: BTreeMap<K, f64>,
}

impl<K: Ord + Clone> Accumulator<K> {
    /// An empty accumulator.
    pub fn new() -> Self {
        Accumulator {
            items: BTreeMap::new(),
        }
    }

    /// Start `key` waiting at priority 0 (an item already waiting keeps its priority).
    pub fn insert(&mut self, key: K) {
        self.items.entry(key).or_insert(0.0);
    }

    /// Stop `key` waiting (it was sent, or is no longer needed). True if it was waiting.
    pub fn remove(&mut self, key: &K) -> bool {
        self.items.remove(key).is_some()
    }

    /// Is `key` waiting?
    pub fn contains(&self, key: &K) -> bool {
        self.items.contains_key(key)
    }

    /// How many items are waiting.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Nothing waiting?
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// One tick passes: every waiting item gains `gain(key)` priority (weight ÷ distance, in the outbox).
    pub fn grow(&mut self, mut gain: impl FnMut(&K) -> f64) {
        for (k, p) in self.items.iter_mut() {
            *p += gain(k);
        }
    }

    /// The waiting items, highest priority first; equal priorities by key, smallest first.
    pub fn by_priority(&self) -> Vec<K> {
        let mut v: Vec<(&K, f64)> = self.items.iter().map(|(k, p)| (k, *p)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        v.into_iter().map(|(k, _)| k.clone()).collect()
    }

    /// Every waiting key, in key order.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.items.keys()
    }

    /// The priority of `key` (None if it isn't waiting).
    pub fn priority(&self, key: &K) -> Option<f64> {
        self.items.get(key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_counts_an_exact_one_second_window() {
        let mut m = ByteMeter::default();
        for t in 0..60 {
            m.add(t, 100);
        }
        assert_eq!(m.per_second(), 6000);
        m.add(60, 0); // tick 0 leaves the window
        assert_eq!(m.per_second(), 5900);
        assert_eq!((m.peak(), m.total(), m.last_tick()), (6000, 6000, 0));
        for t in 61..200 {
            m.add(t, 0);
        }
        assert_eq!(m.per_second(), 0, "a quiet second");
    }

    /// Whatever sizes are sent, any 60 ticks hold at most budget + one message (the plan's bound).
    #[test]
    fn the_bucket_never_lets_a_window_exceed_budget_plus_one_message() {
        let budget = 90_000;
        let mut b = TokenBucket::default();
        let mut sent = Vec::new();
        let mut seed = 7u64;
        for _ in 0..3000 {
            b.refill(budget);
            let mut this_tick = 0;
            while b.has_room() {
                // Sizes 1..4,093, scattered (a tiny random number generator).
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let size = (seed >> 33) % 4093 + 1;
                b.spend(size as usize);
                this_tick += size;
            }
            sent.push(this_tick);
        }
        let worst = sent
            .windows(60)
            .map(|w| w.iter().sum::<u64>())
            .max()
            .unwrap();
        assert!(worst <= budget as u64 + 4093, "worst second {worst}");
        assert!(
            worst >= budget as u64 - 4093,
            "and the budget is used: {worst}"
        );
    }

    #[test]
    fn a_quiet_spell_does_not_save_up_a_burst() {
        let mut b = TokenBucket::default();
        for _ in 0..600 {
            b.refill(60_000);
        }
        assert_eq!(b.bytes_left(), 1000.0, "one tick's worth, not ten seconds'");
    }

    #[test]
    fn higher_priority_first_and_ties_by_key() {
        let mut a: Accumulator<u32> = Accumulator::new();
        for k in [5, 1, 3] {
            a.insert(k);
        }
        a.grow(|&k| if k == 3 { 2.0 } else { 1.0 });
        assert_eq!(a.by_priority(), vec![3, 1, 5]);
        a.insert(3); // already waiting: keeps its priority
        assert_eq!(a.priority(&3), Some(2.0));
        assert!(a.remove(&3) && !a.contains(&3));
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn a_far_item_keeps_climbing_until_it_wins() {
        // Near items keep arriving fresh (priority 0) and gain 1 a tick; the far one gains 0.1 but never resets.
        let mut a: Accumulator<(u8, u32)> = Accumulator::new();
        a.insert((1, 0)); // far
        let mut sent_far_at = None;
        for t in 0..100u32 {
            a.insert((0, t)); // a fresh near item every tick
            a.grow(|k| if k.0 == 1 { 0.1 } else { 1.0 });
            let best = a.by_priority()[0];
            a.remove(&best);
            if best.0 == 1 {
                sent_far_at = Some(t);
                break;
            }
        }
        assert!(sent_far_at.is_some(), "the far item was sent");
    }
}
