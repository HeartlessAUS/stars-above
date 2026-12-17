//! # sa_scenarios: DEV SCENARIOS (start anywhere, with anything, in any conditions)
//!
//! A scenario is a small text file in `scenarios/` that says how a test session starts. Start one with
//! `run.cmd --scenario wrap-seam`, or in game with the number keys while the F3 overlay is showing.
//! Agents use the same files for tests and benchmarks, so "it broke in the cave" can be replayed exactly.
//!
//! **Fields:** title, description, seed, start position, zoom, gravity (M2), pre-built `structures` (M3: rectangles
//! of a material, e.g. a sand pile ready to fall or a pool of water), ships (M5), the planet's sea (Spike 1 M2), a
//! preset (Spike 1 M1) and loose `pieces` (Spike 1 M3: blocks that fall as bodies, to float or sink). Later milestones
//! add inventory, time and weather, and generation overrides. Missing fields use the defaults, so old scenario files
//! keep working when new fields arrive.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// One scenario. Every field is optional in the file (`#[serde(default)]`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenario {
    /// Shown in the overlay.
    pub title: String,
    /// What this scenario is for (one or two sentences).
    pub description: String,
    /// The planet's seed: same seed → same planet.
    pub seed: u64,
    /// Where the camera starts, in blocks (8 pixels) from the left of the strip. Any number works (it wraps).
    pub start_block_x: i64,
    /// Blocks from the top. Leave out (or `None`) to start just above the ground.
    pub start_block_y: Option<i64>,
    /// Screen pixels per world pixel: 0.25, 0.5, 1, 2, 3, 4, 6 or 8 (other numbers snap to the nearest).
    pub zoom: f32,
    /// The planet's gravity in g: 1.0 = Earth (the default), 0.16 ≈ the Moon, 0.38 ≈ Mars, 2.5 ≈ a heavy world.
    pub gravity: f64,
    /// Things built into the world before the game starts, in order (a later one overwrites an earlier one). See
    /// [`Structure`].
    pub structures: Vec<Structure>,
    /// Ships (M5, G-0019) waiting where the scenario starts: each a small block-built craft with a seat and one
    /// thruster, maybe with a loose crate in its hold. See [`ShipPlacement`]. Not part of the ground: a ship is a body
    /// the server makes when the world starts (a guest is sent it like any falling piece).
    pub ships: Vec<ShipPlacement>,
    /// How the planet itself is built beyond its seed (Spike 1 M2, G-0023): so far only the sea level. See
    /// [`Planet`]. Left out of the text when it's the default, so every older scenario's text (which the host sends
    /// a guest, and a save keeps) stays exactly as it was.
    #[serde(skip_serializing_if = "Planet::is_default")]
    pub planet: Planet,
    /// Spike 1 M1 run 2 (C9, I-0049): an F5 preset (`presets/<name>.ron`) to use when this world starts, e.g.
    /// `preset: "thick-air"`. None (the default) = the defaults. Left out of the text when None, so every older
    /// scenario's text stays exactly as it was. A missing or broken preset is reported and the defaults stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Spike 1 bridge run 3 (L4, G-0025): loose rocks, each made as ONE falling piece when the world starts (not part
    /// of the ground: like a ship, a body the server makes; it settles back into pixels where it comes to rest). Same
    /// fields as a structure (`loose` and `fixed` aren't used). WHY not a structure: above the edge of space a sky
    /// block holds itself (Q-0029), so a rock built there as a structure would never fall. Left out of the text when
    /// empty, so every older scenario's text stays exactly as it was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rocks: Vec<Structure>,
    /// Spike 1 M3 (C0, plan G-0024): loose blocks made at the start as falling pieces, not ground: a planks block
    /// dropped into water floats, a stone one sinks. See [`LoosePiece`]. Left out of the text when empty, so every
    /// older scenario's text (which a save keeps and a guest is sent) stays exactly as it was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<LoosePiece>,
}

/// A loose block made when the scenario starts (Spike 1 M3, C0): a falling piece of one material, measured like a
/// [`Structure`] (from the start corner, blocks unless `px: true`, negative y up). It isn't part of the ground: it
/// falls from where it's put (a piece the server makes, like a ship's crate), lands, and settles back into pixels
/// once it rests on solid ground (a piece afloat doesn't).
///
/// Example: `(material: "crate", x: 4, y: -10, w: 2, h: 2)` = a 2 × 2 block of planks (the `crate` material, density
/// 0.7) 4 blocks right of the start and 10 blocks up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoosePiece {
    /// A solid material name: "stone", "dirt", "grass", "crate" (planks), "hull" (ship metal)…
    pub material: String,
    /// Left edge, measured from the start (blocks, or pixels with `px: true`).
    pub x: i64,
    /// Top edge, measured from the start's ground row (negative = up).
    pub y: i64,
    /// Width.
    pub w: i64,
    /// Height.
    pub h: i64,
    /// Units are pixels instead of blocks.
    #[serde(default)]
    pub px: bool,
}

impl LoosePiece {
    /// The rectangle in pixels, measured from the start's corner: (x0, y0, x1, y1), ends excluded.
    pub fn rect_px(&self) -> (i64, i64, i64, i64) {
        let unit = if self.px { 1 } else { 8 };
        let (x0, y0) = (self.x * unit, self.y * unit);
        (x0, y0, x0 + self.w * unit, y0 + self.h * unit)
    }
}

/// The planet's own numbers (Spike 1 M2; idea I-0050 "planet recipe", whose other numbers arrive in Spike 2). The
/// game turns this into `sa_world::PlanetRecipe` when it generates the world (this crate doesn't know `sa_world`).
///
/// Example: `planet: (sea_level_px: 40)` = a sea whose surface is 40 px above the planet's average ground line.
/// WHY a scenario field and not an F5 setting: it's world generation. The save already keeps the scenario's text and
/// a joining guest is sent it, so a sea costs no save field and no bytes (V-0012 row 19).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Planet {
    /// The sea's level in px ABOVE the average ground line (negative = below it); None (the default) = no sea.
    /// −256 to +1,024. ⚠ High values flood most of the planet.
    pub sea_level_px: Option<i64>,
}

impl Planet {
    /// The lowest and highest sea levels a scenario may ask for (px above the average ground line).
    pub const SEA_LEVEL_RANGE: (i64, i64) = (-256, 1024);

    /// Is this the default planet (no sea)? Then the field is left out of the scenario's text.
    pub fn is_default(&self) -> bool {
        *self == Planet::default()
    }

    /// The sea level, held to [`Planet::SEA_LEVEL_RANGE`] (a typo can't drown the whole world or make no sea).
    pub fn sea_level(&self) -> Option<i64> {
        let (lo, hi) = Planet::SEA_LEVEL_RANGE;
        self.sea_level_px.map(|l| l.clamp(lo, hi))
    }
}

/// Where a ship waits when the scenario starts (M5). Measured like a [`Structure`]: blocks from the start block,
/// negative y up. Example: `(x: 3, y: -5)` = the ship's top-left 3 blocks right of the start and 5 blocks up, so a
/// 5-block-tall ship stands on the ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShipPlacement {
    /// Left edge of the ship's picture, blocks from the start.
    pub x: i64,
    /// Top edge, blocks from the start's ground row (negative = up).
    pub y: i64,
    /// Put a loose crate in the hold (default on).
    #[serde(default = "yes")]
    pub with_crate: bool,
    /// The ship's shape, one text row per block row (empty = the built-in tiny ship). Letters: `H` hull, `S` the seat
    /// (an empty cell you sit in), `T` the thruster (a hull block; it pushes from its bottom edge), `C` where the
    /// crate starts (an empty cell), `.` empty. See `sa_server`'s `ship/layout.rs`.
    #[serde(default)]
    pub layout: Vec<String>,
}

/// Serde default for switches that start on.
fn yes() -> bool {
    true
}

/// A filled rectangle built into the world when the scenario starts (M3; used by test scripts to set up sand,
/// water and crumbs exactly).
///
/// Positions are measured from the **start block**: x = 0 is the block column `start_block_x`; y = 0 is the block
/// row of the ground at that column (the block holding the ground's top pixel), or `start_block_y` if that's
/// given. Negative y is UP (into the sky). Units are blocks (8 px) unless `px: true`.
///
/// Example: `(material: "sand", x: 4, y: -6, w: 4, h: 2)` = a 4 × 2 block heap of sand hanging in the air, 4 blocks
/// right of the start and 6 blocks above the ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Structure {
    /// A material name: "air", "grass", "dirt", "stone", "sand", "bedrock", "water" or "gravel".
    pub material: String,
    /// Left edge, measured from the start (blocks, or pixels with `px: true`).
    pub x: i64,
    /// Top edge, measured from the start's ground row (negative = up).
    pub y: i64,
    /// Width.
    pub w: i64,
    /// Height.
    pub h: i64,
    /// Units are pixels instead of blocks.
    #[serde(default)]
    pub px: bool,
    /// Make the pixels loose crumbs (they fall, then pack into a block or fade).
    #[serde(default)]
    pub loose: bool,
    /// Make powder pixels (sand, gravel) stay put.
    #[serde(default)]
    pub fixed: bool,
}

impl Structure {
    /// The rectangle in pixels, measured from the start's corner: (x0, y0, x1, y1), ends excluded.
    pub fn rect_px(&self) -> (i64, i64, i64, i64) {
        let unit = if self.px { 1 } else { 8 };
        let (x0, y0) = (self.x * unit, self.y * unit);
        (x0, y0, x0 + self.w * unit, y0 + self.h * unit)
    }
}

impl Default for Scenario {
    fn default() -> Self {
        Scenario {
            title: "Default planet".into(),
            description: "A fresh planet, starting on the surface.".into(),
            seed: 1,
            start_block_x: 512,
            start_block_y: None,
            zoom: 3.0,
            gravity: 1.0,
            structures: Vec::new(),
            ships: Vec::new(),
            planet: Planet::default(),
            preset: None,
            rocks: Vec::new(),
            pieces: Vec::new(),
        }
    }
}

/// Read a scenario from its text.
pub fn parse(text: &str) -> Result<Scenario, String> {
    ron::from_str(text).map_err(|e| format!("scenario file couldn't be read: {e}"))
}

/// A scenario written out as text that [`parse`] reads back exactly (M7: a host sends its scenario to a guest this
/// way, so the guest needs no scenario file of its own).
pub fn to_text(s: &Scenario) -> String {
    ron::to_string(s).unwrap_or_default() // plain numbers, strings and lists: it can't fail
}

/// Load `scenarios/<name>.ron` from `dir`. Names are plain words (letters, digits, - and _), so a scenario name
/// can never point outside the folder.
pub fn load(dir: &Path, name: &str) -> Result<Scenario, String> {
    let ok_name = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !ok_name {
        return Err(format!(
            "'{name}' isn't a valid scenario name (use letters, digits, - and _)"
        ));
    }
    let path = dir.join(format!("{name}.ron"));
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("no scenario '{name}' ({}: {e})", path.display()))?;
    parse(&text).map_err(|e| format!("{name}: {e}"))
}

/// The names of all scenarios in `dir`, "default" first, then alphabetical.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    e.file_name()
                        .to_str()
                        .and_then(|n| n.strip_suffix(".ron"))
                        .map(String::from)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|n| (n != "default", n.clone()));
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// The real scenarios folder of this project.
    fn real_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s = parse("(seed: 99)").unwrap();
        assert_eq!(s.seed, 99);
        assert_eq!(s.zoom, Scenario::default().zoom);
        assert_eq!(s.start_block_y, None);
    }

    #[test]
    fn structures_read_with_defaults_and_measure_in_blocks_or_pixels() {
        let s = parse(
            r#"(structures: [(material: "sand", x: 4, y: -6, w: 4, h: 2), (material: "dirt", x: 1, y: -3, w: 2, h: 2, px: true, loose: true)])"#,
        )
        .unwrap();
        assert_eq!(s.structures.len(), 2);
        assert_eq!(s.structures[0].rect_px(), (32, -48, 64, -32));
        assert!(!s.structures[0].loose && !s.structures[0].fixed);
        assert_eq!(s.structures[1].rect_px(), (1, -3, 3, -1));
        assert!(s.structures[1].loose);
        assert!(
            parse("(seed: 3)").unwrap().structures.is_empty(),
            "old files still load"
        );
    }

    #[test]
    fn ships_read_with_defaults_and_old_files_have_none() {
        let s = parse(
            r#"(ships: [(x: 3, y: -5), (x: -9, y: -5, with_crate: false, layout: ["HTH"])])"#,
        )
        .unwrap();
        assert_eq!(s.ships.len(), 2);
        assert!(
            s.ships[0].with_crate && s.ships[0].layout.is_empty(),
            "defaults: a crate, the built-in ship"
        );
        assert!(!s.ships[1].with_crate);
        assert_eq!(s.ships[1].layout, vec!["HTH".to_string()]);
        assert!(
            parse("(seed: 3)").unwrap().ships.is_empty(),
            "old files still load"
        );
        assert_eq!(
            parse(&to_text(&s)).unwrap(),
            s,
            "text round trip (a guest gets it as text)"
        );
    }

    /// Spike 1 M2: a scenario's planet (the sea level) reads with its default (no sea), round-trips as text, and an
    /// older scenario's text is exactly what it was (the default planet isn't written).
    #[test]
    fn the_planet_field_reads_round_trips_and_keeps_old_text() {
        let s = parse("(planet: (sea_level_px: Some(40)))").unwrap();
        assert_eq!(s.planet.sea_level(), Some(40));
        assert_eq!(parse(&to_text(&s)).unwrap(), s, "text round trip");
        let old = parse("(seed: 3)").unwrap();
        assert!(old.planet.is_default() && old.planet.sea_level().is_none());
        assert!(!to_text(&old).contains("planet:"), "{}", to_text(&old));
        let wild = parse("(planet: (sea_level_px: Some(99999)))").unwrap();
        assert_eq!(wild.planet.sea_level(), Some(1024), "held to the range");
    }

    /// Spike 1 M3 (C0): loose pieces read with their defaults (blocks), measure like structures, round-trip as text,
    /// and an older scenario's text has no `pieces` part at all (so its saves and guests see the same text).
    #[test]
    fn loose_pieces_read_round_trip_and_keep_old_text() {
        let s = parse(
            r#"(pieces: [(material: "crate", x: 4, y: -10, w: 2, h: 2), (material: "stone", x: 1, y: -3, w: 3, h: 5, px: true)])"#,
        )
        .unwrap();
        assert_eq!(s.pieces.len(), 2);
        assert_eq!(s.pieces[0].rect_px(), (32, -80, 48, -64));
        assert_eq!(s.pieces[1].rect_px(), (1, -3, 4, 2));
        assert_eq!(parse(&to_text(&s)).unwrap(), s, "text round trip");
        let old = parse("(seed: 3)").unwrap();
        assert!(old.pieces.is_empty());
        assert!(!to_text(&old).contains("pieces"), "{}", to_text(&old));
    }

    #[test]
    fn bad_names_and_bad_files_give_clear_errors() {
        assert!(
            load(&real_dir(), "../Cargo")
                .unwrap_err()
                .contains("valid scenario name")
        );
        assert!(
            load(&real_dir(), "does-not-exist")
                .unwrap_err()
                .contains("no scenario")
        );
        assert!(parse("(seed: \"not a number\")").is_err());
    }

    #[test]
    fn every_shipped_scenario_loads() {
        let names = list(&real_dir());
        assert_eq!(names.first().map(String::as_str), Some("default"));
        assert!(names.len() >= 3, "{names:?}");
        for n in names {
            let s = load(&real_dir(), &n).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                !s.title.is_empty() && !s.description.is_empty(),
                "{n}: needs a title and description"
            );
            // M7: a guest gets the scenario as text; it must read back exactly the same.
            assert_eq!(parse(&to_text(&s)).unwrap(), s, "{n}: text round trip");
        }
    }
}
