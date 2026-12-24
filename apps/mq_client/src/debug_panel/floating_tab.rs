//! # The F5 Floating tab (Spike 1 M3 run 6a, plan G-0024 F1)
//!
//! **What it's for.** Every setting M3 added, in one place: the floating rules, walking aboard a ship, what floats
//! and how it bobs, water inside ships (its weight and slosh), flooding through holes, digging holes in ships, and
//! sinking; and (plan G-0045) which other bodies (rafts, chunks) get rooms, are walked aboard and can be dug. Each
//! control is drawn from its settings-table row (`sa_server` `tuning_table/floating.rs` and `tuning_table/bodies.rs`:
//! label, range, (!) warning and help) and sends `DebugCmd::Set`, so the server stays the authority. The last lines
//! say what the floating things did in the last tick.
//!
//! ```text
//!   Floating tab ──Set "floating.…"──► server Tuning.floating (floating/tuning.rs) ──► buoyancy, aboard, flooding,
//!                                                                                      digging, sinking (each tick)
//!   last lines ◄── Session: floating_stats, flood_stats, ship_dig_stats, room_water_total, water_balance
//! ```
//!
//! WHY its own file: `debug_panel.rs` is shared with other tracks; this tab only borrows the panel's row widgets.
//! Before run 6a these rows sat under the Water tab's "More" list, in the order they were built; here they are
//! grouped the way you'd look for them.

use super::rows::row;
use macroquad::ui::Ui;
use sa_client::session::Session;
use sa_net::DebugCmd;

/// What the floating things did in the last tick (read from the built-in server; a guest reads zeros).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Counts {
    floating: sa_server::FloatingStats,
    flood: sa_server::FloodStats,
    dig: sa_server::ShipDigStats,
    /// All the water inside every ship's rooms, pixels.
    room_water: u64,
    /// The world's water balance: 0 = no water made or lost (the conservation check).
    balance: i64,
}

impl Counts {
    /// Read this tick's numbers from the session.
    pub(super) fn read(session: &Session) -> Counts {
        Counts {
            floating: session.floating_stats(),
            flood: session.flood_stats(),
            dig: session.ship_dig_stats(),
            room_water: session.room_water_total(),
            balance: session.water_balance(),
        }
    }
}

/// Draw the tab: the rules, then each group of rows, then the live counts.
pub(super) fn section(ui: &mut Ui, t: &sa_server::Tuning, c: Counts, cmds: &mut Vec<DebugCmd>) {
    // Which rules run at all (Spike 0 turns every row below off).
    row(ui, t, "floating.model", cmds);
    ui.separator();
    floats_rows(ui, t, cmds);
    ui.separator();
    aboard_rows(ui, t, cmds);
    ui.separator();
    room_water_rows(ui, t, cmds);
    ui.separator();
    holes_rows(ui, t, cmds);
    ui.separator();
    bodies_rows(ui, t, cmds);
    ui.separator();
    cargo_rows(ui, t, cmds);
    ui.separator();
    counts(ui, c);
}

/// Plan G-0056 (room cargo): loose grains that reach a room's opening fall in and lie on its floor. The master rule
/// first, then how they get in, then how they move and rest (`sa_server` `tuning_table/cargo.rs`).
fn cargo_rows(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    ui.label(None, "Sand and crumbs in rooms");
    row(ui, t, "cargo.model", cmds);
    row(ui, t, "cargo.enter_cap_px", cmds);
    row(ui, t, "cargo.dig_inside", cmds);
    row(ui, t, "cargo.tip_deg", cmds);
    row(ui, t, "cargo.slide", cmds);
    row(ui, t, "cargo.sleep_ticks", cmds);
    // Slices 2 and 3: what cargo does to the ship and to you, and how it gets out.
    row(ui, t, "cargo.weight", cmds);
    row(ui, t, "cargo.stand", cmds);
    row(ui, t, "cargo.collect", cmds);
    row(ui, t, "cargo.pours_out", cmds);
}

/// Plan G-0045 ("one kind of body"): which bodies that aren't ships (a raft, half a boat, a chunk off a cliff) get
/// rooms, are walked aboard and can be dug, and the sizes and budgets behind that. Slice 5 moved these rows here from
/// "More" (where slices 1-4 left them, in the order they were built), grouped as you'd look for them: the master
/// rule first, then the three "which bodies" choices, then what happens to them, then the numbers.
fn bodies_rows(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    ui.label(None, "Rafts, chunks and other bodies");
    row(ui, t, "bodies.model", cmds);
    row(ui, t, "bodies.rooms", cmds);
    row(ui, t, "bodies.aboard", cmds);
    row(ui, t, "bodies.dig", cmds);
    row(ui, t, "bodies.wet_settle", cmds);
    row(ui, t, "bodies.rooms_stay_body", cmds); // Spike 1 M4 slice 2b: a raft ashore stays a raft
    row(ui, t, "bodies.dig_crumbs", cmds);
    row(ui, t, "bodies.min_size_blocks", cmds);
    row(ui, t, "bodies.aboard_max_tilt_deg", cmds);
    row(ui, t, "bodies.room_min_px", cmds);
    row(ui, t, "bodies.rooms_max_area_px", cmds);
    row(ui, t, "bodies.room_builds_per_tick", cmds);
    // I-0161 run 2 S1 (plan G-0058): fast bodies dent and fling loose grains; grains never hold a body down. Kept in
    // this group because every `bodies.*` row lives here (rows/tests.rs); the plan's "Crumble tab" wording predates it.
    ui.label(None, "Bodies meet loose stuff");
    row(ui, t, "bodies.grains", cmds);
    row(ui, t, "bodies.plough_speed", cmds);
    row(ui, t, "bodies.plough_follows_gravity", cmds);
    row(ui, t, "bodies.plough_keep_share", cmds);
    row(ui, t, "bodies.plough_keep_ticks", cmds); // main agent's review: the keep rule's time and way
    row(ui, t, "bodies.plough_keep_turn_deg", cmds);
    row(ui, t, "bodies.plough_keep_slowing", cmds);
    row(ui, t, "bodies.grains_pin", cmds);
    row(ui, t, "bodies.meet_carry", cmds);
    row(ui, t, "bodies.fling_share", cmds);
    row(ui, t, "bodies.plough_max_px", cmds);
    row(ui, t, "bodies.fast_step_apart", cmds); // S1 finish: far debris never touches near things
    // I-0161 run 2 S2: small settled debris knocked loose again, and bodies bouncing off each other.
    row(ui, t, "bodies.knock_loose", cmds);
    row(ui, t, "bodies.knock_speed", cmds);
    row(ui, t, "bodies.knock_max_blocks", cmds);
    row(ui, t, "bodies.knock_memory", cmds);
    row(ui, t, "bodies.knock_from_above", cmds);
    row(ui, t, "bodies.bounce", cmds);
    row(ui, t, "bodies.bounce_speed", cmds);
}

/// What floats and how: buoyancy, mass from each material, water drag, and when floating pieces settle.
fn floats_rows(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    ui.label(None, "Floating");
    row(ui, t, "floating.buoyancy", cmds);
    row(ui, t, "floating.density_model", cmds);
    row(ui, t, "floating.water_drag", cmds);
    row(ui, t, "floating.settle_afloat", cmds);
    row(ui, t, "floating.settle_on_ships", cmds);
    row(ui, t, "floating.own_splash_px", cmds);
    row(ui, t, "floating.own_splash_speed", cmds);
    row(ui, t, "floating.water_out_beside", cmds); // fix run 8 (E-0041)
    row(ui, t, "floating.beside_max_rise_px", cmds); // fix run 9 (E-0047/E-0051/E-0057)
    row(ui, t, "floating.dug_holes_stay_outside", cmds); // fix run 9 (E-0029/E-0056)
    row(ui, t, "floating.slope_buoyancy_px", cmds); // fix run 10a (E-0058)
    row(ui, t, "floating.wall_less_rooms_go", cmds); // fix run 10a (E-0059)
    row(ui, t, "floating.spin_watch_hands_off_s", cmds); // fix run 11 (E-0070/E-0071)
    // Gravity everywhere S1 (G-0049): how floating feels gravity, and detector #14's watch.
    row(ui, t, "floating.gravity_model", cmds);
    row(ui, t, "floating.drag_follows_gravity", cmds);
    row(ui, t, "floating.slosh_follows_gravity", cmds);
    row(ui, t, "floating.depth_watch_still_s", cmds);
    row(ui, t, "floating.powder_ground_px", cmds); // fix run 16 (E-0088)
    // Fix run 17 (G-0057): rooms meet the world: pouring, room water round bodies, the crate net, falling water.
    row(ui, t, "floating.pour_rate", cmds);
    row(ui, t, "floating.pour_max_angle_deg", cmds);
    row(ui, t, "floating.room_water_fits_bodies", cmds);
    row(ui, t, "floating.room_water_floats_bodies", cmds);
    row(ui, t, "floating.crate_net_hull_only", cmds);
    row(ui, t, "floating.falling_water_lifts", cmds);
    // I-0161 run 2 S3 (plan G-0058): a fast body pays for the water it hits.
    row(ui, t, "floating.water_meet", cmds);
    row(ui, t, "floating.meet_speed", cmds);
}

/// Walking aboard a ship: its frame, how much of its motion you feel, getting off and out of the seat.
fn aboard_rows(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    ui.label(None, "Walking aboard");
    row(ui, t, "floating.aboard.frame", cmds);
    row(ui, t, "floating.aboard.feel", cmds);
    row(ui, t, "floating.aboard.feel_smoothing_s", cmds);
    row(ui, t, "floating.aboard.jump_off", cmds);
    row(ui, t, "floating.aboard.exit_mode", cmds);
    row(ui, t, "floating.aboard.player_weight", cmds);
    row(ui, t, "floating.aboard.player_weight_space", cmds);
    row(ui, t, "floating.aboard.air_reach_px", cmds);
    row(ui, t, "floating.aboard.leave_margin_px", cmds);
    row(ui, t, "floating.aboard.push_water", cmds);
    row(ui, t, "floating.aboard.snap_to_deck", cmds);
    row(ui, t, "floating.aboard.enter_reach_px", cmds); // fix run 7 (E-0032)
    row(ui, t, "floating.aboard.unstick_px", cmds); // fix run 7 (E-0037)
    row(ui, t, "floating.aboard.exit_search_px", cmds); // fix run 7 (E-0030)
    row(ui, t, "floating.aboard.unstick_world_up", cmds); // fix run 11 (E-0072)
    row(ui, t, "floating.aboard.leave_search_px", cmds);
    row(ui, t, "floating.aboard.lost_px", cmds);
    row(ui, t, "floating.aboard.push_world_box", cmds);
    row(ui, t, "floating.aboard.deck_world_up", cmds);
    row(ui, t, "floating.aboard.push_crumbs", cmds); // fix run 15 (E-0084)
    row(ui, t, "floating.aboard.crumbs_lift_px", cmds);
    row(ui, t, "floating.aboard.crumb_push_px", cmds);
    row(ui, t, "floating.aboard.unstick_not_into_hull", cmds);
    row(ui, t, "floating.aboard.push_sand", cmds);
    row(ui, t, "floating.aboard.push_crumbs_into_water", cmds);
    row(ui, t, "floating.aboard.lift_headroom", cmds); // I-0161 run 2 S1 finish
}

/// Water inside a ship's rooms: its weight, how it sloshes, and what it does in free fall.
fn room_water_rows(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    ui.label(None, "Water inside ships");
    row(ui, t, "floating.room_water_weight", cmds);
    row(ui, t, "floating.slosh_lag_s", cmds);
    row(ui, t, "floating.room_water_min_g", cmds);
    // Ship tests S4: room water (and cargo) feels the ship's own acceleration, and spills over an opening's edge.
    row(ui, t, "floating.room_water_feels_thrust", cmds);
    row(ui, t, "floating.room_water_feel_min_g", cmds);
    row(ui, t, "floating.spill_covered", cmds);
}

/// Holes: how fast they leak, digging them, and whether a flooded ship sinks.
fn holes_rows(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    ui.label(None, "Holes, flooding and sinking");
    row(ui, t, "floating.leak_speed", cmds);
    row(ui, t, "floating.leak_cap", cmds);
    row(ui, t, "floating.leak_k", cmds);
    row(ui, t, "floating.ships_diggable", cmds);
    row(ui, t, "floating.dig_every_ticks", cmds);
    row(ui, t, "floating.ships_can_sink", cmds);
    row(ui, t, "floating.unsinkable_max_pct", cmds);
    // Background walls part B (G-0039): how fast a hole mined in a ship's back wall floods, per pixel of hole.
    row(ui, t, "floating.back_hole_rate", cmds);
}

/// What the floating things did in the last tick (three short lines so they fit the panel's width).
fn counts(ui: &mut Ui, c: Counts) {
    let f = c.floating;
    ui.label(
        None,
        &format!(
            "{} pieces touching water, {} afloat, {} woken | {} us",
            f.in_water, f.afloat, f.woken, f.us
        ),
    );
    let fl = c.flood;
    ui.label(
        None,
        &format!(
            "room water {} px | openings {} ({} flowing) | in {} out {} px",
            c.room_water, fl.openings_checked, fl.openings_flowing, fl.in_px, fl.out_px
        ),
    );
    ui.label(
        None,
        &format!(
            "dug from ships {} px | water made or lost: {}",
            c.dig.px, c.balance
        ),
    );
    // Plan G-0045 slice 2: the room finder (rooms by shape): bodies with rooms found, the queue, and its cost.
    let r = f.rooms;
    ui.label(
        None,
        &format!(
            "rooms by shape: {} bodies | queue {} (most {}) | {} us (most {})",
            r.bodies_given_rooms, r.queued, r.max_queued, r.us, r.max_us
        ),
    );
    // Plan G-0045 slice 4: digging any body: what came out of bodies that aren't ships, bodies dug away, splits, crumbs.
    let d = c.dig;
    ui.label(
        None,
        &format!(
            "dug from bodies {} px | dug away {} | cut in parts {} | crumbs {} ({} no room)",
            d.body_px, d.dug_away, d.split_cuts, d.crumbs, d.crumbs_no_room
        ),
    );
}
