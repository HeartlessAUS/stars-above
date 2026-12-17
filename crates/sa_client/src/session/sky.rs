//! # The sky in a session (Spike 1 bridge, plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is stored world (`sa_world`'s `sky.rs`):
//! chunks up there exist once something is written into them. This file is the session's window on that for the
//! harness's sky checks (`sa_harness`'s `sky_checks.rs`) and the F3 overlay.
//!
//! ```text
//!   harness SkyChunks / F3 ──► sky_chunks_stored ──► host: the built-in server's world · guest: its own copy
//! ```
//!
//! A child of `session.rs`, so the hook there stays one line.

use super::Session;

impl Session {
    /// How many sky chunks are stored now: the built-in server's, or a guest's own copy of the world.
    pub fn sky_chunks_stored(&self) -> usize {
        self.srv()
            .map_or_else(|| self.world.sky().len(), |s| s.sky_chunk_count())
    }
}
