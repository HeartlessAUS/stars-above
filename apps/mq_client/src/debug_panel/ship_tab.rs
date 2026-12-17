//! # The F5 Ship tab (M5, plan G-0019)
//!
//! **What it's for.** Every number about how a ship flies, live: thrust, tilt, spin damping, mouse steering
//! strength, how close you must be to get in, the crate's continuous collision, and how far ahead of ordinary pieces
//! ships climb a guest's send queue. Each control sends `DebugCmd::Ship(ShipCmd::...)` to the server, which owns the
//! numbers (`sa_server`'s `ship/tuning.rs`, with the full help text). Labels marked (!) can surprise.
//!
//! ```text
//!   Ship tab ──ShipCmd──► server Tuning.ship ──► ship.rs (thrust, tilt, steering, boarding), crates, outbox weight
//!   last lines: ships, crates and riders now; boardings; the crate safety net's count
//! ```
//!
//! Which keys fly the ship, and keys or mouse, are YOUR settings (`sa_settings` `ships.rs`), not here.
//! WHY its own file: `debug_panel.rs` is shared with other tracks; this tab only borrows its widget helpers.

use super::{number, switch};
use macroquad::hash;
use macroquad::ui::Ui;
use sa_net::{DebugCmd, ShipCmd};
use sa_server::{ShipStats, Tuning};

/// One Ship tab command, wrapped for the queue.
fn cmd(c: ShipCmd) -> DebugCmd {
    DebugCmd::Ship(c)
}

/// Draw the tab: flying, getting in, the crate and the network, then what the ships did.
pub(super) fn section(ui: &mut Ui, t: &Tuning, stats: ShipStats, cmds: &mut Vec<DebugCmd>) {
    flying_rows(ui, t, cmds);
    ui.separator();
    other_rows(ui, t, cmds);
    ui.separator();
    stats_rows(ui, stats);
}

/// Thrust, tilt, spin damping and mouse steering.
fn flying_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let s = t.ship;
    number(
        ui,
        hash!(),
        "thrust (x its weight) (!) under 1 can't lift",
        0.0..5.0,
        s.thrust,
        cmds,
        |v| cmd(ShipCmd::Thrust(v)),
    );
    number(
        ui,
        hash!(),
        "tilt keys turn (radians/s per s)",
        0.0..40.0,
        s.tilt,
        cmds,
        |v| cmd(ShipCmd::Tilt(v)),
    );
    number(
        ui,
        hash!(),
        "spin damping (/s) (!) 0 = spins for ever",
        0.0..20.0,
        s.spin_damping,
        cmds,
        |v| cmd(ShipCmd::SpinDamping(v)),
    );
    number(
        ui,
        hash!(),
        "mouse steering strength (/s per s)",
        0.0..200.0,
        s.aim_strength,
        cmds,
        |v| cmd(ShipCmd::AimStrength(v)),
    );
}

/// Getting in, the crate's continuous collision, and the network priority.
fn other_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let s = t.ship;
    number(
        ui,
        hash!(),
        "get-in reach from the seat (px)",
        0.0..256.0,
        s.board_reach,
        cmds,
        |v| cmd(ShipCmd::BoardReach(v)),
    );
    switch(
        ui,
        hash!(),
        "crate continuous collision (!) off: may leak",
        s.crate_ccd,
        cmds,
        |v| cmd(ShipCmd::CrateCcd(v)),
    );
    number(
        ui,
        hash!(),
        "network priority (x an ordinary piece)",
        1.0..20.0,
        s.net_weight,
        cmds,
        |v| cmd(ShipCmd::NetWeight(v)),
    );
}

/// What the ships did: how many now, boardings and exits, and the crate safety net (should stay 0).
fn stats_rows(ui: &mut Ui, k: ShipStats) {
    ui.label(
        None,
        &format!(
            "{} ships, {} crates, {} riding now",
            k.ships, k.crates, k.riders
        ),
    );
    ui.label(
        None,
        &format!(
            "got in {}, got out {}, no room to get out {}",
            k.boarded, k.left, k.exits_refused
        ),
    );
    ui.label(
        None,
        &format!("crates put back in the hold: {}", k.crates_put_back),
    );
}
