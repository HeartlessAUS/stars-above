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
            // Fix run 8 (E-0044): both corners on whole pixels, the far one worked out exactly as the next picture's
            // near one, so neighbouring sky pictures meet with no gap (the seam lines Hearty saw zoomed out).
            let (next_mx, y1) = screen.at(
                ((cx + 1) * CHUNK_PX) as f64 + half,
                ((cy + 1) * CHUNK_PX) as f64,
            );
            let (x, y, size) = crate::world_view::snapped(x, y, next_mx - size / 2.0, y1);
            let params = DrawTextureParams {
                dest_size: Some(size),
                ..Default::default()
            };
            draw_texture_ex(t, x, y, WHITE, params);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::world_view::snapped;

    /// Fail-first for E-0044: at zoom 0.32 a 512 px picture is 163.84 screen px wide. Rounding only the corner (the
    /// old way) leaves a gap of uncovered pixels between some neighbours; `snapped`, given the far corner worked out
    /// the same way as the neighbour's near one (as the drawing does), makes every right edge exactly the next
    /// picture's left edge, at any zoom and camera offset.
    #[test]
    fn neighbouring_pictures_meet_without_a_gap() {
        let mut old_gaps = 0;
        for zoom in [0.25f64, 0.32, 0.5, 0.77, 1.3] {
            let size = (512.0 * zoom) as f32;
            for offset in [0.0f64, 0.3, 0.49, 0.5, 0.71] {
                // Like `Screen::at_exact`: world → screen in f64, then to f32.
                let at = |k: i64| (offset + (k * 512) as f64 * zoom) as f32;
                for k in -6..6 {
                    let (x, next) = (at(k), at(k + 1));
                    // The old way: the corner rounded, the width as it was; a pixel column is covered when its
                    // middle is inside the picture.
                    if (x.round() + size) < next.round() - 0.5 + 1e-3 {
                        old_gaps += 1;
                    }
                    let (sx, _, s) = snapped(x, 0.0, next, size);
                    let (nx, _, _) = snapped(next, 0.0, at(k + 2), size);
                    assert_eq!(sx + s.x, nx, "zoom {zoom}, offset {offset}, picture {k}");
                    assert_eq!(sx.fract(), 0.0);
                }
            }
        }
        assert!(old_gaps > 0, "the old rounding left gaps (the bug)");
    }
}
