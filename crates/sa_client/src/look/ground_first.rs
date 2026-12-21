//! # Ground first: blocks are drawn over moving water (fix run 4, plan G-0034, issue E-0012)
//!
//! **What it's for.** Hearty's report E-0012: "low splashing water/waves can hide ground pixels as it waves past,
//! blocks should take priority". The world's pixels are drawn first (the tile pictures), then the looks-only water
//! on top of them: surface waves (`apps/mq_client/src/water_view.rs`) and flying splash drops
//! (`particle_view.rs`). Two of those painted over ground:
//!
//! ```text
//!   trough (−h): background colour over the top h pixels of the column ── water only 1–2 px deep on the beach:
//!                the rest of the rectangle covered the stone under it      → [trough_px] stops at the first non-water
//!   crest (+h):  water colour h px above the surface ── under a ledge the crest covered the ledge's bottom pixels
//!                                                                           → [crest_px] stops at the first non-air
//!   splash drop: one pixel of water drawn wherever it is ── a drop drawn on a ground pixel covered it
//!                                                                           → [drop_shows] hides it there
//! ```
//!
//! Hearty's rule, as code: a looks-only water pixel is drawn only where the world has nothing solid. Pieces and ships
//! (not in the grid) are drawn after the waves and drops instead, so they cover them too (`main.rs`'s draw order).
//! Drawing only: the world, the springs and the particles themselves are unchanged.

use sa_world::Material;

/// How many pixels of a crest `h` px tall (h > 0) standing on the surface pixel at row `y` may be drawn: the run of
/// air straight above the surface, at most `h`. `cell(row)` is the world's material in that column.
pub fn crest_px(h: i64, y: i64, cell: impl Fn(i64) -> Material) -> i64 {
    (1..=h.max(0))
        .take_while(|k| cell(y - k) == Material::Air)
        .count() as i64
}

/// How many pixels of a trough `depth` px deep (depth > 0; the spring's height is −depth) may be painted from the
/// surface pixel at row `y` down: the run of water from the surface, at most `depth`.
pub fn trough_px(depth: i64, y: i64, cell: impl Fn(i64) -> Material) -> i64 {
    (0..depth.max(0))
        .take_while(|k| cell(y + k) == Material::Water)
        .count() as i64
}

/// Is a flying drop drawn where the world has `here`? Not on anything solid (ground and blocks take priority).
pub fn drop_shows(here: Material) -> bool {
    !here.is_solid()
}

/// The moving things the window draws over the world's tile pictures, in the order they are drawn (later covers
/// earlier). `main.rs` draws by walking [`MOVING_LAYERS`], so the order is data the tests below can check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Flying pixel particles (splash drops, chips, crumbs).
    Particles,
    /// Surface waves (crests and troughs).
    Waves,
    /// Pieces and ships' pictures.
    Pieces,
    /// What's fixed to a ship: seats and thruster flames.
    ShipParts,
    /// A hot ship's re-entry glow.
    Glow,
    /// Other players, then our player (on top of everything moving).
    Others,
    Player,
}

/// The draw order (fix run 4, E-0012): the looks-only water first, so pieces and ships (blocks too) cover it; before
/// the fix particles and waves came after the pieces and painted over hulls.
pub const MOVING_LAYERS: [Layer; 7] = [
    Layer::Particles,
    Layer::Waves,
    Layer::Pieces,
    Layer::ShipParts,
    Layer::Glow,
    Layer::Others,
    Layer::Player,
];

#[cfg(test)]
mod tests {
    use super::*;
    use Material::{Air, Stone, Water};

    /// A column from row 0 down: `rows[i]` is row i.
    fn column(rows: &[Material]) -> impl Fn(i64) -> Material + '_ {
        |y| {
            usize::try_from(y)
                .ok()
                .and_then(|i| rows.get(i).copied())
                .unwrap_or(Stone)
        }
    }

    /// E-0012's beach: water 2 px deep on stone. A 5 px trough used to paint 3 px of sky over the stone; now only the
    /// 2 water pixels.
    #[test]
    fn a_trough_on_a_shallow_beach_never_paints_over_the_stone() {
        let rows = [Air, Air, Water, Water, Stone, Stone, Stone, Stone];
        assert_eq!(trough_px(5, 2, column(&rows)), 2);
        assert_eq!(trough_px(1, 2, column(&rows)), 1);
        assert_eq!(trough_px(0, 2, column(&rows)), 0);
        // Deep water: the whole trough shows, as before.
        let deep = [Air, Water, Water, Water, Water, Water, Water, Stone];
        assert_eq!(trough_px(4, 1, column(&deep)), 4);
    }

    /// A crest under a ledge stops below it; in open air it's as tall as the spring says.
    #[test]
    fn a_crest_never_covers_ground_above_it() {
        let under_ledge = [Stone, Stone, Air, Air, Water, Water];
        assert_eq!(crest_px(5, 4, column(&under_ledge)), 2);
        let open = [Air, Air, Air, Air, Air, Air, Air, Air, Water];
        assert_eq!(crest_px(3, 8, column(&open)), 3);
        assert_eq!(crest_px(-2, 8, column(&open)), 0); // a trough isn't a crest
        // A crest beside another crest's water (a wave running over water) stops there too: never water over water.
        let over_water = [Air, Water, Air, Water];
        assert_eq!(crest_px(3, 3, column(&over_water)), 1);
    }

    #[test]
    fn drops_show_in_air_and_water_but_not_on_ground() {
        assert!(drop_shows(Air));
        assert!(drop_shows(Water));
        for m in [Stone, Material::Dirt, Material::Sand, Material::Grass] {
            assert!(!drop_shows(m), "{m:?}");
        }
    }

    /// Hearty's rule in the draw order: pieces, ships and what's fixed to them are drawn after (over) the moving
    /// water; players last; each layer once.
    #[test]
    fn blocks_and_ships_are_drawn_over_waves_and_drops() {
        let at = |l: Layer| MOVING_LAYERS.iter().position(|x| *x == l).expect("drawn");
        for water in [Layer::Particles, Layer::Waves] {
            for solid in [Layer::Pieces, Layer::ShipParts] {
                assert!(at(water) < at(solid), "{water:?} must be under {solid:?}");
            }
        }
        assert!(at(Layer::Pieces) < at(Layer::ShipParts)); // seats sit on the hull
        assert_eq!(MOVING_LAYERS.last(), Some(&Layer::Player));
        for l in MOVING_LAYERS {
            assert_eq!(
                MOVING_LAYERS.iter().filter(|x| **x == l).count(),
                1,
                "{l:?}"
            );
        }
    }
}
