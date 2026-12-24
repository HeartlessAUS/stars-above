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
//! - `!sky` (Spike 1 bridge): the sky's chunks that changed, in a critical section written only when the sky holds
//!   something (`sky.rs`).
//! - `aboard` (Spike 1 M3): players standing aboard ships, in the ship's frame (`aboard.rs`).
//! - `!floating` (Spike 1 M3 slice F2): ships' rooms and room water, critical, written only when an older build would
//!   lose something (`floating.rs`).
//! - `crumbs` (background walls part B): each player's collected tally and the mining crumbs waiting to pack,
//!   optional, written only when used (`crumbs.rs`).
//! - `loose` (fix run 16, E-0079): the scenario's loose-piece list (which pieces are its rafts and blocks),
//!   optional, written only when the scenario dropped any (`loose.rs`).
//! - `!cargo` (plan G-0056, room cargo): the grains lying in bodies' rooms, critical (matter), written only when a
//!   body holds any (`cargo.rs`).
//! - `room_pull` (ship tests S4): the pull the water and sand in ships' rooms feel, optional, written only when some
//!   room holds something (`room_pull.rs`).
//! - `authors` (HS-0): which player made and touched each body, and which blocks players placed, optional, written only
//!   when somebody did (`authors.rs`).
//! - `people` (HS-0): whose player number is whose, optional, written only once someone has joined (`people.rs`).
//! - `!out_tray` (HS-0): pieces that have left the planet and aren't in a file yet, critical, written only while there
//!   are any (`out_tray.rs`).
//!
//! **Old saves keep loading.** The file starts with a format version; each section has its own version too. A save
//! from a newer game says so plainly instead of crashing, and a section this game doesn't know (Spike 1's water
//! layer, say) is skipped with a warning; the game then won't save over that file, so the skipped part isn't erased
//! (outside review SV-03). A newer game can mark a section critical (`!name`): then the load stops instead. A
//! committed test file (`tests/fixtures/v1-*.sav`) must always load.
//!
//! Files: `format.rs` (the sections and the bytes), `file.rs` (disk: safe writing, backups, `last.txt`), `ships.rs`
//! (M5: the `ships` section: which pieces are ships and crates, who is riding), `unloadable.rs` (outside review SV-01:
//! a save that fails to load is moved aside under a clear name, never deleted).

mod aboard;
mod authors; // HS-0: the optional `authors` section (who made and touched the bodies, placed blocks)
mod background; // background walls (G-0039): the critical `!background` section
mod cargo; // plan G-0056 (room cargo): the critical `!cargo` section (grains lying in bodies' rooms)
mod crumbs; // background walls part B (G-0039): the optional `crumbs` section (collected tallies)
mod file;
mod floating; // Spike 1 M3 slice F2: the critical `!floating` section (rooms and room water)
mod format;
mod loose; // fix run 16 (E-0079): the optional `loose` section (the scenario's loose-piece list)
mod room_pull; // ship tests S4: the optional `room_pull` section (the pull inside moving ships)
mod ships;
mod sky; // Spike 1 bridge K3: the critical `!sky` section
mod unloadable;

pub use aboard::{AboardPlayerSave, AboardSection};
pub use authors::{AuthorsSection, BodyAuthorSave, PlacedRun, TouchSave};
mod people; // HS-0: the optional `people` section (whose player number is whose)
pub use background::{BackChunkSave, BackgroundSection, ShipBackSave};
pub use cargo::{BodyCargoSave, CargoSection};
pub use crumbs::{CollectedSave, CrumbsSection};
pub use file::{
    MAX_BACKUPS, SaveFileInfo, backup_path, file_info, read_last, read_save, recover_temp,
    remove_save_files, save_path, valid_name, write_last, write_save,
};
pub use floating::{FloatingSection, ShipRoomsSave, from_runs, runs_of};
pub use loose::LooseSection; // plan G-0056: room cargo
pub use people::PeopleSection;
mod out_tray; // HS-0: the critical `!out_tray` section (pieces on their way off the planet)
pub use out_tray::{OutTraySection, ParcelSave};
pub use room_pull::{RoomPullSave, RoomPullSection};
// Plan G-0045 slice 2: `!floating` version 1's structs (still written when every entry is a ship; frozen tests).
pub use floating::v1 as floating_v1;
pub use format::{
    BodySave, ChunkSave, FORMAT_VERSION, LoadedSave, MAGIC, MotionSave, PieceSave, PiecesSection,
    PlayerSave, SaveError, SaveFile, SaveInfo, SimSection, WorldSection, sections_in,
    with_extra_section, with_section_version,
};
pub use ships::{CrateSave, ShipSave, ShipsSection};
pub use sky::{SkyChunkSave, SkySection};
pub use unloadable::keep_unloadable;
