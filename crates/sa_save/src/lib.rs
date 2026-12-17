//! # sa_save: SAVE FILES (milestone M6, plan G-0018)
//!
//! **What it's for.** Quit the game and start it again: the same world, down to every pixel, every falling piece
//! and where you stood. This crate is the save file itself: what's in it, how it turns into bytes and back, and how
//! it's written to disk without ever leaving you without a good save. It knows nothing about how the server works
//! inside: the server fills a [`SaveFile`] (`sa_server/src/save.rs`), the session writes it (`sa_client`), and this
//! crate only checks and packs it.
//!
//! ```text
//!   Server::snapshot() ──► SaveFile ──► to_bytes() ──► write_save(): .sav.tmp, rotate backups, rename ──► saves/
//!   saves/ ──► read_save() ──► SaveFile::from_bytes() (version check, checksum, sections) ──► Server::restore()
//! ```
//!
//! **What a save holds** (one tagged *section* each, so later versions can add more):
//! - `info`: which game build wrote it and when.
//! - `world`: seed, size, the whole scenario it started from (as text), the generator version. Untouched ground is
//!   generated again from these, so saves stay small.
//! - `chunks`: only the chunks that changed since the world was generated (every byte: material + flags).
//! - `players`, `pieces` (falling pieces, their pixels, pose, speed and rest check), `sim` (which chunks were awake,
//!   which crumbs may fade, the tick), `tuning` (the F5 numbers, as readable text). Flying pixel particles are never
//!   in a save: the server lands them first (M4 slices 3–4).
//!
//! **Old saves keep loading.** The file starts with a format version; each section has its own version too. A save
//! from a newer game says so plainly instead of crashing, and a section this game doesn't know (Spike 1's water
//! layer, say) is skipped with a warning. A committed test file (`tests/fixtures/v1-*.sav`) must always load.
//!
//! Files: `format.rs` (the sections and the bytes), `file.rs` (disk: safe writing, backups, `last.txt`), `ships.rs`
//! (M5: the `ships` section: which pieces are ships and crates, who is riding).

mod file;
mod format;
mod ships;

pub use file::{
    MAX_BACKUPS, SaveFileInfo, backup_path, file_info, read_last, read_save, remove_save_files,
    save_path, valid_name, write_last, write_save,
};
pub use format::{
    BodySave, ChunkSave, FORMAT_VERSION, MAGIC, MotionSave, PieceSave, PiecesSection, PlayerSave,
    SaveError, SaveFile, SaveInfo, SimSection, WorldSection,
};
pub use ships::{CrateSave, ShipSave, ShipsSection};
