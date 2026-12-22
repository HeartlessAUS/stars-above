//! # Air pockets drawn as water (Spike 1 M3 run 6a, issue E-0021)
//!
//! **What it's for.** After a sudden move (a boat tipped, a crate falling fast into water) a dark, cave-coloured
//! sliver showed at the hull's edge for about a second. The world is right: the pixels a hull has just left are AIR
//! until the water flows back in (a tick or a few dozen), and air below the cave backdrop line is drawn cave-dark (or
//! sky-blue above it) in the world's own pictures. Fix run 4's underlay (`look/underlay.rs`) hides the hull's own
//! pixels, but not the pixels it has just LEFT, and it is skipped for pieces moving more than 2 px a tick.
//!
//! So the window draws those pockets as the water they are about to be, under the piece (drawing only; the world and
//! its water are untouched):
//!
//! ```text
//!   zone = the floating piece's box grown by `look.air_pocket_px` (8)
//!   seeds = every water pixel in the zone under the waterline beside the piece (`FloatInfo::waterline`)
//!   spread to air pixels next to them (4 ways), still under the waterline and in the zone, each in its neighbour's
//!   water colour ──► a small picture drawn before the pieces (their underlays and pictures go on top)
//! ```
//!
//! WHY only air reached from the water, under the waterline, near a floating piece: that is exactly an air pocket the
//! water is about to fill. A dry cave elsewhere, the air above the sea and a ship's sealed rooms (which the
//! underlay or the picture covers anyway) are never painted.

use super::pixel_turn::{CLEAR as CLEAR_PX, Sprite};
use super::underlay::Underlay;
use sa_world::{Behaviour, MaterialTable, World};
use std::collections::VecDeque;

/// The world box (x not wrapped; right and bottom not included) that is searched for pockets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub left: i64,
    pub top: i64,
    pub right: i64,
    pub bottom: i64,
}

impl Zone {
    /// A piece's box `(x0, y0, x1, y1)` grown by `grow` px on every side.
    pub fn around(bounds: (i64, i64, i64, i64), grow: i64) -> Zone {
        Zone {
            left: bounds.0 - grow,
            top: bounds.1 - grow,
            right: bounds.2 + grow,
            bottom: bounds.3 + grow,
        }
    }
}

/// The air pockets in `zone` (see the file header) as a picture: pixel (i, j) is world pixel (left + i, top + j),
/// clear where there's no pocket. `waterline` is the water's surface beside the piece (px, y down): only pixels at
/// least a whole pixel under it count. `colour` gives a water pixel's colour (the window's `view::pixel_colour`).
pub fn air_pockets(
    world: &World,
    materials: &MaterialTable,
    zone: Zone,
    waterline: f64,
    colour: impl Fn(i64, i64) -> [u8; 3],
) -> Underlay {
    let (w, h) = (
        (zone.right - zone.left).max(0),
        (zone.bottom - zone.top).max(0),
    );
    let mut sprite = Sprite::new(w as usize, h as usize);
    let at = |x: i64, y: i64| ((y - zone.top) * w + (x - zone.left)) as usize;
    let under = |y: i64| y as f64 >= waterline + 1.0;
    let mut seen = vec![false; (w * h) as usize];
    let mut queue: VecDeque<(i64, i64, [u8; 3])> = VecDeque::new();
    for y in zone.top..zone.bottom {
        for x in zone.left..zone.right {
            let cell = world.get_cell(x, y);
            if under(y) && cell != 0 && materials.kind(cell) == Behaviour::Liquid {
                seen[at(x, y)] = true;
                queue.push_back((x, y, colour(x, y)));
            }
        }
    }
    while let Some((x, y, c)) = queue.pop_front() {
        for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            let inside =
                (zone.left..zone.right).contains(&nx) && (zone.top..zone.bottom).contains(&ny);
            if !inside || seen[at(nx, ny)] || !under(ny) || world.get_cell(nx, ny) != 0 {
                continue;
            }
            seen[at(nx, ny)] = true;
            sprite.px[at(nx, ny)] = [c[0], c[1], c[2], 255];
            queue.push_back((nx, ny, c));
        }
    }
    clear_open_air(&mut sprite);
    Underlay {
        left: zone.left,
        top: zone.top,
        sprite,
    }
}

/// Fix run 9 (E-0053): un-paint every painted patch that reaches the picture's edge (the zone's edge). WHY: a real
/// pocket is air the water closes round (beside or under a hull); air under the waterline that runs out to the edge
/// of the search box is open air below the water's level, not a pocket. A boat flying over the sea with a thin
/// stream of water pouring from its hold beside it read as "in the water", and every air pixel under its waterline
/// (the whole box under the hull) was painted as one flat block of water in mid-air.
fn clear_open_air(sprite: &mut Sprite) {
    let (w, h) = (sprite.w as i64, sprite.h as i64);
    let painted = |s: &Sprite, i: i64, j: i64| s.px[(j * w + i) as usize][3] != 0;
    let mut queue: VecDeque<(i64, i64)> = VecDeque::new();
    for j in 0..h {
        for i in 0..w {
            let edge = i == 0 || j == 0 || i == w - 1 || j == h - 1;
            if edge && painted(sprite, i, j) {
                sprite.px[(j * w + i) as usize] = CLEAR_PX;
                queue.push_back((i, j));
            }
        }
    }
    while let Some((i, j)) = queue.pop_front() {
        for (ni, nj) in [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)] {
            if (0..w).contains(&ni) && (0..h).contains(&nj) && painted(sprite, ni, nj) {
                sprite.px[(nj * w + ni) as usize] = CLEAR_PX;
                queue.push_back((ni, nj));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::pixel_turn::CLEAR;
    use sa_world::{Material, WorldSize};

    /// A test world: all air, with a pool of water from row 100 down to row 139 across x 0..200.
    fn pool() -> World {
        let size = WorldSize {
            chunks_x: 8,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 100..140 {
            for x in 0..200 {
                w.set(x, y, Material::Water);
            }
        }
        w
    }

    fn water(_: i64, _: i64) -> [u8; 3] {
        [10, 20, 200]
    }

    /// A 4 × 3 hole cut in the water just under the surface (where a hull just was) is painted water; the air above
    /// the surface isn't; nothing outside the zone is looked at.
    #[test]
    fn a_hole_in_the_water_is_painted_and_the_sky_is_not() {
        let mut w = pool();
        for y in 102..105 {
            for x in 50..54 {
                w.set(x, y, Material::Air);
            }
        }
        let t = MaterialTable::builtin();
        let zone = Zone::around((48, 95, 56, 108), 0);
        let u = air_pockets(&w, &t, zone, 100.0, water);
        let px =
            |x: i64, y: i64| u.sprite.px[((y - u.top) * u.sprite.w as i64 + (x - u.left)) as usize];
        for y in 102..105 {
            for x in 50..54 {
                assert_eq!(px(x, y), [10, 20, 200, 255], "({x}, {y})");
            }
        }
        assert_eq!(px(50, 99), CLEAR, "the air above the surface stays air");
        assert_eq!(px(48, 101), CLEAR, "water stays the world's own picture");
        assert_eq!(u.sprite.px.iter().filter(|p| **p != CLEAR).count(), 12);
    }

    /// An enclosed dry room under the water (stone all round it, like a sealed hold) is never painted: no water
    /// reaches it. The top row under the surface isn't either (the surface reading may be a pixel off).
    #[test]
    fn sealed_air_and_the_surface_row_stay_as_they_are() {
        let mut w = pool();
        for y in 110..120 {
            for x in 60..70 {
                let edge = y == 110 || y == 119 || x == 60 || x == 69;
                w.set(x, y, if edge { Material::Stone } else { Material::Air });
            }
        }
        w.set(30, 100, Material::Air); // a dip in the surface row itself
        let t = MaterialTable::builtin();
        let u = air_pockets(&w, &t, Zone::around((20, 95, 80, 125), 4), 100.0, water);
        assert!(u.sprite.px.iter().all(|p| *p == CLEAR), "nothing to paint");
    }

    /// Fix run 9 (E-0053): a boat flying over the sea with a thin stream of water pouring from it beside its hull. The
    /// stream is water "under the waterline" the boat reads from it, but the air round it runs out to the edge of the
    /// search box: open air, not a pocket. Before the fix the whole box under that line was painted as water.
    #[test]
    fn open_air_round_a_stream_is_not_a_pocket() {
        let mut w = pool();
        for y in 40..100 {
            w.set(75, y, Material::Water); // the stream, from the boat (rows 30..40) down to the sea
        }
        let t = MaterialTable::builtin();
        let u = air_pockets(&w, &t, Zone::around((50, 30, 100, 40), 8), 35.0, water);
        assert!(
            u.sprite.px.iter().all(|p| *p == CLEAR),
            "a block of water in mid-air"
        );
    }
}
