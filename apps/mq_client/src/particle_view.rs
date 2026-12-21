//! # Drawing pixel particles (M4 slices 3–4, G-0015)
//!
//! **What it's for.** Flying pixels (settle clashes, chips, splashes, flying crumbs) aren't in the world grid while
//! they fly, so the tile pictures don't show them. The server lists them every tick in a `ParticleFrame`; the
//! session keeps the latest list (`Session::particles`), and this draws each one as a single world pixel in its
//! material's colour, on top of the world and the pieces.
//!
//! ```text
//!   server ──ParticleFrame { dots }──► Session::particles ──► draw_particles: one small square per dot
//! ```
//!
//! WHY plain squares and no textures: there are at most a few thousand, each one world pixel; a rectangle each is
//! the simplest thing that draws them crisp at every zoom. M7 replaces the frame with burst events the client
//! animates itself; this drawing stays the same.

use crate::world_view::Screen;
use macroquad::prelude::*;
use sa_client::look::Kind;
use sa_client::look::ground_first::drop_shows;
use sa_client::session::Session;
use sa_world::Material;

/// Draw every flying particle as one world pixel, at the copy nearest the camera (x wraps). Placed through the look
/// ([`Kind::Particle`], visual bench G-0028); particles already sit on whole pixels, so every look draws them there.
/// Fix run 4 (E-0012, "blocks should take priority"): a drop over a solid world pixel isn't drawn
/// (`sa_client` `look/ground_first.rs`), and `main.rs` draws pieces and ships after the particles.
pub fn draw_particles(screen: &Screen, session: &Session) {
    let size = screen.len(1.0).max(1.0);
    for dot in &session.particles {
        let (sx, sy) = screen.place(dot.x as f64, dot.y as f64, Kind::Particle);
        if sx < -size || sy < -size || sx > screen_width() || sy > screen_height() {
            continue; // off screen
        }
        if !drop_shows(session.world.get(dot.x as i64, dot.y as i64)) {
            continue; // ground first
        }
        let [r, g, b] = session.materials.colour(Material::from_u8(dot.cell));
        draw_rectangle(sx, sy, size, size, Color::from_rgba(r, g, b, 255));
    }
}
