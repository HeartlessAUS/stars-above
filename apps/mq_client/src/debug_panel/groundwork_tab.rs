//! # The F5 Groundwork tab (Spike 1 M0, plan G-0020)
//!
//! **What it's for.** The three Spike 1 M0 choices the SERVER makes for everyone, changed live: what placing a block
//! into water does, how big the simulation zone round each player is, and how often chunks outside every zone move.
//! Each control sends a `DebugCmd` (`PlaceIntoLiquid`, `ZoneRadius`, `FarChunks`), so the server stays the authority.
//! The same three are settings (`sa_settings` `groundwork.rs`): the game sends those when a world starts
//! (`apps/mq_client/src/groundwork.rs`); a change here lasts for this world. Labels marked (!) can surprise.
//!
//! ```text
//!   Groundwork tab ──DebugCmd──► server Tuning.place_into_liquid / Tuning.zone ──► edit.rs / zone.rs
//!   last lines: chunks stepped near and far, and waiting, in the last simulation step
//! ```
//!
//! WHY its own file: `debug_panel.rs` is shared with other tracks; this tab only borrows its widget helpers.

use super::whole;
use macroquad::hash;
use macroquad::ui::Ui;
use sa_net::{DebugCmd, FarChunks, PlaceIntoLiquid};
use sa_server::{SimStats, Tuning};

/// Draw the tab: placing into water, the zone, then what the zone did.
pub(super) fn section(ui: &mut Ui, t: &Tuning, sim: SimStats, cmds: &mut Vec<DebugCmd>) {
    place_row(ui, t, cmds);
    ui.separator();
    zone_rows(ui, t, cmds);
    ui.separator();
    ui.label(
        None,
        &format!(
            "last step: {} chunks moved ({} far), {} far ones waiting",
            sim.active_chunks, sim.far_chunks, sim.waiting_chunks
        ),
    );
}

/// Placing a block into water: push aside or refused.
fn place_row(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let names: Vec<&str> = PlaceIntoLiquid::ALL.iter().map(|p| p.name()).collect();
    let mut i = (PlaceIntoLiquid::ALL.iter())
        .position(|p| *p == t.place_into_liquid)
        .unwrap_or(0);
    ui.combo_box(hash!(), "block into water", &names, &mut i);
    let chosen = PlaceIntoLiquid::ALL[i.min(PlaceIntoLiquid::ALL.len() - 1)];
    if chosen != t.place_into_liquid {
        cmds.push(DebugCmd::PlaceIntoLiquid(chosen));
    }
}

/// The zone's size (render tiles of 8 chunks) and how often far chunks move.
fn zone_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    whole(
        ui,
        hash!(),
        "zone size (512 px tiles) (!) small = slow sand",
        1.0..16.0,
        t.zone.radius_tiles as i64,
        cmds,
        DebugCmd::ZoneRadius,
    );
    let names: Vec<&str> = FarChunks::ALL.iter().map(|f| f.name()).collect();
    let mut i = (FarChunks::ALL.iter())
        .position(|f| *f == t.zone.far)
        .unwrap_or(2);
    ui.combo_box(
        hash!(),
        "far chunks (!) asleep = sand hangs",
        &names,
        &mut i,
    );
    let chosen = FarChunks::ALL[i.min(FarChunks::ALL.len() - 1)];
    if chosen != t.zone.far {
        cmds.push(DebugCmd::FarChunks(chosen));
    }
}
