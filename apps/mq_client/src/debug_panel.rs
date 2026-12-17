//! The **debug panel** (F5): change how the game feels while you play. Twelve tabs:
//! - **Movement**: gravity, step-up, run and jump speed.
//! - **Mining**: the block-mining experiment (mode, order, speed, multi-block edge).
//! - **Sand & water** (M3): pause / single step / speed of the simulation, fall and flow numbers, swimming, and the
//!   three Q-0014 switches (sand buries you, swimming, placed sand falls). Water-lite (G-0014): push water on/off,
//!   how far pushed water may go, and whether water's flow follows gravity. Leaving the water (X-0017): the exit
//!   jump's height and "dunk to re-arm". Plus a **reload materials.ron** button
//!   (I-0054; the game also reloads it by itself when it's saved, unless that setting is off).
//! - **In sand** (M3b, G-0013): the player's body in sand: how deep sand slows and stops you, feet sinking, the
//!   weaker jump, struggling up, the landing cushion.
//! - **Crumbs** (M3, I-0059): stray-pixel size, diagonal hold, packing, fading.
//! - **Tools** (M3b test bench): what your buttons do: Place = Block or Pour, Dig = Dig or Vacuum, and the pour and
//!   vacuum radius and rate.
//! - **Crumble** (M4 slice 1, G-0015): the support rule (what holds blocks up): on/off, Hearty's B1 numbers (32 rock
//!   pixels to hold, 2 touching to pass support on), sand holding what rests on it (A-0015), the F6 view's yellow line,
//!   the search budget, a "full sweep now" button, and what the check found and cost in the last tick. Slice 2:
//!   break-off on/off, the grace time, the most pieces at once, the physics seam margin, "show colliders" (debug
//!   drawing), and what the pieces cost.
//! - **World** (M6, G-0018): Save now, Load, New world, the save's name, size and age, and "keep backups" (the tab
//!   itself is in `world_saves.rs`).
//! - **Particles** (M4 slices 3–4, `debug_panel/particles_tab.rs`): settling (on/off, the rest check, the 90 degree
//!   and block-grid snaps), pixel particles and chips (the cap, chip impulse and size, mining crumbs flying), splashes
//!   (amount, speed), and what they did. The Crumbs tab has the matching "only mining crumbs fade" switch.
//! - **Network** (M7 step C, G-0017): Host / Stop hosting / Open a second window, one line per guest, and the host's
//!   network numbers (the tab itself is in `net_window.rs`). A guest's window shows the host's numbers, read-only
//!   (every other tab too: a guest's F5 shows the host's `Tuning`, the Particles and Ship tabs' numbers included).
//! - **Ship** (M5, G-0019, `debug_panel/ship_tab.rs`): thrust, tilt, spin damping, mouse steering strength, the
//!   get-in reach, the crate's continuous collision, the ships' network priority, and what the ships did.
//! - **Groundwork** (Spike 1 M0, G-0020, `debug_panel/groundwork_tab.rs`): placing a block into water (push aside or
//!   refused), the simulation zone's size and how often far chunks move, and what the zone did last tick.
//! - **Water** (Spike 1 M2, G-0023, `debug_panel/water_tab.rs`): which water rules run (Spike 1 or Spike 0), how fast
//!   bodies level and the leveller's limits, falling water's speed-up, and what the water did last tick.
//! - **Space** (Spike 1 M1 run 2, G-0022, `debug_panel/space_tab.rs`): gravity's hold height and fade, orbit maths,
//!   the air, re-entry heat, thrust, getting out, driftmail, the substeps; "put my ship in orbit" buttons; presets.
//!
//! Every tuning change is sent to the server as a `DebugCmd` message (the same way a host will tune a multiplayer
//! game), so what you feel is exactly what the server does. The tool choice is yours alone (each player picks their
//! own), so it travels with your input instead ([`Tools`]).
//!
//! Uses macroquad's built-in UI (small and plain, which suits a developer panel). The real settings menu will use
//! egui later (D-0016). Its sliders only leave 100 px for their label by default, which cut most labels off
//! ("landing cushi…", review V-0006), so every slider here goes through [`slider`] with a label column half the
//! panel wide, lined up with the tick boxes' labels.
//!
//! Gravity buttons: Moon 0.16 g, Mars 0.38 g, Earth 1 g, Heavy 2.5 g, Crush 4 g.

use crate::net_window::NetWindow;
use crate::world_saves::{WorldAction, WorldInfo, world_section};
use macroquad::prelude::*;
use macroquad::ui::{Ui, hash, root_ui, widgets};
use sa_client::session::{Role, Session};
use sa_net::{DebugCmd, MiningMode, MiningOrder, PlaceTool, RemoveTool};
use sa_server::SupportStats;

mod groundwork_tab; // Spike 1 M0
mod particles_tab;
mod ship_tab; // M5
mod space_tab; // Spike 1 M1 run 2
mod water_tab; // Spike 1 M2

/// What this player's buttons do (F5 "Tools" tab). Sent with every input, so the server applies it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    /// The "place" button: a whole block, or a stream of pixels.
    pub place: PlaceTool,
    /// The "dig" button: mining, or the vacuum (loose stuff only).
    pub remove: RemoveTool,
    /// Not a button: the F5 Crumble tab's "show colliders" (M4 slice 2), what the physics engine sees drawn over the
    /// world. This player's view only, so it lives here with the other client-side choices.
    pub show_colliders: bool,
}

/// Gravity buttons: (label, g). Real-world values for scale; the game's "1 g" is tuned for feel.
const GRAVITY_PRESETS: [(&str, f64); 5] = [
    ("Moon", 0.16),
    ("Mars", 0.38),
    ("Earth", 1.0),
    ("Heavy", 2.5),
    ("Crush", 4.0),
];

/// The panel's size. 540 px wide so slider and tick-box labels fit (V-0006) while it still clears the F3 overlay on a
/// 1280 px wide window; tall enough for the three rows of tabs (Spike 1 M2: one row, 22 px, taller than before).
const PANEL_SIZE: Vec2 = vec2(540.0, 402.0);

/// Width of the label column on the right of each slider: about half the panel, the same column where a tick box's
/// label starts (macroquad puts those at half the width), so all labels line up. Fits about 36 characters.
const LABEL_W: f32 = 255.0;

/// The tabs, in order, in two rows. WHY two rows: macroquad's tab bar gives every tab the same width, and with seven
/// tabs in one row (75 px each) "Sand & water" ran past its button. Ten tabs were two rows of five (merge of M6's
/// World tab, M4 slices 3–4's Particles tab and M7 step C's Network tab): each tab 105 px, and the longest label,
/// "Sand & water", is 84 px in macroquad's default UI font (ProggyClean, every letter 7/16 of the size, at size 16;
/// measured from the font file). Merge of M5's Ship tab: eleven tabs, five in the first row (105 px, "Sand & water"
/// still fits) and six in the second (88 px each; its longest label, "Particles", is 63 px, so 25 px to spare, more
/// than "Sand & water" has). WHY not a third row: it would take another 22 px from every tab's content. World keeps
/// its place (7), Particles is 8, Network 9, Ship 10. Spike 1 M0's Groundwork tab (11) makes twelve: two rows of six,
/// 88 px each, so "Sand & water" (84 px) still fits and so does "Groundwork" (70 px). Spike 1 M2's Water tab (12)
/// makes thirteen: THREE rows of five (105 px each again, room for 15), so M1's Space tab can join the third row
/// without squeezing any label; the panel grew by one row (22 px) so the tabs' contents keep their room. Spike 1 M1
/// run 2's Space tab (13) joins the third row as planned: fourteen tabs, the third row four wide.
const TABS: [&str; 14] = [
    "Movement",
    "Mining",
    "Sand & water",
    "In sand",
    "Crumbs",
    "Tools",
    "Crumble",
    "World",
    "Particles",
    "Network",
    "Ship",
    "Groundwork",
    "Water",
    "Space",
];

/// How many tabs go in each row (three rows since Spike 1 M2).
const TABS_PER_ROW: usize = 5;

/// Top-right corner, clear of the F3 overlay on the left.
fn panel_pos() -> Vec2 {
    vec2((screen_width() - PANEL_SIZE.x - 10.0).max(0.0), 10.0)
}

/// Is the mouse over the panel? (Then clicks are for the panel, not for digging.)
pub fn mouse_over(open: bool) -> bool {
    let p = panel_pos();
    open && Rect::new(p.x, p.y, PANEL_SIZE.x, PANEL_SIZE.y).contains(Vec2::from(mouse_position()))
}

/// Draw the panel, send any tuning changes to the server, and apply tool choices to `tools`. `tab` is the open tab
/// (kept by the caller). Returns a World tab button press (M6) for the caller to carry out (`world_saves.rs`); a
/// Network tab button press (M7) is carried out here (`net_window.rs`).
pub fn show(
    session: &mut Session,
    tools: &mut Tools,
    tab: &mut u32,
    world: &WorldInfo,
    net: &mut NetWindow,
) -> Option<WorldAction> {
    let t = *session.tuning();
    let net_info = net.info(session);
    let mut net_action = None;
    // What the support check found and cost (only worked out while its tab is open: counting is a whole-planet scan).
    let support = (*tab == 6).then(|| {
        (
            session.server_support().map(|s| s.unsupported_count()),
            session.support_stats(),
        )
    });
    let pieces = session.crumble_stats();
    let particles = session.particle_stats();
    // Spike 1 M1 run 2: the Space tab's counters and the presets' names (read only while its tab is open).
    let space = (*tab == 13).then(|| (session.space_stats(), session.preset_names()));
    let mut preset_action = None;
    let mut cmds: Vec<DebugCmd> = Vec::new();
    let mut reload = false;
    let mut world_action = None;
    widgets::Window::new(hash!(), panel_pos(), PANEL_SIZE)
        .label("Debug (F5)")
        .movable(false)
        .ui(&mut root_ui(), |ui| {
            tab_rows(ui, tab);
            // A guest has no server of its own: the sliders show the host's numbers (read-only), but every count the
            // server keeps (support, pieces, particles, ships) reads 0 here. Say so once at the top of the tabs that
            // show counts, rather than leave zeros that look like "nothing happened" (found after M5, 17 Dec).
            if session.role() == Role::Guest && matches!(*tab, 6 | 8 | 10 | 12 | 13) {
                ui.label(
                    None,
                    "Guest window: the counts below are kept by the host (0 here).",
                );
            }
            match *tab {
                0 => {
                    gravity_section(ui, &t, &mut cmds);
                    movement_section(ui, &t, &mut cmds);
                }
                1 => mining_section(ui, &t, &mut cmds),
                2 => {
                    if ui.button(None, "reload materials.ron") {
                        reload = true;
                    }
                    sand_and_water_section(ui, &t, &mut cmds);
                }
                3 => in_sand_section(ui, &t, &mut cmds),
                4 => crumbs_section(ui, &t, &mut cmds),
                5 => tools_section(ui, &t, tools, &mut cmds),
                6 => {
                    crumble_section(ui, &t, support.unwrap_or_default(), &mut cmds);
                    pieces_section(ui, &t, pieces, &mut tools.show_colliders, &mut cmds);
                }
                7 => world_action = world_section(ui, world),
                8 => particles_tab::section(ui, &t, pieces, particles, &mut cmds),
                9 => net_action = net.section(ui, &net_info, &t, &mut cmds),
                10 => ship_tab::section(ui, &t, session.ship_stats(), &mut cmds), // M5
                11 => groundwork_tab::section(ui, &t, session.sim_stats(), &mut cmds), // Spike 1 M0
                12 => water_tab::section(ui, &t, session.water_stats(), &mut cmds), // Spike 1 M2
                _ => {
                    // Spike 1 M1 run 2 (13)
                    let (stats, names) = space.clone().unwrap_or_default();
                    preset_action = space_tab::section(ui, &t, stats, &names, &mut cmds);
                }
            }
        });
    for c in cmds {
        session.debug(c);
    }
    if let Some(a) = preset_action {
        space_tab::act(a, session);
    }
    // Not a DebugCmd: the file is read where the built-in server lives (the session). The result shows in the
    // overlay's "Data:" line (and in red at the bottom if the file is broken).
    if reload {
        let _ = session.reload_materials();
    }
    if let Some(a) = net_action {
        net.act(a, session);
    }
    world_action
}

/// The rows of tabs ([`TABS`], [`TABS_PER_ROW`] to a row). Each row is its own macroquad tab bar; `tab` is the index
/// into [`TABS`]. A row that doesn't hold the open tab is given an index past its end, so none of its tabs shows as
/// selected; a click in a row makes that row's tab the open one.
fn tab_rows(ui: &mut Ui, tab: &mut u32) {
    let width = PANEL_SIZE.x - 12.0;
    let mut clicked = None;
    for (row, names) in TABS.chunks(TABS_PER_ROW).enumerate() {
        let start = (row * TABS_PER_ROW) as u32;
        let end = start + names.len() as u32;
        let mut sel = if (start..end).contains(tab) {
            *tab - start
        } else {
            u32::MAX
        };
        let before = sel;
        widgets::Tabbar::new(hash!("tabs", row), vec2(width, 22.0), names)
            .selected_tab(Some(&mut sel))
            .ui(ui);
        if sel != before && sel != u32::MAX {
            clicked = Some(start + sel);
        }
    }
    if let Some(t) = clicked {
        *tab = t;
    }
}

/// A slider with the wide label column ([`LABEL_W`]). Use this instead of `ui.slider`, which cuts labels off.
pub(crate) fn slider(ui: &mut Ui, id: u64, label: &str, range: std::ops::Range<f32>, v: &mut f32) {
    widgets::Slider::new(id, range)
        .label(label)
        .label_width(LABEL_W)
        .ui(ui, v);
}

/// A slider for one number; if it moved, queue the matching command.
fn number(
    ui: &mut Ui,
    id: u64,
    label: &str,
    range: std::ops::Range<f32>,
    now: f64,
    cmds: &mut Vec<DebugCmd>,
    make: fn(f64) -> DebugCmd,
) {
    let mut v = now as f32;
    slider(ui, id, label, range, &mut v);
    if (v as f64 - now).abs() > 1e-3 * now.abs().max(1.0) {
        cmds.push(make(v as f64));
    }
}

/// A slider for a whole number; if it moved, queue the matching command.
pub(crate) fn whole(
    ui: &mut Ui,
    id: u64,
    label: &str,
    range: std::ops::Range<f32>,
    now: i64,
    cmds: &mut Vec<DebugCmd>,
    make: fn(i64) -> DebugCmd,
) {
    let mut v = now as f32;
    slider(ui, id, label, range, &mut v);
    if v.round() as i64 != now {
        cmds.push(make(v.round() as i64));
    }
}

/// A whole number too big for a slider's 50 px value box (it showed "20000.0" cut off): macroquad's drag box, which
/// shows the plain whole number across half the panel. Drag it sideways to nudge it, or hold Ctrl and click it to
/// type a number (Enter to finish). If it changed, queue the matching command.
fn big_whole(
    ui: &mut Ui,
    id: u64,
    label: &str,
    (lo, hi): (u32, u32),
    now: u32,
    cmds: &mut Vec<DebugCmd>,
    make: fn(u32) -> DebugCmd,
) {
    let mut v = now;
    ui.drag(id, label, Some((lo, hi)), &mut v);
    if v != now {
        cmds.push(make(v.clamp(lo, hi)));
    }
}

/// A tick box; if it changed, queue the matching command.
pub(crate) fn switch(
    ui: &mut Ui,
    id: u64,
    label: &str,
    now: bool,
    cmds: &mut Vec<DebugCmd>,
    make: fn(bool) -> DebugCmd,
) {
    let mut v = now;
    ui.checkbox(id, label, &mut v);
    if v != now {
        cmds.push(make(v));
    }
}

fn gravity_section(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    number(
        ui,
        hash!(),
        "gravity (g)",
        // The server's own limits (scenarios are held to them too).
        sa_server::PLANET_G_MIN as f32..sa_server::PLANET_G_MAX as f32,
        t.planet_g,
        cmds,
        DebugCmd::Gravity,
    );
    for (i, (label, value)) in GRAVITY_PRESETS.iter().enumerate() {
        if i > 0 {
            ui.same_line(0.0); // the preset buttons sit in one row
        }
        if ui.button(None, *label) {
            cmds.push(DebugCmd::Gravity(*value));
        }
    }
    ui.separator();
}

fn movement_section(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    let mut step = t.step_up_px as f32;
    slider(ui, hash!(), "step-up (px)", 0.0..16.0, &mut step);
    if step.round() as i64 != t.step_up_px {
        cmds.push(DebugCmd::StepUp(step.round() as i64));
    }
    number(
        ui,
        hash!(),
        "run (px/s)",
        10.0..600.0,
        t.run_speed,
        cmds,
        DebugCmd::RunSpeed,
    );
    number(
        ui,
        hash!(),
        "jump (px/s)",
        10.0..800.0,
        t.jump_speed,
        cmds,
        DebugCmd::JumpSpeed,
    );
    ui.separator();
}

fn mining_section(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    let mut mode = (t.mining_mode == MiningMode::Circle) as usize;
    ui.combo_box(
        hash!(),
        "mining",
        &["Block (takes time)", "Circle (instant, old)"],
        &mut mode,
    );
    let new_mode = if mode == 0 {
        MiningMode::Block
    } else {
        MiningMode::Circle
    };
    if new_mode != t.mining_mode {
        cmds.push(DebugCmd::MiningMode(new_mode));
    }
    const ORDERS: [MiningOrder; 3] = [
        MiningOrder::FromAir,
        MiningOrder::FromCentre,
        MiningOrder::FromCursor,
    ];
    let mut order = ORDERS
        .iter()
        .position(|o| *o == t.mining_order)
        .unwrap_or(0);
    ui.combo_box(
        hash!(),
        "order",
        &["Nearest air first", "From the centre", "From the cursor"],
        &mut order,
    );
    if ORDERS[order.min(2)] != t.mining_order {
        cmds.push(DebugCmd::MiningOrder(ORDERS[order.min(2)]));
    }
    number(
        ui,
        hash!(),
        "mine (px/s)",
        5.0..1000.0,
        t.mining_speed,
        cmds,
        DebugCmd::MiningSpeed,
    );
    // 0 = always one block; 4 = always four. Near a block's edge its neighbour joins in; near a corner, all four.
    number(
        ui,
        hash!(),
        "multi-block edge (px)",
        0.0..4.0,
        t.mining_edge_px,
        cmds,
        DebugCmd::MiningEdge,
    );
    let mut split = t.mining_split_speed;
    ui.checkbox(hash!(), "share speed between blocks", &mut split);
    if split != t.mining_split_speed {
        cmds.push(DebugCmd::MiningSplitSpeed(split));
    }
}

fn sand_and_water_section(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    // Pause, single step, speed.
    switch(
        ui,
        hash!(),
        "pause simulation",
        t.sim_paused,
        cmds,
        DebugCmd::SimPause,
    );
    // On its own row: after `same_line`, the button landed off the right edge, because the tick box above is as
    // wide as the panel (V-0006).
    if ui.button(None, "step one tick (while paused)") {
        cmds.push(DebugCmd::SimStep);
    }
    whole(
        ui,
        hash!(),
        "sim steps per tick",
        0.0..4.0,
        t.sim_speed as i64,
        cmds,
        |n| DebugCmd::SimSpeed(n.max(0) as u32),
    );
    whole(
        ui,
        hash!(),
        "fall (px/tick at 1 g)",
        1.0..16.0,
        t.sim.fall_px,
        cmds,
        DebugCmd::FallPx,
    );
    whole(
        ui,
        hash!(),
        "water flow (px/tick)",
        0.0..32.0,
        t.sim.water_spread,
        cmds,
        DebugCmd::WaterSpread,
    );
    whole(
        ui,
        hash!(),
        "water looks (px)",
        0.0..512.0,
        t.sim.water_search_px,
        cmds,
        DebugCmd::WaterSearch,
    );
    ui.separator();
    // Water and the player (Q-0014 B1).
    switch(
        ui,
        hash!(),
        "swimming (water slows; hold jump)",
        t.swimming,
        cmds,
        DebugCmd::Swimming,
    );
    number(
        ui,
        hash!(),
        "water drag (x)",
        0.05..1.0,
        t.water_drag,
        cmds,
        DebugCmd::WaterDrag,
    );
    number(
        ui,
        hash!(),
        "swim up (px/s)",
        0.0..600.0,
        t.swim_speed,
        cmds,
        DebugCmd::SwimSpeed,
    );
    // Leaving the water (Hearty's play-test, X-0017): a normal jump's height the moment your feet leave the water,
    // then dunk (go fully under) before the next one. Off = the old surface bobbing, to compare.
    number(
        ui,
        hash!(),
        "exit jump (x a normal jump)",
        0.0..2.0,
        t.water_exit_jump,
        cmds,
        DebugCmd::WaterExitJump,
    );
    switch(
        ui,
        hash!(),
        "dunk to re-arm the exit jump",
        t.dunk_to_rearm,
        cmds,
        DebugCmd::DunkToRearm,
    );
    // Water-lite (G-0014): switch either off to compare with the old water.
    switch(
        ui,
        hash!(),
        "push water (pools rise round you)",
        t.sim.water_displace,
        cmds,
        DebugCmd::WaterDisplace,
    );
    whole(
        ui,
        hash!(),
        "push reach (px)",
        1.0..sa_server::DISPLACE_LIFT_MAX_PX as f32, // the server clamps to the same limit (V-0007, finding 7)
        t.displace_lift_px,
        cmds,
        DebugCmd::DisplaceLiftPx,
    );
    switch(
        ui,
        hash!(),
        "water flow follows gravity",
        t.sim.water_follows_gravity,
        cmds,
        DebugCmd::WaterFollowsGravity,
    );
    ui.separator();
    // Sand and the player (Q-0014 A and C).
    switch(
        ui,
        hash!(),
        "sand buries you (you must dig out)",
        t.sand_buries_player,
        cmds,
        DebugCmd::SandBuriesPlayer,
    );
    switch(
        ui,
        hash!(),
        "placed sand falls",
        t.placed_sand_falls,
        cmds,
        DebugCmd::PlacedSandFalls,
    );
    // Generated sand, fixed until disturbed (Hearty, Q-0019). Off lets every held pixel go at once.
    switch(
        ui,
        hash!(),
        "generated sand is fixed until disturbed",
        t.held_sand,
        cmds,
        DebugCmd::HeldSand,
    );
    whole(
        ui,
        hash!(),
        "disturb distance px (!) big = more falls",
        0.0..64.0,
        t.disturb_px,
        cmds,
        DebugCmd::DisturbPx,
    );
    switch(
        ui,
        hash!(),
        "loosening spreads with falling sand (!)",
        t.held_spreads,
        cmds,
        DebugCmd::HeldSpreads,
    );
}

fn crumbs_section(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    switch(
        ui,
        hash!(),
        "crumbs (stray pixels fall)",
        t.sim.crumbs,
        cmds,
        DebugCmd::Crumbs,
    );
    whole(
        ui,
        hash!(),
        "largest crumb island (px)",
        0.0..32.0,
        t.sim.crumb_max_px as i64,
        cmds,
        DebugCmd::CrumbMaxPx,
    );
    switch(
        ui,
        hash!(),
        "corner contact holds",
        t.sim.crumb_diagonal_holds,
        cmds,
        DebugCmd::CrumbDiagonalHolds,
    );
    whole(
        ui,
        hash!(),
        "pack at (of 64)",
        1.0..64.0,
        t.sim.pack_px as i64,
        cmds,
        DebugCmd::PackPx,
    );
    // Hearty (Q-0019): packing firms crumbs where they lie. Labelled (!): the old M3 rule fills the cell's air and
    // water with the material, so it makes pixels.
    switch(
        ui,
        hash!(),
        "packing fills the cell (!) makes pixels",
        t.sim.pack_fills_cell,
        cmds,
        DebugCmd::PackFillsCell,
    );
    // 0 = never fade (the world slowly fills with dust).
    number(
        ui,
        hash!(),
        "fade after (s, 0 = never)",
        0.0..300.0,
        t.sim.crumb_fade_s,
        cmds,
        DebugCmd::CrumbFadeS,
    );
    whole(
        ui,
        hash!(),
        "check every (ticks)",
        1.0..120.0,
        t.sim.crumb_check_ticks as i64,
        cmds,
        DebugCmd::CrumbCheckTicks,
    );
    // M4 slice 3: settle rubble and landed debris never fade. Labelled (!): off = the M3 rule, rubble can vanish.
    switch(
        ui,
        hash!(),
        "only mining crumbs fade (!)",
        t.sim.only_mining_crumbs_fade,
        cmds,
        |v| DebugCmd::Particles(sa_net::ParticleCmd::OnlyMiningCrumbsFade(v)),
    );
}

/// The player's body in sand (M3b plan, G-0013). "Depth" = rows of loose sand pressing on the side you move
/// towards, from your feet up.
fn in_sand_section(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    // Sideways: full speed up to the feet depth, slower down to nothing at the wall depth.
    whole(
        ui,
        hash!(),
        "feet push aside (px deep)",
        0.0..21.0,
        t.sand_feet_px,
        cmds,
        DebugCmd::SandFeetPx,
    );
    whole(
        ui,
        hash!(),
        "wall: can't move (px deep)",
        1.0..23.0,
        t.sand_wall_px,
        cmds,
        DebugCmd::SandWallPx,
    );
    // Feet sink (both times the planet's gravity; 0 = feet don't sink).
    whole(
        ui,
        hash!(),
        "feet sink (px at 1 g)",
        0.0..21.0,
        t.feet_sink_px,
        cmds,
        DebugCmd::FeetSinkPx,
    );
    number(
        ui,
        hash!(),
        "sink speed (px/s at 1 g)",
        0.0..600.0,
        t.sink_speed,
        cmds,
        DebugCmd::SinkSpeed,
    );
    number(
        ui,
        hash!(),
        "landing cushion (px)",
        0.0..22.0,
        t.landing_cushion_px,
        cmds,
        DebugCmd::LandingCushionPx,
    );
    ui.separator();
    // Getting up out of sand: always possible, but rough.
    number(
        ui,
        hash!(),
        "jump lost in sand (0-1)",
        0.0..1.0,
        t.sand_jump_loss,
        cmds,
        DebugCmd::SandJumpLoss,
    );
    whole(
        ui,
        hash!(),
        "struggle burst (px)",
        1.0..22.0,
        t.struggle_burst_px,
        cmds,
        DebugCmd::StruggleBurstPx,
    );
    number(
        ui,
        hash!(),
        "struggle pause (s)",
        0.0..2.0,
        t.struggle_gap_s,
        cmds,
        DebugCmd::StruggleGapS,
    );
    number(
        ui,
        hash!(),
        "slower per (px of sand)",
        1.0..256.0,
        t.struggle_depth_px,
        cmds,
        DebugCmd::StruggleDepthPx,
    );
}

/// The test bench tools (M3b plan section 4). The two choices are this player's own (sent with the input); the
/// radius and rate numbers are server tuning like everything else.
fn tools_section(ui: &mut Ui, t: &sa_server::Tuning, tools: &mut Tools, cmds: &mut Vec<DebugCmd>) {
    let mut place = (tools.place == PlaceTool::Pour) as usize;
    ui.combo_box(
        hash!(),
        "place",
        &["Block (8x8 cell)", "Pour (stream)"],
        &mut place,
    );
    tools.place = if place == 0 {
        PlaceTool::Block
    } else {
        PlaceTool::Pour
    };
    let mut remove = (tools.remove == RemoveTool::Vacuum) as usize;
    ui.combo_box(
        hash!(),
        "dig",
        &["Dig (mine)", "Vacuum (loose only)"],
        &mut remove,
    );
    tools.remove = if remove == 0 {
        RemoveTool::Dig
    } else {
        RemoveTool::Vacuum
    };
    ui.label(
        None,
        "Pour uses the selected block (Q/E). Vacuum never takes rock.",
    );
    ui.separator();
    number(
        ui,
        hash!(),
        "pour radius (px)",
        0.0..24.0,
        t.pour_radius_px,
        cmds,
        DebugCmd::PourRadius,
    );
    number(
        ui,
        hash!(),
        "pour rate (px/s)",
        1.0..5000.0,
        t.pour_rate,
        cmds,
        DebugCmd::PourRate,
    );
    number(
        ui,
        hash!(),
        "vacuum radius (px)",
        0.0..32.0,
        t.vacuum_radius_px,
        cmds,
        DebugCmd::VacuumRadius,
    );
    number(
        ui,
        hash!(),
        "vacuum rate (px/s)",
        1.0..10000.0,
        t.vacuum_rate,
        cmds,
        DebugCmd::VacuumRate,
    );
}

/// The support rule (M4 slice 1, G-0015): which blocks something holds up. Changing a number makes the server work
/// every link out again and run one full sweep. The last lines show what it found and cost in the last tick:
/// `found` = (unsupported strong blocks, the work numbers); None while crumble is off.
fn crumble_section(
    ui: &mut Ui,
    t: &sa_server::Tuning,
    found: (Option<usize>, SupportStats),
    cmds: &mut Vec<DebugCmd>,
) {
    let s = t.support;
    switch(
        ui,
        hash!(),
        "crumble (track what holds blocks)",
        s.on,
        cmds,
        DebugCmd::Crumble,
    );
    // B1 (Q-0015 / Q-0016): 32 of 64 rock pixels to hold; 2 pixels facing across an edge to pass support on.
    // Labelled (!) (review V-0010, M8): 1 makes a block with a single rock pixel hold things up, so every chipped
    // fringe pixel becomes its own piece when it falls (143 on seed 1) and the tick slows down.
    whole(
        ui,
        hash!(),
        "hold: rock px a block needs (!) low = many pieces",
        1.0..64.0,
        s.hold_px as i64,
        cmds,
        DebugCmd::SupportHoldPx,
    );
    whole(
        ui,
        hash!(),
        "touch: px facing to pass support",
        1.0..8.0,
        s.touch_px as i64,
        cmds,
        DebugCmd::SupportTouchPx,
    );
    // A-0015: sand and gravel hold up what rests on them, from below only.
    switch(
        ui,
        hash!(),
        "sand holds what rests on it",
        s.heap_holds,
        cmds,
        DebugCmd::HeapHolds,
    );
    // Only the F6 view uses it: blocks held up only through blocks under this many rock pixels show yellow.
    whole(
        ui,
        hash!(),
        "yellow line: hold px (F6 view)",
        1.0..64.0,
        s.warn_px as i64,
        cmds,
        DebugCmd::SupportWarnPx,
    );
    // Labelled (!): a low budget makes ordinary ticks run full sweeps (a few ms each on the whole planet). A whole
    // number box instead of a slider: the slider's value box is 50 px wide and showed "20000.0" cut off.
    big_whole(
        ui,
        hash!(),
        "search budget (!) low = more sweeps",
        (0, sa_server::SUPPORT_BUDGET_MAX),
        s.search_budget,
        cmds,
        |n| DebugCmd::SupportBudget(n as i64),
    );
    if ui.button(None, "full sweep now") {
        cmds.push(DebugCmd::SupportFullSweep);
    }
    ui.separator();
    let (unsupported, st) = found;
    match unsupported {
        Some(n) => {
            ui.label(None, &format!("unsupported strong blocks (red in F6): {n}"));
            ui.label(
                None,
                &format!(
                    "last tick: {} blocks searched, {} us",
                    st.last_visits, st.last_us
                ),
            );
            ui.label(
                None,
                &format!(
                    "full sweeps so far: {} (last one {} us)",
                    st.full_sweeps, st.last_sweep_us
                ),
            );
        }
        None => ui.label(None, "crumble is off: nothing is tracked (the M3 world)"),
    }
}

/// Pieces breaking off and falling (M4 slice 2): on/off (off = the slice 1 world, red but nothing falls), the grace
/// time, the most pieces at once (labelled (!): too low and unsupported blocks wait in place), the seam window's
/// margin, the collider debug drawing (this player's view only), and what the pieces cost in the last tick.
fn pieces_section(
    ui: &mut Ui,
    t: &sa_server::Tuning,
    stats: sa_server::CrumbleStats,
    show_colliders: &mut bool,
    cmds: &mut Vec<DebugCmd>,
) {
    ui.separator();
    switch(
        ui,
        hash!(),
        "break off (unsupported blocks fall)",
        t.break_off,
        cmds,
        DebugCmd::BreakOff,
    );
    whole(
        ui,
        hash!(),
        "grace ticks before falling (6 = 0.1 s)",
        0.0..60.0,
        t.grace_ticks as i64,
        cmds,
        DebugCmd::GraceTicks,
    );
    big_whole(
        ui,
        hash!(),
        "max pieces (!) low = blocks wait",
        (0, 2000),
        t.max_pieces,
        cmds,
        |n| DebugCmd::MaxPieces(n as i64),
    );
    big_whole(
        ui,
        hash!(),
        "seam margin (px) for the physics",
        (32, 1024), // Spike 1 M1 (B4): at least 2 × a piece's top speed per tick
        t.seam_margin_px as u32,
        cmds,
        |n| DebugCmd::SeamMargin(n as i64),
    );
    // V-0010 M6: fast pieces' physics step is split so they can't pass through each other. Labelled (!): 1 turns it
    // off (stacked pieces swap places at high gravity); high values cost a whole physics step each.
    whole(
        ui,
        hash!(),
        "most physics substeps a tick (!) 1 = off",
        1.0..16.0,
        t.piece_substeps as i64,
        cmds,
        DebugCmd::PieceSubsteps,
    );
    // V-0010 M3: what a piece covers and can't push out within 64 px goes to the nearest free spots found by one
    // search. Labelled (!): low = sand and water stay hidden inside big pieces.
    big_whole(
        ui,
        hash!(),
        "push-aside search cells (!) low = hides",
        (0, 1_000_000),
        t.push_search_cells,
        cmds,
        |n| DebugCmd::PushSearchCells(n as i64),
    );
    ui.checkbox(hash!(), "show colliders (debug drawing)", show_colliders);
    ui.label(
        None,
        &format!(
            "pieces: {} ({} moving), {} broke off so far, {} waiting",
            stats.pieces, stats.awake, stats.broken_off, stats.waiting
        ),
    );
    ui.label(
        None,
        &format!(
            "last tick: pieces {} us (physics {} us), break-off {} us",
            stats.step_us, stats.physics.step_us, stats.break_us
        ),
    );
    ui.label(
        None,
        &format!(
            "piece messages: {} bytes last tick; terrain built in {:.0} ms",
            stats.last_bytes, stats.physics.build_ms
        ),
    );
}
