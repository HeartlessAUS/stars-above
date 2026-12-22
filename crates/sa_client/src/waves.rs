//! # Surface waves on this window (Spike 1 M2, slice D3; plan G-0023)
//!
//! **What it's for.** Every window runs its own copy of the surface springs (`sa_sim` `springs.rs`) from the
//! server's wave kicks, so ripples cost a few bytes a tick instead of a height for every column. The front end
//! draws them (`apps/mq_client/src/water_view.rs`): crests in water colour above the surface, troughs in the
//! background colour over the top water pixels. The grid's surface stays flat: nothing in the world depends on a
//! wave.
//!
//! ```text
//!   server tick T: kicks, then the springs step ──ServerMsg::Waves { tick: T, kicks, g }──► on_message:
//!       (missed ticks: step them first, no kicks) ─► the same kicks ─► one step at g ─► stepped_to = T
//!   the server sends one on EVERY tick its springs move (kicks or not), so this copy steps exactly when it does,
//!   with the world as it is at the end of that tick: the local window's springs match the server's bit for bit
//! ```
//!
//! A guest may miss some (its budget, or a message older than 6 ticks dropped): then it steps the missed ticks
//! without their kicks, and its ripples differ a little until they calm. If the server goes quiet while this copy
//! still has springs (it missed the calming ticks), `on_players_tick` steps them on so they don't freeze.
//!
//! **Gravity everywhere S2:** the springs step at the gravity the MESSAGE says (`g`, 1/2,048 g), never at this
//! window's own copy of the tuning: a guest hears of an F5 gravity change on another lane, maybe a tick late, and
//! stepping one tick at the old g would leave its ripples different from the server's until they calm. Missed ticks
//! step at the last gravity heard.

use sa_net::{WAVE_G_ONE, WaveKick, wave_g_q16};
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
    /// Gravity everywhere S2: the gravity of the last `Waves` message (1/2,048 g; 0 = none yet, read as 1 g), for
    /// the ticks this copy steps on its own (missed ones, quiet ones).
    g: u16,
}

impl ClientWaves {
    /// One `ServerMsg::Waves` for server tick `tick` whose springs stepped at gravity `g` (1/2,048 g): catch up any
    /// missed ticks, take the kicks, step once (see the file header). With `params` None (waves off, or Spike 0's
    /// water) every spring is dropped.
    pub fn on_message(
        &mut self,
        world: &World,
        table: &MaterialTable,
        (tick, g): (u64, u16),
        kicks: &[WaveKick],
        params: Option<SpringParams>,
    ) {
        let Some(p) = params else {
            self.springs.clear();
            return;
        };
        let lut = liquid_lut(table);
        if self.stepped_to > 0 && tick > self.stepped_to + 1 && !self.springs.is_empty() {
            let last = self.g_q16();
            for _ in 0..(tick - self.stepped_to - 1).min(MAX_CATCH_UP) {
                self.springs.step_at_gravity(world, &lut, p, last);
            }
        }
        self.g = g;
        let kicks: Vec<_> = kicks.iter().map(wave_kick_from_wire).collect();
        self.springs.kick(world, &lut, &kicks);
        self.springs.step_at_gravity(world, &lut, p, wave_g_q16(g));
        self.stepped_to = tick;
        self.peak = self.peak.max(self.springs.len());
    }

    /// The server's tick moved on to `tick` (a `Players` message). A copy that still has springs but hasn't had a
    /// `Waves` message for [`QUIET_TICKS`] steps them itself (it missed the calming ticks), at the last gravity it
    /// heard; a fresh copy just remembers the tick.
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
        let g = self.g_q16();
        for _ in 0..(tick - self.stepped_to).min(MAX_CATCH_UP) {
            self.springs.step_at_gravity(world, &lut, p, g);
        }
        self.stepped_to = tick;
    }

    /// The last heard gravity as the springs' whole number (1 g before any message).
    fn g_q16(&self) -> i64 {
        wave_g_q16(self.last_g())
    }

    /// The gravity of the last `Waves` message (1/2,048 g; 1 g before any). The harness's `WaveGravity` compares it
    /// with the server's.
    pub fn last_g(&self) -> u16 {
        if self.g == 0 { WAVE_G_ONE } else { self.g }
    }

    /// The last server tick these springs stepped (0 = never). The harness compares a guest's springs with the
    /// server's at this tick (`WavesMatchLate`).
    pub fn stepped_to(&self) -> u64 {
        self.stepped_to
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

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{Material, WorldSize};

    /// A 4 × 2 chunk world with a pool all the way round (water from y 64 down).
    fn pool() -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        for x in 0..256 {
            for y in 64..128 {
                w.set(x, y, Material::Water);
            }
        }
        w
    }

    /// Gravity everywhere S2: a window steps at the gravity each message says, whatever its own tuning holds: two
    /// copies fed the same messages match each other and a server-side copy stepped at the same g, and differ from a
    /// copy that stepped one tick at the wrong g (what a guest hearing of an F5 change late used to do).
    #[test]
    fn a_window_steps_at_the_messages_gravity() {
        let (w, table) = (pool(), MaterialTable::builtin());
        let lut = liquid_lut(&table);
        let p = sa_sim::water::springs::CALM;
        let kick = WaveKick {
            x: 100,
            y: 64,
            width: 6,
            strength: -6 * 256,
        };
        let moon = sa_net::wave_g_to_wire(0.16);
        let (mut a, mut b) = (ClientWaves::default(), ClientWaves::default());
        let mut server = Springs::new();
        let mut stale = Springs::new();
        for tick in 1..=40u64 {
            let g = if tick < 10 { WAVE_G_ONE } else { moon }; // F5: Moon at tick 10
            let kicks = if tick == 1 { vec![kick] } else { vec![] };
            a.on_message(&w, &table, (tick, g), &kicks, Some(p));
            b.on_message(&w, &table, (tick, g), &kicks, Some(p));
            let k: Vec<_> = kicks.iter().map(wave_kick_from_wire).collect();
            server.kick(&w, &lut, &k);
            server.step_at_gravity(&w, &lut, p, wave_g_q16(g));
            stale.kick(&w, &lut, &k);
            let late = if tick <= 10 { WAVE_G_ONE } else { moon }; // heard of the change a tick late
            stale.step_at_gravity(&w, &lut, p, wave_g_q16(late));
        }
        assert_eq!(a.springs, b.springs);
        assert_eq!(a.springs, server, "the window = the server");
        assert!(!a.springs.is_empty(), "still rippling at tick 40");
        assert_ne!(
            a.springs, stale,
            "one tick at the old gravity changes the ripple"
        );
    }

    /// Ticks this copy steps on its own (a missed message) use the last gravity heard, and with no message yet, 1 g.
    #[test]
    fn missed_ticks_step_at_the_last_gravity_heard() {
        assert_eq!(ClientWaves::default().g_q16(), 65_536);
        let mut c = ClientWaves::default();
        let (w, table) = (pool(), MaterialTable::builtin());
        let kick = WaveKick {
            x: 100,
            y: 64,
            width: 6,
            strength: -6 * 256,
        };
        let moon = sa_net::wave_g_to_wire(0.16);
        c.on_message(
            &w,
            &table,
            (1, moon),
            &[kick],
            Some(sa_sim::water::springs::CALM),
        );
        assert_eq!(c.g_q16(), wave_g_q16(moon));
        assert_eq!(c.stepped_to(), 1);
    }
}
