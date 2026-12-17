//! # The F5 Ship tab (M5, plan G-0019)
//!
//! **What it's for.** Every number about how a ship flies, live: thrust, tilt, spin damping, mouse steering
//! strength, how close you must be to get in, the crate's continuous collision, and how far ahead of ordinary pieces
//! ships climb a guest's send queue. The server owns the numbers (`sa_server`'s `ship/tuning.rs`); each control is
//! drawn from its settings-table row (`tuning_table/ship.rs`: label, range, help) and sends `DebugCmd::Set`. Labels
//! marked (!) can surprise.
//!
//! ```text
//!   Ship tab ──Set "ship.…"──► server Tuning.ship ──► ship.rs (thrust, tilt, steering, boarding), crates, outbox weight
//!   last lines: ships, crates and riders now; boardings; the crate safety net's count
//! ```
//!
//! Which keys fly the ship, and keys or mouse, are YOUR settings (`sa_settings` `ships.rs`), not here.
//! WHY its own file: `debug_panel.rs` is shared with other tracks; this tab only borrows the panel's row widgets.

use super::rows::row;
use macroquad::ui::Ui;
use sa_net::DebugCmd;
use sa_server::{ShipStats, Tuning};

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
    row(ui, t, "ship.thrust", cmds);
    row(ui, t, "ship.tilt", cmds);
    row(ui, t, "ship.spin_damping", cmds);
    row(ui, t, "ship.aim_strength", cmds);
}

/// Getting in, the crate's continuous collision, and the network priority.
fn other_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "ship.board_reach", cmds);
    row(ui, t, "ship.crate_ccd", cmds);
    row(ui, t, "ship.net_weight", cmds);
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
