//! # A swimmer's body drawn without an air gap round it (fix run 15, issues E-0085 and E-0086)
//!
//! **What it's for.** In water a player's body pushes the water out of its box (water-lite, `sa_server` `water.rs`
//! `displace`): the box's pixels in the world are AIR, and the water stands right round it. That's correct, and the
//! figure normally covers that air exactly. But the window draws the figure BLENDED between the last two ticks
//! (`Session::player_draw_pos`, smooth movement at any frame rate), while the world's pixels are the newest tick's.
//! So a swimmer falling at 250 px/s (about 4 px a tick) is drawn up to 4 px above the air box its body has already
//! made: Hearty saw "a small air pocket at the feet" (E-0085), and walking on the sea floor a pixel of air at the
//! front, "left and right" (E-0086). Checked on the recording: the world round the box is water on every tick.
//!
//! So the window paints those air pixels as the water round them, under the figure (drawing only; the world, the
//! water and every fingerprint are untouched):
//!
//! ```text
//!   the body's box at the newest tick (its top-left world pixel)
//!     for each row of the box: the pixel just left of it AND the pixel just right of it are water?
//!        yes: every AIR pixel of the box on that row is drawn in the water's colour (the left neighbour's)
//!        no:  left alone (above the surface, beside a wall: real air)
//!   then the figure is drawn on top, where the blend puts it
//! ```
//! WHY both sides: a row with water on only one side is at the edge of the water (a wall, the shore, the surface's
//! ragged edge), where the air may be real. WHY the newest box and not the gap alone: under the figure the paint is
//! hidden anyway, so painting the whole row is the same picture with less work.
//!
//! Setting `look.swim_gap` (on); off = before fix run 15.

use sa_server::{PLAYER_H, PLAYER_W};
use sa_world::{Behaviour, Material, MaterialTable, World};

/// One air pixel of a swimmer's box to paint: world (x, y) and its colour.
pub type GapPixel = (i64, i64, [u8; 3]);

/// Is world pixel (x, y) water (any liquid)?
fn liquid(world: &World, materials: &MaterialTable, x: i64, y: i64) -> bool {
    let cell = world.get_cell(x, y);
    cell != 0 && materials.kind(cell) == Behaviour::Liquid
}

/// The air pixels of the body box with its top-left world pixel at `corner` to paint as water (see the file header),
/// each in the colour `colour` gives the water pixel just left of its row.
pub fn swim_gap(
    world: &World,
    materials: &MaterialTable,
    corner: (i64, i64),
    colour: impl Fn(i64, i64) -> [u8; 3],
) -> Vec<GapPixel> {
    let (x0, y0) = corner;
    let mut out = Vec::new();
    for y in y0..y0 + PLAYER_H {
        let (left, right) = (x0 - 1, x0 + PLAYER_W);
        if !liquid(world, materials, left, y) || !liquid(world, materials, right, y) {
            continue;
        }
        let c = colour(left, y);
        for x in x0..x0 + PLAYER_W {
            if world.get(x, y) == Material::Air {
                out.push((x, y, c));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::WorldSize;

    /// Air above row 100, water from row 100 to 199, stone below.
    fn sea() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 100..200 {
            for x in 0..w.size().width_px() {
                w.set(
                    x,
                    y,
                    if y < 200 {
                        Material::Water
                    } else {
                        Material::Stone
                    },
                );
            }
        }
        w
    }

    /// The body as the server leaves it: its box air, water all round.
    fn dig_body(w: &mut World, (x0, y0): (i64, i64)) {
        for y in y0..y0 + PLAYER_H {
            for x in x0..x0 + PLAYER_W {
                w.set(x, y, Material::Air);
            }
        }
    }

    fn blue(_: i64, _: i64) -> [u8; 3] {
        [0, 0, 255]
    }

    /// E-0085: a swimmer deep under water: every pixel of its air box is painted (220), so a figure drawn up to 4 px
    /// behind it shows water, not air, below its feet.
    #[test]
    fn a_deep_swimmers_box_is_painted_as_water() {
        let mut w = sea();
        dig_body(&mut w, (40, 150));
        let t = MaterialTable::builtin();
        let gap = swim_gap(&w, &t, (40, 150), blue);
        assert_eq!(gap.len() as i64, PLAYER_W * PLAYER_H);
        assert!(gap.iter().all(|&(_, _, c)| c == [0, 0, 255]));
    }

    /// Half out at the surface: only the rows under it are painted; the head's rows in the air stay air.
    #[test]
    fn rows_above_the_surface_stay_air() {
        let mut w = sea();
        dig_body(&mut w, (40, 90)); // rows 90..112: 10 above the surface, 12 under it
        let t = MaterialTable::builtin();
        let gap = swim_gap(&w, &t, (40, 90), blue);
        assert_eq!(gap.len() as i64, 12 * PLAYER_W);
        assert!(gap.iter().all(|&(_, y, _)| y >= 100));
    }

    /// Against a wall (stone on one side): not painted, the air there may be real.
    #[test]
    fn beside_a_wall_is_left_alone() {
        let mut w = sea();
        dig_body(&mut w, (40, 150));
        for y in 150..172 {
            w.set(39, y, Material::Stone);
        }
        let t = MaterialTable::builtin();
        assert!(swim_gap(&w, &t, (40, 150), blue).is_empty());
    }
}
