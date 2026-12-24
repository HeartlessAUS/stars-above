//! # The view from orbit: sky, edge of space and the placeholder planet (Spike 1 M1 slice D, run 3)
//!
//! **What it's for.** When you fly high, three things are drawn that the flat world strip can't show:
//! - **D1, the sky above the world** ([`draw_sky_above`]): the world's own pictures stop at its top edge (y = 0),
//!   but the air goes on up to the edge of space. This band carries the sky's colour on up, by how much air is left,
//!   with the same ramp the pictures use (`sa_client` `orbit_view::SkyRamp`), so there's no seam.
//! - **D1, the edge-of-space line** ([`draw_edge_line`]): a thin dashed line where the air ends, with its height
//!   (the live F5 number). Above it: no air, no drag, no heat, and E won't get you out.
//! - **D2, the placeholder planet** ([`draw_planet`]): above the air, a big plain disc drawn below you over the
//!   flat strip, curving away, with a pale rim of air and a few dark marks that slide past as you fly (so you can see
//!   it turn under you). It is a PLACEHOLDER (Hearty, I-0093: "debug is fine, a blank sprite, or whatever
//!   placeholder is easy"); the real stylised planet replaces this file's `draw_planet` and `orbit_view::planet_disc`.
//!
//! ```text
//!   main.rs, every frame:  clear (space colour) ──► draw_sky_above ──► draw_edge_line ──► world pictures
//!                          ──► draw_planet (fades in over the 600 px below the edge of space) ──► pieces, ships, …
//! ```
//!
//! Client only (0 bytes). Settings: `graphics.planet_view`, `graphics.edge_of_space_line` (`sa_settings` space.rs).
//! Drawing uses macroquad's own `sin`/`cos` to place pixels; the numbers come from `orbit_view` (P-05 rule 1).

use crate::world_view::Screen;
use macroquad::prelude::*;
use sa_client::orbit_view::{SkyRamp, planet_disc};
use sa_client::session::Session;
use sa_client::weather_looks::SkyTint;
use sa_settings::Settings;

/// The sky band is drawn in strips about this many screen pixels tall (thin enough that no step shows).
const BAND_SCREEN_PX: f64 = 3.0;
/// The placeholder planet's colours: a plain muted land colour, a pale rim of air, darker marks.
const PLANET_RGB: [u8; 3] = [62, 92, 60];
const RIM_RGB: [u8; 3] = [150, 196, 236];
const MARK_RGB: [u8; 3] = [42, 62, 44];
/// How many marks go round the placeholder planet (one per this share of the world's width).
const MARKS: i64 = 24;

/// D1: the sky between the world's top edge (y = 0) and the edge of space, in thin strips of colour (see the file
/// header). Nothing to draw when neither is on screen. `tint`: how dark a storm has the sky (Spike 1 M4).
pub fn draw_sky_above(screen: &Screen, session: &Session, tint: SkyTint) {
    let ramp = SkyRamp::for_height(session.world.size().height_px());
    let (sw, sh) = (screen_width(), screen_height());
    let (_, top) = screen.world_at(0.0, 0.0);
    let (_, bottom) = screen.world_at(0.0, sh);
    let (from, to) = (top.max(ramp.edge_y()), bottom.min(0.0));
    if from >= to {
        return;
    }
    let step = BAND_SCREEN_PX / screen.len(1.0) as f64; // world px per strip
    let mut y = from;
    while y < to {
        let next = (y + step).min(to);
        let [r, g, b] = tint.of(ramp.rgb((y + next) / 2.0));
        let (_, sy0) = screen.at(0.0, y);
        let (_, sy1) = screen.at(0.0, next);
        // +1 px overlap so rounding never leaves a hairline gap between strips.
        draw_rectangle(
            0.0,
            sy0,
            sw,
            sy1 - sy0 + 1.0,
            Color::from_rgba(r, g, b, 255),
        );
        y = next;
    }
}

/// D1: the edge-of-space line and its label, where the live tuning puts it (nothing when it's off screen, off in
/// the settings, or there's no air).
pub fn draw_edge_line(screen: &Screen, session: &Session, s: &Settings) {
    if !s.bool("graphics.edge_of_space_line") {
        return;
    }
    let live = SkyRamp::of_tuning(session.tuning());
    if live.top_h <= 0.0 {
        return;
    }
    let (_, sy) = screen.at(0.0, live.edge_y());
    let (sw, sh) = (screen_width(), screen_height());
    if sy < -20.0 || sy > sh + 20.0 {
        return;
    }
    let colour = Color::new(0.62, 0.8, 1.0, 0.6);
    let mut x = 0.0;
    while x < sw {
        draw_line(x, sy, (x + 14.0).min(sw), sy, 1.5, colour); // dashes: 14 on, 8 off
        x += 22.0;
    }
    let label = format!("edge of space ({:.0} px up)", live.top_h);
    draw_text(&label, 12.0, sy - 6.0, 20.0, colour);
}

/// D2: the placeholder planet below you (see the file header), faded in as you near the edge of space.
pub fn draw_planet(screen: &Screen, session: &Session, s: &Settings) {
    if !s.bool("graphics.planet_view") {
        return;
    }
    let (sw, sh) = (screen_width(), screen_height());
    let centre = screen.world_at(sw / 2.0, sh / 2.0);
    let zoom = screen.len(1.0) as f64;
    let ring = session.ring();
    let top_h = session.tuning().space.atmosphere_top_px;
    let Some(d) = planet_disc(&ring, top_h, centre, zoom, (sw as f64, sh as f64)) else {
        return;
    };
    let a = d.alpha as f32;
    let colour = |[r, g, b]: [u8; 3], alpha: f32| Color::from_rgba(r, g, b, (alpha * 255.0) as u8);
    let (cx, cy, r) = (d.cx as f32, d.cy as f32, d.r as f32);
    // WHY 255 sides: draw_poly takes a u8; on a disc this big each side's bulge is under half a pixel.
    draw_poly(cx, cy, 255, r + 10.0, 0.0, colour(RIM_RGB, a * 0.35)); // a pale rim of air
    draw_poly(cx, cy, 255, r, 0.0, colour(PLANET_RGB, a));
    draw_marks(
        session,
        d.r,
        (d.cx, d.cy),
        centre.0,
        zoom,
        colour(MARK_RGB, a),
    );
}

/// Dark marks round the placeholder planet's rim, one every world width ÷ [`MARKS`], at their place along the strip,
/// so they slide past at the ground's speed on screen as you fly: the planet turns under you.
fn draw_marks(session: &Session, r: f64, (cx, cy): (f64, f64), cam_x: f64, zoom: f64, c: Color) {
    let width = session.world.size().width_px() as f64;
    let spacing = width / MARKS as f64;
    for k in 0..MARKS {
        let dx = sa_world::shortest_dx(cam_x, k as f64 * spacing, width);
        let angle = dx * zoom / r; // arc length on screen ÷ radius
        if angle.abs() > 0.6 {
            continue; // well off the screen's sides
        }
        let (sin, cos) = angle.sin_cos();
        let (x, y) = (cx + (r - 6.0) * sin, cy - (r - 6.0) * cos);
        let params = DrawRectangleParams {
            offset: vec2(0.5, 0.5),
            rotation: angle as f32,
            color: c,
        };
        draw_rectangle_ex(x as f32, y as f32, 40.0, 7.0, params);
    }
}
