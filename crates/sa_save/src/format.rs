//! # The save format: sections ↔ bytes
//!
//! **The bytes of a save file** (all numbers little-endian):
//!
//! | Bytes | What |
//! |---|---|
//! | 0..8 | the magic word `SA-SAVE` and a zero byte: "this is a Stars Above save" |
//! | 8..12 | the **format version** ([`FORMAT_VERSION`], now 1). Everything after this depends on it |
//! | 12..20 | a checksum (FNV-1a, 64 bits) of every byte from 20 to the end: a damaged or cut-off file is caught here |
//! | 20..24 | how long the body is once unpacked (so a broken file can't ask for gigabytes) |
//! | 24.. | the body, packed with LZ4 (`lz4_flex`): a list of **sections**, written with `postcard` |
//!
//! **A section** is a tag (`"chunks"`), its own version number, and its bytes. Reading a save looks at each one:
//! - a section this game knows, at a version it knows: read it;
//! - a known section from a NEWER game (a higher version): a required one stops the load with a clear message;
//!   an optional one is skipped with a warning;
//! - a tag this game has never heard of (a later game's water layer, say): skipped with a warning;
//! - a **critical** tag (it starts with `!`, outside review SV-03) this game doesn't know, or knows only at an older
//!   version: the load stops (the save is then kept aside, never deleted). See `format/critical.rs`.
//!
//! A load that skipped anything reports it ([`LoadedSave::skipped`]), and the game then won't save over that file,
//! because saving would erase what it skipped.
//!
//! **Changing the format later** (so old saves keep loading): never change what an existing section version means.
//! Add a field by writing the section at version 2 with a new struct, and keep reading version 1 with the old one
//! (turning it into the new one). The committed fixture `tests/fixtures/v1-*.sav` proves version 1 still loads.
//!
//! **Spike 1 rule (plan review P-08, rule 3):** world-shaping data that an older build must not silently drop (room
//! water, orbit state, a `pieces` version with new physical state) goes in a **critical** section, `!name`; data an
//! older build may safely ignore (cosmetic, or worked out again at load) goes in an ordinary optional section. Prefer
//! a new section over bumping the required `world` section: a newer `world` makes every older build refuse the save.
//!
//! **Section versions so far:** `pieces` is at version 3 (version 2: the M4 fixes, review V-0010: the blocks carved
//! out of the physics terrain for pieces, and the lost-piece safety net's memory; version 3: M4 slices 3–4, each
//! piece's "never settles" flag and its rest check's memory); versions 1 and 2 are still read ([`v1`], [`v2`]).
//! `sim` is at version 2 (M4 slices 3–4: which crumbs mining made, the only ones that may fade); version 1 is still
//! read ([`sim_v1`]). Every other section is at version 1. `!sky` (Spike 1 bridge, `sky.rs`) is the first critical
//! section: version 1, written only when the sky holds something. `!floating` is read up to version 2 (plan G-0045
//! slice 2: each entry says whether its body was made as a ship) and written at version 2 only when a body that isn't
//! a ship is in it; otherwise at version 1, byte for byte as before (`floating.rs`).
//!
//! WHY postcard and not RON for the big parts: a chunk is 4,096 bytes and a save can hold hundreds; postcard writes
//! them as they are (no text), and LZ4 then squeezes the long runs of air and stone. The tuning numbers and the
//! scenario ARE kept as RON text inside their sections: they live in other crates, gain fields all the time, and RON
//! with `#[serde(default)]` reads an old text with missing or extra fields without complaint.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The first 8 bytes of every save: "SA-SAVE" and a zero byte.
pub const MAGIC: [u8; 8] = *b"SA-SAVE\0";

/// The newest format this game writes and reads. Saves with a higher number come from a newer game.
pub const FORMAT_VERSION: u32 = 1;

/// Bytes before the packed body (magic, version, checksum, body length).
const HEADER_LEN: usize = 24;

/// The biggest unpacked body this game will try to read (256 MB). The whole Spike 0 planet is about 17 MB, so a
/// bigger number means a damaged file, not a big world.
const MAX_BODY_BYTES: usize = 256 * 1024 * 1024;

/// Every section this game knows: its tag, the version it writes (and the newest it reads), and whether a save
/// without it can still be loaded. Rows are only ever appended (the bridge's `!sky` is the ninth, M3's `aboard`
/// the tenth, M3 F2's `!floating` the eleventh, background walls' `!background` the twelfth, mining crumbs' `crumbs`
/// the thirteenth, fix run 16's `loose` the fourteenth, room cargo's `!cargo` the fifteenth, ship tests S4's
/// `room_pull` the sixteenth, HS-0's `authors`, `people` and `!out_tray` the seventeenth to nineteenth).
const SECTIONS: [(&str, u16, bool); 19] = [
    (INFO, 1, false),
    (WORLD, 1, true),
    (CHUNKS, 1, true),
    (PLAYERS, 1, false),
    (PIECES, 3, false),
    (SIM, 2, false),
    (TUNING, 1, false),
    (SHIPS, 1, false),
    (SKY, 1, false),
    (ABOARD, 1, false),
    // Plan G-0045 slice 2: `!floating` is READ up to version 2; it is WRITTEN at 1 unless a body that isn't a ship
    // needs it (`SaveFile::to_bytes`, `floating.rs` `needs_v2`).
    (FLOATING, 2, false),
    (BACKGROUND, 1, false),
    (CRUMBS, 1, false),
    (LOOSE, 1, false),
    (CARGO, 1, false),     // plan G-0056 (room cargo)
    (ROOM_PULL, 1, false), // ship tests S4
    (AUTHORS, 1, false),   // HS-0
    (PEOPLE, 1, false),    // HS-0
    (OUT_TRAY, 1, false),  // HS-0
];
const INFO: &str = "info";
const WORLD: &str = "world";
const CHUNKS: &str = "chunks";
const PLAYERS: &str = "players";
const PIECES: &str = "pieces";
const SIM: &str = "sim";
const TUNING: &str = "tuning";
/// M5 (G-0019): which pieces are ships and crates, and who rides what (`ships.rs`).
const SHIPS: &str = "ships";
/// Spike 1 bridge K3 (G-0025): the sky's chunks (`sky.rs`). Critical (`!`): written only when the sky holds
/// something, and then an older build must refuse the save rather than drop the sky.
const SKY: &str = "!sky";
/// Spike 1 M3 slice B: who stands aboard which ship (`aboard.rs`; optional, written only when someone is).
const ABOARD: &str = "aboard";
/// Spike 1 M3 slice F2: ships' rooms and room water (`floating.rs`). Critical (`!`): room water is matter. Written
/// only when an older build would lose something (room water, doorways, holes).
const FLOATING: &str = "!floating";
/// Background walls (G-0039): back-wall chunks that differ from the natural one (`background.rs`). Critical (`!`):
/// a built back wall holds up the blocks in front. Written only when used.
const BACKGROUND: &str = "!background";
/// Background walls part B (G-0039 step 11): each player's collected tally and the mining crumbs waiting to pack
/// (`crumbs.rs`). Optional (an older build loses only the tallies), written only when used.
const CRUMBS: &str = "crumbs";
/// Fix run 16 (E-0079): the scenario's loose-piece list (`loose.rs`). Optional (an older build loses only which
/// pieces are the scenario's rafts and blocks, never a pixel), written only when the scenario dropped any.
const LOOSE: &str = "loose";
/// Plan G-0056 (room cargo): the grains lying in bodies' rooms (`cargo.rs`). Critical (`!`): cargo is matter. Written
/// only when some body holds a grain.
const CARGO: &str = "!cargo";
/// Ship tests S4: the pull the water and sand in ships' rooms feel (`room_pull.rs`). Optional (an older build works it
/// out afresh), written only when some room holds something.
const ROOM_PULL: &str = "room_pull";
/// HS-0 (server groundwork): who made and touched the bodies, and which blocks players placed (`authors.rs`). Optional
/// (an older build loses only the names), written only when a player did.
const AUTHORS: &str = "authors";
/// HS-0: whose player number is whose (`people.rs`). Optional, written only once someone has joined.
const PEOPLE: &str = "people";
/// HS-0: what has left the planet and isn't in a file yet (`out_tray.rs`). Critical: these pixels are nowhere else.
const OUT_TRAY: &str = "!out_tray";

// ------------------------------------------------------------------------------------------------------------
// What a save holds
// ------------------------------------------------------------------------------------------------------------

/// A whole save, read or about to be written. Each field is one section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveFile {
    pub info: SaveInfo,
    pub world: WorldSection,
    /// Only the chunks that changed since the world was generated (or every chunk, with "save the whole world").
    pub chunks: Vec<ChunkSave>,
    pub players: Vec<PlayerSave>,
    pub pieces: PiecesSection,
    pub sim: SimSection,
    /// The server's tuning (F5 numbers, the planet's gravity) as RON text. Empty = the game's defaults.
    pub tuning_ron: String,
    /// M5: which pieces are ships and crates, and who is riding (`ships.rs`). Empty in every save before M5.
    pub ships: crate::ShipsSection,
    /// Spike 1 bridge K3: the sky's chunks (`sky.rs`, section `!sky`). Empty (and then not written at all) while the
    /// sky holds nothing.
    pub sky: crate::SkySection,
    /// Spike 1 M3: who stands aboard which ship (`aboard.rs`). Empty (and not written) when nobody is.
    pub aboard: crate::AboardSection,
    /// Spike 1 M3 slice F2: ships' rooms and room water (`floating.rs`, section `!floating`). Empty (and not written)
    /// when no ship has anything an older build would lose.
    pub floating: crate::FloatingSection,
    /// Background walls (G-0039): back-wall chunks that differ from the natural one (`background.rs`, section
    /// `!background`). Empty (and not written) while nobody changed a back wall.
    pub background: crate::BackgroundSection,
    /// Background walls part B (G-0039): each player's collected tally and mining crumbs waiting to pack (`crumbs.rs`,
    /// section `crumbs`). Empty (and not written) while nobody collected anything.
    pub crumbs: crate::CrumbsSection,
    /// Fix run 16 (E-0079): the scenario's loose-piece list (`loose.rs`, section `loose`). Empty (and not written)
    /// when the scenario dropped no loose pieces; a save from before it loads with an empty list.
    pub loose: crate::LooseSection,
    /// Plan G-0056 (room cargo): the grains lying in bodies' rooms (`cargo.rs`, section `!cargo`). Empty (and not
    /// written) while no body holds a grain; a save from before room cargo loads with none.
    pub cargo: crate::CargoSection,
    /// Ship tests S4: the pull the water and sand in ships' rooms feel (`room_pull.rs`, section `room_pull`). Empty (and
    /// not written) while no room holds anything; a save from before it loads with none (worked out afresh).
    pub room_pull: crate::RoomPullSection,
    /// HS-0: who made and touched each body, and the blocks players placed (`authors.rs`, section `authors`). Empty (and
    /// not written) while nobody did; a save from before it loads with everything made by nobody.
    pub authors: crate::AuthorsSection,
    /// HS-0: whose player number is whose (`people.rs`, section `people`). Empty (and not written) until a guest joins.
    pub people: crate::PeopleSection,
    /// HS-0: pieces on their way off the planet (`out_tray.rs`, section `!out_tray`). Empty (and not written) but for
    /// the moment one leaves.
    pub out_tray: crate::OutTraySection,
}

/// Section `info`: who wrote the save and when (shown in F5, never needed to load).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SaveInfo {
    /// The game build that wrote it (the commit, e.g. `5d5f052`), or `harness`/`test`.
    pub game_build: String,
    /// When, in seconds since 1970 (UTC).
    pub saved_unix_s: u64,
}

/// Section `world`: everything needed to generate the untouched world again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorldSection {
    /// The planet's seed (also inside the scenario; kept here so a damaged scenario text still names the planet).
    pub seed: u64,
    /// The planet's size in chunks.
    pub chunks_x: u32,
    pub chunks_y: u32,
    /// The scenario's name when the world started (`default`, `collapse-lab`…): the save's world name.
    pub scenario_name: String,
    /// The whole scenario as RON text, written INTO the save: editing the scenario file later can't change it.
    pub scenario_ron: String,
    /// `sa_world::GENERATOR_VERSION` when saved. If the game's generator has changed since, untouched ground may
    /// look different (the load warns).
    pub generator_version: u32,
    /// Every chunk was saved (setting "Save the whole world"), not just the changed ones.
    pub whole_world: bool,
}

/// One chunk's pixels: 64 × 64 bytes, row by row (material id + flags, exactly as in the world).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChunkSave {
    pub cx: u32,
    pub cy: u32,
    pub cells: Vec<u8>,
}

/// One player: where they are, how fast they move, and everything the movement code remembers between ticks, so
/// they carry on exactly (mid-jump, half sunk in sand, half way through mining a block).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerSave {
    pub id: u32,
    /// Top-left of the box, world pixels; speed in px/s.
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    pub facing: i8,
    /// Jump timers: coyote time left, buffered jump left (s), and whether jump was held last tick.
    pub coyote: f64,
    pub buffered_jump: f64,
    pub jump_was_held: bool,
    /// Ticks until the next dig / place.
    pub dig_wait: u32,
    pub place_wait: u32,
    /// Block mining: the blocks being mined (first, last) and the pixels "owed"; pour and vacuum likewise.
    pub mining_cell: Option<((i64, i64), (i64, i64))>,
    pub mining_budget: f64,
    pub pour_budget: f64,
    pub vacuum_budget: f64,
    /// Feet in sand: pixels sunk, and the part of a pixel sunk so far.
    pub sunk_px: i64,
    pub sink_progress: f64,
    /// Struggling up through sand: ticks to the next burst, bursts so far, struggled last tick.
    pub struggle_wait: u32,
    pub struggle_count: u64,
    pub struggled: bool,
    /// Leaving the water: the exit jump is armed; swam up last tick.
    pub exit_armed: bool,
    pub swam_up: bool,
    /// What the player had chosen to place and their tools (from their last input): the material's byte, the place
    /// tool (0 = Block, 1 = Pour) and the dig tool (0 = Dig, 1 = Vacuum).
    pub place_material: u8,
    pub place_tool: u8,
    pub remove_tool: u8,
}

/// Section `pieces` (version 3): every falling piece, plus what break-off remembers between ticks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PiecesSection {
    /// The id the next piece will get (ids are never reused).
    pub next_id: u32,
    /// Pieces made since the world started (F5 numbers, harness reports).
    pub broken_off: u64,
    pub pieces: Vec<PieceSave>,
    /// Unsupported blocks waiting for the grace time: (block x, block y, ticks waited).
    pub waiting: Vec<(i64, i64, u32)>,
    /// Blocks left unsupported by the world as loaded (break off at load off), with a fingerprint of the pixels round
    /// them: they stay until something next to them changes.
    pub dormant: Vec<(i64, i64, u64)>,
    /// Break-off has looked at the world at least once.
    pub looked: bool,
    /// Where the physics seam window was (a chunk column).
    pub seam_col: i64,
    /// Version 2: blocks (block x wrapped, block y) switched OFF in the physics terrain because a piece covers them,
    /// whatever their pixels say (review V-0010, H2). `None` = a version 1 save, from before carving: the game works
    /// them out from the pieces when it loads.
    pub carved: Option<Vec<(i64, i64)>>,
    /// Version 2: pieces the lost-piece safety net has frozen since the world started (F5 numbers, harness
    /// `LostPieces`).
    pub lost_pieces: u64,
}

/// One falling piece: its own pixels and where it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PieceSave {
    pub id: u32,
    /// `w` × `h` pixel bytes, row by row, 0 = empty.
    pub w: i64,
    pub h: i64,
    pub cells: Vec<u8>,
    /// The world pixel its top-left came from (it keeps its look).
    pub origin: (i64, i64),
    /// Its pose: centre in world pixels and angle (radians, clockwise on screen).
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    /// Resting (the physics engine put it to sleep).
    pub asleep: bool,
    /// The physics body exactly as the physics engine holds it (None if it had none).
    pub body: Option<BodySave>,
    /// Version 2: its last pose with its centre inside the world (x, y, angle), and whether the lost-piece safety net
    /// froze it there for good (review V-0010, H1). A version 1 piece gets its own pose and `false`.
    pub last_good: (f64, f64, f64),
    pub frozen: bool,
    /// Version 3 (M4 slices 3–4): it never settles back into pixels (M5's ship and crate). Older pieces: `false`
    /// (nothing set it before slices 3–4).
    pub keep_body: bool,
    /// Version 3: how it moved after the last physics step and its rest check's memory, so it settles (and chips
    /// on landing) exactly as it would have. `None` = an older save: the game takes the speed from the saved body
    /// and starts the rest count from 0 (it settles at most `rest_ticks` later than it would have).
    pub motion: Option<MotionSave>,
}

/// A piece's motion and rest check (version 3 of `pieces`; M4 slices 3–4, `crumble/settle.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MotionSave {
    /// Speed (px/s, y down) and spin (radians/s, clockwise) after the last physics step.
    pub vx: f64,
    pub vy: f64,
    pub spin: f64,
    /// Ticks in a row it has been slow (the rest check).
    pub slow_ticks: u32,
    /// The tick it broke off (for "time from break-off to settled").
    pub born: u64,
}

/// Version 2 of the `pieces` section (the M4 fixes, before slices 3–4). Only ever read, and turned into the current
/// version; never written.
mod v2 {
    use super::BodySave;
    use serde::{Deserialize, Serialize};

    /// `pieces` version 2.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PiecesSection {
        pub next_id: u32,
        pub broken_off: u64,
        pub pieces: Vec<PieceSave>,
        pub waiting: Vec<(i64, i64, u32)>,
        pub dormant: Vec<(i64, i64, u64)>,
        pub looked: bool,
        pub seam_col: i64,
        pub carved: Option<Vec<(i64, i64)>>,
        pub lost_pieces: u64,
    }

    /// A piece in `pieces` version 2.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PieceSave {
        pub id: u32,
        pub w: i64,
        pub h: i64,
        pub cells: Vec<u8>,
        pub origin: (i64, i64),
        pub x: f64,
        pub y: f64,
        pub angle: f64,
        pub asleep: bool,
        pub body: Option<BodySave>,
        pub last_good: (f64, f64, f64),
        pub frozen: bool,
    }

    impl From<PiecesSection> for super::PiecesSection {
        fn from(s: PiecesSection) -> Self {
            super::PiecesSection {
                next_id: s.next_id,
                broken_off: s.broken_off,
                pieces: s.pieces.into_iter().map(Into::into).collect(),
                waiting: s.waiting,
                dormant: s.dormant,
                looked: s.looked,
                seam_col: s.seam_col,
                carved: s.carved,
                lost_pieces: s.lost_pieces,
            }
        }
    }

    impl From<PieceSave> for super::PieceSave {
        fn from(p: PieceSave) -> Self {
            super::PieceSave {
                id: p.id,
                w: p.w,
                h: p.h,
                cells: p.cells,
                origin: p.origin,
                x: p.x,
                y: p.y,
                angle: p.angle,
                asleep: p.asleep,
                body: p.body,
                last_good: p.last_good,
                frozen: p.frozen,
                keep_body: false, // nothing could set it before slices 3–4
                motion: None,     // worked out from the body at load
            }
        }
    }
}

/// Version 1 of the `pieces` section, exactly as M6 first wrote it (before the M4 fixes). Only ever read, and
/// turned into the current version; never written. WHY kept: old saves keep loading (the committed fixture
/// `v1-drop-lab.sav` has a v1 `pieces` section with a falling slab).
mod v1 {
    use super::BodySave;
    use serde::{Deserialize, Serialize};

    /// `pieces` version 1.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PiecesSection {
        pub next_id: u32,
        pub broken_off: u64,
        pub pieces: Vec<PieceSave>,
        pub waiting: Vec<(i64, i64, u32)>,
        pub dormant: Vec<(i64, i64, u64)>,
        pub looked: bool,
        pub seam_col: i64,
    }

    /// A piece in `pieces` version 1.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct PieceSave {
        pub id: u32,
        pub w: i64,
        pub h: i64,
        pub cells: Vec<u8>,
        pub origin: (i64, i64),
        pub x: f64,
        pub y: f64,
        pub angle: f64,
        pub asleep: bool,
        pub body: Option<BodySave>,
    }

    impl From<PiecesSection> for super::PiecesSection {
        fn from(s: PiecesSection) -> Self {
            super::PiecesSection {
                next_id: s.next_id,
                broken_off: s.broken_off,
                pieces: s.pieces.into_iter().map(Into::into).collect(),
                waiting: s.waiting,
                dormant: s.dormant,
                looked: s.looked,
                seam_col: s.seam_col,
                carved: None, // not known: worked out from the pieces at load
                lost_pieces: 0,
            }
        }
    }

    impl From<PieceSave> for super::PieceSave {
        fn from(p: PieceSave) -> Self {
            super::PieceSave {
                last_good: (p.x, p.y, p.angle),
                frozen: false,
                keep_body: false,
                motion: None,
                id: p.id,
                w: p.w,
                h: p.h,
                cells: p.cells,
                origin: p.origin,
                x: p.x,
                y: p.y,
                angle: p.angle,
                asleep: p.asleep,
                body: p.body,
            }
        }
    }
}

/// A piece's physics body in the physics engine's own units (metres, y up, 32-bit numbers), copied exactly so the
/// loaded piece is bit-for-bit where it was and moving as fast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BodySave {
    /// Position (m).
    pub x: f32,
    pub y: f32,
    /// Rotation as its cosine and sine (how the engine stores it; an angle wouldn't come back exactly).
    pub cos: f32,
    pub sin: f32,
    /// Speed (m/s) and spin (rad/s).
    pub vx: f32,
    pub vy: f32,
    pub spin: f32,
}

/// Section `sim` (version 2): the falling sand and water's memory, and the server's clock.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimSection {
    /// Server ticks so far (random choices and the crumb checks follow it).
    pub tick: u64,
    /// Chunks awake for the next step (index = cy × chunks_x + cx): sand that was falling keeps falling.
    pub awake: Vec<u32>,
    /// Chunks holding crumbs (checked for packing and fading).
    pub crumb_chunks: Vec<u32>,
    /// Per player id: chunks where that player's box held sand up or water back.
    pub held_by_player: Vec<(u32, Vec<u32>)>,
    /// Version 2 (M4 slices 3–4): the crumbs mining made (world pixels, x wrapped), the only ones that may fade.
    /// A version 1 save has none: after loading it nothing fades, which errs towards keeping pixels.
    pub fades: Vec<(i64, i64)>,
}

/// Version 1 of the `sim` section (before M4 slices 3–4). Only ever read, and turned into the current version.
mod sim_v1 {
    use serde::{Deserialize, Serialize};

    /// `sim` version 1.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct SimSection {
        pub tick: u64,
        pub awake: Vec<u32>,
        pub crumb_chunks: Vec<u32>,
        pub held_by_player: Vec<(u32, Vec<u32>)>,
    }

    impl From<SimSection> for super::SimSection {
        fn from(s: SimSection) -> Self {
            super::SimSection {
                tick: s.tick,
                awake: s.awake,
                crumb_chunks: s.crumb_chunks,
                held_by_player: s.held_by_player,
                fades: Vec::new(),
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------------------
// Errors
// ------------------------------------------------------------------------------------------------------------

/// Why a save couldn't be read or written. Every case has a plain sentence ([`fmt::Display`]) for the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The file doesn't start with `SA-SAVE`: not a save at all.
    NotASave,
    /// Written by a newer game (a format this game doesn't read yet).
    NewerFormat { found: u32, newest: u32 },
    /// A section this game needs was written by a newer game.
    NewerSection {
        tag: String,
        found: u16,
        newest: u16,
    },
    /// A critical section (its tag starts with `!`, outside review SV-03) that this game doesn't know: a newer game
    /// marked it "don't load the save without it".
    UnknownCritical { tag: String, version: u16 },
    /// The file is cut short, damaged, or doesn't make sense (the details say where).
    Damaged(String),
    /// A section this game needs isn't there.
    Missing(&'static str),
    /// There's no save with that name.
    NoSave(String),
    /// The disk said no (the message from the system).
    Io(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::NotASave => write!(f, "this file isn't a Stars Above save"),
            SaveError::NewerFormat { found, newest } => write!(
                f,
                "this save was made by a newer version of the game (save format {found}; this game reads up to {newest})"
            ),
            SaveError::NewerSection { tag, found, newest } => write!(
                f,
                "this save's '{tag}' part was made by a newer version of the game (version {found}; this game reads up to {newest})"
            ),
            SaveError::UnknownCritical { tag, version } => write!(
                f,
                "this save has a '{tag}' part (version {version}) that a newer version of the game made and this game doesn't know; it can't be left out, so the save can't be loaded here"
            ),
            SaveError::Damaged(why) => write!(f, "the save is damaged ({why})"),
            SaveError::Missing(tag) => write!(f, "the save has no '{tag}' part"),
            SaveError::NoSave(name) => write!(f, "there's no save called '{name}'"),
            SaveError::Io(e) => write!(f, "couldn't read or write the save ({e})"),
        }
    }
}

impl std::error::Error for SaveError {}

impl SaveError {
    /// Was the save made by a newer game (so a newer build can still open it)? Used to tell the player so when such
    /// a save is kept aside (outside review SV-01).
    pub fn from_a_newer_game(&self) -> bool {
        matches!(
            self,
            SaveError::NewerFormat { .. }
                | SaveError::NewerSection { .. }
                | SaveError::UnknownCritical { .. }
        )
    }
}

// ------------------------------------------------------------------------------------------------------------
// To bytes and back
// ------------------------------------------------------------------------------------------------------------

/// A section as it sits in the file: tag, version, bytes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct RawSection {
    tag: String,
    version: u16,
    data: Vec<u8>,
}

// Critical sections, and what a load had to skip (outside review SV-03 / P-08 rule 3): `format/critical.rs`.
mod critical;
pub use critical::{sections_in, with_extra_section, with_section_version};

/// A save read from its bytes ([`SaveFile::load_bytes`]): the save, the warnings, and the tags of the sections this
/// game had to skip (unknown, or written by a newer game). Something skipped means the file holds more than this
/// game read, so it must not be saved over (see `format/critical.rs`).
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedSave {
    pub file: SaveFile,
    pub warnings: Vec<String>,
    pub skipped: Vec<String>,
}

impl SaveFile {
    /// The whole save as bytes, ready to write (see the file header for the layout). The `!sky` section is added
    /// last, and only when the sky holds something (Spike 1 bridge K3): with an empty sky the bytes are exactly what
    /// the writer before the bridge made.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        let mut sections = vec![
            raw(INFO, &self.info)?,
            raw(WORLD, &self.world)?,
            raw(CHUNKS, &self.chunks)?,
            raw(PLAYERS, &self.players)?,
            raw(PIECES, &self.pieces)?,
            raw(SIM, &self.sim)?,
            raw(TUNING, &self.tuning_ron)?,
            raw(SHIPS, &self.ships)?,
        ];
        if !self.sky.is_empty() {
            sections.push(raw(SKY, &self.sky)?);
        }
        // Spike 1 M3: only when someone is aboard, so every other save stays byte for byte as before.
        if !self.aboard.is_empty() {
            sections.push(raw(ABOARD, &self.aboard)?);
        }
        // Spike 1 M3 F2: only when an older build would lose something, so every other save stays as before. Plan
        // G-0045 slice 2: at version 1 (byte for byte as before) unless a body that isn't a ship is in it.
        if !self.floating.is_empty() {
            sections.push(if self.floating.needs_v2() {
                raw_at(FLOATING, 2, &self.floating)?
            } else {
                raw_at(
                    FLOATING,
                    1,
                    &crate::floating::v1::FloatingSection::from(&self.floating),
                )?
            });
        }
        // Background walls (G-0039): only when a back wall differs from the natural one.
        if !self.background.is_empty() {
            sections.push(raw(BACKGROUND, &self.background)?);
        }
        // Mining crumbs (G-0039 part B): only when someone collected something or crumbs wait to pack.
        if !self.crumbs.is_empty() {
            sections.push(raw(CRUMBS, &self.crumbs)?);
        }
        // The scenario's loose-piece list (fix run 16, E-0079): only when the scenario dropped loose pieces.
        if !self.loose.is_empty() {
            sections.push(raw(LOOSE, &self.loose)?);
        }
        // Room cargo (plan G-0056): only when some body holds a grain.
        if !self.cargo.is_empty() {
            sections.push(raw(CARGO, &self.cargo)?);
        }
        // Ship tests S4: only when some room holds water or cargo.
        if !self.room_pull.is_empty() {
            sections.push(raw(ROOM_PULL, &self.room_pull)?);
        }
        // HS-0: only when a player made or touched something.
        if !self.authors.is_empty() {
            sections.push(raw(AUTHORS, &self.authors)?);
        }
        if !self.people.is_empty() {
            sections.push(raw(PEOPLE, &self.people)?);
        }
        if !self.out_tray.is_empty() {
            sections.push(raw(OUT_TRAY, &self.out_tray)?);
        }
        pack(&sections)
    }

    /// Read a save from its bytes. Returns the save and any warnings (sections skipped). Never panics: a broken,
    /// cut-off or newer file gives an error that says why. (The game uses [`SaveFile::load_bytes`], which also says
    /// which sections were skipped.)
    pub fn from_bytes(bytes: &[u8]) -> Result<(SaveFile, Vec<String>), SaveError> {
        SaveFile::load_bytes(bytes).map(|l| (l.file, l.warnings))
    }

    /// Read a save from its bytes, like [`SaveFile::from_bytes`], and also list the sections this game skipped.
    pub fn load_bytes(bytes: &[u8]) -> Result<LoadedSave, SaveError> {
        read_sections(unpack_sections(bytes)?)
    }
}

/// The magic word and the format version: is this a save, and one this game can read?
fn check_header(bytes: &[u8]) -> Result<(), SaveError> {
    if bytes.len() < MAGIC.len() || bytes[..MAGIC.len()] != MAGIC {
        // A file cut off inside the magic word is a damaged save; anything else isn't a save at all.
        return if !bytes.is_empty() && MAGIC.starts_with(bytes) {
            Err(damaged("the file is cut short"))
        } else {
            Err(SaveError::NotASave)
        };
    }
    let version = read_u32(bytes, 8).ok_or_else(|| damaged("the file is cut short"))?;
    match version {
        1 => Ok(()),
        0 => Err(damaged("its format number is 0")),
        found => Err(SaveError::NewerFormat {
            found,
            newest: FORMAT_VERSION,
        }),
    }
}

/// One section's bytes, with the version this game writes it at.
fn raw<T: Serialize>(tag: &str, value: &T) -> Result<RawSection, SaveError> {
    let version = SECTIONS.iter().find(|s| s.0 == tag).map_or(1, |s| s.1);
    raw_at(tag, version, value)
}

/// One section's bytes at a given version (plan G-0045 slice 2: `!floating` is written at 1 or 2 as needed).
fn raw_at<T: Serialize>(tag: &str, version: u16, value: &T) -> Result<RawSection, SaveError> {
    let data = postcard::to_allocvec(value)
        .map_err(|e| SaveError::Io(format!("couldn't encode the '{tag}' part: {e}")))?;
    Ok(RawSection {
        tag: tag.to_string(),
        version,
        data,
    })
}

/// Sections → the file's bytes: header, checksum, packed body.
fn pack(sections: &[RawSection]) -> Result<Vec<u8>, SaveError> {
    let body = postcard::to_allocvec(sections)
        .map_err(|e| SaveError::Io(format!("couldn't encode the save: {e}")))?;
    let packed = lz4_flex::block::compress(&body);
    let mut tail = Vec::with_capacity(4 + packed.len());
    tail.extend_from_slice(&(body.len() as u32).to_le_bytes());
    tail.extend_from_slice(&packed);
    let mut out = Vec::with_capacity(HEADER_LEN + packed.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&fnv1a(&tail).to_le_bytes());
    out.extend_from_slice(&tail);
    Ok(out)
}

/// Format 1: check the checksum, unpack the body, and split it into its sections (not yet read). The header's magic
/// word and version are checked first, so this also serves `critical.rs`'s helpers.
fn unpack_sections(bytes: &[u8]) -> Result<Vec<RawSection>, SaveError> {
    check_header(bytes)?;
    if bytes.len() < HEADER_LEN {
        return Err(damaged("the file is cut short"));
    }
    let stored = u64::from_le_bytes(bytes[12..20].try_into().unwrap_or_default());
    if fnv1a(&bytes[20..]) != stored {
        return Err(damaged(
            "its checksum doesn't match: part of it is missing or changed",
        ));
    }
    let body_len = read_u32(bytes, 20).unwrap_or(0) as usize;
    if body_len > MAX_BODY_BYTES {
        return Err(damaged("it claims to be bigger than any world"));
    }
    let body = lz4_flex::block::decompress(&bytes[HEADER_LEN..], body_len)
        .map_err(|e| damaged(&format!("it couldn't be unpacked: {e}")))?;
    if body.len() != body_len {
        return Err(damaged("it unpacked to the wrong size"));
    }
    decode_all(&body, "the list of parts")
}

/// Read every section into a [`SaveFile`]: known ones decoded, unknown ones skipped with a warning (see the file
/// header for the rules).
fn read_sections(sections: Vec<RawSection>) -> Result<LoadedSave, SaveError> {
    read_sections_knowing(sections, &SECTIONS)
}

/// [`read_sections`] with a given table of known sections. WHY a parameter: a test reads a save exactly as an older
/// build would, with that build's shorter table (the bridge's `!sky` test: a build before it refuses a save that
/// holds the sky). The game always passes [`SECTIONS`].
fn read_sections_knowing(
    sections: Vec<RawSection>,
    known: &[(&'static str, u16, bool)],
) -> Result<LoadedSave, SaveError> {
    let mut file = SaveFile::default();
    let mut warnings = Vec::new();
    let mut skipped = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for s in sections {
        let Some(&(tag, newest, required)) = known.iter().find(|k| k.0 == s.tag) else {
            // A critical part must never be left out: refuse the load (SV-03; `format/critical.rs`).
            if critical::is_critical(&s.tag) {
                return Err(SaveError::UnknownCritical {
                    tag: s.tag,
                    version: s.version,
                });
            }
            warnings.push(format!(
                "skipped the save's '{}' part: this game doesn't know it (made by a newer version?)",
                s.tag
            ));
            skipped.push(s.tag);
            continue;
        };
        if seen.contains(&s.tag) {
            warnings.push(format!(
                "the save has a second '{tag}' part; the first was used"
            ));
            continue;
        }
        if s.version == 0 || s.version > newest {
            if required || s.version == 0 || critical::is_critical(tag) {
                return Err(SaveError::NewerSection {
                    tag: tag.to_string(),
                    found: s.version,
                    newest,
                });
            }
            warnings.push(format!(
                "skipped the save's '{tag}' part: made by a newer version of the game (version {}; this game reads up to {newest})",
                s.version
            ));
            skipped.push(s.tag);
            continue;
        }
        seen.push(s.tag.clone());
        decode_section(&mut file, tag, s.version, &s.data)?;
    }
    for &(tag, _, required) in known {
        if required && !seen.iter().any(|t| t == tag) {
            return Err(SaveError::Missing(tag));
        }
    }
    Ok(LoadedSave {
        file,
        warnings,
        skipped,
    })
}

/// Decode one known section, at `version` (already checked to be one this game reads), into its field of `file`.
/// Every section is at version 1 except `pieces` and `sim`, whose older versions are read with their old structs and
/// turned into the current ones.
fn decode_section(
    file: &mut SaveFile,
    tag: &'static str,
    version: u16,
    data: &[u8],
) -> Result<(), SaveError> {
    match tag {
        INFO => file.info = decode_all(data, tag)?,
        WORLD => file.world = decode_all(data, tag)?,
        CHUNKS => file.chunks = decode_all(data, tag)?,
        PLAYERS => file.players = decode_all(data, tag)?,
        PIECES if version == 1 => file.pieces = decode_all::<v1::PiecesSection>(data, tag)?.into(),
        PIECES if version == 2 => file.pieces = decode_all::<v2::PiecesSection>(data, tag)?.into(),
        PIECES => file.pieces = decode_all(data, tag)?,
        SIM if version == 1 => file.sim = decode_all::<sim_v1::SimSection>(data, tag)?.into(),
        SIM => file.sim = decode_all(data, tag)?,
        TUNING => file.tuning_ron = decode_all(data, tag)?,
        SHIPS => file.ships = decode_all(data, tag)?,
        SKY => file.sky = decode_all(data, tag)?,
        ABOARD => file.aboard = decode_all(data, tag)?,
        // Plan G-0045 slice 2: version 1 (every save before it, and every save whose entries are all ships).
        FLOATING if version == 1 => {
            file.floating = decode_all::<crate::floating::v1::FloatingSection>(data, tag)?.into()
        }
        FLOATING => file.floating = decode_all(data, tag)?,
        BACKGROUND => file.background = decode_all(data, tag)?,
        CRUMBS => file.crumbs = decode_all(data, tag)?,
        LOOSE => file.loose = decode_all(data, tag)?, // fix run 16 (E-0079)
        CARGO => file.cargo = decode_all(data, tag)?, // plan G-0056 (room cargo)
        ROOM_PULL => file.room_pull = decode_all(data, tag)?, // ship tests S4
        AUTHORS => file.authors = decode_all(data, tag)?, // HS-0
        PEOPLE => file.people = decode_all(data, tag)?, // HS-0
        OUT_TRAY => file.out_tray = decode_all(data, tag)?, // HS-0
        _ => {}
    }
    Ok(())
}

/// Decode `T` from `data` with postcard, insisting every byte is used. WHY insist: leftover bytes mean the section
/// was written as something else (a different version), and reading it as this would give nonsense.
fn decode_all<T: DeserializeOwned>(data: &[u8], what: &str) -> Result<T, SaveError> {
    let (value, rest) = postcard::take_from_bytes::<T>(data)
        .map_err(|e| damaged(&format!("its '{what}' part couldn't be read: {e}")))?;
    if !rest.is_empty() {
        return Err(damaged(&format!(
            "its '{what}' part has {} bytes too many",
            rest.len()
        )));
    }
    Ok(value)
}

/// The little-endian u32 at `at`, if the bytes reach that far.
fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(b.try_into().ok()?))
}

/// FNV-1a, 64 bits: a simple, well-known checksum (the same one the world fingerprint uses). Catches damaged and
/// cut-off files; it isn't protection against someone changing a save on purpose (nothing needs that).
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn damaged(why: &str) -> SaveError {
    SaveError::Damaged(why.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A save with something in every section (not a real world; the format doesn't care).
    pub(crate) fn sample() -> SaveFile {
        SaveFile {
            info: SaveInfo {
                game_build: "test".into(),
                saved_unix_s: 1_800_000_000,
            },
            world: WorldSection {
                seed: 7,
                chunks_x: 4,
                chunks_y: 2,
                scenario_name: "collapse-lab".into(),
                scenario_ron: "(seed: 7, start_block_x: 12)".into(),
                generator_version: 1,
                whole_world: false,
            },
            chunks: vec![
                ChunkSave {
                    cx: 1,
                    cy: 0,
                    cells: (0..4096).map(|i| (i % 7) as u8).collect(),
                },
                ChunkSave {
                    cx: 3,
                    cy: 1,
                    cells: vec![3; 4096],
                },
            ],
            players: vec![PlayerSave {
                id: 0,
                x: 100.25,
                y: -3.5,
                vx: 12.0,
                vy: -225.0,
                facing: -1,
                mining_cell: Some(((1, 2), (3, 4))),
                struggle_count: 9,
                exit_armed: true,
                place_material: 4,
                place_tool: 1,
                ..Default::default()
            }],
            pieces: PiecesSection {
                next_id: 5,
                broken_off: 4,
                pieces: vec![PieceSave {
                    id: 4,
                    w: 8,
                    h: 16,
                    cells: vec![3; 128],
                    origin: (-8, 40),
                    x: 4.0,
                    y: 48.0,
                    angle: 0.25,
                    asleep: false,
                    body: Some(BodySave {
                        x: 0.25,
                        y: -3.0,
                        cos: 0.96891,
                        sin: 0.247404,
                        vx: 0.5,
                        vy: -2.0,
                        spin: 0.1,
                    }),
                    last_good: (4.0, 47.5, 0.25),
                    frozen: true,
                    keep_body: true,
                    motion: Some(MotionSave {
                        vx: 30.0,
                        vy: -120.5,
                        spin: 0.75,
                        slow_ticks: 12,
                        born: 1200,
                    }),
                }],
                waiting: vec![(3, 4, 2)],
                dormant: vec![(9, 9, 0xdead_beef)],
                looked: true,
                seam_col: 2,
                carved: Some(vec![(0, 5), (1, 5)]),
                lost_pieces: 1,
            },
            sim: SimSection {
                tick: 1234,
                awake: vec![0, 5],
                crumb_chunks: vec![5],
                held_by_player: vec![(0, vec![1, 2])],
                fades: vec![(100, 40), (255, 127)],
            },
            tuning_ron: "(planet_g: 0.38)".into(),
            ships: Default::default(),
            sky: Default::default(),
            aboard: crate::AboardSection {
                players: vec![crate::AboardPlayerSave {
                    id: 1,
                    ship: 9,
                    x: -5.25,
                    y: -42.0,
                    vx: 3.5,
                    vy: 0.0,
                    extra_accel: (-150.0, 0.0),
                }],
                felt: vec![(9, 12.5, -3.0, 0.25)],
            },
            floating: Default::default(), // M3 F2: its own tests (`floating.rs`, below)
            background: Default::default(), // background walls: its own tests (`background.rs`)
            crumbs: Default::default(),   // mining crumbs: its own tests (`crumbs.rs`)
            loose: Default::default(),    // fix run 16: its own tests (`loose.rs`)
            cargo: Default::default(),    // plan G-0056: its own tests (`cargo.rs`)
            room_pull: Default::default(), // ship tests S4: its own tests (`room_pull.rs`)
            authors: Default::default(),  // HS-0: its own tests (`authors.rs`)
            people: Default::default(),   // HS-0: `sa_server` `save.rs`, and the frozen sections
            out_tray: Default::default(), // HS-0: `sa_server` `space/out_tray.rs`, and the same
        }
    }

    /// The writer exactly as it was before the bridge (main 2a11a34's `to_bytes`, copied): the eight sections, packed.
    fn main_writer(s: &SaveFile) -> Vec<u8> {
        let sections = vec![
            raw(INFO, &s.info).unwrap(),
            raw(WORLD, &s.world).unwrap(),
            raw(CHUNKS, &s.chunks).unwrap(),
            raw(PLAYERS, &s.players).unwrap(),
            raw(PIECES, &s.pieces).unwrap(),
            raw(SIM, &s.sim).unwrap(),
            raw(TUNING, &s.tuning_ron).unwrap(),
            raw(SHIPS, &s.ships).unwrap(),
        ];
        pack(&sections).unwrap()
    }

    /// Spike 1 bridge K3: with an empty sky a save is byte for byte what the writer before the bridge made (so older
    /// builds load it, and every save size in the harness is unchanged).
    #[test]
    fn an_empty_sky_save_is_byte_identical_to_the_writer_before_the_bridge() {
        let mut s = sample();
        // WHY no one aboard: M3's optional `aboard` section (merged after the bridge) isn't part of the writer this
        // test copies; it has its own "written only when used" test. This test is about the sky alone.
        s.aboard = Default::default();
        assert_eq!(s.to_bytes().unwrap(), main_writer(&s));
        let blank = SaveFile::default();
        assert_eq!(blank.to_bytes().unwrap(), main_writer(&blank));
    }

    /// Spike 1 bridge K3: a build from before the bridge (its table of known sections, the first eight rows) refuses a
    /// save that holds the sky (`UnknownCritical`, so the save is kept aside, never loaded without its sky and saved
    /// over), and still loads one whose sky is empty.
    #[test]
    fn a_build_without_the_sky_refuses_a_save_holding_it() {
        // WHY no one aboard: the "older build" here is the first eight rows, which don't know M3's optional `aboard`
        // section either; it would skip it (with a warning) and the comparison below is about the sky alone.
        let no_aboard = || SaveFile {
            aboard: Default::default(),
            ..sample()
        };
        let mut s = no_aboard();
        s.sky.chunks.push(crate::SkyChunkSave {
            cx: 1,
            cy: -3,
            cells: vec![3; 4096],
        });
        let old_table = &SECTIONS[..8];
        let holding_sky = unpack_sections(&s.to_bytes().unwrap()).unwrap();
        let Err(e) = read_sections_knowing(holding_sky, old_table) else {
            panic!("a build without the sky loaded a save holding it");
        };
        assert_eq!(
            e,
            SaveError::UnknownCritical {
                tag: "!sky".into(),
                version: 1
            }
        );
        let empty = unpack_sections(&no_aboard().to_bytes().unwrap()).unwrap();
        let loaded = read_sections_knowing(empty, old_table).unwrap();
        assert_eq!(
            loaded.file,
            no_aboard(),
            "an empty sky: the older build loads it all"
        );
    }

    /// Spike 1 M3 slice F2 (the plan: "an older build must never save over room water it can't read"): a build from
    /// before F2 (the first ten rows of the table) refuses a save holding room water (`UnknownCritical`, so the save
    /// is kept aside), and a save with no `!floating` section is exactly what that build wrote and still loads.
    #[test]
    fn a_build_without_floating_refuses_a_save_holding_room_water() {
        let old_table = &SECTIONS[..10];
        let mut s = sample();
        s.floating.ships.push(crate::ShipRoomsSave {
            id: 4,
            w: 2,
            h: 1,
            kinds: vec![(0, 2)],
            rooms: vec![(1, 2)],
            water: vec![2],
            ..Default::default()
        });
        let holding = unpack_sections(&s.to_bytes().unwrap()).unwrap();
        let Err(e) = read_sections_knowing(holding, old_table) else {
            panic!("a build without F2 loaded a save holding room water");
        };
        assert_eq!(
            e,
            SaveError::UnknownCritical {
                tag: "!floating".into(),
                version: 1
            }
        );
        let dry = unpack_sections(&sample().to_bytes().unwrap()).unwrap();
        let loaded = read_sections_knowing(dry, old_table).unwrap();
        assert_eq!(
            loaded.file,
            sample(),
            "no room water: the older build loads it all"
        );
    }

    /// Plan G-0045 slice 2: a save whose `!floating` holds only ships writes it at version 1 (what every older build
    /// reads); one holding a body that isn't a ship (a raft) writes version 2, which comes back exactly here and which
    /// a build reading only version 1 refuses (`NewerSection`: the save is kept aside, never loaded dry).
    #[test]
    fn floating_is_written_at_version_2_only_for_a_body_that_isnt_a_ship() {
        let entry = |made_as_ship: bool| crate::ShipRoomsSave {
            id: 4,
            w: 2,
            h: 1,
            kinds: vec![(0, 2)],
            rooms: vec![(1, 2)],
            water: vec![2],
            made_as_ship,
            ..Default::default()
        };
        let version_of = |s: &SaveFile| {
            let bytes = s.to_bytes().unwrap();
            let all = crate::sections_in(&bytes).unwrap();
            all.into_iter().find(|t| t.0 == FLOATING).map(|t| t.1)
        };
        let mut ship = sample();
        ship.floating.ships.push(entry(true));
        assert_eq!(
            version_of(&ship),
            Some(1),
            "only ships: version 1, as before"
        );
        let mut raft = sample();
        raft.floating.ships.push(entry(false));
        assert_eq!(version_of(&raft), Some(2), "a raft: version 2");
        let (back, warnings) = SaveFile::from_bytes(&raft.to_bytes().unwrap()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, raft, "version 2 comes back exactly");
        let (back, _) = SaveFile::from_bytes(&ship.to_bytes().unwrap()).unwrap();
        assert_eq!(back, ship, "version 1 comes back as ships");
        let mut older: Vec<(&'static str, u16, bool)> = SECTIONS.to_vec();
        for row in older.iter_mut().filter(|r| r.0 == FLOATING) {
            row.1 = 1; // a build from before slice 2 reads `!floating` up to version 1
        }
        let holding = unpack_sections(&raft.to_bytes().unwrap()).unwrap();
        assert_eq!(
            read_sections_knowing(holding, &older).unwrap_err(),
            SaveError::NewerSection {
                tag: FLOATING.into(),
                found: 2,
                newest: 1
            }
        );
        let ships_only = unpack_sections(&ship.to_bytes().unwrap()).unwrap();
        assert!(read_sections_knowing(ships_only, &older).is_ok());
    }

    /// Background walls (G-0039): a build from before them (the first eleven rows of the table) refuses a save
    /// holding a changed back wall (`UnknownCritical`, so the save is kept aside), and a save whose back walls
    /// nobody changed has no `!background` section and still loads there.
    #[test]
    fn a_build_without_background_refuses_a_save_holding_back_walls() {
        let old_table = &SECTIONS[..11];
        let mut s = sample();
        s.background.chunks.push(crate::BackChunkSave {
            cx: 2,
            cy: 9,
            cells: vec![0x83; 4096],
        });
        let holding = unpack_sections(&s.to_bytes().unwrap()).unwrap();
        let Err(e) = read_sections_knowing(holding, old_table) else {
            panic!("a build without background walls loaded a save holding one");
        };
        assert_eq!(
            e,
            SaveError::UnknownCritical {
                tag: "!background".into(),
                version: 1
            }
        );
        let plain = unpack_sections(&sample().to_bytes().unwrap()).unwrap();
        let loaded = read_sections_knowing(plain, old_table).unwrap();
        assert_eq!(loaded.file, sample(), "no back wall changed: loads it all");
    }

    /// Merge of the bridge (`!sky`) and M3 slice B (`aboard`): a save holding both writes both, in table order, and
    /// both come back exactly.
    #[test]
    fn a_save_with_the_sky_and_someone_aboard_keeps_both() {
        let mut s = sample();
        assert!(!s.aboard.is_empty(), "the sample has someone aboard");
        s.sky.chunks.push(crate::SkyChunkSave {
            cx: 2,
            cy: -5,
            cells: vec![3; 4096],
        });
        let bytes = s.to_bytes().unwrap();
        let tags: Vec<String> = crate::sections_in(&bytes)
            .unwrap()
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert_eq!(
            &tags[tags.len() - 2..],
            &["!sky".to_string(), "aboard".to_string()]
        );
        let (back, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, s);
    }

    #[test]
    fn every_section_comes_back_exactly() {
        let s = sample();
        let bytes = s.to_bytes().unwrap();
        assert_eq!(&bytes[..8], b"SA-SAVE\0");
        let (back, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, s);
    }

    #[test]
    fn a_world_of_air_packs_small() {
        // LZ4 squeezes runs: 50 chunks of air are a few hundred bytes, not 200 KB.
        let mut s = sample();
        s.chunks = (0..50)
            .map(|i| ChunkSave {
                cx: i,
                cy: 0,
                cells: vec![0; 4096],
            })
            .collect();
        let n = s.to_bytes().unwrap().len();
        assert!(n < 3_000, "{n} bytes");
    }

    #[test]
    fn a_file_that_is_not_a_save_says_so() {
        for bytes in [&b""[..], b"hello", b"(seed: 1)", b"SA-SAVX\0\x01\0\0\0"] {
            assert_eq!(SaveFile::from_bytes(bytes), Err(SaveError::NotASave));
        }
    }

    #[test]
    fn a_save_from_a_newer_game_says_so() {
        let mut bytes = sample().to_bytes().unwrap();
        bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
        let e = SaveFile::from_bytes(&bytes).unwrap_err();
        assert_eq!(
            e,
            SaveError::NewerFormat {
                found: 2,
                newest: 1
            }
        );
        assert!(e.to_string().contains("newer version"), "{e}");
    }

    #[test]
    fn every_cut_off_length_is_an_error_never_a_panic() {
        let bytes = sample().to_bytes().unwrap();
        for len in 0..bytes.len() {
            let r = SaveFile::from_bytes(&bytes[..len]);
            assert!(r.is_err(), "cut at {len} bytes still loaded");
        }
    }

    #[test]
    fn a_changed_byte_anywhere_is_caught() {
        let bytes = sample().to_bytes().unwrap();
        // Every byte after the format number: the checksum catches it (or the magic/version check does).
        for at in 12..bytes.len() {
            let mut b = bytes.clone();
            b[at] ^= 0x5a;
            assert!(
                matches!(SaveFile::from_bytes(&b), Err(SaveError::Damaged(_))),
                "byte {at}"
            );
        }
    }

    #[test]
    fn garbage_with_a_good_header_and_checksum_never_panics() {
        // Someone (or a bug) writes nonsense but a correct checksum: every part must still fail cleanly.
        let mut seed = 0x1234_5678_u64;
        for round in 0..300 {
            let len = 4 + (round * 7) % 200;
            let body: Vec<u8> = (0..len)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 33) as u8
                })
                .collect();
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&MAGIC);
            bytes.extend_from_slice(&1u32.to_le_bytes());
            bytes.extend_from_slice(&fnv1a(&body).to_le_bytes());
            bytes.extend_from_slice(&body);
            let _ = SaveFile::from_bytes(&bytes); // an error is fine; a panic fails the test
        }
        // A body that claims to be enormous is refused before anything is unpacked.
        let mut tail = (u32::MAX).to_le_bytes().to_vec();
        tail.extend_from_slice(&[0; 16]);
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&fnv1a(&tail).to_le_bytes());
        bytes.extend_from_slice(&tail);
        assert!(matches!(
            SaveFile::from_bytes(&bytes),
            Err(SaveError::Damaged(_))
        ));
    }

    /// The sample's sections, as they'd be written.
    fn sample_sections() -> Vec<RawSection> {
        let s = sample();
        vec![
            raw(INFO, &s.info).unwrap(),
            raw(WORLD, &s.world).unwrap(),
            raw(CHUNKS, &s.chunks).unwrap(),
            raw(PLAYERS, &s.players).unwrap(),
            raw(PIECES, &s.pieces).unwrap(),
            raw(SIM, &s.sim).unwrap(),
            raw(TUNING, &s.tuning_ron).unwrap(),
            raw(ABOARD, &s.aboard).unwrap(), // Spike 1 M3 (the sample has someone aboard)
        ]
    }

    /// A `pieces` section written at version 1 (M6 before the M4 fixes, as in the committed fixture) still reads: the
    /// new fields take their "not saved" values (carving worked out at load, nothing frozen, last good = its pose).
    #[test]
    fn a_version_1_pieces_section_still_reads() {
        let s = sample();
        let old = v1::PiecesSection {
            next_id: s.pieces.next_id,
            broken_off: s.pieces.broken_off,
            pieces: s
                .pieces
                .pieces
                .iter()
                .map(|p| v1::PieceSave {
                    id: p.id,
                    w: p.w,
                    h: p.h,
                    cells: p.cells.clone(),
                    origin: p.origin,
                    x: p.x,
                    y: p.y,
                    angle: p.angle,
                    asleep: p.asleep,
                    body: p.body,
                })
                .collect(),
            waiting: s.pieces.waiting.clone(),
            dormant: s.pieces.dormant.clone(),
            looked: s.pieces.looked,
            seam_col: s.pieces.seam_col,
        };
        let mut sections = sample_sections();
        sections[4] = RawSection {
            tag: PIECES.into(),
            version: 1,
            data: postcard::to_allocvec(&old).unwrap(),
        };
        let (back, warnings) = SaveFile::from_bytes(&pack(&sections).unwrap()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let p = &back.pieces.pieces[0];
        assert_eq!((p.last_good, p.frozen), ((4.0, 48.0, 0.25), false));
        assert_eq!(
            (back.pieces.carved.clone(), back.pieces.lost_pieces),
            (None, 0)
        );
        assert_eq!(
            (p.cells.clone(), p.body, back.pieces.waiting.clone()),
            (
                s.pieces.pieces[0].cells.clone(),
                s.pieces.pieces[0].body,
                s.pieces.waiting.clone()
            )
        );
        // And a version 1 section read as version 2 (or the other way round) is caught, not misread.
        sections[4].version = 2;
        assert!(matches!(
            SaveFile::from_bytes(&pack(&sections).unwrap()),
            Err(SaveError::Damaged(_))
        ));
    }

    /// A `pieces` section written at version 2 (the M4 fixes, before slices 3–4) still reads: no piece keeps its
    /// body, and the motion is left for the game to take from the saved body. A `sim` section at version 1 reads
    /// with no fading crumbs.
    #[test]
    fn a_version_2_pieces_section_and_a_version_1_sim_section_still_read() {
        let s = sample();
        let old = v2::PiecesSection {
            next_id: s.pieces.next_id,
            broken_off: s.pieces.broken_off,
            pieces: (s.pieces.pieces.iter())
                .map(|p| v2::PieceSave {
                    id: p.id,
                    w: p.w,
                    h: p.h,
                    cells: p.cells.clone(),
                    origin: p.origin,
                    x: p.x,
                    y: p.y,
                    angle: p.angle,
                    asleep: p.asleep,
                    body: p.body,
                    last_good: p.last_good,
                    frozen: p.frozen,
                })
                .collect(),
            waiting: s.pieces.waiting.clone(),
            dormant: s.pieces.dormant.clone(),
            looked: s.pieces.looked,
            seam_col: s.pieces.seam_col,
            carved: s.pieces.carved.clone(),
            lost_pieces: s.pieces.lost_pieces,
        };
        let old_sim = sim_v1::SimSection {
            tick: s.sim.tick,
            awake: s.sim.awake.clone(),
            crumb_chunks: s.sim.crumb_chunks.clone(),
            held_by_player: s.sim.held_by_player.clone(),
        };
        let mut sections = sample_sections();
        sections[4] = RawSection {
            tag: PIECES.into(),
            version: 2,
            data: postcard::to_allocvec(&old).unwrap(),
        };
        sections[5] = RawSection {
            tag: SIM.into(),
            version: 1,
            data: postcard::to_allocvec(&old_sim).unwrap(),
        };
        let (back, warnings) = SaveFile::from_bytes(&pack(&sections).unwrap()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut want = s.clone();
        for p in &mut want.pieces.pieces {
            (p.keep_body, p.motion) = (false, None);
        }
        want.sim.fades.clear();
        assert_eq!(back, want, "everything else exactly as saved");
        // A version 2 section read as version 3 is caught, not misread.
        sections[4].version = 3;
        assert!(matches!(
            SaveFile::from_bytes(&pack(&sections).unwrap()),
            Err(SaveError::Damaged(_))
        ));
    }

    #[test]
    fn an_unknown_section_is_skipped_with_a_warning() {
        // Spike 1 may add a separate water layer: an older game skips it and loads everything else.
        let mut sections = sample_sections();
        sections.insert(
            3,
            RawSection {
                tag: "water".into(),
                version: 1,
                data: vec![1, 2, 3, 4, 5],
            },
        );
        let (back, warnings) = SaveFile::from_bytes(&pack(&sections).unwrap()).unwrap();
        assert_eq!(back, sample());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("'water'"), "{warnings:?}");
    }

    #[test]
    fn a_newer_optional_section_is_skipped_and_a_newer_required_one_stops_the_load() {
        let mut sections = sample_sections();
        sections[5].version = 3; // sim (this game reads up to 2)
        sections[5].data = vec![9, 9, 9];
        let (back, warnings) = SaveFile::from_bytes(&pack(&sections).unwrap()).unwrap();
        assert_eq!(back.sim, SimSection::default(), "skipped");
        assert_eq!(back.chunks, sample().chunks, "the rest loaded");
        assert!(warnings[0].contains("'sim'"), "{warnings:?}");

        let mut sections = sample_sections();
        sections[2].version = 2; // chunks
        assert!(matches!(
            SaveFile::from_bytes(&pack(&sections).unwrap()),
            Err(SaveError::NewerSection { ref tag, found: 2, newest: 1 }) if tag == "chunks"
        ));
    }

    #[test]
    fn a_missing_required_section_or_a_misread_one_is_an_error() {
        let mut sections = sample_sections();
        sections.remove(1); // world
        assert_eq!(
            SaveFile::from_bytes(&pack(&sections).unwrap()),
            Err(SaveError::Missing("world"))
        );
        // Optional sections may be missing: the game uses its defaults.
        let sections: Vec<RawSection> = sample_sections().into_iter().take(3).collect();
        let (back, _) = SaveFile::from_bytes(&pack(&sections).unwrap()).unwrap();
        assert!(back.players.is_empty() && back.tuning_ron.is_empty());
        // A section whose bytes don't fit what its tag says (a bug, or a version mix-up) is damaged, not nonsense.
        let mut sections = sample_sections();
        sections[1].data.push(0);
        assert!(matches!(
            SaveFile::from_bytes(&pack(&sections).unwrap()),
            Err(SaveError::Damaged(_))
        ));
    }

    #[test]
    fn errors_read_as_plain_sentences() {
        for e in [
            SaveError::NotASave,
            SaveError::Damaged("x".into()),
            SaveError::Missing("world"),
            SaveError::NoSave("default".into()),
            SaveError::Io("denied".into()),
        ] {
            let text = e.to_string();
            assert!(text.len() > 10 && !text.contains("Err"), "{text}");
        }
    }
}
