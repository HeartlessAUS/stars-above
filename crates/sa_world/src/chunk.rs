//! A chunk: a 64×64 square of material pixels, plus a change counter.
//!
//! Each pixel is one byte: the material id plus two flag bits (loose crumb / fixed powder, see material.rs).
//! [`Chunk::get`] gives just the material; [`Chunk::get_cell`] / [`Chunk::set_cell`] see the whole byte.

use crate::material::Material;

/// Pixels along one side of a chunk, as a `usize` for indexing.
pub const CHUNK: usize = 64;

/// One chunk. `version` goes up every time a pixel really changes, so a front end can rebuild its picture of
/// this chunk only when needed ("dirty tracking").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Row by row from the top-left: index = y * 64 + x. One byte per pixel: a [`Material`] id plus flags.
    cells: Box<[u8]>,
    version: u32,
}

impl Chunk {
    /// A chunk filled with one material.
    pub fn filled(m: Material) -> Chunk {
        Chunk {
            cells: vec![m as u8; CHUNK * CHUNK].into_boxed_slice(),
            version: 0,
        }
    }

    /// The material at local position (x, y), each 0..64 (flag bits ignored).
    pub fn get(&self, x: usize, y: usize) -> Material {
        Material::from_u8(self.cells[y * CHUNK + x])
    }

    /// The whole byte at local position (x, y): material id plus the loose/fixed flags.
    pub fn get_cell(&self, x: usize, y: usize) -> u8 {
        self.cells[y * CHUNK + x]
    }

    /// Change one pixel to a plain material (no flags). Returns true if it actually changed (and bumps the version).
    pub fn set(&mut self, x: usize, y: usize, m: Material) -> bool {
        self.set_cell(x, y, m as u8)
    }

    /// Change one pixel's whole byte (material id plus flags). Returns true if it actually changed.
    pub fn set_cell(&mut self, x: usize, y: usize, cell: u8) -> bool {
        self.swap_cell(x, y, cell) != cell
    }

    /// Change one pixel's whole byte and hand back the byte that was there before (equal to `cell` = nothing
    /// changed, and the version stays put). WHY return the old byte: the world keeps a running count of every
    /// material (Spike 1 M0, "nothing made or lost"), and it needs to know what a write replaced without reading
    /// the pixel twice on the sand simulation's hottest path.
    pub fn swap_cell(&mut self, x: usize, y: usize, cell: u8) -> u8 {
        let here = &mut self.cells[y * CHUNK + x];
        let old = *here;
        if old != cell {
            *here = cell;
            self.version = self.version.wrapping_add(1);
        }
        old
    }

    /// How many real changes this chunk has had.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The raw bytes (for messages, fingerprints, and saving in M6).
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// Replace every pixel at once (a chunk received from the server). Bumps the version if anything differs.
    /// Returns false if `cells` isn't exactly 64×64 bytes (nothing changes).
    pub fn replace_cells(&mut self, cells: &[u8]) -> bool {
        if cells.len() != CHUNK * CHUNK {
            return false;
        }
        if *self.cells != *cells {
            self.cells.copy_from_slice(cells);
            self.version = self.version.wrapping_add(1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_counts_only_real_changes() {
        let mut c = Chunk::filled(Material::Stone);
        assert!(!c.set(3, 4, Material::Stone)); // same material: no change
        assert_eq!(c.version(), 0);
        assert!(c.set(3, 4, Material::Air));
        assert_eq!(c.get(3, 4), Material::Air);
        assert_eq!(c.get(4, 3), Material::Stone);
        assert_eq!(c.version(), 1);
    }

    #[test]
    fn replacing_cells_bumps_the_version_only_when_different() {
        let mut a = Chunk::filled(Material::Stone);
        let b = Chunk::filled(Material::Dirt);
        assert!(a.replace_cells(b.cells()));
        assert_eq!((a.get(0, 0), a.version()), (Material::Dirt, 1));
        assert!(a.replace_cells(b.cells()));
        assert_eq!(a.version(), 1); // identical: no change
        assert!(!a.replace_cells(&[0u8; 10])); // wrong size: refused
    }

    #[test]
    fn cells_keep_their_flags_and_get_ignores_them() {
        let mut c = Chunk::filled(Material::Air);
        let loose_dirt = Material::Dirt as u8 | crate::material::LOOSE;
        assert!(c.set_cell(1, 2, loose_dirt));
        assert_eq!(c.get_cell(1, 2), loose_dirt);
        assert_eq!(c.get(1, 2), Material::Dirt);
        assert!(
            c.set(1, 2, Material::Dirt),
            "clearing the flag is a real change"
        );
        assert_eq!(c.get_cell(1, 2), Material::Dirt as u8);
    }
}
