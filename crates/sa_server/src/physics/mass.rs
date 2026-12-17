//! # A piece's mass from its pixels, material by material (Spike 1 M3 C1; outside review GP-06)
//!
//! **What it's for.** Before M3 a piece's mass came from ONE averaged density spread evenly over its collider, so its
//! centre of mass was always the middle of its shape. A boat with a stone keel then balanced like a plank: as happy
//! upside down as upright. Now, with `floating.density_model` = per material (the default), a piece made of MORE
//! than one density gets its mass, centre of mass and turning inertia straight from its pixels:
//!
//! ```text
//!   each pixel: mass = its material's density × MASS_PER_DENSITY ÷ 256 px per m²   (a stone pixel 2.6 ÷ 64 kg)
//!   mass    = Σ pixel masses                                   (exactly the pixels' sum)
//!   centre  = Σ mass × pixel centre ÷ mass                      (where the heavy pixels are: low, for a keel)
//!   inertia = Σ mass × (distance from the centre)² + Σ mass × s² ÷ 6   (s = a pixel's side; its own spin)
//!   ──► Rapier: the collider's own density becomes 0 and the body gets these as "additional" mass properties
//! ```
//!
//! WHY the collider shape stays exactly as it was (density 0, not a collider per material as plan G-0024 C1 first
//! said): the mass and centre come out the same either way, but separate colliders per material would change how the
//! piece TOUCHES things (rectangles split at every material border), and a second shape per mixed block would overlap
//! the first. One shape for contacts, the pixels for mass, keeps contacts exactly as before.
//!
//! WHY a piece of one material (or of several with the same density) keeps the old way bit for bit: its mass is then
//! already its density over its shape, so nothing would be gained, and every older script's debris (dirt islands,
//! stone towers, the M5 ship's hull) keeps its exact results. Only mixed pieces (grass on dirt, a planks boat with a
//! stone keel) change: that change is the point of C1.
//!
//! A child of `physics.rs` (like `players.rs`); its hook there is one `mod` line. The callers (`crumble.rs` and its
//! children, wherever a piece's body is made or reshaped) call [`Physics::use_pixel_mass`] right after.

use super::{PX_PER_M, Physics};
use crate::piece::Bitmap;
use rapier2d::prelude::*;
use sa_world::MaterialTable;

/// A piece's mass worked out from its pixels (see the file header). Positions in the piece's own frame: px from the
/// centre of its bitmap, x right, y DOWN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelMass {
    /// kg.
    pub mass: f64,
    /// The centre of mass, px from the bitmap's centre (x right, y down).
    pub centre: (f64, f64),
    /// The turning inertia about that centre, kg·m².
    pub inertia: f64,
}

/// kg per pixel of density 1: `MASS_PER_DENSITY` (kg per m² per unit of density) over the 256 pixels in a square
/// metre (16 × 16 px).
fn kg_per_px() -> f64 {
    crate::crumble::MASS_PER_DENSITY as f64 / (PX_PER_M * PX_PER_M)
}

/// The mass of `bitmap`'s pixels, material by material, or None if every pixel has the same density (then the old
/// averaged way is already exact, so it is kept bit for bit: see the file header).
pub fn pixel_mass(table: &MaterialTable, bitmap: &Bitmap) -> Option<PixelMass> {
    let mut first: Option<f32> = None;
    let mut mixed = false;
    let (mut m, mut mx, mut my) = (0.0f64, 0.0f64, 0.0f64);
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    let centre_of = |i: usize| {
        let (lx, ly) = ((i as i64 % bitmap.w) as f64, (i as i64 / bitmap.w) as f64);
        (lx + 0.5 - hw, ly + 0.5 - hh)
    };
    for (i, &cell) in bitmap.cells.iter().enumerate().filter(|(_, c)| **c != 0) {
        let d = table.density(cell);
        mixed |= first.is_some_and(|f| f != d);
        first.get_or_insert(d);
        let pm = d as f64 * kg_per_px();
        let (x, y) = centre_of(i);
        (m, mx, my) = (m + pm, mx + pm * x, my + pm * y);
    }
    if !mixed || m <= 0.0 {
        return None;
    }
    let centre = (mx / m, my / m);
    // Each pixel's own spin: a square of side s turns with mass × s² ÷ 6 (s = 1/16 m).
    let own = 1.0 / (6.0 * PX_PER_M * PX_PER_M);
    let mut inertia = 0.0;
    for (i, &cell) in bitmap.cells.iter().enumerate().filter(|(_, c)| **c != 0) {
        let pm = table.density(cell) as f64 * kg_per_px();
        let (x, y) = centre_of(i);
        let r2 = ((x - centre.0).powi(2) + (y - centre.1).powi(2)) / (PX_PER_M * PX_PER_M);
        inertia += pm * (r2 + own);
    }
    Some(PixelMass {
        mass: m,
        centre,
        inertia,
    })
}

impl Physics {
    /// Spike 1 M3 (C1): give piece `id` (just added or reshaped with `bitmap`) its mass from its pixels, material by
    /// material, when `per_material` is on (`floating.density_model`, Spike 1) and its pixels aren't all one density
    /// (see the file header). Otherwise nothing changes: the averaged density it was built with stays.
    pub fn use_pixel_mass(
        &mut self,
        id: u32,
        bitmap: &Bitmap,
        table: &MaterialTable,
        per_material: bool,
    ) {
        if !per_material {
            return;
        }
        let Some(pm) = pixel_mass(table, bitmap) else {
            return;
        };
        let Some(&h) = self.pieces.get(&id) else {
            return;
        };
        let colliders: Vec<ColliderHandle> =
            (self.world.bodies.get(h)).map_or(Vec::new(), |rb| rb.colliders().to_vec());
        for c in colliders {
            if let Some(c) = self.world.colliders.get_mut(c) {
                c.set_density(0.0); // the shape still touches things; the pixels below carry the mass
            }
        }
        let Some(rb) = self.world.bodies.get_mut(h) else {
            return;
        };
        // Rapier's frame: metres, y UP (so the centre's y flips).
        let com = Vector::new(
            (pm.centre.0 / PX_PER_M) as f32,
            (-pm.centre.1 / PX_PER_M) as f32,
        );
        let props = MassProperties::new(com, pm.mass as f32, pm.inertia as f32);
        rb.set_additional_mass_properties(props, false);
        self.mass_stale.insert(id); // worked out again before its next weight (as a new or reshaped piece's is)
    }

    /// Spike 1 M3 (C1): put piece `id` back on the averaged way (its colliders at `density`, kg per m², and no pixel
    /// mass), when `floating.density_model` is switched to averaged while it exists.
    pub fn use_average_mass(&mut self, id: u32, density: f32) {
        let Some(&h) = self.pieces.get(&id) else {
            return;
        };
        let colliders: Vec<ColliderHandle> =
            (self.world.bodies.get(h)).map_or(Vec::new(), |rb| rb.colliders().to_vec());
        for c in colliders {
            if let Some(c) = self.world.colliders.get_mut(c) {
                c.set_density(density);
            }
        }
        if let Some(rb) = self.world.bodies.get_mut(h) {
            rb.set_additional_mass_properties(MassProperties::default(), false);
        }
        self.mass_stale.insert(id);
    }

    /// A piece's mass (kg) and its centre of mass in its own frame (px from the bitmap's centre, y down), as Rapier
    /// has them now (tests).
    #[cfg(test)]
    pub fn piece_mass_centre(&mut self, id: u32) -> Option<(f64, (f64, f64))> {
        let h = *self.pieces.get(&id)?;
        let rb = self.world.bodies.get_mut(h)?;
        rb.recompute_mass_properties_from_colliders(&self.world.colliders);
        let c = rb.mass_properties().local_mprops.local_com;
        Some((
            rb.mass() as f64,
            (c.x as f64 * PX_PER_M, -(c.y as f64) * PX_PER_M),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::Pose as PiecePose;
    use sa_world::{Material, World, WorldSize};

    /// A bitmap of whole 8 × 8 blocks, one material per letter: S stone, P planks (the `crate` material), H hull.
    fn blocks(rows: &[&str]) -> Bitmap {
        let (w, h) = (rows[0].len() as i64 * 8, rows.len() as i64 * 8);
        let mut b = Bitmap::new(w, h);
        for (by, row) in rows.iter().enumerate() {
            for (bx, letter) in row.chars().enumerate() {
                let m = match letter {
                    'S' => Material::Stone,
                    'P' => Material::Crate,
                    'H' => Material::Hull,
                    _ => continue,
                };
                for y in 0..8 {
                    for x in 0..8 {
                        b.set(bx as i64 * 8 + x, by as i64 * 8 + y, m as u8);
                    }
                }
            }
        }
        b
    }

    fn empty_physics() -> Physics {
        let w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        Physics::new(&w, &MaterialTable::builtin(), 32)
    }

    /// C1 (plan G-0024): a 3 × 1-block body, stone on the left and planks in the other two: its mass is the pixels'
    /// sum (2.6 + 0.7 + 0.7 kg = 4.0 kg) within 1%, and its centre of mass sits left of the middle by the worked-out
    /// amount, (2.6 × −8 + 0.7 × 0 + 0.7 × 8) ÷ 4.0 = −3.8 px, within 0.5 px. Fail-first: without `use_pixel_mass`
    /// the centre stays at the middle (0 px) and the mass is the averaged collider's.
    #[test]
    fn a_stone_and_planks_body_is_heavy_on_its_stone_side() {
        let table = MaterialTable::builtin();
        let b = blocks(&["SPP"]);
        let mut p = empty_physics();
        let avg = (2.6 + 0.7 + 0.7) / 3.0 * 4.0;
        let pose = PiecePose {
            x: 100.0,
            y: 100.0,
            angle: 0.0,
        };
        p.add_piece(1, &b, pose, 32, avg as f32);
        p.use_pixel_mass(1, &b, &table, true);
        let (mass, centre) = p.piece_mass_centre(1).unwrap();
        assert!((mass - 4.0).abs() < 0.04, "mass {mass:.4} kg, want 4.0");
        assert!(
            (centre.0 + 3.8).abs() < 0.5 && centre.1.abs() < 0.5,
            "centre {centre:?}, want (−3.8, 0)"
        );
    }

    /// C1: one material (the M5 tiny ship's hull) gives no pixel mass, so it keeps its averaged collider exactly;
    /// and with the averaged model a mixed piece is left alone too.
    #[test]
    fn one_material_and_the_averaged_model_keep_the_old_mass() {
        let table = MaterialTable::builtin();
        let ship = crate::ship::read_layout(&[]).unwrap().bitmap;
        assert_eq!(pixel_mass(&table, &ship), None, "the tiny ship is all hull");
        let mixed = blocks(&["SPP"]);
        let mut p = empty_physics();
        let pose = PiecePose {
            x: 100.0,
            y: 100.0,
            angle: 0.0,
        };
        p.add_piece(1, &mixed, pose, 32, 10.0);
        let before = p.piece_mass_centre(1).unwrap();
        p.use_pixel_mass(1, &mixed, &table, false);
        assert_eq!(
            p.piece_mass_centre(1).unwrap(),
            before,
            "averaged: untouched"
        );
    }

    /// The pixel sums by hand for a keel: two planks blocks over one stone block, centre 3.8 px below the middle.
    #[test]
    fn a_keel_lowers_the_centre_of_mass() {
        let table = MaterialTable::builtin();
        let pm = pixel_mass(&table, &blocks(&["P", "P", "S"])).unwrap();
        // Blocks' centres at y −8, 0, +8 (px from the middle): (0.7 × −8 + 0.7 × 0 + 2.6 × 8) ÷ 4.0 = 3.8 px down.
        // (1e-5: the materials' densities are 32-bit numbers, 0.7 isn't exact in them.)
        assert!((pm.mass - 4.0).abs() < 1e-5, "{}", pm.mass);
        assert!((pm.centre.1 - 3.8).abs() < 1e-5 && pm.centre.0.abs() < 1e-9);
        assert!(pm.inertia > 0.0);
    }
}
