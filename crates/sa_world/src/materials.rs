//! The **material table**: the numbers that describe each material, read from `data/materials.ron` (moddable).
//!
//! For every material: how it moves ([`Behaviour`]: static, powder or liquid), how heavy it is (`density`: a
//! heavier powder sinks through a lighter liquid, so sand sinks in water), how fast it's mined (`mining_speed`, a
//! multiplier: answers I-0046 Q2), its colour, whether its crumbs fade away (`crumbs_fade`), and how dense it looks
//! to the planet scanner later (`scan_density`, I-0031).
//!
//! **Safe by design:** the built-in table ([`MaterialTable::builtin`]) is compiled in. A missing or broken file
//! falls back to it with a warning instead of crashing, and a material left out of the file keeps its built-in
//! numbers. New materials can't be *added* through the file yet (ids live in code, `material.rs`); only their
//! properties change. Air always stays empty and bedrock always stays put, whatever the file says.

use crate::material::{FIXED, ID_MASK, LOOSE, Material};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// How a material moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Behaviour {
    /// Stays where it is (dirt, stone): only mining or building changes it.
    #[default]
    Static,
    /// Falls and piles up (sand, gravel, and crumbs of any solid material).
    Powder,
    /// Falls, spreads sideways and levels out (water).
    Liquid,
}

/// The numbers for one material (one entry in `data/materials.ron`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialProps {
    /// Static, Powder or Liquid.
    pub behaviour: Behaviour,
    /// Heavier sinks through lighter: a powder swaps places with a lighter liquid below it. Water is 1.0.
    pub density: f32,
    /// Mining speed multiplier: 1.0 = the normal speed (F5 "mine"), 0.5 = takes twice as long.
    pub mining_speed: f64,
    /// Base colour (red, green, blue); the picture adds a little per-block and per-pixel variation.
    pub colour: (u8, u8, u8),
    /// Do crumbs of this material fade away when they don't pack into a block? (Sand is meant to be loose: no.)
    pub crumbs_fade: bool,
    /// How dense it looks to the planet scanner (I-0031, not used yet).
    pub scan_density: f32,
}

/// The built-in numbers for one material (also what a fresh `data/materials.ron` contains).
fn builtin_props(m: Material) -> MaterialProps {
    let [r, g, b] = m.base_rgb();
    let (behaviour, density, mining_speed, crumbs_fade, scan_density) = match m {
        Material::Air => (Behaviour::Static, 0.0, 1.0, false, 0.0),
        Material::Grass => (Behaviour::Static, 1.4, 1.0, true, 1.4),
        Material::Dirt => (Behaviour::Static, 1.5, 1.0, true, 1.5),
        Material::Stone => (Behaviour::Static, 2.6, 0.7, true, 2.6),
        Material::Sand => (Behaviour::Powder, 1.6, 1.5, false, 1.6),
        Material::Bedrock => (Behaviour::Static, 3.0, 0.0, false, 3.0),
        Material::Water => (Behaviour::Liquid, 1.0, 1.0, false, 1.0),
        Material::Gravel => (Behaviour::Powder, 2.0, 1.2, false, 2.0),
        // M5 (G-0019): a ship's hull and a crate's planks. They only live inside ship and crate pictures, so only
        // the density matters today (it sets their mass: a light alloy hull, a crate lighter than water).
        Material::Hull => (Behaviour::Static, 2.0, 0.5, false, 2.0),
        Material::Crate => (Behaviour::Static, 0.7, 1.0, true, 0.7),
    };
    MaterialProps {
        behaviour,
        density,
        mining_speed,
        colour: (r, g, b),
        crumbs_fade,
        scan_density,
    }
}

/// The whole table, plus quick lookups by pixel byte for the simulation.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialTable {
    /// Index = material id.
    props: Vec<MaterialProps>,
    /// How each possible pixel BYTE moves, flags included (a loose crumb of dirt is a powder; fixed sand is static).
    /// Worked out once, because the simulation asks this for every pixel it looks at.
    kinds: [Behaviour; 256],
    /// Density of each possible pixel byte.
    densities: [f32; 256],
}

/// The file's shape: `(materials: { "sand": (behaviour: Powder, ...), ... })`.
#[derive(Deserialize)]
struct MaterialsFile {
    materials: BTreeMap<String, MaterialProps>,
}

impl MaterialTable {
    /// The compiled-in table (used when `data/materials.ron` is missing or broken).
    pub fn builtin() -> MaterialTable {
        MaterialTable::from_props(Material::ALL.iter().map(|m| builtin_props(*m)).collect())
    }

    fn from_props(props: Vec<MaterialProps>) -> MaterialTable {
        let mut t = MaterialTable {
            props,
            kinds: [Behaviour::Static; 256],
            densities: [0.0; 256],
        };
        for byte in 0..=255u8 {
            let p = *t.get(Material::from_u8(byte));
            t.densities[byte as usize] = p.density;
            // Air (even with stray flag bits) never moves itself, and FIXED powder stays put.
            t.kinds[byte as usize] = if byte & ID_MASK == 0 || byte & FIXED != 0 {
                Behaviour::Static
            } else if byte & LOOSE != 0 && p.behaviour == Behaviour::Static {
                Behaviour::Powder // a crumb of a solid material falls like sand
            } else {
                p.behaviour
            };
        }
        t
    }

    /// Read a table from the text of a materials file. Materials missing from the file keep their built-in
    /// numbers. Returns the table and any warnings (unknown names, rules that were overridden).
    pub fn parse(text: &str) -> Result<(MaterialTable, Vec<String>), String> {
        let file: MaterialsFile =
            ron::from_str(text).map_err(|e| format!("materials file couldn't be read: {e}"))?;
        let mut props: Vec<MaterialProps> =
            Material::ALL.iter().map(|m| builtin_props(*m)).collect();
        let mut warnings = Vec::new();
        for (name, p) in file.materials {
            let Some(m) = Material::from_name(&name) else {
                warnings.push(format!(
                    "materials: '{name}' isn't a material (new materials can't be added from the file yet)"
                ));
                continue;
            };
            let mut p = p;
            if m == Material::Air && p.behaviour != Behaviour::Static {
                warnings.push("materials: air always stays empty (behaviour ignored)".into());
                p.behaviour = Behaviour::Static;
            }
            if m == Material::Bedrock && p.behaviour != Behaviour::Static {
                warnings.push("materials: bedrock always stays put (behaviour ignored)".into());
                p.behaviour = Behaviour::Static;
            }
            props[m as usize] = p;
        }
        Ok((MaterialTable::from_props(props), warnings))
    }

    /// Load `path`. Never fails: a missing or broken file gives the built-in table plus a warning.
    pub fn load(path: &Path) -> (MaterialTable, Vec<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => match MaterialTable::parse(&text) {
                Ok(ok) => ok,
                Err(e) => (
                    MaterialTable::builtin(),
                    vec![format!(
                        "{}: {e}; using the built-in materials",
                        path.display()
                    )],
                ),
            },
            Err(e) => (
                MaterialTable::builtin(),
                vec![format!(
                    "no materials file ({}: {e}); using the built-in materials",
                    path.display()
                )],
            ),
        }
    }

    /// The numbers for one material.
    pub fn get(&self, m: Material) -> &MaterialProps {
        &self.props[m as usize]
    }

    /// How a pixel byte moves, with its flags taken into account (loose crumbs fall; fixed powder stays).
    pub fn kind(&self, cell: u8) -> Behaviour {
        self.kinds[cell as usize]
    }

    /// The density of a pixel byte.
    pub fn density(&self, cell: u8) -> f32 {
        self.densities[cell as usize]
    }

    /// Do both tables make every pixel move the same way (same behaviour and density for every byte)? False means
    /// a reload changed how something falls, flows or sinks, so the simulation must look again (live reload,
    /// I-0054). Colours, mining speed and the rest don't count.
    pub fn moves_like(&self, other: &MaterialTable) -> bool {
        self.kinds == other.kinds && self.densities == other.densities
    }

    /// The base colour of a material as [r, g, b].
    pub fn colour(&self, m: Material) -> [u8; 3] {
        let (r, g, b) = self.get(m).colour;
        [r, g, b]
    }

    /// The table written out as a materials file (how `data/materials.ron` was first made).
    pub fn to_ron(&self) -> String {
        let mut out = String::from("(\n    materials: {\n");
        for m in Material::ALL {
            let p = self.get(m);
            out.push_str(&format!(
                "        \"{}\": (behaviour: {:?}, density: {:?}, mining_speed: {:?}, colour: ({}, {}, {}), crumbs_fade: {}, scan_density: {:?}),\n",
                m.name(),
                p.behaviour,
                p.density,
                p.mining_speed,
                p.colour.0,
                p.colour.1,
                p.colour.2,
                p.crumbs_fade,
                p.scan_density
            ));
        }
        out.push_str("    },\n)\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn flags_change_how_a_pixel_moves() {
        let t = MaterialTable::builtin();
        assert_eq!(t.kind(Material::Dirt as u8), Behaviour::Static);
        assert_eq!(
            t.kind(Material::Dirt as u8 | LOOSE),
            Behaviour::Powder,
            "a crumb falls"
        );
        assert_eq!(t.kind(Material::Sand as u8), Behaviour::Powder);
        assert_eq!(
            t.kind(Material::Sand as u8 | FIXED),
            Behaviour::Static,
            "fixed sand stays"
        );
        assert_eq!(t.kind(Material::Water as u8), Behaviour::Liquid);
        assert_eq!(t.kind(0), Behaviour::Static);
        assert!(t.density(Material::Sand as u8) > t.density(Material::Water as u8));
        assert!(t.density(Material::Gravel as u8) > t.density(Material::Sand as u8));
    }

    #[test]
    fn a_file_changes_only_what_it_mentions_and_warns_about_the_rest() {
        let text = r#"(materials: {
            "sand": (behaviour: Static, density: 9.0, mining_speed: 2.0, colour: (1, 2, 3), crumbs_fade: true, scan_density: 1.0),
            "bedrock": (behaviour: Powder, density: 3.0, mining_speed: 0.0, colour: (0, 0, 0), crumbs_fade: false, scan_density: 3.0),
            "cheese": (behaviour: Static, density: 1.0, mining_speed: 1.0, colour: (0, 0, 0), crumbs_fade: false, scan_density: 1.0),
        })"#;
        let (t, warnings) = MaterialTable::parse(text).unwrap();
        assert_eq!(t.get(Material::Sand).density, 9.0);
        assert_eq!(t.colour(Material::Sand), [1, 2, 3]);
        assert_eq!(t.kind(Material::Sand as u8), Behaviour::Static);
        assert_eq!(
            t.kind(Material::Bedrock as u8),
            Behaviour::Static,
            "bedrock can't be made to fall"
        );
        assert_eq!(
            t.get(Material::Dirt),
            MaterialTable::builtin().get(Material::Dirt),
            "dirt untouched"
        );
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn a_broken_or_missing_file_falls_back_to_the_built_in_table() {
        assert!(MaterialTable::parse("(materials: { \"sand\": (density: 1.0) })").is_err());
        let (t, warnings) = MaterialTable::load(Path::new("no/such/materials.ron"));
        assert_eq!(t, MaterialTable::builtin());
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn the_shipped_materials_file_loads_cleanly_and_covers_every_material() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/materials.ron");
        let text = std::fs::read_to_string(&path).expect("data/materials.ron is shipped");
        for m in Material::ALL {
            assert!(
                text.contains(&format!("\"{}\"", m.name())),
                "{} is missing",
                m.name()
            );
        }
        let (_, warnings) = MaterialTable::parse(&text).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn only_behaviour_and_density_count_as_moving_differently() {
        let t = MaterialTable::builtin();
        let mut props: Vec<MaterialProps> = Material::ALL.iter().map(|m| *t.get(*m)).collect();
        props[Material::Sand as usize].colour = (0, 0, 0);
        props[Material::Stone as usize].mining_speed = 9.0;
        assert!(
            MaterialTable::from_props(props.clone()).moves_like(&t),
            "colour, mining"
        );
        props[Material::Sand as usize].density = 5.0;
        assert!(
            !MaterialTable::from_props(props.clone()).moves_like(&t),
            "density"
        );
        props[Material::Sand as usize].density = t.get(Material::Sand).density;
        props[Material::Dirt as usize].behaviour = Behaviour::Powder;
        assert!(
            !MaterialTable::from_props(props).moves_like(&t),
            "behaviour"
        );
    }

    #[test]
    fn the_table_writes_out_as_a_file_that_reads_back_the_same() {
        let t = MaterialTable::builtin();
        let (back, warnings) = MaterialTable::parse(&t.to_ron()).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(back, t);
    }
}
