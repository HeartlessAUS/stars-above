//! # What is on its way off the planet: section `!out_tray` (server groundwork HS-0, row 4)
//!
//! **What it's for.** A piece that leaves the planet first goes into the planet's out-tray and only then, outside the
//! tick, into a file (`sa_server/src/space/out_tray.rs`). This section keeps the tray over a save, so a game that stops
//! in between loses nothing and posts nothing twice.
//!
//! **Critical, version 1** (the `!`): these pixels are in no other section, so an older build that skipped it would lose
//! them; it refuses the save instead. **Written only when the tray holds something,** which is rare: then only a save
//! made in the moment a piece leaves has it.

use serde::{Deserialize, Serialize};

/// Section `!out_tray` (version 1). Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutTraySection {
    pub parcels: Vec<ParcelSave>,
}

/// One piece on its way out, as its file will describe it (`Driftmail` in `sa_server/src/space/driftmail.rs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParcelSave {
    /// The piece's number and the planet tick when it left.
    pub id: u32,
    pub tick: u64,
    /// The world it left.
    pub origin: String,
    pub size: (i64, i64),
    pub pixels: u64,
    pub velocity: (f64, f64),
    pub spin: f64,
    /// What each letter in `rows` means, and the picture, a letter per pixel.
    pub legend: Vec<(char, String)>,
    pub rows: Vec<String>,
}

impl OutTraySection {
    /// Nothing on its way out (then the save has no `!out_tray` section).
    pub fn is_empty(&self) -> bool {
        self.parcels.is_empty()
    }
}
