//! # Flight log: settled debris knocked loose, and bodies bouncing (run 2 of the ship tests, slice S2)
//!
//! **What it's for.** When a ship hits a block lying on the ground oddly (it stops dead, or something flies off that
//! should have stayed), a report should say what the rules did. This file turns the server's counts
//! (`sa_server::KnockCounts`, `crumble/knock.rs`; `PhysicsStats::fast_pairs`, `physics/bounce.rs`) into:
//!
//! ```text
//!   a tick in which debris was knocked loose
//!       ──► event "body 3 knocked loose a settled crate block (64 px, 0.7 kg) at 400 px/s"
//!   the piece limit kept one from coming loose (once per spell)
//!       ──► event "settled debris stayed put: the piece limit is reached"
//!   F3 and the F5 Particles tab ──► "knock: N loosened, M remembered, F forgotten, P fast meetings"
//!   every tick, the facts detectors #33 and #34 read
//! ```

use super::FlightLog;
use crate::detectors::KnockFacts;
use sa_server::CrumbleStats;
use sa_world::Material;

/// What the log remembers from the last tick.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct KnockWatch {
    refused: u64,
    /// The last tick refused one too (so a spell is one event).
    refusing: bool,
}

/// The F3 / F5 line (counts since the start, but the pieces remembered right now).
pub fn knock_line(k: &CrumbleStats) -> String {
    let n = &k.knock;
    format!(
        "knock: {} loosened, {} remembered, {} forgotten (changed), {} (full); {} fast meetings",
        n.loosened, n.remembered, n.changed, n.crowded_out, k.physics.fast_pairs
    )
}

/// What detectors #33 and #34 read (`detectors/knock.rs`).
pub fn knock_facts(k: &CrumbleStats) -> KnockFacts {
    KnockFacts {
        blocked: k.knock.blocked.map(|b| (b.body, b.from, b.to)),
        fast_pairs: k.physics.fast_pairs,
    }
}

impl FlightLog {
    /// Note what was knocked loose this tick (the biggest piece; see the file header). `k`: the server's counts now.
    pub(super) fn knock_events(&mut self, k: &CrumbleStats, tick: u64) {
        if let Some(e) = k.knock.event {
            let what = Material::from_u8(e.material).name();
            self.note(
                tick,
                format!(
                    "body {} knocked loose a settled {what} block ({} px, {:.1} kg) at {:.0} px/s",
                    e.body, e.px, e.kg, e.speed
                ),
            );
        }
        let refusing = k.knock.refused > self.knock.refused;
        if refusing && !self.knock.refusing {
            self.note(
                tick,
                "settled debris stayed put: the piece limit is reached".into(),
            );
        }
        self.knock = KnockWatch {
            refused: k.knock.refused,
            refusing,
        };
    }
}
