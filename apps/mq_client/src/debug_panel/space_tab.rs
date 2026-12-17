//! # The F5 Space tab (Spike 1 M1, plan G-0022 C8 + C9; run 2)
//!
//! **What it's for.** Every number about flying to space, live, for the M1 slider session: gravity's hold height and
//! fade, orbit maths, the air (edge of space, how fast it thins, drag), re-entry heat, thrust, getting out, what flies
//! off into space (driftmail), and which pieces decide the physics substeps. Two buttons put your ship somewhere
//! without the climb, the derived numbers say what the settings mean (the ring's radius, the pieces' top speed, a lap's
//! time), and **presets** keep a set of numbers to load again with one click. Each control sends
//! `DebugCmd::Space(SpaceCmd::...)` to the server, which owns the numbers (`sa_server` `space/tuning.rs`, with the full
//! help text). Labels marked (!) can surprise.
//!
//! ```text
//!   Space tab ──SpaceCmd──► server Tuning.space ──► gravity, ring, air, heat, exits, driftmail, substeps
//!   "orbit at [h]" / "place at [h]" ──SetOrbit(h, h) / PlaceShip(h, 0, 0)──► the ship you ride (else the first)
//!   presets: [list] Load ──Session::load_preset──► ClientMsg::SetTuning     "Save as [name]" ──► presets/<name>.ron
//!   last lines: derived numbers, then what space did (heat, exits refused, driftmail, ticks at top speed)
//! ```
//!
//! WHY presets here and not above the tabs (the plan): a row above the tabs takes 22 px from every tab; presets are
//! about these numbers. WHY a thread-local for the tab's own boxes (orbit height, preset name): the panel's functions
//! are called fresh each frame and macroquad's widgets need somewhere to keep what you typed; the game loop is one
//! thread, so one small cell is the simplest home (no new parameter through `main.rs`).

use super::{number, switch};
use macroquad::hash;
use macroquad::ui::Ui;
use sa_client::session::Session;
use sa_net::{
    DebugCmd, DragOn, ExitRule, GravityFade, LostToSpace, ReentryHeat, SidewaysPush, SpaceCmd,
    SubstepsFrom, ThrustReference,
};
use sa_server::Tuning;
use sa_server::space::SpaceStats;
use std::cell::RefCell;

/// What the tab keeps between frames (see the file header).
struct TabState {
    /// The height for the two "put my ship" buttons (px above the average ground).
    height: u32,
    /// The preset name being typed, the preset picked in the list, and the last preset message.
    name: String,
    pick: usize,
    status: String,
}

thread_local! {
    static STATE: RefCell<TabState> = const { RefCell::new(TabState {
        height: 2000,
        name: String::new(),
        pick: 0,
        status: String::new(),
    }) };
}

/// A button press the caller carries out after drawing (it needs the session, which the panel is reading).
pub(super) enum PresetAction {
    Load(String),
    Save(String),
}

/// One Space tab command, wrapped for the queue.
fn cmd(c: SpaceCmd) -> DebugCmd {
    DebugCmd::Space(c)
}

/// Draw the tab. Returns a preset button press for the caller ([`act`]).
pub(super) fn section(
    ui: &mut Ui,
    t: &Tuning,
    stats: SpaceStats,
    presets: &[String],
    cmds: &mut Vec<DebugCmd>,
) -> Option<PresetAction> {
    let action = preset_rows(ui, presets);
    ui.separator();
    place_rows(ui, cmds);
    ui.separator();
    gravity_rows(ui, t, cmds);
    ui.separator();
    air_rows(ui, t, cmds);
    ui.separator();
    ship_rows(ui, t, cmds);
    ui.separator();
    derived_rows(ui, t);
    stats_rows(ui, stats);
    action
}

/// Carry out a preset button press: load (sent to the server) or save the numbers in use now into `presets/`.
pub(super) fn act(a: PresetAction, session: &mut Session) {
    let msg = match a {
        PresetAction::Load(name) => match session.load_preset(&name) {
            Ok(()) => format!("loaded preset '{name}'"),
            Err(e) => format!("couldn't load '{name}': {e}"),
        },
        PresetAction::Save(name) => {
            let dir = sa_client::presets::presets_dir(&session.scenario_dir);
            match sa_client::presets::save(&dir, &name, session.tuning()) {
                Ok(p) => format!("saved {}", p.display()),
                Err(e) => format!("couldn't save: {e}"),
            }
        }
    };
    STATE.with(|s| s.borrow_mut().status = msg);
}

/// The presets: pick one and Load, or type a name and Save the numbers in use now.
fn preset_rows(ui: &mut Ui, presets: &[String]) -> Option<PresetAction> {
    STATE.with(|cell| {
        let st = &mut *cell.borrow_mut();
        let mut action = None;
        if presets.is_empty() {
            ui.label(None, "no presets in presets/ yet");
        } else {
            let names: Vec<&str> = presets.iter().map(String::as_str).collect();
            st.pick = st.pick.min(names.len() - 1);
            ui.combo_box(hash!(), "preset", &names, &mut st.pick);
            if ui.button(None, "Load preset") {
                action = Some(PresetAction::Load(presets[st.pick].clone()));
            }
        }
        ui.input_text(hash!(), "new preset's name", &mut st.name);
        if ui.button(None, "Save preset as that name") {
            action = Some(PresetAction::Save(st.name.trim().to_string()));
        }
        if !st.status.is_empty() {
            ui.label(None, &st.status);
        }
        action
    })
}

/// "Put my ship in orbit at [height]" (a circular orbit) and "Place my ship at [height]" (still).
fn place_rows(ui: &mut Ui, cmds: &mut Vec<DebugCmd>) {
    STATE.with(|cell| {
        let st = &mut *cell.borrow_mut();
        ui.drag(
            hash!(),
            "height for the buttons (px)",
            Some((0, 20_000)),
            &mut st.height,
        );
        let h = st.height.min(20_000) as f64;
        if ui.button(None, "Put my ship in orbit at that height") {
            cmds.push(cmd(SpaceCmd::SetOrbit(h, h)));
        }
        if ui.button(None, "Place my ship there, still") {
            cmds.push(cmd(SpaceCmd::PlaceShip(h, 0.0, 0.0)));
        }
    });
}

/// A drop-down for one choice; if it changed, queue the matching command.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: u64,
    label: &str,
    (all, name): (&[T], fn(T) -> &'static str),
    now: T,
    cmds: &mut Vec<DebugCmd>,
    make: fn(T) -> SpaceCmd,
) {
    let names: Vec<&str> = all.iter().map(|c| name(*c)).collect();
    let mut i = all.iter().position(|c| *c == now).unwrap_or(0);
    ui.combo_box(id, label, &names, &mut i);
    let chosen = all[i.min(all.len() - 1)];
    if chosen != now {
        cmds.push(cmd(make(chosen)));
    }
}

/// Gravity: the hold height, how it fades, orbit maths and the sideways push.
fn gravity_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let s = t.space;
    number(
        ui,
        hash!(),
        "gravity holds up to (px)",
        0.0..4000.0,
        s.hold_height_px,
        cmds,
        |v| cmd(SpaceCmd::HoldHeight(v)),
    );
    let fade = (
        &GravityFade::ALL[..],
        GravityFade::name as fn(GravityFade) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "then it fades",
        fade,
        s.gravity_fade,
        cmds,
        SpaceCmd::GravityFade,
    );
    number(
        ui,
        hash!(),
        "straight line: gone after (px)",
        1000.0..20_000.0,
        s.straight_fade_px,
        cmds,
        |v| cmd(SpaceCmd::StraightFadePx(v)),
    );
    switch(
        ui,
        hash!(),
        "orbit maths (!) off: no orbits",
        s.orbit_maths,
        cmds,
        |v| cmd(SpaceCmd::OrbitMaths(v)),
    );
    let push = (
        &SidewaysPush::ALL[..],
        SidewaysPush::name as fn(SidewaysPush) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "sideways push high up",
        push,
        s.sideways_push,
        cmds,
        SpaceCmd::SidewaysPush,
    );
}

/// The air: the edge of space, how fast it thins, drag, and re-entry heat.
fn air_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let s = t.space;
    number(
        ui,
        hash!(),
        "edge of space (px)",
        0.0..8000.0,
        s.atmosphere_top_px,
        cmds,
        |v| cmd(SpaceCmd::AtmosphereTop(v)),
    );
    number(
        ui,
        hash!(),
        "air thins every (px)",
        50.0..2000.0,
        s.scale_height_px,
        cmds,
        |v| cmd(SpaceCmd::ScaleHeight(v)),
    );
    number(
        ui,
        hash!(),
        "air drag (x) 0 = none",
        0.0..3.0,
        s.air_drag,
        cmds,
        |v| cmd(SpaceCmd::AirDrag(v)),
    );
    let on = (&DragOn::ALL[..], DragOn::name as fn(DragOn) -> &'static str);
    choice(
        ui,
        hash!(),
        "drag slows (!) every piece",
        on,
        s.drag_on,
        cmds,
        SpaceCmd::DragOn,
    );
    let heat = (
        &ReentryHeat::ALL[..],
        ReentryHeat::name as fn(ReentryHeat) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "re-entry heat",
        heat,
        s.reentry_heat,
        cmds,
        SpaceCmd::ReentryHeat,
    );
    number(
        ui,
        hash!(),
        "heating (x)",
        0.0..5.0,
        s.heat_rate,
        cmds,
        |v| cmd(SpaceCmd::HeatRate(v)),
    );
    number(
        ui,
        hash!(),
        "heats above (px/s)",
        0.0..1500.0,
        s.heat_from_speed,
        cmds,
        |v| cmd(SpaceCmd::HeatFromSpeed(v)),
    );
    number(
        ui,
        hash!(),
        "cools (share a second)",
        0.05..2.0,
        s.cool_rate,
        cmds,
        |v| cmd(SpaceCmd::CoolRate(v)),
    );
}

/// Thrust, getting out, the lost-above line, driftmail and the substeps.
fn ship_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let s = t.space;
    let thrust = (
        &ThrustReference::ALL[..],
        ThrustReference::name as fn(ThrustReference) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "thrust is",
        thrust,
        s.thrust_reference,
        cmds,
        SpaceCmd::ThrustReference,
    );
    number(
        ui,
        hash!(),
        "thrust in space (x)",
        0.1..1.0,
        s.thrust_in_space,
        cmds,
        |v| cmd(SpaceCmd::ThrustInSpace(v)),
    );
    let exit = (
        &ExitRule::ALL[..],
        ExitRule::name as fn(ExitRule) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "E gets you out",
        exit,
        s.exit_rule,
        cmds,
        SpaceCmd::ExitRule,
    );
    let mut lost = s.lost_above_px as u32;
    ui.drag(
        hash!(),
        "lost-above line (px) (!) low: ceiling",
        Some((4000, 100_000)),
        &mut lost,
    );
    if lost as f64 != s.lost_above_px.round() {
        cmds.push(cmd(SpaceCmd::LostAbove(lost.clamp(4000, 100_000) as f64)));
    }
    let gone = (
        &LostToSpace::ALL[..],
        LostToSpace::name as fn(LostToSpace) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "past the line",
        gone,
        s.lost_to_space,
        cmds,
        SpaceCmd::LostToSpace,
    );
    let sub = (
        &SubstepsFrom::ALL[..],
        SubstepsFrom::name as fn(SubstepsFrom) -> &'static str,
    );
    choice(
        ui,
        hash!(),
        "substeps from",
        sub,
        s.substeps_from,
        cmds,
        SpaceCmd::SubstepsFrom,
    );
}

/// What the settings mean: the ring's radius, the pieces' top speed, and a circular lap's time at the hold height and
/// at the edge of space (the same ring maths the server runs).
fn derived_rows(ui: &mut Ui, t: &Tuning) {
    let ring = t.ring();
    let s = t.space;
    let top = t.piece_substeps as f64 * 240.0;
    ui.label(
        None,
        &format!(
            "ring radius R {:.0} px | pieces' top speed {top:.0} px/s",
            ring.radius(0.0)
        ),
    );
    ui.label(
        None,
        &format!(
            "a lap at {:.0} px: {:.1} s | at the edge of space ({:.0} px): {:.1} s",
            s.hold_height_px,
            ring.circular_lap(s.hold_height_px),
            s.atmosphere_top_px,
            ring.circular_lap(s.atmosphere_top_px)
        ),
    );
}

/// What space did: the flown ship's heat, exits refused, driftmail, and ticks at top speed.
fn stats_rows(ui: &mut Ui, k: SpaceStats) {
    ui.label(
        None,
        &format!(
            "heat now {:.0}%, hottest {:.0}% | exits refused in space {}",
            k.flown_heat * 100.0,
            k.heat_peak * 100.0,
            k.exit_refused
        ),
    );
    ui.label(
        None,
        &format!(
            "driftmail sent {} ({} px), kept frozen {} | ticks at top speed {}",
            k.exported, k.exported_px, k.driftmail_kept, k.top_speed_ticks
        ),
    );
}
