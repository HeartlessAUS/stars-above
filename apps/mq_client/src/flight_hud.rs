//! # Flying high: the path line, the heat gauge and glow, the flight numbers (Spike 1 M1 slice D, run 3)
//!
//! **What it's for.** What you need to fly to orbit by eye (plan G-0022 D3–D4):
//! - **D3, the path line** ([`draw_path`]): where your ship will coast if you let go of thrust now, worked out on
//!   this PC by the ring maths (`sa_client` `orbit_view::path_ahead`: no air, no thrust), with its lowest and
//!   highest points marked with their heights. Let go of W when the lowest point clears the edge-of-space line and
//!   you're in orbit. The part inside the air is fainter, because drag will bend it. It stops at the first solid
//!   pixel of your copy of the world, or after one lap.
//! - **D4, the glow** ([`draw_glow`]): a hot ship glows on its leading side (the way it's moving), as strongly as
//!   it's hot (the server's `ShipHeat`).
//! - **D4, the gauge and numbers** ([`draw_hud`]): while riding, a heat gauge (0–100%, top right) and one line of
//!   flight numbers near the bottom (height, speed over the ground, the path's lowest and highest points).
//!
//! ```text
//!   your ship's pose and speed ──orbit_view::path_ahead──► the line (screen: drawn from the ship's own spot, so it
//!                                                          never jumps across the wrap seam)
//!   ShipHeat (server) ──session.ship_heat──► glow + gauge        settings: graphics.trajectory_line,
//!   Ring::apsides ──► the numbers line                               graphics.trajectory_seconds, hud.flight_numbers
//! ```
//!
//! Client only (0 bytes). P-05 rule 1: every number here is the server's or comes from `orbit_view` / the ring
//! maths, which use only + − × ÷ and `sqrt`.

use crate::space_settings::ship_motion;
use crate::world_view::Screen;
use macroquad::prelude::*;
use sa_client::orbit_view::{Path, leading_side, path_ahead};
use sa_client::session::Session;
use sa_net::ReentryHeat;
use sa_settings::Settings;

/// Draw every Nth predicted tick of the path (60 a second is far more than a line needs).
const PATH_EVERY: usize = 3;
/// Slower than this (px/s) the ship counts as sitting still: no path line, and the numbers say so. WHY: at rest the
/// ring maths' "highest point" is a meaningless huge number (the agent screenshot on the pad showed 1e12 px).
const RESTING_SPEED: f64 = 5.0;

/// D3: the path line for the ship you ride (see the file header).
pub fn draw_path(screen: &Screen, session: &Session, s: &Settings) {
    if !s.bool("graphics.trajectory_line") {
        return;
    }
    let Some(ship) = session.me().riding else {
        return;
    };
    let Some((x, y, vx, vy)) = ship_motion(session, ship) else {
        return;
    };
    if vx.hypot(vy) < RESTING_SPEED {
        return; // sitting still (on the pad): no path to show
    }
    // Flight track (G-0027 A): the path line is real-orbit (m1a) maths. With m1b or m1c in space it would draw an orbit
    // the ship doesn't fly, so it's hidden there (a straight / level path line is a later polish, if Hearty wants one).
    let t = session.tuning();
    let ring_now = session.ring();
    if t.space.flight_model != sa_net::FlightModel::RealOrbit
        && ring_now.height(y) > t.space.atmosphere_top_px
    {
        return;
    }
    let world = &session.world;
    let (width, height) = (world.size().width_px(), world.size().height_px());
    // The client's own copy of the world: solid pixels stop the line (above or below the strip nothing is solid).
    let solid = |px: f64, py: f64| {
        let (ix, iy) = (px.floor() as i64, py.floor() as i64);
        (0..height).contains(&iy) && world.get(ix.rem_euclid(width), iy).is_solid()
    };
    let seconds = s.int("graphics.trajectory_seconds").clamp(5, 120) as f64;
    let top_h = session.tuning().space.atmosphere_top_px;
    let ring = session.ring();
    let path = path_ahead(
        &ring,
        top_h,
        (x, y),
        (vx, vy),
        seconds,
        width as f64,
        &solid,
    );
    draw_path_line(screen, &path, (x, y));
}

/// The path's points on screen: x measured from the ship's own spot, so a path longer than half the planet doesn't
/// jump to the other copy of the strip halfway along.
fn draw_path_line(screen: &Screen, path: &Path, (x0, y0): (f64, f64)) {
    let (sx0, _) = screen.at(x0, y0);
    let on_screen = |px: f64, py: f64| (sx0 + screen.len(px - x0), screen.at(x0, py).1);
    let mut last = (sx0, screen.at(x0, y0).1);
    for (i, p) in path.points.iter().enumerate() {
        if i % PATH_EVERY != 0 && i + 1 != path.points.len() {
            continue;
        }
        let now = on_screen(p.x, p.y);
        let alpha = if p.in_air { 0.35 } else { 0.85 }; // fainter inside the air: drag will bend it
        draw_line(
            last.0,
            last.1,
            now.0,
            now.1,
            2.0,
            Color::new(0.55, 0.9, 1.0, alpha),
        );
        last = now;
    }
    let marks = [(path.lowest, "lowest"), (path.highest, "highest")];
    for (mark, word) in marks {
        let Some((i, h)) = mark else {
            continue;
        };
        let p = path.points[i];
        let (sx, sy) = on_screen(p.x, p.y);
        draw_circle(sx, sy, 5.0, Color::new(1.0, 1.0, 1.0, 0.9));
        let text = format!("{word} {h:.0} px");
        draw_text(&text, sx + 8.0, sy - 8.0, 20.0, WHITE);
    }
}

/// D4: every hot ship's glow on its leading side (nothing with re-entry heat off).
pub fn draw_glow(screen: &Screen, session: &Session) {
    if session.tuning().space.reentry_heat == ReentryHeat::Off {
        return;
    }
    for (ship, _, _) in session.seats() {
        let heat = session.ship_heat(ship);
        if heat < 0.02 {
            continue;
        }
        let Some((_, _, vx, vy)) = ship_motion(session, ship) else {
            continue;
        };
        let (Some(dir), Some(p)) = (leading_side((vx, vy)), session.pieces.get(&ship)) else {
            continue;
        };
        let pose = session.piece_draw_pose(p);
        glow_at(screen, (pose.x, pose.y), dir, heat);
    }
}

/// Layered see-through circles ahead of the ship's middle along its motion: orange when warm, yellow-white when hot.
/// WHY the screen-px floor: zoomed out to 1/4 in flight, a ship-sized glow was a few pixels across and the agent
/// screenshots barely showed it; it never shrinks below half its world size in screen px.
fn glow_at(screen: &Screen, (x, y): (f64, f64), (dx, dy): (f64, f64), heat: f64) {
    let h = heat.clamp(0.0, 1.0) as f32;
    let colour = |alpha: f32| Color::new(1.0, 0.45 + 0.45 * h, 0.15 + 0.5 * h * h, alpha * h);
    let (cx, cy) = screen.at(x, y);
    let px = |world: f32| screen.len(world as f64).max(world * 0.5);
    for (ahead, radius, alpha) in [(34.0, 18.0, 0.25), (26.0, 24.0, 0.3), (18.0, 30.0, 0.35)] {
        let along = px(ahead);
        let (sx, sy) = (cx + dx as f32 * along, cy + dy as f32 * along);
        draw_circle(sx, sy, px(radius), colour(alpha));
    }
}

/// D4: while riding, the heat gauge (with re-entry heat on) and the flight numbers line (`hud.flight_numbers`).
/// Fix run 7 (E-0030): and for 3 s after E found no room to get out, a line saying so.
pub fn draw_hud(session: &Session, s: &Settings) {
    let Some(ship) = session.me().riding else {
        return;
    };
    if session.tuning().space.reentry_heat != ReentryHeat::Off {
        draw_gauge(session.ship_heat(ship));
    }
    if s.bool("hud.flight_numbers") {
        draw_numbers(session, ship);
    }
    let k = session.ship_stats();
    if k.exits_refused > 0 && session.tick_count().saturating_sub(k.refused_at_tick) < NOTICE_TICKS
    {
        draw_notice(
            "No room to get out here: move the ship or dig round it",
            136.0,
        );
    }
}

/// How long (ticks, 3 s) a one-line notice ("no room to get out", "lost above") stays on screen.
const NOTICE_TICKS: u64 = 180;

/// Fix run 7 (E-0033): for 3 s after a piece flew past the lost-above line and left as driftmail, a line saying so
/// (riding or not). WHY: Hearty saw debris "lost in space" with nothing to say where it went; leaving is by design
/// (driftmail), so the fix is to show it, not to keep the piece.
pub fn draw_driftmail_notice(session: &Session) {
    let st = session.space_stats();
    if st.exported > 0 && session.tick_count().saturating_sub(st.exported_at_tick) < NOTICE_TICKS {
        draw_notice(
            "A piece flew past the lost-above line: sent off as driftmail",
            176.0,
        );
    }
}

/// One centred line on a dark band, `above_bottom` px up from the bottom of the window.
fn draw_notice(text: &str, above_bottom: f32) {
    let dims = measure_text(text, None, 22, 1.0);
    let x = (screen_width() - dims.width) / 2.0;
    let top = screen_height() - above_bottom;
    draw_rectangle(
        x - 8.0,
        top,
        dims.width + 16.0,
        30.0,
        Color::new(0.0, 0.0, 0.0, 0.65),
    );
    draw_text(text, x, top + 22.0, 22.0, WHITE);
}

/// The heat gauge: a bar at the right of the screen, filling from yellow to red, with the percentage.
fn draw_gauge(heat: f64) {
    let h = heat.clamp(0.0, 1.0) as f32;
    let (w, bar_h) = (180.0, 14.0);
    let (x, y) = (screen_width() - w - 24.0, 64.0);
    draw_rectangle(
        x - 6.0,
        y - 26.0,
        w + 12.0,
        bar_h + 34.0,
        Color::new(0.0, 0.0, 0.0, 0.55),
    );
    draw_text(
        format!("Heat {:.0}%", heat * 100.0),
        x,
        y - 6.0,
        20.0,
        WHITE,
    );
    draw_rectangle_lines(x, y, w, bar_h, 1.5, Color::new(1.0, 1.0, 1.0, 0.7));
    draw_rectangle(
        x,
        y,
        w * h,
        bar_h,
        Color::new(1.0, 0.9 - 0.7 * h, 0.2 * (1.0 - h), 0.9),
    );
}

/// One line near the bottom of the screen, above the flying keys hint: height, speed over the ground and the path's
/// lowest and highest points. WHY at the bottom: the top-left is the F3 overlay's, and the agent screenshots showed
/// the two overlapping when this line was at the top.
fn draw_numbers(session: &Session, ship: u32) {
    let Some((_, y, vx, vy)) = ship_motion(session, ship) else {
        return;
    };
    let ring = session.ring();
    let h = ring.height(y);
    let path = match ring.apsides(h, -vy, ring.l_of(h, vx)) {
        _ if vx.hypot(vy) < RESTING_SPEED => "sitting still".into(),
        Some((lo, hi)) if lo > 0.0 => format!("path lowest {lo:.0} px, highest {hi:.0} px"),
        Some((_, hi)) => format!("path comes down (highest {hi:.0} px)"),
        None => "path escapes".into(),
    };
    let text = format!("Height {h:.0} px   {vx:.0} px/s over the ground   {path}");
    let dims = measure_text(&text, None, 22, 1.0);
    let x = (screen_width() - dims.width) / 2.0;
    let top = screen_height() - 100.0;
    draw_rectangle(
        x - 8.0,
        top,
        dims.width + 16.0,
        30.0,
        Color::new(0.0, 0.0, 0.0, 0.55),
    );
    draw_text(&text, x, top + 22.0, 22.0, WHITE);
}
