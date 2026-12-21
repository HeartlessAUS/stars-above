//! Tests for pixel-locked and RotSprite turning (`pixel_turn.rs`): quarter turns are exact, no colour is ever made
//! up, a one-colour shape keeps one colour, and the sizes line up with the source.

use super::*;
use std::f64::consts::{FRAC_PI_2, PI};

const RED: Rgba = [200, 30, 30, 255];
const BLUE: Rgba = [30, 30, 200, 255];
const GREEN: Rgba = [30, 200, 30, 255];

/// A `w` × `h` picture where every pixel is a different colour (so any mix-up shows).
fn numbered(w: usize, h: usize) -> Sprite {
    let px = (0..w * h)
        .map(|i| [i as u8, (i * 7) as u8, 100, 255])
        .collect();
    Sprite { w, h, px }
}

/// A red square with a blue outline, `n` × `n`.
fn outlined(n: usize) -> Sprite {
    let mut s = Sprite::new(n, n);
    for y in 0..n {
        for x in 0..n {
            let edge = x == 0 || y == 0 || x == n - 1 || y == n - 1;
            s.px[y * n + x] = if edge { BLUE } else { RED };
        }
    }
    s
}

#[test]
fn a_quarter_turn_is_exact() {
    // Clockwise with y down: the top row ends up as the right-hand column.
    let src = numbered(5, 3);
    let out = rotate_nearest(&src, FRAC_PI_2);
    assert_eq!((out.w, out.h), (3, 5));
    for j in 0..5 {
        for i in 0..3 {
            assert_eq!(
                out.px[j * 3 + i],
                src.get(j as i64, (3 - 1 - i) as i64),
                "pixel ({i}, {j})"
            );
        }
    }
    // Even sizes too (the parity rule), and four quarter turns come back to the start.
    let src = numbered(32, 8);
    let mut s = src.clone();
    for _ in 0..4 {
        s = rotate_nearest(&s, FRAC_PI_2);
    }
    assert_eq!(s, src);
}

#[test]
fn no_turn_and_a_half_turn_are_exact() {
    let src = numbered(7, 4);
    assert_eq!(rotate_nearest(&src, 0.0), src);
    let half = rotate_nearest(&src, PI);
    for y in 0..4 {
        for x in 0..7 {
            assert_eq!(half.px[y * 7 + x], src.get(6 - x as i64, 3 - y as i64));
        }
    }
}

#[test]
fn turned_size_is_the_bounding_box_with_matching_parity() {
    assert_eq!(turned_size(32, 8, 0.0), (32, 8));
    assert_eq!(turned_size(32, 8, FRAC_PI_2), (8, 32));
    assert_eq!(turned_size(33, 8, PI), (33, 8));
    let (w, h) = turned_size(10, 10, PI / 4.0); // 14.14 → 15, then even like 10 → 16
    assert_eq!((w, h), (16, 16));
}

#[test]
fn pixel_locked_never_makes_a_colour() {
    let src = numbered(9, 6);
    for deg in [3.0_f64, 17.0, 30.0, 45.0, 77.0, 133.0, 250.0] {
        let out = rotate_nearest(&src, deg.to_radians());
        for p in &out.px {
            assert!(*p == CLEAR || src.px.contains(p), "{deg}°: made up {p:?}");
        }
    }
}

#[test]
fn rotsprite_never_makes_a_colour_and_keeps_edges_one_colour() {
    let src = outlined(12);
    for deg in [10.0_f64, 30.0, 45.0, 63.0] {
        let out = rotsprite(&src, deg.to_radians());
        let colours: std::collections::BTreeSet<Rgba> = out.px.iter().copied().collect();
        assert!(
            colours.iter().all(|c| [CLEAR, RED, BLUE].contains(c)),
            "{deg}°: {colours:?}"
        );
        // Every see-through pixel's opaque neighbours are outline blue: the red inside never reaches the edge.
        for y in 0..out.h as i64 {
            for x in 0..out.w as i64 {
                if out.get(x, y) != CLEAR {
                    continue;
                }
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let n = out.get(x + dx, y + dy);
                    assert!(
                        n == CLEAR || n == BLUE,
                        "{deg}°: red at the edge near ({x}, {y})"
                    );
                }
            }
        }
    }
}

#[test]
fn rotsprite_of_a_one_colour_shape_stays_one_colour() {
    let mut src = Sprite::new(8, 8);
    src.px.iter_mut().for_each(|p| *p = GREEN);
    for deg in [5.0_f64, 22.5, 45.0] {
        let out = rotsprite(&src, deg.to_radians());
        assert!(out.px.iter().all(|p| *p == GREEN || *p == CLEAR));
        let opaque = out.px.iter().filter(|p| **p == GREEN).count() as i64;
        assert!(
            (opaque - 64).abs() <= 12,
            "{deg}°: {opaque} pixels, the square had 64"
        );
    }
}

#[test]
fn rotsprite_with_no_turn_or_a_quarter_turn_matches_pixel_locked_on_blocks() {
    // A shape made of whole rectangles has no staircase edges for Scale2x to smooth (only its outer corners round,
    // by less than a pixel), so at 0° and 90° RotSprite gives the pixel-locked picture.
    let src = outlined(10);
    assert_eq!(rotsprite(&src, 0.0), src);
    assert_eq!(rotsprite(&src, FRAC_PI_2), rotate_nearest(&src, FRAC_PI_2));
}

#[test]
fn scale2x_smooths_a_staircase() {
    // A 2 × 2 checker of red and see-through: the gap between the two reds' corners fills in.
    let mut src = Sprite::new(2, 2);
    src.px = vec![RED, CLEAR, CLEAR, RED];
    let out = scale2x(&src);
    assert_eq!(out.w, 4);
    assert_eq!(out.get(1, 1), RED); // inside the top-left red pixel: unchanged
    // The see-through pixels' corners that touch both reds fill in, so the two reds join up as a diagonal...
    assert_eq!(out.get(2, 1), RED);
    assert_eq!(out.get(1, 2), RED);
    // ...and their far corners stay see-through.
    assert_eq!(out.get(3, 0), CLEAR);
    assert_eq!(out.get(0, 3), CLEAR);
    let red = out.px.iter().filter(|p| **p == RED).count();
    assert_eq!(red, 10);
}

#[test]
fn similar_treats_shades_of_one_material_as_one_colour() {
    assert!(similar([120, 110, 100, 255], [150, 90, 120, 255]));
    assert!(!similar([120, 110, 100, 255], [200, 110, 100, 255]));
    assert!(!similar(CLEAR, [0, 0, 0, 255]));
    assert!(similar(CLEAR, [9, 9, 9, 0]));
}
