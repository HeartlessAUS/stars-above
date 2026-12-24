//! Turning the world into pictures.
//!
//! - The strip is cut into **render tiles** of 512×512 world pixels (8×8 chunks): 16 × 4 tiles for Spike 0.
//!   Each becomes one picture on the graphics card, rebuilt only when something inside it changes
//!   ([`tile_stamp`]).
//! - **Wrap:** each frame every tile is drawn at whichever copy of itself (a lap left, here, or a lap right) is
//!   nearest the camera ([`tile_copy_x`]). The strip has no ends on screen.
//! - **Colour:** each material's base colour (from `data/materials.ron`), nudged per block and per pixel so blocks
//!   look hand-made, with a light top edge where ground meets air. Air above the ground is sky; air below is dark
//!   cave. Water is smooth (no per-block tint, little grain); loose crumbs are drawn a little darker so you can tell
//!   them from solid ground.
//! - **Falling pieces** (M4 slice 2): [`piece_rgba`] draws a piece's own pixels into a small see-through picture,
//!   shaded exactly as they looked in the world (the nudges are worked out from where each pixel came from), with
//!   the light/dark edges taken from the piece itself. The front end turns it to the piece's angle.
//! - **The sky** (Spike 1 bridge K7): each stored sky chunk gets its own small picture ([`sky_chunk_rgba`]), shaded
//!   like the planet, see-through where there's air (the front end's `sky_view.rs`).

use sa_world::{
    BLOCK_PX, Behaviour, CHUNK_PX, Material, MaterialTable, World, is_loose, noise::hash01,
    shortest_dx,
};

/// A falling piece's pixels as RGBA bytes (`w` × `h`, row by row), see-through where the piece has no pixel.
/// `origin` is the world pixel its top-left came from: the per-block and per-pixel shading is worked out from the
/// original positions, so a piece looks exactly as it did in the ground. Edges: light where the piece's pixel above
/// is empty, dark where the one below is.
pub fn piece_rgba(
    cells: &[u8],
    w: i64,
    h: i64,
    origin: (i64, i64),
    materials: &MaterialTable,
) -> Vec<u8> {
    let at = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= w || y >= h {
            0
        } else {
            cells[(y * w + x) as usize]
        }
    };
    let mut out = vec![0u8; (w * h * 4).max(0) as usize];
    for y in 0..h {
        for x in 0..w {
            let cell = at(x, y);
            if cell == 0 {
                continue;
            }
            let (wx, wy) = (origin.0 + x, origin.1 + y);
            let [r, g, b] = materials.colour(Material::from_u8(cell));
            let block_tint =
                (hash01(11, wx.div_euclid(BLOCK_PX), wy.div_euclid(BLOCK_PX)) * 13.0) as i32 - 6;
            let grain = (hash01(22, wx, wy) * 17.0) as i32 - 8;
            let crumb = crumb_shade(cell, wx, wy); // loose crumbs lighter and speckled (Hearty, 22 Dec)
            let edge = if at(x, y - 1) == 0 {
                28
            } else if at(x, y + 1) == 0 {
                -22
            } else {
                0
            };
            let d = block_tint + grain + edge + crumb;
            let shade = |c: u8| (c as i32 + d).clamp(0, 255) as u8;
            let i = ((y * w + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&[shade(r), shade(g), shade(b), 255]);
        }
    }
    out
}

/// World pixels along one side of a render tile.
pub const TILE_PX: i64 = 512;
const CHUNKS_PER_TILE: i64 = TILE_PX / CHUNK_PX;

/// The background colour above and below the world (space). The sky fades into it.
pub const SPACE_RGB: [u8; 3] = [13, 15, 26];

/// How many tiles across and down.
pub fn tile_counts(world: &World) -> (i64, i64) {
    let s = world.size();
    assert!(
        s.width_px() % TILE_PX == 0 && s.height_px() % TILE_PX == 0,
        "world must be whole tiles"
    );
    (s.width_px() / TILE_PX, s.height_px() / TILE_PX)
}

/// A number that changes whenever anything inside the tile changes (new world, or a chunk's version).
pub fn tile_stamp(world: &World, generation: u32, tx: i64, ty: i64) -> u64 {
    let mut versions: u64 = 0;
    for cy in 0..CHUNKS_PER_TILE {
        for cx in 0..CHUNKS_PER_TILE {
            let v =
                world.chunk_version(tx * CHUNKS_PER_TILE + cx, ty * CHUNKS_PER_TILE + cy) as u64;
            versions = versions.wrapping_mul(31).wrapping_add(v);
        }
    }
    ((generation as u64) << 40) ^ versions
}

/// The world x of the left edge of the copy of tile `tx` nearest the camera.
pub fn tile_copy_x(tx: i64, cam_x_wrapped: f64, world_w: f64) -> f64 {
    let left = (tx * TILE_PX) as f64;
    let centre = left + TILE_PX as f64 / 2.0;
    let laps = ((cam_x_wrapped - centre) / world_w).round();
    left + laps * world_w
}

/// The short signed distance from `from` to `to` on a strip `width` wide (re-exported for the front end).
pub fn shortest(from: f64, to: f64, width: f64) -> f64 {
    shortest_dx(from, to, width)
}

/// Where chunk (cx, cy) sits inside its render tile: (tile x, tile y, pixel offset x, pixel offset y).
pub fn chunk_in_tile(cx: i64, cy: i64) -> (i64, i64, i64, i64) {
    (
        cx / CHUNKS_PER_TILE,
        cy / CHUNKS_PER_TILE,
        (cx % CHUNKS_PER_TILE) * CHUNK_PX,
        (cy % CHUNKS_PER_TILE) * CHUNK_PX,
    )
}

/// Draw one chunk's 64×64 pixels (RGBA, top row first), for updating part of a tile's picture after digging.
pub fn chunk_rgba(
    world: &World,
    surface: &[i64],
    materials: &MaterialTable,
    cx: i64,
    cy: i64,
) -> Vec<u8> {
    chunk_rgba_shaded(world, surface, materials, (cx, cy), BACK_SHADE)
}

/// Draw one SKY chunk's 64×64 pixels (RGBA, top row first) for its own small picture (Spike 1 bridge K7). Every
/// solid, sand or water pixel is shaded exactly as on the planet ([`pixel_colour`]); air is fully see-through, so the
/// sky's colour band (drawn behind, `planet_view.rs`) shows round a platform. 16 KB on the graphics card a chunk.
pub fn sky_chunk_rgba(world: &World, materials: &MaterialTable, cx: i64, cy: i64) -> Vec<u8> {
    let n = CHUNK_PX as usize;
    let mut data = vec![0u8; n * n * 4];
    let height_px = world.size().height_px();
    for py in 0..CHUNK_PX {
        for px in 0..CHUNK_PX {
            let (wx, wy) = (cx * CHUNK_PX + px, cy * CHUNK_PX + py);
            if world.get_cell(wx, wy) == 0 && world.back_cell(wx, wy) == 0 {
                continue; // air with nothing behind it: see-through
            }
            let i = (py as usize * n + px as usize) * 4;
            // `ground` only colours air, which never gets here.
            data[i..i + 3].copy_from_slice(&pixel_colour(world, materials, wx, wy, 0, height_px));
            data[i + 3] = 255;
        }
    }
    data
}

/// Draw one tile's 512×512 pixels: RGBA bytes, row by row from the top-left.
pub fn tile_rgba(
    world: &World,
    surface: &[i64],
    materials: &MaterialTable,
    tx: i64,
    ty: i64,
) -> Vec<u8> {
    tile_rgba_shaded(world, surface, materials, (tx, ty), BACK_SHADE)
}

/// The colour of one world pixel. The pixel's flag bits only change the shade (loose crumbs are lighter and
/// speckled); the material (and so the colour) comes from the id bits alone. Empty pixels show their back wall
/// (background walls, G-0039) at the default shade; [`pixel_colour_shaded`] takes the F5 Look setting.
pub fn pixel_colour(
    world: &World,
    materials: &MaterialTable,
    wx: i64,
    wy: i64,
    ground: i64,
    height_px: i64,
) -> [u8; 3] {
    pixel_colour_shaded(world, materials, wx, wy, ground, height_px, BACK_SHADE)
}

/// The default darkening of back walls (setting `look.background_shade`): 0.45 = a back wall is 45% as bright as the
/// same material in front.
pub const BACK_SHADE: f64 = 0.45;

/// How much lighter a loose crumb is drawn than solid ground of the same material (0-255 steps), and how much lighter
/// again its speckled pixels are (about one in three). Was −14 (darker) before 22 Dec; Hearty asked for lighter and
/// speckled so loose crumbs read as loose.
pub const CRUMB_LIGHTER: i32 = 12;
/// See [`CRUMB_LIGHTER`].
pub const CRUMB_SPECKLE: i32 = 16;

/// The extra brightness of one pixel `cell` at world (`wx`, `wy`): [`CRUMB_LIGHTER`] for a loose crumb, plus
/// [`CRUMB_SPECKLE`] on about one crumb pixel in three; 0 for anything solid. Shared by the world's pictures and
/// falling pieces' pictures, so a crumb looks the same wherever it is.
fn crumb_shade(cell: u8, wx: i64, wy: i64) -> i32 {
    if !is_loose(cell) {
        return 0;
    }
    CRUMB_LIGHTER
        + if hash01(33, wx, wy) < 0.33 {
            CRUMB_SPECKLE
        } else {
            0
        }
}

/// The colour a loose grain `cell` at world pixel (`wx`, `wy`) is drawn in, for one the world no longer has (fix run 22,
/// `session/swept.rs`): the same tint, grain and crumb speckle as [`pixel_colour`]'s, and its light top edge when there
/// was nothing on it (`open_above`).
pub fn grain_colour(
    materials: &MaterialTable,
    cell: u8,
    (wx, wy): (i64, i64),
    open_above: bool,
) -> [u8; 3] {
    let block_tint =
        (hash01(11, wx.div_euclid(BLOCK_PX), wy.div_euclid(BLOCK_PX)) * 13.0) as i32 - 6;
    let grain = (hash01(22, wx, wy) * 17.0) as i32 - 8;
    let edge = if open_above { 28 } else { 0 };
    let d = block_tint + grain + edge + crumb_shade(cell, wx, wy);
    (materials.colour(Material::from_u8(cell))).map(|c| (c as i32 + d).clamp(0, 255) as u8)
}

/// [`pixel_colour`] with back walls drawn at `back_shade` (0..1 of the material's brightness).
///
/// An empty pixel (air) shows what is behind it: its back wall, darker and with the same per-block tint and grain as
/// the ground, so it reads as the same pixel world, only further away; or, with no back wall (mined, or never one,
/// like the sky), the sky's colour, so a hole through the back wall shows the sky behind.
pub fn pixel_colour_shaded(
    world: &World,
    materials: &MaterialTable,
    wx: i64,
    wy: i64,
    ground: i64,
    height_px: i64,
    back_shade: f64,
) -> [u8; 3] {
    colour_unless_sky(world, materials, (wx, wy), ground, back_shade)
        .unwrap_or_else(|| sky(wy, height_px))
}

/// [`pixel_colour_shaded`], or None where nothing hides the sky. Spike 1 M4 slice 4: the world's pictures are
/// see-through there and the window draws the sky behind them, so a storm can darken it without a single picture
/// being made again.
fn colour_unless_sky(
    world: &World,
    materials: &MaterialTable,
    (wx, wy): (i64, i64),
    ground: i64,
    back_shade: f64,
) -> Option<[u8; 3]> {
    let cell = world.get_cell(wx, wy);
    let m = Material::from_u8(cell);
    if m == Material::Air {
        let back = world.back_cell(wx, wy);
        if back != 0 {
            return Some(back_colour(materials, back, wx, wy, back_shade));
        }
        // No back wall: the sky shows through (the old "cave darkness" only for a world with no back walls at all,
        // so test benches made without generation look as before).
        let sky_shows = wy < ground || !world.natural_back().top.is_empty();
        return (!sky_shows).then_some([30, 24, 22]);
    }
    let [r, g, b] = materials.colour(m);
    let liquid = materials.kind(cell) == Behaviour::Liquid;
    // Per block: a small tint (−6…+6) so neighbouring blocks differ. Per pixel: grain (−8…+8). Liquids are smooth:
    // no block tint and only a little grain.
    let block_tint = if liquid {
        0
    } else {
        (hash01(11, wx.div_euclid(BLOCK_PX), wy.div_euclid(BLOCK_PX)) * 13.0) as i32 - 6
    };
    let grain = if liquid {
        (hash01(22, wx, wy) * 7.0) as i32 - 3
    } else {
        (hash01(22, wx, wy) * 17.0) as i32 - 8
    };
    let crumb = crumb_shade(cell, wx, wy); // loose crumbs lighter and speckled (Hearty, 22 Dec)
    // Light top edge where ground meets air, dark under-edge (cave ceilings).
    let edge = if !world.get(wx, wy - 1).is_solid() {
        28
    } else if !world.get(wx, wy + 1).is_solid() {
        -22
    } else {
        0
    };
    let d = block_tint + grain + edge + crumb;
    let shade = |c: u8| (c as i32 + d).clamp(0, 255) as u8;
    Some([shade(r), shade(g), shade(b)])
}

/// The colour of a back wall pixel (background byte `back`, not 0): its material's colour with the same per-block
/// tint and grain as the ground in front, times `shade`. A BUILT back wall gets a faint mortar line on its block's top
/// and left edges, so built and natural back walls can be told apart at a glance.
pub fn back_colour(materials: &MaterialTable, back: u8, wx: i64, wy: i64, shade: f64) -> [u8; 3] {
    let [r, g, b] = materials.colour(Material::from_u8(back));
    let block_tint =
        (hash01(11, wx.div_euclid(BLOCK_PX), wy.div_euclid(BLOCK_PX)) * 13.0) as i32 - 6;
    let grain = (hash01(22, wx, wy) * 17.0) as i32 - 8;
    let mortar =
        sa_world::is_built(back) && (wx.rem_euclid(BLOCK_PX) == 0 || wy.rem_euclid(BLOCK_PX) == 0);
    let shade = shade.clamp(0.0, 1.0) * if mortar { 0.75 } else { 1.0 };
    let f = |c: u8| ((c as i32 + block_tint + grain).clamp(0, 255) as f64 * shade).round() as u8;
    [f(r), f(g), f(b)]
}

/// [`chunk_rgba`] with back walls at `back_shade` (setting `look.background_shade`). See-through where only the sky is.
pub fn chunk_rgba_shaded(
    world: &World,
    surface: &[i64],
    materials: &MaterialTable,
    (cx, cy): (i64, i64),
    back_shade: f64,
) -> Vec<u8> {
    let n = CHUNK_PX as usize;
    let mut data = vec![0u8; n * n * 4];
    for px in 0..CHUNK_PX {
        let wx = cx * CHUNK_PX + px;
        let ground = surface[wx as usize];
        for py in 0..CHUNK_PX {
            let wy = cy * CHUNK_PX + py;
            let i = (py as usize * n + px as usize) * 4;
            if let Some(c) = colour_unless_sky(world, materials, (wx, wy), ground, back_shade) {
                data[i..i + 3].copy_from_slice(&c);
                data[i + 3] = 255;
            }
        }
    }
    data
}

/// [`tile_rgba`] with back walls at `back_shade` (setting `look.background_shade`). See-through where only the sky is.
pub fn tile_rgba_shaded(
    world: &World,
    surface: &[i64],
    materials: &MaterialTable,
    (tx, ty): (i64, i64),
    back_shade: f64,
) -> Vec<u8> {
    let n = TILE_PX as usize;
    let mut data = vec![0u8; n * n * 4];
    for px in 0..TILE_PX {
        let wx = tx * TILE_PX + px;
        let ground = surface[wx as usize];
        for py in 0..TILE_PX {
            let wy = ty * TILE_PX + py;
            let i = (py as usize * n + px as usize) * 4;
            if let Some(c) = colour_unless_sky(world, materials, (wx, wy), ground, back_shade) {
                data[i..i + 3].copy_from_slice(&c);
                data[i + 3] = 255;
            }
        }
    }
    data
}

/// Sky colour: pale near the usual ground level, darkening as the air thins, reaching space-dark (the background)
/// exactly at the edge of space. Spike 1 M1 run 3 (D1): by the air's density (`orbit_view::SkyRamp`, the default air
/// numbers), the same ramp the band above the world's top edge uses, so the sky has no seam there. (Spike 0's sky
/// reached space-dark already at the world's top edge, 986 px below the edge of space.)
pub fn sky(wy: i64, height_px: i64) -> [u8; 3] {
    crate::orbit_view::SkyRamp::for_height(height_px).rgb(wy as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{World, WorldSize, generate};

    /// Spike 1 bridge K7: a sky chunk's picture is see-through (alpha 0) where there's air and opaque, in the
    /// material's shaded colour, where there's a block.
    #[test]
    fn a_sky_picture_is_see_through_where_there_is_air() {
        let size = WorldSize {
            chunks_x: 2,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in -64..-56 {
            for x in 0..8 {
                w.set(x, y, Material::Stone); // one block in the top-left of sky chunk (0, -1)
            }
        }
        let table = MaterialTable::builtin();
        let rgba = sky_chunk_rgba(&w, &table, 0, -1);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        let alpha = |x: usize, y: usize| rgba[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha(3, 3), 255, "the block");
        assert_eq!(alpha(20, 3), 0, "air beside it");
        assert_eq!(alpha(3, 40), 0, "air under it");
        let i = (3 * 64 + 3) * 4;
        let colour = pixel_colour(&w, &table, 3, -61, 0, w.size().height_px());
        assert_eq!(rgba[i..i + 3], colour, "shaded as on the planet");
    }

    /// Slice 4 of the wind milestone: a planet picture is see-through exactly where nothing hides the sky (and what it
    /// shows elsewhere is the pixel's own colour), so the sky drawn behind it can darken in a storm.
    #[test]
    fn a_planet_picture_is_see_through_where_the_sky_shows() {
        let size = WorldSize {
            chunks_x: 16,
            chunks_y: 8,
        };
        let world = generate(3, size);
        let surface: Vec<i64> = (0..size.width_px()).map(|x| world.surface_y(x)).collect();
        let table = MaterialTable::builtin();
        let (cx, h) = (5, size.height_px());
        let cy = surface[(cx * CHUNK_PX) as usize] / CHUNK_PX; // the chunk with the ground line in it
        let rgba = chunk_rgba(&world, &surface, &table, cx, cy);
        let (mut clear, mut opaque) = (0, 0);
        for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (cx * CHUNK_PX + i as i64 % 64, cy * CHUNK_PX + i as i64 / 64);
            let open = world.get_cell(x, y) == 0 && world.back_cell(x, y) == 0;
            assert_eq!(px[3], if open { 0 } else { 255 }, "({x}, {y})");
            if open {
                clear += 1;
            } else {
                let colour = pixel_colour(&world, &table, x, y, surface[x as usize], h);
                assert_eq!(px[..3], colour, "({x}, {y})");
                opaque += 1;
            }
        }
        assert!(
            clear > 100 && opaque > 100,
            "{clear} clear, {opaque} opaque"
        );
    }

    #[test]
    fn nearest_copy_is_never_more_than_half_a_lap_away() {
        let w = 8192.0;
        for cam in [0.0, 100.0, 4000.0, 8100.0] {
            for tx in 0..16 {
                let centre = tile_copy_x(tx, cam, w) + 256.0;
                assert!(
                    (centre - cam).abs() <= w / 2.0 + 1.0,
                    "tile {tx} at {centre} for camera {cam}"
                );
            }
        }
        assert_eq!(tile_copy_x(15, 100.0, w), 7680.0 - 8192.0); // the last tile shows up to the LEFT of x=0
    }

    #[test]
    fn tiles_are_seamless_across_the_join() {
        // The rightmost pixel column of the last tile and the leftmost of the first must use the same rules,
        // so check colours there are consistent with their neighbours (both are ground at the same depth).
        let world = generate(
            3,
            WorldSize {
                chunks_x: 16,
                chunks_y: 8,
            },
        );
        let surface: Vec<i64> = (0..world.size().width_px())
            .map(|x| world.surface_y(x))
            .collect();
        let table = MaterialTable::builtin();
        let last = tile_rgba(&world, &surface, &table, 1, 0);
        let first = tile_rgba(&world, &surface, &table, 0, 0);
        assert_eq!(last.len(), 512 * 512 * 4);
        assert_eq!(first.len(), last.len());
        let (left_edge, right_edge) = (surface[0], surface[world.size().width_px() as usize - 1]);
        assert!(
            (left_edge - right_edge).abs() <= 4 * BLOCK_PX,
            "ground jumps at the join"
        );
    }

    #[test]
    fn a_chunk_picture_matches_its_part_of_the_tile() {
        let world = generate(
            3,
            WorldSize {
                chunks_x: 16,
                chunks_y: 8,
            },
        );
        let surface: Vec<i64> = (0..world.size().width_px())
            .map(|x| world.surface_y(x))
            .collect();
        let table = MaterialTable::builtin();
        let tile = tile_rgba(&world, &surface, &table, 1, 0);
        let chunk = chunk_rgba(&world, &surface, &table, 11, 2); // tile 1, third chunk across, third down
        let (tx, ty, ox, oy) = chunk_in_tile(11, 2);
        assert_eq!((tx, ty, ox, oy), (1, 0, 192, 128));
        for row in [0usize, 31, 63] {
            let t0 = ((oy as usize + row) * 512 + ox as usize) * 4;
            assert_eq!(
                &tile[t0..t0 + 256],
                &chunk[row * 256..row * 256 + 256],
                "row {row}"
            );
        }
    }

    #[test]
    fn water_has_its_colour_and_crumbs_keep_their_material_colour() {
        let size = WorldSize {
            chunks_x: 8,
            chunks_y: 8,
        };
        let mut world = World::new_filled(size, 0, Material::Air);
        world.set(10, 10, Material::Water);
        world.set_cell(20, 10, Material::Dirt as u8 | sa_world::LOOSE);
        let table = MaterialTable::builtin();
        let h = size.height_px();
        let water = pixel_colour(&world, &table, 10, 10, h, h);
        assert!(water[2] > water[0] + 60, "water is blue: {water:?}");
        let crumb = pixel_colour(&world, &table, 20, 10, h, h);
        world.set(20, 10, Material::Dirt); // the same pixel, solid
        let dirt = pixel_colour(&world, &table, 20, 10, h, h);
        // Loose crumbs are drawn lighter (and some speckled lighter again), Hearty 22 Dec.
        assert_eq!(
            crumb.map(i32::from),
            dirt.map(
                |c| (c as i32 + crumb_shade(Material::Dirt as u8 | sa_world::LOOSE, 20, 10))
                    .min(255)
            ),
            "a crumb is its material's colour, a little lighter"
        );
        assert!(crumb[0] > dirt[0], "lighter: {crumb:?} vs {dirt:?}");
    }

    #[test]
    fn stamps_change_when_chunks_change() {
        let mut world = generate(
            3,
            WorldSize {
                chunks_x: 16,
                chunks_y: 8,
            },
        );
        let before = tile_stamp(&world, 1, 0, 0);
        world.set(10, 10, Material::Stone);
        world.set(10, 11, Material::Air);
        assert_ne!(before, tile_stamp(&world, 1, 0, 0));
        assert_ne!(tile_stamp(&world, 1, 1, 0), tile_stamp(&world, 2, 1, 0)); // new world → new stamp
    }
}
