//! What one pixel of the world is made of.
//!
//! Stored as **one byte per pixel**, so a 64×64 chunk is 4 KB. The byte holds (M3 plan, G-0012):
//! - bits 0–5: the material id (the number after each name below; room for 64 materials);
//! - bit 7 [`LOOSE`]: a *crumb* of a normally solid material, so it falls like sand (crumbs, I-0059);
//! - bit 6 [`FIXED`]: a powder that stays put (placed sand while the "placed sand falls" switch is off);
//! - both bits together, [`HELD`]: generated sand that holds like rock until something changes near it (Hearty's
//!   Q-0019 answer, I-0067 option 2). Not a crumb: [`is_loose`] says no.
//!
//! [`Material::from_u8`] ignores the flag bits, so code that only asks "what material is here?" never sees them.
//! The numbers that describe each material (how it moves, how heavy it is, its colour…) live in
//! `data/materials.ron`, read by [`crate::MaterialTable`]; the built-in colours below are the fallback.

/// Flag bit: this pixel is a loose crumb of a normally solid material, so it falls like sand.
pub const LOOSE: u8 = 0x80;
/// Flag bit: this pixel is a powder (sand, gravel) that must stay put, e.g. sand placed while "placed sand falls"
/// is switched off.
pub const FIXED: u8 = 0x40;
/// Both flag bits: generated sand, held in place like rock until a change happens near it (then the server clears
/// both bits and it falls like any sand). Hearty's Q-0019 answer: "fixed until disturbed".
///
/// WHY its own marker and not plain [`FIXED`]: FIXED sand is placed sand that stays put for good (Q-0014 C) and
/// the test benches' sand walls (scenario `fixed: true`). If disturbing cleared FIXED, digging or vacuuming next to
/// a bench wall would bring it down, and those scripts would test something else. LOOSE + FIXED was unused (a crumb
/// that can't move means nothing), the material table already treats any FIXED byte as staying put, saves and the
/// network carry the byte as it is, and no new material id is needed (pixel counts per material don't change).
pub const HELD: u8 = FIXED | LOOSE;
/// The bits of a cell byte that hold the material id.
pub const ID_MASK: u8 = 0x3F;

/// A material. The number after each name is the byte stored in chunks. **Never reorder**: saves depend on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Material {
    /// Empty space (sky, caves).
    #[default]
    Air = 0,
    Grass = 1,
    Dirt = 2,
    Stone = 3,
    /// A powder: falls and piles up (M3).
    Sand = 4,
    /// The planet's unbreakable core: the "anchored ground" that holds structures up (M4).
    Bedrock = 5,
    /// A liquid (M3): falls, spreads sideways and levels out. You can walk (and swim) through it.
    Water = 6,
    /// A powder, heavier than sand (M3).
    Gravel = 7,
    /// A ship's metal hull (M5, G-0019). Only ever inside a ship's own pixel picture: ships never settle back into
    /// the world, so a hull pixel is never in the grid (if one ever were, it would behave like rock).
    Hull = 8,
    /// A wooden crate's planks (M5): the loose crate that tumbles in a ship's hold. Like the hull, it lives in its
    /// own pixel picture and never settles into the world.
    Crate = 9,
}

impl Material {
    /// Every material, in byte order.
    pub const ALL: [Material; 10] = [
        Material::Air,
        Material::Grass,
        Material::Dirt,
        Material::Stone,
        Material::Sand,
        Material::Bedrock,
        Material::Water,
        Material::Gravel,
        Material::Hull,
        Material::Crate,
    ];

    /// Turn a stored byte back into a material. The flag bits ([`LOOSE`], [`FIXED`]) are ignored. Unknown ids
    /// become air rather than crashing.
    pub fn from_u8(v: u8) -> Material {
        Material::ALL
            .get((v & ID_MASK) as usize)
            .copied()
            .unwrap_or(Material::Air)
    }

    /// The material with this name (as in [`Material::name`]), if there is one.
    pub fn from_name(name: &str) -> Option<Material> {
        Material::ALL.iter().copied().find(|m| m.name() == name)
    }

    /// The name shown to players, in logs and in data files.
    pub fn name(self) -> &'static str {
        match self {
            Material::Air => "air",
            Material::Grass => "grass",
            Material::Dirt => "dirt",
            Material::Stone => "stone",
            Material::Sand => "sand",
            Material::Bedrock => "bedrock",
            Material::Water => "water",
            Material::Gravel => "gravel",
            Material::Hull => "hull",
            Material::Crate => "crate",
        }
    }

    /// The built-in base colour (red, green, blue). The game uses the colour from `data/materials.ron`
    /// ([`crate::MaterialTable`]); this is the fallback when that file is missing or broken.
    pub fn base_rgb(self) -> [u8; 3] {
        match self {
            Material::Air => [0, 0, 0],
            Material::Grass => [86, 160, 70],
            Material::Dirt => [128, 88, 56],
            Material::Stone => [118, 118, 126],
            Material::Sand => [212, 190, 120],
            Material::Bedrock => [48, 44, 52],
            Material::Water => [52, 112, 200],
            Material::Gravel => [140, 134, 128],
            Material::Hull => [150, 160, 174], // metal grey, a little blue so it stands out from stone
            Material::Crate => [156, 108, 60], // wood brown
        }
    }

    /// Does it block movement (can you stand on it)? Air and water don't: you walk and swim through water.
    pub fn is_solid(self) -> bool {
        !matches!(self, Material::Air | Material::Water)
    }

    /// Can a player dig it? (Bedrock never breaks; air and water have nothing to dig.)
    pub fn is_breakable(self) -> bool {
        !matches!(self, Material::Air | Material::Bedrock | Material::Water)
    }
}

/// Is this cell byte a loose crumb? (Not [`HELD`] sand, which carries the LOOSE bit too but stays put.)
pub fn is_loose(cell: u8) -> bool {
    cell & HELD == LOOSE
}

/// Is this cell byte a powder that's been fixed in place? (Held generated sand is too, until it's disturbed.)
pub fn is_fixed(cell: u8) -> bool {
    cell & FIXED != 0
}

/// Is this cell byte generated sand that's still held in place ([`HELD`])?
pub fn is_held(cell: u8) -> bool {
    cell & HELD == HELD
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spike 1 bridge E2 (outside review P-09): material ids are frozen. Chunks, saves and the network store the
    /// byte; data files (`materials.ron`, driftmail) use the name. Inserting, reordering or renaming a material would
    /// turn every saved world's stone into something else, so the committed list below may only grow at the end.
    #[test]
    fn material_ids_are_frozen() {
        const FROZEN: [(u8, &str, &str); 10] = [
            (0, "Air", "air"),
            (1, "Grass", "grass"),
            (2, "Dirt", "dirt"),
            (3, "Stone", "stone"),
            (4, "Sand", "sand"),
            (5, "Bedrock", "bedrock"),
            (6, "Water", "water"),
            (7, "Gravel", "gravel"),
            (8, "Hull", "hull"),
            (9, "Crate", "crate"),
        ];
        for (i, (byte, debug, name)) in FROZEN.iter().enumerate() {
            let m = *Material::ALL.get(i).expect("a material was removed");
            assert_eq!(
                (m as u8, format!("{m:?}").as_str(), m.name()),
                (*byte, *debug, *name),
                "material {i}: only append new materials (never insert, reorder or rename)"
            );
        }
        for (i, m) in Material::ALL.iter().enumerate().skip(FROZEN.len()) {
            assert_eq!(*m as usize, i, "a new material goes at the end");
        }
    }

    #[test]
    fn bytes_round_trip_and_unknown_bytes_are_air() {
        for m in Material::ALL {
            assert_eq!(Material::from_u8(m as u8), m);
        }
        // Id 63 (the highest the id bits hold) is no material. (This used 200 = id 8 with both flag bits, until M5
        // made id 8 the ship's hull.)
        assert_eq!(Material::from_u8(ID_MASK), Material::Air);
    }

    #[test]
    fn bedrock_is_solid_but_unbreakable() {
        assert!(Material::Bedrock.is_solid() && !Material::Bedrock.is_breakable());
        assert!(Material::Stone.is_breakable() && !Material::Air.is_solid());
    }

    #[test]
    fn flag_bits_never_change_the_material() {
        for m in Material::ALL {
            for flags in [0, LOOSE, FIXED, LOOSE | FIXED] {
                assert_eq!(
                    Material::from_u8(m as u8 | flags),
                    m,
                    "{m:?} with {flags:#x}"
                );
            }
        }
        assert!(is_loose(Material::Dirt as u8 | LOOSE) && !is_loose(Material::Dirt as u8));
        assert!(is_fixed(Material::Sand as u8 | FIXED) && !is_fixed(Material::Sand as u8));
        // Held generated sand (Q-0019): stays put like fixed sand, and is never counted as a crumb.
        let held = Material::Sand as u8 | HELD;
        assert!(is_held(held) && is_fixed(held) && !is_loose(held));
        assert!(!is_held(Material::Sand as u8 | FIXED) && !is_held(Material::Dirt as u8 | LOOSE));
    }

    #[test]
    fn water_is_neither_solid_nor_diggable_and_names_round_trip() {
        assert!(!Material::Water.is_solid() && !Material::Water.is_breakable());
        assert!(Material::Gravel.is_solid() && Material::Gravel.is_breakable());
        for m in Material::ALL {
            assert_eq!(Material::from_name(m.name()), Some(m));
        }
        assert_eq!(Material::from_name("cheese"), None);
    }
}
