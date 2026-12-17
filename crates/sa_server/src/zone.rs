//! # The simulation zone: full speed near players, slower far away (Spike 1 M0, part D2; idea I-0075)
//!
//! **What it's for.** Before Spike 1 the sand and water simulation stepped EVERY awake chunk every tick, wherever it
//! was on the planet. Sand nobody can see doesn't need full speed, so now chunks near any player step every tick and
//! the rest step less often (the `performance.far_chunks` setting: every tick, every 2nd, every 4th = default, or
//! not at all until someone comes near). The rule itself lives in `sa_sim` ([`sa_sim::Zone`]); this file only says,
//! each tick, where the players are and whether far chunks are due.
//!
//! ```text
//!   every tick:  players (walking AND riding ships; guests too) ──► their chunks = the zone's centres
//!                zone radius (render tiles × 8 chunks) ──► near: within it of SOME player across (wrapped x), at any
//!                height: the whole column (Spike 1 M1, outside review P-01: `sa_sim::Zone::near` says why)
//!                far chunks due? tick % every == 0 (never, for "asleep")
//! ```
//!
//! WHY a far chunk that isn't due stays awake: so it carries on later and never freezes half-way (with "asleep" it
//! waits until a player comes near, which is the ⚠ on that choice). Everything stays deterministic: the zone depends
//! only on the tick and where the players are.
//!
//! With nobody on the planet (unit tests, a server alone) there's no zone: every awake chunk steps, as in Spike 0.

use crate::Server;
use crate::player::{PLAYER_H, PLAYER_W};
use sa_world::CHUNK_PX;

impl Server {
    /// This tick's simulation zone (see the file header); None = every awake chunk steps.
    pub(crate) fn sim_zone(&self) -> Option<sa_sim::Zone> {
        let z = self.tuning.zone;
        let every = z.far.every();
        if every == Some(1) {
            return None; // "full speed": the Spike 0 behaviour, exactly
        }
        let centres: Vec<(i64, i64)> = (self.players.iter())
            .chain(self.ships.rider_players())
            .map(|p| {
                let (x, y) = (p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64 / 2.0);
                (
                    (x.floor() as i64).div_euclid(CHUNK_PX),
                    (y.floor() as i64).div_euclid(CHUNK_PX),
                )
            })
            .collect();
        if centres.is_empty() {
            return None;
        }
        Some(sa_sim::Zone {
            centres,
            radius: z.radius_chunks(),
            far_due: every.is_some_and(|n| self.tick.is_multiple_of(n)),
        })
    }
}
