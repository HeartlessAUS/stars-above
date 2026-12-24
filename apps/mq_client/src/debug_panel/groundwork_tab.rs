//! # The F5 Groundwork tab (Spike 1 M0, plan G-0020)
//!
//! **What it's for.** The three Spike 1 M0 choices the SERVER makes for everyone, changed live: what placing a block
//! into water does, how big the simulation zone round each player is, and how often chunks outside every zone move.
//! Each control is drawn from its settings-table row (`tuning_table/groundwork.rs`) and sends `DebugCmd::Set`, so the
//! server stays the authority. The same three are settings (`sa_settings` `groundwork.rs`): the game sends those when
//! a world starts (`apps/mq_client/src/seed_world.rs`); a change here lasts for this world. Labels marked (!) can
//! surprise.
//!
//! ```text
//!   Groundwork tab ──Set──► server Tuning.place_into_liquid / Tuning.zone ──► edit.rs / zone.rs
//!   last lines: chunks stepped near and far, and waiting, in the last simulation step
//! ```
//!
//! WHY its own file: `debug_panel.rs` is shared with other tracks; this tab only borrows the panel's row widgets.

use super::rows::row;
use macroquad::ui::Ui;
use sa_net::DebugCmd;
use sa_server::{SimStats, Tuning};

/// Draw the tab: placing into water, the zone, then what the zone did.
pub(super) fn section(ui: &mut Ui, t: &Tuning, sim: SimStats, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "place_into_liquid", cmds); // push aside or refused
    ui.separator();
    // The zone's size (render tiles of 8 chunks) and how often far chunks move.
    row(ui, t, "zone.radius_tiles", cmds);
    row(ui, t, "zone.far", cmds);
    row(ui, t, "zone.flooding_near_ticks", cmds); // fix run 18: a flooding boat far away keeps full speed
    ui.separator();
    ui.label(
        None,
        &format!(
            "last step: {} chunks moved ({} far), {} far ones waiting",
            sim.active_chunks, sim.far_chunks, sim.waiting_chunks
        ),
    );
}
