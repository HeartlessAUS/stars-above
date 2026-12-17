//! # Drawing the sky's stored chunks (Spike 1 bridge K7, plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is stored world (`sa_world`'s `sky.rs`): a
//! platform built 1,800 px up is real blocks. The planet is drawn as 512 × 512 tiles (`world_view.rs`); the sky is
//! sparse, so each stored sky chunk that holds anything gets its own 64 × 64 picture instead (16 KB on the graphics
//! card; a whole 512 px tile would be 1 MB for one platform).
//!
//! ```text
//!   world_view.rs sync: a changed chunk from the picture queue (same budget, nearest first)
//!        cy ≥ 0 ──► its tile's part (as before)        cy < 0 ──► SkyLayer::update ──► its own small picture
//!   main.rs draw: clear ──► sky band (planet_view) ──► tiles ──► placeholder planet ──► SkyLayer::draw ──► pieces…
//! ```
//!
//! Air in a sky picture is see-through, so M1's sky colour band (drawn behind everything, `planet_view.rs`) shows
//! round a platform; drawn after the placeholder planet, so a platform still shows when you look down from orbit.
//! An untouched sky has no pictures at all (nothing to build, nothing to draw).

use crate::world_view::Screen;
use macroquad::prelude::*;
use sa_client::session::Session;
use sa_client::view::sky_chunk_rgba;
use sa_world::CHUNK_PX;
use std::collections::BTreeMap;

/// The sky's chunk pictures, by (cy, cx) (drawn top row first, left to right, so the order never changes).
#[derive(Default)]
pub struct SkyLayer {
    pictures: BTreeMap<(i64, i64), Texture2D>,
}

impl SkyLayer {
    /// A new world (or reloaded materials): drop every picture and make one for each stored sky chunk that holds
    /// anything.
    pub fn rebuild_all(&mut self, session: &Session) {
        self.pictures.clear();
        let stored: Vec<(i64, i64)> = (session.world.sky_chunks_with_matter())
            .map(|(cx, cy, _)| (cx, cy))
            .collect();
        for (cx, cy) in stored {
            self.update(session, cx, cy);
        }
    }

    /// Sky chunk (cx, cy) changed: draw its picture again, or drop it if the chunk is all air now.
    pub fn update(&mut self, session: &Session, cx: i64, cy: i64) {
        let bytes = sky_chunk_rgba(&session.world, &session.materials, cx, cy);
        // Every pixel's alpha (each 4th byte, from byte 3) is 0: the chunk is all air.
        if bytes.iter().skip(3).step_by(4).all(|&alpha| alpha == 0) {
            self.pictures.remove(&(cy, cx));
            return;
        }
        let image = Image {
            bytes,
            width: CHUNK_PX as u16,
            height: CHUNK_PX as u16,
        };
        match self.pictures.get(&(cy, cx)) {
            Some(t) => t.update(&image),
            None => {
                let t = Texture2D::from_image(&image);
                t.set_filter(FilterMode::Nearest); // crisp pixels, no blur
                self.pictures.insert((cy, cx), t);
            }
        }
    }

    /// Draw every sky picture that's on screen, each at its copy nearest the camera.
    pub fn draw(&self, screen: &Screen) {
        let size = screen.len(CHUNK_PX as f64);
        let half = CHUNK_PX as f64 / 2.0;
        for (&(cy, cx), t) in &self.pictures {
            // The copy of the chunk's MIDDLE nearest the camera, then back half a chunk: a chunk that straddles the
            // camera's far side is never drawn a lap away.
            let (mx, y) = screen.at((cx * CHUNK_PX) as f64 + half, (cy * CHUNK_PX) as f64);
            let x = mx - size / 2.0;
            if x > screen_width() || y > screen_height() || x + size < 0.0 || y + size < 0.0 {
                continue;
            }
            let params = DrawTextureParams {
                dest_size: Some(vec2(size, size)),
                ..Default::default()
            };
            draw_texture_ex(t, x.round(), y.round(), WHITE, params);
        }
    }
}
