//! # Spike 1 M1 space in the game window (plan G-0022, run 2)
//!
//! Two small jobs, kept out of `main.rs`:
//! - **The camera while flying (C7).** Riding a ship with "zoom out as you climb" on, the camera zooms out by itself
//!   as the ground below gets further away (`sa_client` `camera.rs`), never further out than `camera.space_zoom_min`
//!   (default ¼); since the flight track (G-0027 B) the wheel zooms in and out on top of that, within the furthest
//!   zoom-out allowed on foot, in a ship and in space ([`zoom_limit`]).
//! - **The F3 flight line (C8).** Height, speed over the ground, gravity here, air density, heat, the path's lowest
//!   and highest points, angular momentum, ticks at top speed and pieces lost above / posted as driftmail.
//!
//! ```text
//!   camera.*           ──(every frame, riding)──► ViewCamera::follow_height
//!   F3                 ◄── f3_line(session)  (P-05 rule 1: every number here is the server's or worked out from the
//!                          same ring maths and tuning both ends have; heat comes from the server, never guessed)
//! ```
//!
//! (Before the Spike 1 bridge this file also sent the `space.*` settings to the server when a world started; that is
//! now one loop for every seeding setting, `seed_world.rs`.)
//! WHY one file, not the plan's `flight_numbers.rs` plus a settings file: both are a few lines each, and they're
//! "the space milestone in the window".

use macroquad::prelude::*;
use sa_client::camera::{
    ViewCamera, ground_below, min_zoom_index, space_zoom_floor, zoom_limit_index,
};
use sa_client::session::Session;
use sa_settings::Settings;

/// C7 + flight track (G-0027 B.3): riding a ship with "zoom out as you climb" on, the height rule picks how far the
/// camera zooms out by itself (never past the floor setting or the strip's width limit) and the wheel's offset rides
/// on top; otherwise the wheel picks your own step. `limit` = how far out the wheel may go here ([`zoom_limit`]).
pub fn follow_height(
    cam: &mut ViewCamera,
    session: &Session,
    s: &Settings,
    centre: (f64, f64),
    (sw, sh): (f32, f32),
    width: f64,
    limit: usize,
) {
    let riding = session.me().riding.is_some();
    if !(riding && s.bool("camera.zoom_follows_height")) {
        cam.no_height(limit);
        return;
    }
    let floor =
        space_zoom_floor(s.choice("camera.space_zoom_min")).max(min_zoom_index(sw as f64, width));
    let below = ground_below(&session.world, centre.0, centre.1);
    cam.follow_height(below, sh as f64, floor, limit);
}

/// Flight track (G-0027 B.5): how far out the WHEEL may zoom where you are now: on foot (`camera.zoom_out_on_foot`),
/// riding inside the air (`camera.zoom_out_in_ship`) or riding above the edge of space (`camera.zoom_out_in_space`);
/// never wider than the strip allows (`min_zoom_index`). `centre` = the player's middle (world px).
pub fn zoom_limit(
    session: &Session,
    s: &Settings,
    centre: (f64, f64),
    sw: f32,
    width: f64,
) -> usize {
    let key = if session.me().riding.is_none() {
        "camera.zoom_out_on_foot"
    } else if session.ring().height(centre.1) > session.tuning().space.atmosphere_top_px {
        "camera.zoom_out_in_space"
    } else {
        "camera.zoom_out_in_ship"
    };
    zoom_limit_index(s.choice(key)).max(min_zoom_index(sw as f64, width))
}

/// C8: the F3 overlay's flight line (None when you're not riding a ship).
pub fn f3_line(session: &Session) -> Option<String> {
    let ship = session.me().riding?;
    let (x, y, vx, vy) = ship_motion(session, ship)?;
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
        t.gravity_here(x, y).g, // gravity everywhere (S0): the one source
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
