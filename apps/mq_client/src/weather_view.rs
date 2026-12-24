//! # Drawing the wind's looks: the sky, grass shoots, rain and wind streaks (Spike 1 M4, slice 4)
//!
//! **What it's for.** The thinking is all in `sa_client` (`grass.rs`, `weather_looks.rs`), without the engine; this file
//! reads the settings, says which part of the world is on screen, and draws the answers as plain rectangles.
//!
//! ```text
//!   main.rs, every frame:
//!     WeatherView::follow     settings + the view ──► WindLooks (grass, rain, streaks, sky)
//!     draw_sky                behind everything: the world's pictures are see-through where there is only sky
//!     … the world's pictures …
//!     draw_grass              in front of the ground and of water, behind pieces, ships and players
//!     … pieces, ships, players …
//!     draw_gloom              a storm's shade over all of that
//!     draw_weather            rain and streaks, in front of everybody
//! ```
//!
//! **Many small rectangles, few calls.** Two thousand shoots are about seven thousand rectangles. macroquad's
//! `draw_rectangle` looks up its drawing state for each, so grass goes out as meshes of up to [`MESH_QUADS`] instead
//! ([`Quads`]): the same picture for about a quarter of the time.

use crate::world_view::Screen;
use macroquad::models::{Mesh, Vertex, draw_mesh};
use macroquad::prelude::*;
use sa_client::grass::{GrassLook, ViewRect};
use sa_client::look::Kind;
use sa_client::orbit_view::SkyRamp;
use sa_client::session::Session;
use sa_client::weather_looks::rain::{Drop, SPLASH_TICKS};
use sa_client::weather_looks::{LookChoices, WindLooks};
use sa_settings::Settings;

/// Zoomed out past this (screen px for a world px), grass isn't drawn or worked out: a shoot would be thinner than a
/// screen pixel, and all it could do is flicker.
const LEAST_GRASS_ZOOM: f32 = 0.5;
/// Rectangles in one mesh. WHY this many: macroquad takes at most 10,000 corners and 5,000 triangle corners a call.
const MESH_QUADS: usize = 800;

/// The window's settings for all this.
pub fn choices(s: &Settings) -> LookChoices {
    let grass = GrassLook {
        nodes: s.int("grass.nodes") as usize,
        density: s.float("grass.density"),
        short_px: (s.int("grass.short_min_px"), s.int("grass.short_max_px")),
        long_px: (s.int("grass.long_min_px"), s.int("grass.long_max_px")),
        long_share: s.float("grass.long_share"),
        flower_chance: s.float("grass.flower_chance"),
        stiffness: s.float("grass.stiffness"),
        knock: s.float("grass.knock"),
        shine: s.float("grass.shine"),
        max_shoots: s.int("grass.max_shoots") as usize,
    };
    LookChoices {
        grass: s.bool("grass.shoots").then_some(grass),
        rain: s.float("look.rain"),
        streaks: s.float("look.wind_streaks"),
        storm_sky: s.float("look.storm_sky"),
        spray: s.float("look.ship_spray"),
    }
}

/// What this window keeps between frames for the wind's looks.
#[derive(Default)]
pub struct WeatherView {
    pub looks: WindLooks,
    quads: Quads,
}

impl WeatherView {
    /// Bring the looks up to the session's latest tick for what `screen` shows.
    pub fn follow(&mut self, screen: &Screen, session: &mut Session, s: &Settings) {
        let (x0, y0) = screen.world_at(0.0, 0.0);
        let (x1, y1) = screen.world_at(screen_width(), screen_height());
        let mut wanted = choices(s);
        if screen.len(1.0) < LEAST_GRASS_ZOOM {
            wanted.grass = None;
        }
        // (With the look the pieces are drawn with, so rain ends on a ship's roof where this very frame shows it.)
        let view = ViewRect { x0, y0, x1, y1 };
        self.looks.follow(session, view, &wanted, screen.look());
    }

    /// How many shoots have broken in this window so far (None = none, as it should be): detector #26.
    pub fn broken_grass(&self) -> Option<u64> {
        Some(self.looks.grass.stats.resets).filter(|&n| n > 0)
    }

    /// The sky behind the world's own pictures: its rows of colour, darker in a storm. One rectangle per colour.
    pub fn draw_sky(&self, screen: &Screen, session: &Session) {
        let height = session.world.size().height_px();
        let ramp = SkyRamp::for_height(height);
        let (_, top) = screen.world_at(0.0, 0.0);
        let (_, bottom) = screen.world_at(0.0, screen_height());
        let (from, to) = (
            (top.floor() as i64).max(0),
            (bottom.ceil() as i64).min(height),
        );
        let mut y = from;
        while y < to {
            let clear = ramp.rgb(y as f64);
            // Near the ground hundreds of rows have the same colour.
            let same = (y + 1..to)
                .take_while(|&row| ramp.rgb(row as f64) == clear)
                .count() as i64;
            let next = y + 1 + same;
            let (sy0, sy1) = (screen.at(0.0, y as f64).1, screen.at(0.0, next as f64).1);
            let [r, g, b] = self.looks.sky.of(clear);
            draw_rectangle(
                0.0,
                sy0.round(),
                screen_width(),
                sy1.round() - sy0.round(),
                Color::from_rgba(r, g, b, 255),
            );
            y = next;
        }
        // Slice 4c: a heavy storm's sky is all but one colour from top to bottom, so it hangs darker at the top of the
        // view. One rectangle whose upper corners are dark and whose lower ones are clear.
        let size = session.world.size();
        let (_, middle) = screen.world_at(0.0, screen_height() / 2.0);
        let heavy = self
            .looks
            .sky
            .hangs(SkyRamp::for_height(size.height_px()).air_left(middle));
        if heavy > 0.0 {
            let (w, h) = (screen_width(), screen_height() * 0.75);
            let (dark, clear) = (
                Color::new(0.05, 0.06, 0.09, heavy as f32),
                Color::new(0.05, 0.06, 0.09, 0.0),
            );
            let corner = |x, y, c| Vertex::new(x, y, 0.0, 0.0, 0.0, c);
            draw_mesh(&Mesh {
                vertices: vec![
                    corner(0.0, 0.0, dark),
                    corner(w, 0.0, dark),
                    corner(w, h, clear),
                    corner(0.0, h, clear),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                texture: None,
            });
        }
    }

    /// Every shoot in view, as whole world pixels on the world's own grid.
    pub fn draw_grass(&mut self, screen: &Screen) {
        let px = screen.len(1.0);
        let (sw, sh) = (screen_width(), screen_height());
        for ((left, top), runs) in self.looks.grass.runs() {
            // From the middle of the patch, so one that straddles the far side of the planet isn't split.
            let half = sa_world::CHUNK_PX as f64 / 2.0;
            let (mx, my) = screen.at(left as f64 + half, top as f64 + half);
            let (ox, oy) = (mx - half as f32 * px, my - half as f32 * px);
            for r in runs {
                let (x, y) = (ox + r.x as f32 * px, oy + r.y as f32 * px);
                let (w, h) = (r.w as f32 * px, r.h as f32 * px);
                if x > sw || y > sh || x + w < 0.0 || y + h < 0.0 {
                    continue;
                }
                let [red, green, blue] = r.rgb;
                self.quads
                    .add((x, y, w, h), Color::from_rgba(red, green, blue, 255));
            }
        }
        self.quads.draw();
    }

    /// A storm takes some of the light from the ground and everyone on it too, not only from the sky.
    pub fn draw_gloom(&self, screen: &Screen, session: &Session) {
        let (x, y) = screen.world_at(screen_width() / 2.0, screen_height() / 2.0);
        let size = session.world.size();
        let column = (x.floor() as i64).rem_euclid(size.width_px()) as usize;
        let ground = session.surface.get(column).copied().unwrap_or(0);
        let air = SkyRamp::for_height(size.height_px()).air_left(y);
        let gloom = self.looks.sky.gloom(air, y - ground as f64);
        if gloom > 0.004 {
            let dark = Color::new(0.07, 0.09, 0.15, gloom as f32);
            draw_rectangle(0.0, 0.0, screen_width(), screen_height(), dark);
        }
    }

    /// Fix run 22: the extra drops of a wide ship's splash, one world pixel each in the water's own colour, drawn with the
    /// real ones (behind ships).
    pub fn draw_spray(&self, screen: &Screen, session: &Session) {
        let size = screen.len(1.0).max(1.0);
        let [r, g, b] = session.materials.colour(sa_world::Material::Water);
        for d in &self.looks.spray.drops {
            let (sx, sy) = screen.place(d.x.floor(), d.y.floor(), Kind::Particle);
            draw_rectangle(sx, sy, size, size, Color::from_rgba(r, g, b, 255));
        }
    }

    /// Rain, its splashes, and the wind's streaks.
    pub fn draw_weather(&mut self, screen: &Screen) {
        let rain = &self.looks.rain;
        // A long drop of a downpour is six or more little rectangles. When a world pixel is a screen pixel (or less),
        // one slanted one fills the same steps.
        let px = screen.len(1.0);
        let slim = px <= 1.0;
        for d in rain.drops.iter().filter(|d| d.pour && slim) {
            let (x, y) = screen.place(d.x, d.y + 1.0, Kind::Particle);
            let up = d.len as f32 * px;
            let top = (x - d.lean as f32 * up, y - up);
            self.quads.add_slanted(top, (x, y), drop_colour(d));
        }
        let mut dot = |x: f64, y: f64, w: f64, h: f64, colour: Color| {
            let (sx, sy) = screen.place(x, y, Kind::Particle);
            let size = (screen.len(w).max(1.0), screen.len(h).max(1.0));
            self.quads.add((sx, sy, size.0, size.1), colour);
        };
        for d in &rain.drops {
            let colour = drop_colour(d);
            if d.pour && slim {
                continue; // drawn above
            }
            // A tail of whole pixels up the slant, joined where they share a column.
            let (mut row, end) = (0, d.len);
            while row < end {
                let x = (d.x - d.lean * row as f64).floor();
                let run = (row..end)
                    .take_while(|&k| (d.x - d.lean * k as f64).floor() == x)
                    .count() as i64;
                let y = d.y.floor() - (row + run - 1) as f64;
                dot(x, y, 1.0, run as f64, colour);
                row += run;
            }
        }
        for s in &rain.splashes {
            // Two pixels jumping apart, and gone; a downpour's drop throws them further, and one straight up.
            let k = s.age / SPLASH_TICKS;
            let shows = if s.pour { 0.75 } else { 0.55 };
            let colour = Color::new(0.75, 0.84, 0.95, shows * (1.0 - k) as f32);
            let far = if s.pour { 2.0 } else { 1.0 };
            let (out, up) = (
                1.0 + (2.0 * far * k).floor(),
                (4.0 * k * (1.0 - k) * 2.0 * far).floor(),
            );
            dot(s.x as f64 - out, s.y as f64 - up, 1.0, 1.0, colour);
            dot(s.x as f64 + out, s.y as f64 - up, 1.0, 1.0, colour);
            if s.pour {
                dot(s.x as f64, s.y as f64 - up - 1.0, 1.0, 1.0, colour);
            }
        }
        for s in &self.looks.streaks.list {
            let colour = Color::new(0.93, 0.96, 1.0, 0.22 * s.shows() as f32);
            // Its pixels from the front back, joined where they share a row. (They end at a ship: fix run 22.)
            let mut run: Option<(i64, i64, i64)> = None; // left, right, row
            for (x, row) in s.pixels() {
                run = match run {
                    Some((a, b, r)) if r == row => Some((a.min(x), b.max(x), r)),
                    done => {
                        if let Some((a, b, r)) = done {
                            dot(a as f64, r as f64, (b - a + 1) as f64, 1.0, colour);
                        }
                        Some((x, x, row))
                    }
                };
            }
            if let Some((a, b, r)) = run {
                dot(a as f64, r as f64, (b - a + 1) as f64, 1.0, colour);
            }
        }
        self.quads.draw();
    }
}

/// How a drop is drawn: a downpour's are paler and clearer, and in both some are brighter than the rest.
fn drop_colour(d: &Drop) -> Color {
    match (d.pour, d.bright) {
        (false, false) => Color::new(0.68, 0.78, 0.92, 0.38),
        (false, true) => Color::new(0.68, 0.78, 0.92, 0.62),
        (true, false) => Color::new(0.74, 0.83, 0.95, 0.46),
        (true, true) => Color::new(0.80, 0.88, 0.98, 0.70),
    }
}

/// Rectangles collected into meshes (see the file header).
#[derive(Default)]
struct Quads {
    vertices: Vec<Vertex>,
    indices: Vec<u16>,
}

impl Quads {
    /// One more rectangle (screen px); draws what is there when the mesh is full.
    fn add(&mut self, (x, y, w, h): (f32, f32, f32, f32), colour: Color) {
        self.corners([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], colour);
    }

    /// One more line from `top` to `foot` (screen px), one px wide.
    fn add_slanted(&mut self, top: (f32, f32), foot: (f32, f32), colour: Color) {
        let beside = |(x, y): (f32, f32)| (x + 1.0, y);
        self.corners([top, beside(top), beside(foot), foot], colour);
    }

    /// Four corners, going round.
    fn corners(&mut self, corners: [(f32, f32); 4], colour: Color) {
        let first = self.vertices.len() as u16;
        for (cx, cy) in corners {
            self.vertices
                .push(Vertex::new(cx, cy, 0.0, 0.0, 0.0, colour));
        }
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|k: u16| first + k));
        if self.vertices.len() >= 4 * MESH_QUADS {
            self.draw();
        }
    }

    /// Draw and forget them (the room is kept).
    fn draw(&mut self) {
        if self.vertices.is_empty() {
            return;
        }
        let mut mesh = Mesh {
            vertices: std::mem::take(&mut self.vertices),
            indices: std::mem::take(&mut self.indices),
            texture: None,
        };
        draw_mesh(&mesh);
        mesh.vertices.clear();
        mesh.indices.clear();
        (self.vertices, self.indices) = (mesh.vertices, mesh.indices);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_settings::spike0_defs;

    /// The settings' defaults and the maths' own defaults are the same numbers, so a window nobody has touched, the
    /// harness's checks and the unit tests all look at the same grass.
    #[test]
    fn the_default_settings_are_the_default_look() {
        assert_eq!(
            choices(&Settings::new(spike0_defs())),
            LookChoices::default()
        );
    }
}
