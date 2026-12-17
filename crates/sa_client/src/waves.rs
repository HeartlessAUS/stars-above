//! # Surface waves on this window (Spike 1 M2, slice D3; plan G-0023)
//!
//! **What it's for.** Every window runs its own copy of the surface springs (`sa_sim` `springs.rs`) from the
//! server's wave kicks, so ripples cost a few bytes a tick instead of a height for every column. The front end
//! draws them (`apps/mq_client/src/water_view.rs`): crests in water colour above the surface, troughs in the
//! background colour over the top water pixels. The grid's surface stays flat: nothing in the world depends on a
//! wave.
//!
//! ```text
//!   server tick T: kicks, then the springs step ──ServerMsg::Waves { tick: T, kicks }──► on_message:
//!       (missed ticks: step them first, no kicks) ─► the same kicks ─► one step ─► stepped_to = T
//!   the server sends one on EVERY tick its springs move (kicks or not), so this copy steps exactly when it does,
//!   with the world as it is at the end of that tick: the local window's springs match the server's bit for bit
//! ```
//!
//! A guest may miss some (its budget, or a message older than 6 ticks dropped): then it steps the missed ticks
//! without their kicks, and its ripples differ a little until they calm. If the server goes quiet while this copy
//! still has springs (it missed the calming ticks), `on_players_tick` steps them on so they don't freeze.

use sa_net::WaveKick;
use sa_server::{SpringParams, Springs, liquid_lut, wave_kick_from_wire};
use sa_world::{MaterialTable, World};

/// At most this many missed ticks are made up at once (a long stall just restarts the ripples' pace).
const MAX_CATCH_UP: u64 = 30;

/// A guest whose springs haven't stepped for this many ticks while the server's ticks go on steps them itself.
const QUIET_TICKS: u64 = 8;

/// This window's copy of the surface springs (see the file header).
#[derive(Clone, Debug, Default)]
pub struct ClientWaves {
    /// The springs, exactly as the server's when every message arrived.
    pub springs: Springs,
    /// The last server tick these springs stepped (0 = never).
    stepped_to: u64,
    /// The most springs at once since [`ClientWaves::take_peak`] (the harness's `SeesWaves`).
    peak: usize,
}

impl ClientWaves {
    /// One `ServerMsg::Waves`: catch up any missed ticks, take the kicks, step once (see the file header). With
    /// `params` None (waves off, or Spike 0's water) every spring is dropped.
    pub fn on_message(
        &mut self,
        world: &World,
        table: &MaterialTable,
        tick: u64,
        kicks: &[WaveKick],
        params: Option<SpringParams>,
    ) {
        let Some(p) = params else {
            self.springs.clear();
            return;
        };
        let lut = liquid_lut(table);
        if self.stepped_to > 0 && tick > self.stepped_to + 1 && !self.springs.is_empty() {
            for _ in 0..(tick - self.stepped_to - 1).min(MAX_CATCH_UP) {
                self.springs.step(world, &lut, p);
            }
        }
        let kicks: Vec<_> = kicks.iter().map(wave_kick_from_wire).collect();
        self.springs.kick(world, &lut, &kicks);
        self.springs.step(world, &lut, p);
        self.stepped_to = tick;
        self.peak = self.peak.max(self.springs.len());
    }

    /// The server's tick moved on to `tick` (a `Players` message). A copy that still has springs but hasn't had a
    /// `Waves` message for [`QUIET_TICKS`] steps them itself (it missed the calming ticks); a fresh copy just
    /// remembers the tick.
    pub fn on_players_tick(
        &mut self,
        world: &World,
        table: &MaterialTable,
        tick: u64,
        params: Option<SpringParams>,
    ) {
        if self.springs.is_empty() || tick <= self.stepped_to + QUIET_TICKS {
            return;
        }
        let Some(p) = params else {
            self.springs.clear();
            return;
        };
        let lut = liquid_lut(table);
        for _ in 0..(tick - self.stepped_to).min(MAX_CATCH_UP) {
            self.springs.step(world, &lut, p);
        }
        self.stepped_to = tick;
    }

    /// The most springs this window had at once since the last call; starts again from now.
    pub fn take_peak(&mut self) -> usize {
        std::mem::replace(&mut self.peak, self.springs.len())
    }

    /// Forget every spring (a new world, a loaded save).
    pub fn clear(&mut self) {
        self.springs.clear();
        self.stepped_to = 0;
    }
}
