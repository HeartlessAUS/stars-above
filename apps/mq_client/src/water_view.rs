//! # Drawing surface waves (Spike 1 M2, slice D3; plan G-0023)
//!
//! **What it's for.** The grid's water surface stays flat (waves are looks: nothing in the world depends on them).
//! This window's copy of the surface springs (`Session::waves`, `sa_client/src/waves.rs`) says how far each surface
//! column is pushed; this draws that on top of the world:
//!
//! ```text
//!   crest (+h px):   a column of water colour h px tall, standing on the surface pixel
//!   trough (−h px):  the background colour (sky, or cave dark below the backdrop line) over the top h water pixels
//!   |h| under 1 px:  nothing (the springs keep the fractions; a ripple that small isn't visible anyway)
//! ```
//!
//! WHY plain rectangles: at most a few thousand columns move at once, each one pixel wide; a rectangle each is the
//! simplest crisp drawing at every zoom (as `particle_view.rs` does for particles).
//!
//! **Ground first (fix run 4, E-0012).** Hearty: "low splashing water/waves can hide ground pixels as it waves past,
//! blocks should take priority". A trough on a beach where the water is only 1–2 px deep painted its background
//! colour over the stone under the water, and a crest under a ledge painted water over the ledge. Now a crest is
//! drawn only over the air above the surface and a trough only over the water under it (`sa_client`
//! `look/ground_first.rs`, unit-tested), and `main.rs` draws pieces and ships after the waves, so a hull covers them.

use crate::world_view::Screen;
use macroquad::prelude::*;
use sa_client::look::Kind;
use sa_client::look::ground_first::{crest_px, trough_px};
use sa_client::session::Session;
use sa_client::view::sky;
use sa_client::weather_looks::SkyTint;
use sa_world::Material;

/// The cave backdrop colour (`sa_client` `view.rs` draws air under the backdrop line this colour).
const CAVE_RGB: [u8; 3] = [30, 24, 22];

/// Draw every moving surface column's crest or trough (see the file header). `tint`: how dark a storm has the sky.
pub fn draw_waves(screen: &Screen, session: &Session, tint: SkyTint) {
    if session.waves.springs.is_empty() {
        return;
    }
    let px = screen.len(1.0).max(1.0);
    let [r, g, b] = session.materials.colour(Material::Water);
    let water = Color::from_rgba(r, g, b, 255);
    let height_px = session.world.size().height_px();
    for (&(x, y), _) in session.waves.springs.iter() {
        let h = session.waves.springs.height_px(x, y);
        if h == 0 {
            continue;
        }
        let (sx, sy) = screen.place(x as f64, y as f64, Kind::Water); // visual bench: whole pixels already
        if sx < -px
            || sx > screen_width()
            || sy < -screen.len(16.0)
            || sy > screen_height() + screen.len(16.0)
        {
            continue; // off screen
        }
        if h > 0 {
            // Ground first: only the air straight above the surface (a ledge above stops the crest).
            let up = crest_px(h, y, |row| session.world.get(x, row));
            draw_rectangle(sx, sy - px * up as f32, px, px * up as f32, water);
        } else {
            // Ground first: only the water under the surface (a shallow beach's stone stays visible).
            let down = trough_px(-h, y, |row| session.world.get(x, row));
            let ground = session.surface.get(x as usize).copied().unwrap_or(i64::MAX);
            let [r, g, b] = if y < ground {
                tint.of(sky(y, height_px))
            } else {
                CAVE_RGB
            };
            draw_rectangle(sx, sy, px, px * down as f32, Color::from_rgba(r, g, b, 255));
        }
    }
}
