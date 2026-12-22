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
//!
//! **Fix run 12 (E-0048/E-0055): the same pockets, quicker** (`graphics.quick_pockets`, on). In the harbour replays
//! the window spent up to ~7 ms of a tick frame remaking pockets for three or four boats. [`PocketInput`] copies what
//! the search reads (the zone's pixels plus one row above and below, the waterline, the materials version) once;
//! when it equals last tick's copy, the window keeps last tick's picture (a resting boat in still water: most ticks).
//! Otherwise [`air_pockets_from`] works the picture out from the copy, colouring only the water pixels that really
//! paint a pocket (the old search coloured every water pixel in the zone first). [`air_pockets`] stays as the
//! reference: a property test checks both give the same picture, pixel for pixel, on random worlds.
//!
//! ```text
//!   tick ──► PocketInput::read (zone ± 1 row) ──► same as last tick? ──yes──► keep the picture (no work, no upload)
//!                                                      └──no──► air_pockets_from ──► upload into the old texture
//! ```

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

/// Fix run 12 (E-0048/E-0055): everything [`air_pockets`] reads for one piece, copied once: the zone, the waterline,
/// the materials version and the world's bytes in the zone plus ONE ROW ABOVE AND BELOW it. WHY the extra rows: a
/// water pixel's colour (`view::pixel_colour`) has a light top edge that looks at the pixel above and below it, so a
/// change just outside the zone can change a pocket's colour. Two equal inputs (same world, same materials table)
/// make the same picture, so the window can keep last tick's picture when this tick's input is equal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PocketInput {
    /// The box searched.
    pub zone: Zone,
    /// The waterline beside the piece, as bits (so the input compares exactly).
    waterline_bits: u64,
    /// The materials version the colours come from (a reload of materials.ron makes every input differ).
    materials: u32,
    /// The world's bytes, row by row: rows `zone.top - 1` to `zone.bottom` (both included), columns `zone.left` to
    /// `zone.right` (not included).
    cells: Vec<u8>,
}

impl PocketInput {
    /// Copy what the search for `zone` with `waterline` reads out of `world` (`materials`: the materials version).
    pub fn read(world: &World, zone: Zone, waterline: f64, materials: u32) -> PocketInput {
        let w = (zone.right - zone.left).max(0);
        let h = (zone.bottom - zone.top).max(0);
        let mut cells = Vec::with_capacity((w * (h + 2)) as usize);
        for y in zone.top - 1..zone.top + h + 1 {
            for x in zone.left..zone.left + w {
                cells.push(world.get_cell(x, y));
            }
        }
        PocketInput {
            zone,
            waterline_bits: waterline.to_bits(),
            materials,
            cells,
        }
    }

    /// The zone's width and height (px; never negative).
    fn size(&self) -> (i64, i64) {
        let z = self.zone;
        ((z.right - z.left).max(0), (z.bottom - z.top).max(0))
    }

    /// The copied byte of world pixel (x, y): x inside the zone, y from one row above it to one row below.
    fn cell(&self, x: i64, y: i64) -> u8 {
        let w = self.size().0;
        self.cells[((y - self.zone.top + 1) * w + (x - self.zone.left)) as usize]
    }
}

/// Fix run 12 (E-0048/E-0055): [`air_pockets`] worked out from a [`PocketInput`]: the same picture, pixel for pixel
/// (the property test below compares the two on random worlds), but quicker. It reads the copy instead of the world,
/// and works out a water pixel's colour only when that pixel's water really paints a pocket (then keeps it). WHY:
/// most water in the zone has no air next to it, and colouring all of it first was most of the old search's time.
///
/// Same picture, because the pockets spread in exactly the old order (the same queue of the same seeds, the same
/// neighbour order), and each painted pixel takes the colour of the water pixel its spread started from, as before.
pub fn air_pockets_from(
    input: &PocketInput,
    materials: &MaterialTable,
    colour: impl Fn(i64, i64) -> [u8; 3],
) -> Underlay {
    let zone = input.zone;
    let (w, h) = input.size();
    let waterline = f64::from_bits(input.waterline_bits);
    let mut sprite = Sprite::new(w as usize, h as usize);
    let at = |x: i64, y: i64| ((y - zone.top) * w + (x - zone.left)) as usize;
    let under = |y: i64| y as f64 >= waterline + 1.0;
    let mut seen = vec![false; (w * h) as usize];
    // Each queued pixel carries the index (`at`) of the water pixel its spread started from; that pixel's colour is
    // worked out the first time it is needed and kept in `colours`.
    let mut colours: Vec<Option<[u8; 3]>> = vec![None; (w * h) as usize];
    let mut queue: VecDeque<(i64, i64, usize)> = VecDeque::new();
    for y in (zone.top..zone.top + h).filter(|y| under(*y)) {
        for x in zone.left..zone.left + w {
            let cell = input.cell(x, y);
            if cell != 0 && materials.kind(cell) == Behaviour::Liquid {
                seen[at(x, y)] = true;
                queue.push_back((x, y, at(x, y)));
            }
        }
    }
    while let Some((x, y, seed)) = queue.pop_front() {
        for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            let inside =
                (zone.left..zone.left + w).contains(&nx) && (zone.top..zone.top + h).contains(&ny);
            if !inside || seen[at(nx, ny)] || !under(ny) || input.cell(nx, ny) != 0 {
                continue;
            }
            seen[at(nx, ny)] = true;
            let c = *colours[seed].get_or_insert_with(|| {
                let s = seed as i64;
                colour(zone.left + s % w, zone.top + s / w)
            });
            sprite.px[at(nx, ny)] = [c[0], c[1], c[2], 255];
            queue.push_back((nx, ny, seed));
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

    /// Fix run 12: the quick search on the three worlds above gives the reference's picture exactly.
    #[test]
    fn the_quick_search_matches_the_reference_on_the_examples() {
        let t = MaterialTable::builtin();
        let mut hole = pool();
        for y in 102..105 {
            for x in 50..54 {
                hole.set(x, y, Material::Air);
            }
        }
        let cases = [
            (hole, Zone::around((48, 95, 56, 108), 0), 100.0),
            (pool(), Zone::around((20, 95, 80, 125), 4), 100.0),
            (pool(), Zone::around((50, 30, 100, 40), 8), 35.0),
        ];
        for (w, zone, line) in cases {
            let slow = air_pockets(&w, &t, zone, line, water);
            let quick = air_pockets_from(&PocketInput::read(&w, zone, line, 0), &t, water);
            assert_eq!((slow.left, slow.top), (quick.left, quick.top));
            assert_eq!(slow.sprite.px, quick.sprite.px);
        }
    }

    /// Fix run 12: a change in the row just above or below the zone changes the input (a water pixel's colour looks
    /// at the pixels above and below it), and so does the waterline or the materials version; nothing else does.
    #[test]
    fn the_input_sees_the_rows_just_outside_the_zone() {
        let zone = Zone::around((40, 100, 60, 110), 0);
        let w = pool();
        let base = PocketInput::read(&w, zone, 100.0, 0);
        assert_eq!(
            base,
            PocketInput::read(&w, zone, 100.0, 0),
            "same world, same input"
        );
        for y in [zone.top - 1, zone.bottom] {
            let mut changed = pool();
            changed.set(45, y, Material::Stone);
            assert_ne!(base, PocketInput::read(&changed, zone, 100.0, 0), "row {y}");
        }
        let mut far = pool();
        far.set(45, zone.bottom + 1, Material::Stone);
        assert_eq!(
            base,
            PocketInput::read(&far, zone, 100.0, 0),
            "two rows out"
        );
        assert_ne!(base, PocketInput::read(&w, zone, 100.5, 0), "waterline");
        assert_ne!(base, PocketInput::read(&w, zone, 100.0, 1), "materials");
    }

    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]
        /// Fix run 12 (the incremental-code rule): on random small worlds of water, air, stone and sand, with a random
        /// zone and waterline, the quick search gives the reference's picture pixel for pixel, with the window's real
        /// colours (`view::pixel_colour`, which differ pixel by pixel, so a pocket coloured from the wrong water pixel
        /// shows). Squares of 1 or 2 px make ragged pockets, where the order the spread takes decides each colour.
        #[test]
        fn the_quick_search_matches_the_reference(
            blocks in proptest::collection::vec(0u8..7, 96 * 48),
            square in 1i64..3,
            zone in (0i64..40, 10i64..50, 4i64..60, 4i64..40),
            line in 0.0f64..120.0,
        ) {
            let size = WorldSize { chunks_x: 8, chunks_y: 4 };
            let mut w = World::new_filled(size, 0, Material::Air);
            // `square` × `square` px squares, mostly water and air (so pockets form), some stone and sand.
            for (i, b) in blocks.iter().enumerate() {
                let m = match b {
                    0..=2 => Material::Water,
                    3 | 4 => Material::Air,
                    5 => Material::Stone,
                    _ => Material::Sand,
                };
                let (bx, by) = ((i % 96) as i64 * square, (i / 96) as i64 * square + 20);
                for y in by..by + square {
                    for x in bx..bx + square {
                        w.set(x, y, m);
                    }
                }
            }
            let t = MaterialTable::builtin();
            let zone = Zone { left: zone.0 * 2, top: zone.1, right: zone.0 * 2 + zone.2, bottom: zone.1 + zone.3 };
            let height = w.size().height_px();
            let colour = |x: i64, y: i64| crate::view::pixel_colour(&w, &t, x, y, 0, height);
            let slow = air_pockets(&w, &t, zone, line, colour);
            let quick = air_pockets_from(&PocketInput::read(&w, zone, line, 0), &t, colour);
            prop_assert_eq!(slow.sprite.px, quick.sprite.px);
        }
    }
}
