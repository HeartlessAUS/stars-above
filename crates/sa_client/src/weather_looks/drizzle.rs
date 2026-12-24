//! # Drizzle: a few drips at random (Spike 1 M4, slice 4c)
//!
//! **What it's for.** Light rain isn't thin heavy rain. In a drizzle there are no steady lanes of drops at all: single
//! drips come down here and there, now and then a handful, sometimes nearly none.
//!
//! ```text
//!   a lane of sky, as the drops see it (they all fall equally fast, so the picture only slides down):
//!
//!     ┊ cell ┊ cell ┊ cell ┊ cell ┊ …      every cell of every lane has dice of its own:
//!     ┊  ·   ┊      ┊      ┊    · ┊            is there a drip in it?   (nearly always: no)
//!                                              where in the cell?       (so there is never a beat)
//! ```
//!
//! **How many** drifts by itself, by two slow noises over place and time: a planet-wide one of about six seconds, and
//! patches a few hundred px wide. A drip keeps the number it began with, so none vanishes half-way down.
//!
//! Only the seed and the clock are asked, so every window draws the same drips and nothing is remembered.
//!
//! **Between a drizzle and a storm** the drips fade out while the steady lanes fade in ([`steady`], [`drips`]); from a
//! storm's rain up there are only lanes, exactly as before.

use sa_world::noise::{hash01, periodic_2d};

const DRIP_SALT: u64 = 0x6EA5_5000_0000_0005;
/// Up to this much rain (a storm = 1; a drizzle is 0.33) only drips fall; above it steady lanes begin.
const ONLY_DRIPS: f64 = 0.4;
/// The height of one cell (px), and the chance of a drip in it when it rains [`ONLY_DRIPS`] much, on average.
const CELL_PX: f64 = 200.0;
const CHANCE: f64 = 0.03;
/// The sizes of the two noises: how long a spell lasts (px of falling: 6 s at 7 px a tick), how wide a patch is (px).
const SPELL_PX: f64 = 2_520.0;
const PATCH_PX: f64 = 400.0;
/// The most [`mood`] can be.
const MOST_MOOD: f64 = 3.0;

/// The part of a storm's steady lanes there are when it rains this much: none in a drizzle, exactly all in a storm.
pub fn steady(rain: f64) -> f64 {
    ((rain.min(1.0) - ONLY_DRIPS) / (1.0 - ONLY_DRIPS)).max(0.0)
}

/// How likely drips are when it rains this much (1 = the most): more and more up to [`ONLY_DRIPS`], none in a storm.
pub fn drips(rain: f64) -> f64 {
    (rain / ONLY_DRIPS).min(1.0) * (1.0 - steady(rain))
}

/// How freely it drips (0 to [`MOST_MOOD`], 1 on average) for the two noises' values (0 to 1). The spell swings all the
/// way, down to nearly none; patches only by half. WHY: with both at full swing two dry ones together made half a
/// minute without a single drip, and that looks broken.
fn mood(spell: f64, patch: f64) -> f64 {
    2.0 * spell * (0.5 + patch)
}

/// The drips of one lane.
#[derive(Clone, Copy, Debug)]
pub struct DripLane {
    pub seed: u64,
    /// The lane's number round the planet, where it meets the ground (px), and the planet's width.
    pub number: i64,
    pub x: f64,
    pub width: f64,
    /// How likely drips are ([`drips`], times the window's own setting).
    pub likely: f64,
}

impl DripLane {
    /// The rows of its drips between `top` and `bottom`, from the top down, each with a die (0 to 1) for its looks.
    /// `fallen` is how far a drop has fallen since the world began.
    pub fn rows(self, fallen: f64, top: f64, bottom: f64) -> impl Iterator<Item = (f64, f64)> {
        let seed = self.seed ^ DRIP_SALT;
        let cell = |row: f64| ((fallen - row) / CELL_PX).floor() as i64;
        let most = CHANCE * self.likely;
        let cells = (most > 0.0).then(|| cell(bottom)..=cell(top)); // (no cells at all in a storm)
        cells.into_iter().flatten().rev().filter_map(move |k| {
            let die = hash01(seed, self.number, 3 * k);
            if die >= most * MOST_MOOD {
                return None; // (nearly every cell: the noises are only asked for the rest)
            }
            let since = (k as f64 + hash01(seed, self.number, 3 * k + 1)) * CELL_PX;
            let spell = periodic_2d(seed.wrapping_add(1), 0.0, since, 1.0, SPELL_PX);
            let patch = since * PATCH_PX / SPELL_PX;
            let patch = periodic_2d(seed.wrapping_add(2), self.x, patch, self.width, PATCH_PX);
            let row = fallen - since;
            let falls = die < most * mood(spell, patch) && row >= top && row < bottom;
            falls.then(|| (row, hash01(seed, self.number, 3 * k + 2)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A storm is all lanes and a drizzle all drips; in between each gives way to the other, never both at full.
    #[test]
    fn drips_give_way_to_lanes() {
        assert_eq!((steady(0.33), steady(1.0), steady(3.0)), (0.0, 1.0, 1.0));
        assert_eq!((drips(0.0), drips(1.0), drips(3.0)), (0.0, 0.0, 0.0));
        assert!(drips(0.33) > 0.8 && drips(0.1) < drips(0.33));
        let mut last = steady(0.4);
        for k in 41..=100 {
            let now = k as f64 / 100.0;
            assert!(steady(now) > last && drips(now) <= drips(now - 0.01));
            last = steady(now);
        }
    }

    /// A drip falls steadily: the drips of a tick are those of the tick before, a step further down.
    #[test]
    fn a_drip_falls_all_the_way() {
        let lanes = (0..400).map(|n| DripLane {
            seed: 7,
            number: n,
            x: n as f64 * 3.0,
            width: 8192.0,
            likely: 1.0,
        });
        let mut seen = 0;
        for lane in lanes {
            for tick in 1_000..1_100 {
                let at = |t: i64| t as f64 * 7.0;
                let now: Vec<_> = lane.rows(at(tick), 100.0, 500.0).collect();
                let next: Vec<_> = lane.rows(at(tick + 1), 107.0, 507.0).collect();
                assert_eq!(now.len(), next.len());
                for (a, b) in now.iter().zip(&next) {
                    assert!((b.0 - a.0 - 7.0).abs() < 1e-6 && a.1 == b.1);
                }
                seen += now.len();
            }
        }
        assert!(seen > 500, "{seen}");
    }
}
