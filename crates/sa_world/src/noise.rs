//! "Smooth randomness" (value noise) for world generation, wrapping seamlessly around the strip.
//!
//! The idea in three steps:
//! 1. **Random numbers on a grid.** Every few blocks (the "step") there's a grid point with a random value 0..1.
//!    The value comes from [`hash01`], so the same seed and grid point always give the same number.
//! 2. **Blend between them.** Between two grid points we blend smoothly (smoothstep), giving rolling curves
//!    instead of steps.
//! 3. **Layer it ("fractal").** Add a big, slow layer, then smaller, faster layers at half the strength each:
//!    big hills with bumps on them.
//!
//! **Why it wraps:** the number of grid points around the strip is a whole number, and the last point blends
//! into the first, so x = width looks exactly like x = 0. No seam.
//!
//! Prior art: the classic value-noise technique (as in FastNoise Lite, MIT). Written here rather than added
//! as a library because the wrap-around matters and the code is short enough to explain fully.

/// Turn (seed, a, b) into a repeatable number between 0 (inclusive) and 1 (exclusive).
/// It mixes the bits thoroughly (the "SplitMix64" recipe) so neighbouring inputs give unrelated outputs.
pub fn hash01(seed: u64, a: i64, b: i64) -> f64 {
    let mut z = seed
        ^ (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64)
            .wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            .rotate_left(17);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// Smoothstep: an S-shaped blend from 0 to 1, so curves have no sharp corners at grid points.
fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// How many grid points fit round a strip `width` wide when they're about `step` apart (at least 1).
fn cells_round(width: f64, step: f64) -> i64 {
    ((width / step).round() as i64).max(1)
}

/// One layer of 1D noise along x. Result 0..1. Repeats exactly every `width`.
pub fn periodic_1d(seed: u64, x: f64, width: f64, step: f64) -> f64 {
    let cells = cells_round(width, step);
    let fx = x.rem_euclid(width) / (width / cells as f64); // position measured in grid cells
    let i0 = fx.floor() as i64;
    let t = smooth(fx - i0 as f64);
    let a = hash01(seed, i0.rem_euclid(cells), 0);
    let b = hash01(seed, (i0 + 1).rem_euclid(cells), 0); // the last point blends into point 0: the wrap
    a + (b - a) * t
}

/// One layer of 2D noise. Repeats every `width` along x; y doesn't repeat. Result 0..1.
pub fn periodic_2d(seed: u64, x: f64, y: f64, width: f64, step: f64) -> f64 {
    let cells = cells_round(width, step);
    let fx = x.rem_euclid(width) / (width / cells as f64);
    let fy = y / step;
    let (ix, iy) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (smooth(fx - ix as f64), smooth(fy - iy as f64));
    let corner = |dx: i64, dy: i64| hash01(seed, (ix + dx).rem_euclid(cells), iy + dy);
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * tx;
    let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * tx;
    top + (bottom - top) * ty
}

/// Several 1D layers: each next layer has half the step (finer detail) and half the strength. Result 0..1.
pub fn fractal_1d(seed: u64, x: f64, width: f64, step: f64, layers: u32) -> f64 {
    let (mut total, mut strength, mut sum_strength, mut step) = (0.0, 1.0, 0.0, step);
    for layer in 0..layers {
        total += strength * periodic_1d(seed.wrapping_add(layer as u64 * 1013), x, width, step);
        sum_strength += strength;
        strength *= 0.5;
        step = (step * 0.5).max(1.0);
    }
    total / sum_strength
}

/// Several 2D layers, as [`fractal_1d`]. Result 0..1.
pub fn fractal_2d(seed: u64, x: f64, y: f64, width: f64, step: f64, layers: u32) -> f64 {
    let (mut total, mut strength, mut sum_strength, mut step) = (0.0, 1.0, 0.0, step);
    for layer in 0..layers {
        total += strength * periodic_2d(seed.wrapping_add(layer as u64 * 7919), x, y, width, step);
        sum_strength += strength;
        strength *= 0.5;
        step = (step * 0.5).max(1.0);
    }
    total / sum_strength
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn values_stay_between_0_and_1(seed in any::<u64>(), x in -1e6f64..1e6, y in -1e4f64..1e4) {
            for v in [hash01(seed, x as i64, y as i64), periodic_1d(seed, x, 1024.0, 64.0),
                      fractal_1d(seed, x, 1024.0, 64.0, 4), fractal_2d(seed, x, y, 1024.0, 24.0, 3)] {
                prop_assert!((0.0..=1.0).contains(&v), "{}", v);
            }
        }

        #[test]
        fn noise_repeats_every_strip_width(seed in any::<u64>(), x in 0.0f64..1024.0, y in 0.0f64..256.0) {
            prop_assert!((fractal_1d(seed, x, 1024.0, 64.0, 4) - fractal_1d(seed, x + 1024.0, 1024.0, 64.0, 4)).abs() < 1e-9);
            prop_assert!((fractal_2d(seed, x, y, 1024.0, 24.0, 3) - fractal_2d(seed, x - 3.0 * 1024.0, y, 1024.0, 24.0, 3)).abs() < 1e-9);
        }
    }

    #[test]
    fn no_jump_at_the_seam() {
        // Just before the end of the strip and just after its start must be nearly equal.
        for seed in 0..50 {
            let before = fractal_1d(seed, 1024.0 - 0.01, 1024.0, 64.0, 4);
            let after = fractal_1d(seed, 0.0, 1024.0, 64.0, 4);
            assert!(
                (before - after).abs() < 0.01,
                "seed {seed}: {before} vs {after}"
            );
        }
    }
}
