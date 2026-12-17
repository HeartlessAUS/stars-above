//! # Spike 1 M1 space settings in the game window (plan G-0022, run 2)
//!
//! Three small jobs, kept out of `main.rs`:
//! - **Settings → server.** The `space.*` settings (`sa_settings` `space.rs`) are the world's choices, so when a world
//!   starts (a new world, a load, a scenario) they're sent as F5 commands (`DebugCmd::Space`), exactly as if you'd
//!   changed them in the F5 Space tab. Not for a guest (the host decides) and not in agent mode (a test script sets
//!   what it needs itself, so the window plays exactly like the headless run). Like `water_settings.rs`.
//! - **The camera while flying (C7).** Riding a ship with "zoom out as you climb" on, the drawn zoom follows how far
//!   the ground below is (`sa_client` `camera.rs`), never further out than `camera.space_zoom_min` (default ¼).
//! - **The F3 flight line (C8).** Height, speed over the ground, gravity here, air density, heat, the path's lowest
//!   and highest points, angular momentum, ticks at top speed and pieces lost above / posted as driftmail.
//!
//! ```text
//!   settings space.*   ──(new world)──► DebugCmd::Space(LostToSpace | DragOn | ReentryHeat | ExitRule | SubstepsFrom)
//!   camera.*           ──(every frame, riding)──► ViewCamera::follow_height
//!   F3                 ◄── f3_line(session)  (P-05 rule 1: every number here is the server's or worked out from the
//!                          same ring maths and tuning both ends have; heat comes from the server, never guessed)
//! ```
//!
//! WHY one file, not the plan's `flight_numbers.rs` plus a settings file: all three are a few lines each, and they're
//! all "the space milestone in the window".

use macroquad::prelude::*;
use sa_client::camera::{ViewCamera, ground_below, min_zoom_index, space_zoom_floor};
use sa_client::session::{Role, Session};
use sa_net::{DebugCmd, DragOn, ExitRule, LostToSpace, ReentryHeat, SpaceCmd, SubstepsFrom};
use sa_settings::Settings;

/// What this window remembers between frames.
#[derive(Default)]
pub struct SpaceSettings {
    /// The world (session generation) the settings were last sent for.
    sent_for: Option<u32>,
}

impl SpaceSettings {
    /// Once per frame, before the tick: send the space settings if this is a new world (see the file header).
    pub fn frame(&mut self, settings: &Settings, session: &mut Session, agent: bool) {
        if agent || session.role() == Role::Guest || self.sent_for == Some(session.generation) {
            return;
        }
        self.sent_for = Some(session.generation);
        for cmd in server_commands(settings) {
            session.debug(DebugCmd::Space(cmd));
        }
    }
}

/// Find the server choice whose F5 name is `word` (unknown words: the default).
fn pick<T: Copy + Default>(all: &[T], name: fn(&T) -> &'static str, word: &str) -> T {
    all.iter()
        .copied()
        .find(|c| name(c) == word)
        .unwrap_or_default()
}

/// The space settings as server commands.
fn server_commands(settings: &Settings) -> [SpaceCmd; 5] {
    let c = |k: &str| settings.choice(k);
    [
        SpaceCmd::LostToSpace(pick(
            &LostToSpace::ALL,
            |v| v.name(),
            c("space.lost_to_space"),
        )),
        SpaceCmd::DragOn(pick(&DragOn::ALL, |v| v.name(), c("space.drag_on"))),
        SpaceCmd::ReentryHeat(pick(
            &ReentryHeat::ALL,
            |v| v.name(),
            c("space.reentry_heat"),
        )),
        SpaceCmd::ExitRule(pick(&ExitRule::ALL, |v| v.name(), c("space.exit_rule"))),
        SpaceCmd::SubstepsFrom(pick(
            &SubstepsFrom::ALL,
            |v| v.name(),
            c("space.substeps_from"),
        )),
    ]
}

/// C7: riding a ship with "zoom out as you climb" on, draw at the step that keeps the ground below in view (never
/// past the floor setting or the strip's width limit); otherwise draw at the step you chose.
pub fn follow_height(
    cam: &mut ViewCamera,
    session: &Session,
    s: &Settings,
    centre: (f64, f64),
    (sw, sh): (f32, f32),
    width: f64,
) {
    let riding = session.me().riding.is_some();
    if !(riding && s.bool("camera.zoom_follows_height")) {
        cam.zoom_index = cam.chosen_index;
        return;
    }
    let floor =
        space_zoom_floor(s.choice("camera.space_zoom_min")).max(min_zoom_index(sw as f64, width));
    let below = ground_below(&session.world, centre.0, centre.1);
    cam.follow_height(below, sh as f64, floor);
}

/// C8: the F3 overlay's flight line (None when you're not riding a ship).
pub fn f3_line(session: &Session) -> Option<String> {
    let ship = session.me().riding?;
    let (_, y, vx, vy) = ship_motion(session, ship)?;
    let ring = session.ring();
    let t = session.tuning();
    let h = ring.height(y);
    let l = ring.l_of(h, vx);
    let path = match ring.apsides(h, -vy, l) {
        Some((lo, hi)) => format!("lowest {lo:.0}, highest {hi:.0}"),
        None => "escaping".into(),
    };
    let st = session.space_stats();
    let lost = session.crumble_stats().lost_above;
    Some(format!(
        "Flight: {h:.0} px up | {vx:.0} px/s over the ground | gravity {:.3} g | air {:.3} | heat {:.0}% | path {path} | L {l:.0} | top speed {} ticks | lost above {lost}, posted {}",
        t.gravity_px_at(y) / 900.0,
        t.air_density_at_y(y),
        session.ship_heat(ship) * 100.0,
        st.top_speed_ticks,
        st.exported
    ))
}

/// The ship's middle (world x, y) and velocity (px/s, y down): the host's from its server; a guest's from its last
/// two poses (the same numbers the server sent, one tick apart). Run 3: also the path line and the glow
/// (`flight_hud.rs`).
pub fn ship_motion(session: &Session, ship: u32) -> Option<(f64, f64, f64, f64)> {
    if let Some(p) = session.server_pieces().get(&ship) {
        let (vx, vy, _) = p.velocity();
        return Some((p.pose.x, p.pose.y, vx, vy));
    }
    let c = session.pieces.get(&ship)?;
    let width = session.world.size().width_px() as f64;
    let dx = sa_world::shortest_dx(c.prev.x, c.pose.x, width);
    let dt = sa_server::TICK_DT;
    Some((c.pose.x, c.pose.y, dx / dt, (c.pose.y - c.prev.y) / dt))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every choice word in the settings names a server choice, and the defaults become the server's defaults.
    #[test]
    fn every_space_setting_word_names_a_server_choice() {
        let defs = sa_settings::spike0_defs();
        let def = |k: &str| defs.iter().find(|d| d.key == k).unwrap().choices.to_vec();
        let names = |v: Vec<&'static str>| v;
        assert_eq!(
            def("space.lost_to_space"),
            names(LostToSpace::ALL.iter().map(|v| v.name()).collect())
        );
        assert_eq!(
            def("space.drag_on"),
            names(DragOn::ALL.iter().map(|v| v.name()).collect())
        );
        assert_eq!(
            def("space.reentry_heat"),
            names(ReentryHeat::ALL.iter().map(|v| v.name()).collect())
        );
        assert_eq!(
            def("space.exit_rule"),
            names(ExitRule::ALL.iter().map(|v| v.name()).collect())
        );
        assert_eq!(
            def("space.substeps_from"),
            names(SubstepsFrom::ALL.iter().map(|v| v.name()).collect())
        );
        let mut t = sa_server::Tuning::default();
        for c in server_commands(&Settings::new(defs.clone())) {
            t.apply(DebugCmd::Space(c));
        }
        assert_eq!(
            t.space,
            sa_server::space::SpaceTuning::default(),
            "the settings' defaults are the server's"
        );
    }
}
