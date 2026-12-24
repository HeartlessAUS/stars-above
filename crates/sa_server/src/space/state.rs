//! # What the server keeps about space between ticks (Spike 1 M1 run 2, plan G-0022 slice C)
//!
//! **What it's for.** One field on [`crate::Server`] (`space`) holds everything slice C added that lives from tick to
//! tick, so `lib.rs` changes by one line: every ship's re-entry heat (`heat.rs`), where driftmail is written
//! (`driftmail.rs`) and the counters the harness and the F5 Space tab read ([`SpaceStats`]).
//!
//! ```text
//!   Server.space: SpaceState
//!     ├── stats: SpaceStats      exits refused above the edge of space, pieces sent as driftmail, ticks at top speed
//!     ├── heat: HeatLog          heat per ship (0–1) and what the guests were last sent   (heat.rs)
//!     └── driftmail: Option<…>   the outbox folder and this world's name                 (driftmail.rs)
//! ```
//!
//! Not saved yet: a loaded world starts with every ship cold (saving heat and orbits is slice E).

use super::driftmail::DriftmailOut;
use super::heat::HeatLog;
use std::collections::BTreeSet;

/// Counters about space since the world started (F5 Space tab, F3, harness checks).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpaceStats {
    /// Times E was pressed to get out of a ship above the edge of space and refused (C6).
    pub exit_refused: u64,
    /// Pieces sent off as driftmail (written into the outbox and taken out of the world), and their pixels.
    pub exported: u64,
    pub exported_px: u64,
    /// Pieces that crossed the lost-above line with no outbox folder set: they stay frozen at the line, nothing lost.
    /// (A disk that says no is `mail_stuck` below, HS-0.)
    pub driftmail_kept: u64,
    /// Ticks the flown ship spent at the pieces' top speed (V-0012 #22: does the 960 px/s clamp bind?).
    pub top_speed_ticks: u64,
    /// The flown ship's heat now (0–1) and the most it has had (C5).
    pub flown_heat: f64,
    pub heat_peak: f64,
    /// Fix run 7 (E-0033): the server tick the last piece went off as driftmail (0 = never), so the window can say so
    /// for a moment ("debris lost in space" was driftmail working as designed, with nothing on screen to say it).
    pub exported_at_tick: u64,
    /// HS-0: parcels in the out-tray, not in a file yet (waiting for the next save, or for the disk), and whether the
    /// disk said no last time.
    pub mail_waiting: u64,
    pub mail_stuck: bool,
}

/// Everything slice C keeps between ticks (see the file header).
#[derive(Clone, Debug, Default)]
pub struct SpaceState {
    pub stats: SpaceStats,
    pub(crate) heat: HeatLog,
    /// Where driftmail goes (None: nowhere set, so lost pieces stay frozen at the line instead).
    pub(crate) driftmail: Option<DriftmailOut>,
    /// Pieces whose driftmail had nowhere to go: not tried again (they stay frozen).
    pub(crate) driftmail_failed: BTreeSet<u32>,
    /// HS-0: what has left the planet and isn't in a file yet (`out_tray.rs`). Saved.
    pub(crate) out_tray: super::out_tray::OutTray,
}
