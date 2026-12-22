//! # Water passes a standing player (fix run 9, E-0049)
//!
//! **What it's for.** Water-lite (G-0014) makes a player's box solid to water, so a pool rises round you. Hearty dug a
//! notch at a pool's edge and stood in its mouth: the water stopped at their box like a wall, and the notch behind
//! them stayed dry ("water still blocked by player, needs to flow \"around\""). Fix run 2's `water.flows_past` only
//! helps a body that is MOVING (the water it walks into goes behind it); a body standing still dammed the water for
//! ever.
//!
//! **The rule.** Each tick, for a player on the planet, the rows of their box are looked at from the bottom up. Where
//! the column just beside the box on one side holds water and the column on the other side is empty (air, no piece,
//! no other player), one water pixel moves straight across, from the water side to the empty side: the water goes
//! round the body as it would round a real one, which is thinner than its box. At most
//! `water.flows_round_px` pixels a tick (0 = off: the player dams water, as before fix run 9).
//!
//! ```text
//!   ~~~~~|box|          ~~~~~|box|~       ~~~~|box|~~~~
//!   ~~~~~|   |   ──►    ~~~~~|   |~  ──►  ~~~~|   |~~~~   (the levels meet: nothing moves any more)
//!   ~~~~~|   |  .       ~~~~~|   |~~      ~~~~|   |~~~~
//! ```
//!
//! WHY only straight across, at the same row: water only moves where it is higher on one side than the other at that
//! row, so it can only ever even the two sides out, never lift water up. Every pixel is moved, never made or lost.

use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::PixelMask;
use sa_world::{Behaviour, MaterialTable, World};

/// Move up to `max_px` water pixels straight across the player box whose top-left is `corner` (see the file header).
/// `others`: other players' boxes (top-left), never a place to put water; `pieces`: every piece's pixels. Every
/// changed pixel goes into `touched` (the simulation wakes there). Returns how many moved.
pub(crate) fn flow_round_box(
    world: &mut World,
    table: &MaterialTable,
    corner: (i64, i64),
    others: &[(i64, i64)],
    pieces: Option<&PixelMask>,
    max_px: i64,
    touched: &mut Vec<(i64, i64)>,
) -> usize {
    if max_px <= 0 {
        return 0;
    }
    let (x0, y0) = corner;
    let width = world.size().width_px();
    let (left, right) = (x0 - 1, x0 + PLAYER_W);
    let in_other = |x: i64, y: i64| {
        (others.iter()).any(|&(bx, by)| {
            (bx, by) != corner
                && (x - bx).rem_euclid(width) < PLAYER_W
                && (by..by + PLAYER_H).contains(&y)
        })
    };
    let water = |w: &World, x: i64, y: i64| {
        let c = w.get_cell(x, y);
        c != 0 && table.kind(c) == Behaviour::Liquid && !pieces.is_some_and(|m| m.contains(x, y))
    };
    let empty = |w: &World, x: i64, y: i64| {
        w.get_cell(x, y) == 0 && !pieces.is_some_and(|m| m.contains(x, y)) && !in_other(x, y)
    };
    let mut moved = 0;
    // Under water (water over your head) the water already goes round you, over the top: nothing to do. WHY it
    // matters: it kept the pool's shape exactly as before for a swimmer (`water-exit-jump`'s jumps out are measured
    // to 0.1 px).
    if (x0..x0 + PLAYER_W).any(|x| water(world, x, y0 - 1)) {
        return 0;
    }
    for y in (y0..y0 + PLAYER_H).rev() {
        if moved as i64 >= max_px {
            break;
        }
        for (from, to) in [(left, right), (right, left)] {
            if water(world, from, y) && empty(world, to, y) && world.move_cell((from, y), (to, y)) {
                touched.extend([(from, y), (to, y)]);
                moved += 1;
                break;
            }
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::Material;

    /// A pool on the left of a standing player's box (rows 178..200 of the flat world's air, ground from 200), the
    /// notch on the right dry. Water goes across, a pixel a row at most per tick and `max_px` a tick, and stops once
    /// both sides are level; the water total never changes.
    #[test]
    fn water_crosses_a_standing_box_until_both_sides_are_level() {
        let table = MaterialTable::builtin();
        let mut w = flat_world();
        let corner = (100, 178); // the box: x 100..110, y 178..200 (standing on the ground at 200)
        for y in 186..200 {
            for x in 60..100 {
                w.set(x, y, Material::Water); // 14 px deep on the left, up to the box
            }
        }
        for y in 150..200 {
            w.set(116, y, Material::Stone); // the notch's far wall: 6 px wide behind the box
        }
        let count = |w: &World| {
            (0..300)
                .flat_map(|y| (0..300).map(move |x| (x, y)))
                .filter(|&(x, y)| w.get(x, y) == Material::Water)
                .count()
        };
        let before = count(&w);
        let mut touched = Vec::new();
        assert_eq!(
            flow_round_box(&mut w, &table, corner, &[], None, 0, &mut touched),
            0,
            "0 = off"
        );
        assert_eq!(
            flow_round_box(&mut w, &table, corner, &[], None, 3, &mut touched),
            3,
            "three rows a tick at most"
        );
        assert_eq!(w.get(110, 199), Material::Water, "the bottom row first");
        let mut ticks = 0;
        while flow_round_box(&mut w, &table, corner, &[corner], None, 3, &mut touched) > 0 {
            // Let the water settle as the simulation would (here by hand): each side levels out as one body.
            settle(&mut w, 60, 100);
            settle(&mut w, 110, 116);
            ticks += 1;
            assert!(ticks < 400, "it never stops");
        }
        assert_eq!(count(&w), before, "nothing made or lost");
        assert_eq!(w.get(112, 199), Material::Water, "the notch has water");
        assert_eq!(
            w.get(110, 185),
            Material::Air,
            "never above the pool's own surface"
        );
    }

    /// Lay the water in columns x0..x1 (rows 150..200) out flat from the bottom, row by row, as levelled water.
    fn settle(w: &mut World, x0: i64, x1: i64) {
        let cells = || (150..200).flat_map(move |y| (x0..x1).map(move |x| (x, y)));
        let n = cells()
            .filter(|&(x, y)| w.get(x, y) == Material::Water)
            .count();
        let bottom_up: Vec<(i64, i64)> = (150..200)
            .rev()
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .collect();
        for (i, &(x, y)) in bottom_up.iter().enumerate() {
            w.set(
                x,
                y,
                if i < n {
                    Material::Water
                } else {
                    Material::Air
                },
            );
        }
    }
}
