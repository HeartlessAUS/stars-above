//! # Room cargo settings (plan G-0056 "sand and crumbs inside ships", slices 1-3)
//!
//! **What it's for.** Loose grains (mining crumbs, sand, gravel) that reach a room's opening fall into the room and lie
//! on its floor as room cargo (`floating/room_cargo.rs`, `sa_sim::cargo`). These are its settings: slice 1's (how
//! grains get in and move), slice 2's (weight, standing on it, collecting it) and slice 3's (pouring out).
//!
//! ```text
//!   cargo.model ──today──► grains bounce off rooms' openings and a dug room pixel's crumb goes the old way
//!        │                  (exactly the game before room cargo: every old fingerprint is main's)
//!        └──rooms take grains──► enter_cap_px a tick a body · tip_deg · slide · dig_inside · sleep_ticks
//!                                weight · stand · collect (slice 2) · pours_out (slice 3)
//! ```
//!
//! Saved with the world as part of `Tuning` (appended last before the unsaved `planet`), so `#[serde(default)]`: an
//! older save loads with these defaults.

use sa_net::Choices;
use serde::{Deserialize, Serialize};

/// Room cargo on or off (setting `cargo.model`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CargoModel {
    /// Grains that reach a room's opening fall in and lie on its floor (default).
    #[default]
    RoomsTakeGrains,
    /// ⚠ Exactly as before room cargo: grains bounce off rooms' openings (crumbs pile on roofs and in holes).
    Today,
}

impl Choices for CargoModel {
    const CHOICES: &'static [Self] = &[CargoModel::RoomsTakeGrains, CargoModel::Today];
    fn label(self) -> &'static str {
        match self {
            CargoModel::RoomsTakeGrains => "rooms take grains",
            CargoModel::Today => "today",
        }
    }
}

/// What a pixel dug from inside a room drops (setting `cargo.dig_inside`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DigInside {
    /// A grain of cargo, right where it was cut (default).
    #[default]
    IntoTheRoom,
    /// ⚠ As before: a crumb in the nearest free world cell within 2 px, else it's gone (a room pixel isn't free, so
    /// digging inside a room loses pixels).
    AsBefore,
}

impl Choices for DigInside {
    const CHOICES: &'static [Self] = &[DigInside::IntoTheRoom, DigInside::AsBefore];
    fn label(self) -> &'static str {
        match self {
            DigInside::IntoTheRoom => "into the room",
            DigInside::AsBefore => "as before",
        }
    }
}

/// Room cargo's settings (see the file header). Every number's range is in its row (`tuning_table/cargo.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CargoTuning {
    /// Rooms take grains (default) or ⚠ today (grains bounce off openings, exactly as before).
    pub model: CargoModel,
    /// The most grains one body takes in through its openings in a tick (default 32; 1 to 256).
    pub enter_cap_px: u32,
    /// How far (degrees) a body tilts before the sand in it runs to the low side (default 45; 20 to 80).
    pub tip_deg: f64,
    /// Grains slide off piles diagonally, like the world's sand (default on).
    pub slide: bool,
    /// What a pixel dug from inside a room drops.
    pub dig_inside: DigInside,
    /// Ticks in a row in which no grain could move before a body's cargo stops being worked out (default 30; 5 to
    /// 600).
    pub sleep_ticks: u32,
    // ---- Slice 2 (appended): weight, standing on it, collecting it. ----
    /// Cargo weighs its body down, like room water (on), or ⚠ not at all (off: a ship full of sand floats like an
    /// empty one).
    pub weight: bool,
    /// Players aboard stand on cargo like deck, and their box is solid to grains (default), or ⚠ walk through it.
    pub stand: CargoStand,
    /// Players aboard collect cargo crumbs like ground crumbs, and dig and vacuum take cargo grains (on).
    pub collect: bool,
    // ---- Slice 3 (appended): pouring out. ----
    /// When grains leave a room through its openings (a doorway, a hole) into the world.
    pub pours_out: PoursOut,
}

/// Whether players aboard stand on cargo (setting `cargo.stand`, slice 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CargoStand {
    /// Cargo is ground under your feet (you stand on a pile, lifted out of it gently), and your box is solid to
    /// grains, so sand rests on your head (default).
    #[default]
    StandOnIt,
    /// ⚠ Cargo isn't there for players: you walk through piles and sink into them (grains still fall round you).
    WalkThrough,
}

impl Choices for CargoStand {
    const CHOICES: &'static [Self] = &[CargoStand::StandOnIt, CargoStand::WalkThrough];
    fn label(self) -> &'static str {
        match self {
            CargoStand::StandOnIt => "stand on it",
            CargoStand::WalkThrough => "walk through",
        }
    }
}

/// When cargo leaves a room through its openings (setting `cargo.pours_out`, slice 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PoursOut {
    /// Holes and tipping (default), like the world's sand: a grain whose next straight fall lands on an opening (a hole
    /// under it, beyond the picture) leaves into the world there, so a hole in the floor drains the sand above it.
    /// Doorways hold a pile like a sill while the ship is upright; tipped past `tip_deg` or capsized, grains slide out
    /// of them too and the sand runs out.
    #[default]
    AnyOpening,
    /// ⚠ Only while the ship is tipped past `tip_deg` (or capsized): upright, every opening holds its grains like a
    /// door sill (even a hole in the floor).
    WhenTipped,
    /// ⚠ Never: cargo stays in its rooms for ever, even in a capsized ship (as slice 2).
    Never,
}

impl Choices for PoursOut {
    const CHOICES: &'static [Self] = &[PoursOut::AnyOpening, PoursOut::WhenTipped, PoursOut::Never];
    fn label(self) -> &'static str {
        match self {
            PoursOut::AnyOpening => "holes, and doors when tipped",
            PoursOut::WhenTipped => "only when tipped",
            PoursOut::Never => "never",
        }
    }
}

impl Default for CargoTuning {
    fn default() -> Self {
        CargoTuning {
            model: CargoModel::RoomsTakeGrains,
            enter_cap_px: 32,
            tip_deg: 45.0,
            slide: true,
            dig_inside: DigInside::IntoTheRoom,
            sleep_ticks: 30,
            weight: true,
            stand: CargoStand::StandOnIt,
            collect: true,
            pours_out: PoursOut::AnyOpening,
        }
    }
}

impl CargoTuning {
    /// Is room cargo on (`model` = rooms take grains)?
    pub fn on(&self) -> bool {
        self.model == CargoModel::RoomsTakeGrains
    }

    /// Does a pixel dug from inside a room become cargo? Only with cargo on and `dig_inside` = into the room.
    pub fn dig_into_room(&self) -> bool {
        self.on() && self.dig_inside == DigInside::IntoTheRoom
    }

    /// Does cargo weigh its body down (cargo on and `weight` on)?
    pub fn weighs(&self) -> bool {
        self.on() && self.weight
    }

    /// Do players aboard stand on cargo, and are their boxes solid to grains (cargo on, `stand` = stand on it)?
    pub fn stand_on(&self) -> bool {
        self.on() && self.stand == CargoStand::StandOnIt
    }

    /// Do players aboard collect cargo, and do dig and vacuum take it (cargo on and `collect` on)?
    pub fn collects(&self) -> bool {
        self.on() && self.collect
    }

    /// May grains leave through openings now, for a body whose cargo's "down" is picture direction `down_index`
    /// (0 = the picture's own down: upright)? Slice 3's moves between rooms ride on the same switch.
    pub fn pours_now(&self, down_index: usize) -> bool {
        self.on()
            && match self.pours_out {
                PoursOut::AnyOpening => true,
                PoursOut::WhenTipped => down_index != 0,
                PoursOut::Never => false,
            }
    }

    /// Do grains move through openings at all (slice 3: side entry, moving between rooms)? Off only with
    /// `pours_out` = never (or cargo off).
    pub fn moves_through_openings(&self) -> bool {
        self.on() && self.pours_out != PoursOut::Never
    }
}
