//! Sizes and the wrap maths.
//!
//! Everything is measured in **world pixels** (one material pixel). A block is 8×8 pixels; a chunk is 64×64.
//! The planet is a strip `width` pixels wide whose ends join, so x is always taken "modulo the width".

/// Pixels along one side of a block (decision: blocks are 8×8 material pixels).
pub const BLOCK_PX: i64 = 8;
/// Pixels along one side of a chunk.
pub const CHUNK_PX: i64 = 64;
/// Blocks along one side of a chunk.
pub const BLOCKS_PER_CHUNK: i64 = CHUNK_PX / BLOCK_PX;

/// Bring any x (even huge or negative) into the strip `0..width`.
/// Example with width 100: 105 → 5, −1 → 99, 250 → 50. `rem_euclid` is remainder that never goes negative.
pub fn wrap_x(x: i64, width: i64) -> i64 {
    x.rem_euclid(width)
}

/// The shortest signed distance from `from` to `to` on a strip that wraps: going right is positive, left is
/// negative, and the answer is never more than half the width. Example (width 100): from 95 to 5 is +10, not −90.
pub fn shortest_dx(from: f64, to: f64, width: f64) -> f64 {
    let d = (to - from).rem_euclid(width);
    if d > width / 2.0 { d - width } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn examples_from_the_comments() {
        assert_eq!(wrap_x(105, 100), 5);
        assert_eq!(wrap_x(-1, 100), 99);
        assert_eq!(wrap_x(250, 100), 50);
        assert_eq!(shortest_dx(95.0, 5.0, 100.0), 10.0);
        assert_eq!(shortest_dx(5.0, 95.0, 100.0), -10.0);
    }

    // proptest tries thousands of random numbers and shrinks any failure to the simplest example.
    proptest! {
        #[test]
        fn wrapped_x_is_always_inside_the_strip(x in -10_000_000i64..10_000_000, width in 1i64..100_000) {
            let v = wrap_x(x, width);
            prop_assert!((0..width).contains(&v));
        }

        #[test]
        fn going_once_round_the_planet_lands_on_the_same_spot(x in -10_000_000i64..10_000_000, width in 1i64..100_000, laps in -50i64..50) {
            prop_assert_eq!(wrap_x(x + laps * width, width), wrap_x(x, width));
        }

        #[test]
        fn shortest_distance_is_short_and_correct(from in -50_000.0f64..50_000.0, to in -50_000.0f64..50_000.0, width in 2.0f64..20_000.0) {
            let d = shortest_dx(from, to, width);
            prop_assert!(d.abs() <= width / 2.0 + 1e-9);
            // Moving by d from `from` must reach `to` (same place on the strip).
            let miss = (from + d - to).rem_euclid(width);
            prop_assert!(miss < 1e-6 || width - miss < 1e-6, "missed by {}", miss);
        }
    }
}
