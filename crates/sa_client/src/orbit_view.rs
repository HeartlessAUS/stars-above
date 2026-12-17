//! # The view from orbit, without the engine (Spike 1 M1 slice D, plan G-0022 D1–D4, run 3)
//!
//! **What it's for.** The maths behind what the window draws when you fly high, kept here (no macroquad) so it can
//! be tested without a window. The window's drawing is in `apps/mq_client/src/planet_view.rs` (sky, edge line,
//! placeholder planet) and `flight_hud.rs` (path line, heat gauge and glow, flight numbers).
//!
//! ```text
//!   D1 sky       world y ──SkyRamp──► how much air is left (1 at the ground, 0 at the edge of space) ──► a colour
//!                between the air's pale blue and space. The world's own pictures (`view::sky`) and the band drawn
//!                above the world's top edge use the SAME ramp, so the sky has no seam at y = 0.
//!   D2 planet    camera height + zoom ──planet_disc──► a big flat-colour disc whose top is the ground line (never
//!                lower than 85% of the screen), faded in from 600 px below the edge of space. A PLACEHOLDER for
//!                Hearty's stylised planet (I-0093): the real one replaces `planet_disc` and its drawing only.
//!   D3 path      the ridden ship's height and speed ──path_ahead──► the coasting path (the ring maths' `predict`:
//!                no air, no thrust), stopped at the first solid pixel or after one lap; its lowest and highest
//!                turning points; which part is inside the air.
//!   D4 glow      the ship's velocity ──leading_side──► which way its hot side faces.
//! ```
//!
//! **Same answer on every PC (outside review P-05 rule 1).** Everything here that the client works out for itself
//! uses only + − × ÷, `sqrt` and whole numbers: no `exp`, `sin` or `cos`, whose last bit can differ between maths
//! libraries. That's why the air's thinning is `thin()` below, not `exp`. The ring maths it calls
//! (`sa_server::space::ring`) keeps the same rule. (The window's drawing may use `sin`/`cos` to place pixels: a
//! picture, not a number anything depends on.)
//!
//! Client only: nothing here is sent anywhere (0 bytes).

use crate::view::SPACE_RGB;
use sa_server::Tuning;
use sa_server::space::{Body, Ring};
use sa_world::average_ground_y;

/// The colour of the thickest air (the pale blue Spike 0's sky reached near the ground).
pub const AIR_RGB: [u8; 3] = [150, 196, 236];

/// The air's defaults (`space.atmosphere_top_px`, `space.scale_height_px`), used for the world's own sky pictures.
/// WHY the defaults there: the pictures are built once per world; drawing them from the live numbers would mean
/// rebuilding every picture when an F5 slider moves. The edge-of-space line uses the live numbers.
const DEFAULT_TOP_H: f64 = 1600.0;
const DEFAULT_SCALE_H: f64 = 400.0;

// ---- D1: the sky ----

/// How the sky's colour changes with height: the air's thinning (D1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyRamp {
    /// The average ground's y (world px, y down), where the air is thickest.
    pub ground_y: f64,
    /// The edge of space: no air at and above this height (px above the average ground).
    pub top_h: f64,
    /// How fast the air thins (px).
    pub scale_h: f64,
}

impl SkyRamp {
    /// The live ramp, from this world's tuning (the edge-of-space line and the HUD).
    pub fn of_tuning(t: &Tuning) -> SkyRamp {
        SkyRamp {
            ground_y: t.planet.ground_y_px,
            top_h: t.space.atmosphere_top_px,
            scale_h: t.space.scale_height_px,
        }
    }

    /// The ramp the world's own pictures use: the default air over a world `height_px` tall (see `DEFAULT_TOP_H`).
    pub fn for_height(height_px: i64) -> SkyRamp {
        let size = sa_world::WorldSize {
            chunks_x: 1,
            chunks_y: (height_px / sa_world::CHUNK_PX).max(1) as u32,
        };
        SkyRamp {
            ground_y: average_ground_y(size),
            top_h: DEFAULT_TOP_H,
            scale_h: DEFAULT_SCALE_H,
        }
    }

    /// World y (px) of the edge of space.
    pub fn edge_y(&self) -> f64 {
        self.ground_y - self.top_h
    }

    /// How much of the air's colour is left at world y: 1 at and below the average ground, falling as the air thins,
    /// exactly 0 at and above the edge of space (so the sky meets space there with no step).
    pub fn air_left(&self, wy: f64) -> f64 {
        let h = self.ground_y - wy;
        if h <= 0.0 {
            return 1.0;
        }
        if h >= self.top_h || self.top_h <= 0.0 {
            return 0.0;
        }
        let scale = self.scale_h.max(1.0);
        let (here, edge) = (thin(h / scale), thin(self.top_h / scale));
        ((here - edge) / (1.0 - edge)).clamp(0.0, 1.0)
    }

    /// The sky's colour at world y: between the air's blue and space, by how much air is left.
    pub fn rgb(&self, wy: f64) -> [u8; 3] {
        let t = self.air_left(wy);
        [0, 1, 2].map(|i| {
            let (s, a) = (SPACE_RGB[i] as f64, AIR_RGB[i] as f64);
            (s + (a - s) * t + 0.5) as u8
        })
    }
}

/// e^(−x) for x ≥ 0, written as (1 + x/32)^−32 (five squarings): only + − × ÷ (P-05 rule 1, see the file header).
/// Within 0.009 of e^(−x) everywhere (test `thin_is_close_to_exp`; the error is about x²·e^(−x)/64, worst at x = 2):
/// plenty for a colour.
fn thin(x: f64) -> f64 {
    let mut y = 1.0 + x.max(0.0) / 32.0;
    for _ in 0..5 {
        y *= y; // y², y⁴, y⁸, y¹⁶, y³²
    }
    1.0 / y
}

// ---- D2: the placeholder planet ----

/// How far below the edge of space (px) the placeholder planet starts to fade in.
pub const PLANET_FADE_PX: f64 = 600.0;
/// The lowest the planet's top may sink on screen (a share of the screen's height), so it always peeks in.
pub const PLANET_TOP_LOWEST: f64 = 0.85;
/// ... but it never rises above the edge-of-space line: its top stays at least this many screen px below it.
pub const PLANET_BELOW_EDGE_PX: f64 = 40.0;
/// The planet's radius on screen, in screen sizes (big: only a gentle curve of it shows, Hearty's "only a bit of the
/// planet in view").
pub const PLANET_RADIUS_SCREENS: f64 = 2.5;

/// Where to draw the placeholder planet this frame (screen px), or None while it's invisible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetDisc {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    /// 0 (invisible) – 1 (solid).
    pub alpha: f64,
    /// How far the planet has turned (radians on the disc): marks on it move past at the ground's speed on screen.
    pub turn: f64,
}

/// D2: the placeholder planet for a camera at world (`cam_x`, `cam_y`) drawn at `zoom` on a `screen` (w, h) px.
/// Its top is where the average ground is on screen (it sinks as you climb: Hearty's "the planet slowly moves
/// lower"), but never below [`PLANET_TOP_LOWEST`] of the screen, nor above the edge-of-space line (it stays
/// [`PLANET_BELOW_EDGE_PX`] under it); it fades in over the [`PLANET_FADE_PX`] below the
/// edge of space (`top_h`, px above the ground).
pub fn planet_disc(
    ring: &Ring,
    top_h: f64,
    (cam_x, cam_y): (f64, f64),
    zoom: f64,
    (sw, sh): (f64, f64),
) -> Option<PlanetDisc> {
    let h = ring.height(cam_y);
    let alpha = ((h - (top_h - PLANET_FADE_PX)) / PLANET_FADE_PX).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return None;
    }
    let ground_on_screen = (ring.ground_y - cam_y) * zoom + sh / 2.0;
    // WHY the second limit: lifted to 85% of the screen, the planet could sit above the edge-of-space line (the
    // first agent screenshot a lap into orbit showed it); the planet is below the air, so it stays a little under
    // that line wherever the line is on screen.
    let edge_on_screen = (ring.ground_y - top_h - cam_y) * zoom + sh / 2.0;
    let lowest_top = (sh * PLANET_TOP_LOWEST).max(edge_on_screen + PLANET_BELOW_EDGE_PX);
    let top = ground_on_screen.min(lowest_top);
    let r = PLANET_RADIUS_SCREENS * sw.max(sh);
    Some(PlanetDisc {
        cx: sw / 2.0,
        cy: top + r,
        r,
        alpha,
        turn: cam_x * zoom / r,
    })
}

// ---- D3: the path line ----

/// One point of the path ahead (world px: x carries on past the seam, it isn't wrapped).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPoint {
    pub x: f64,
    pub y: f64,
    /// Inside the air (below the edge of space): drawn fainter, as drag will bend this part.
    pub in_air: bool,
}

/// The coasting path ahead of a ship (D3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub points: Vec<PathPoint>,
    /// The turning points on the drawn part: (index into `points`, height px above the average ground).
    pub lowest: Option<(usize, f64)>,
    pub highest: Option<(usize, f64)>,
    /// True if it stopped at a solid pixel (it would land or crash there).
    pub hits_ground: bool,
}

/// D3: the path a ship at world (x, y) moving at `v` (px/s, y down) would coast along for `seconds` (no air, no
/// thrust: the ring maths' `predict`), stopped at the first point where `solid(x, y)` (the client's own copy of the
/// world) or after one lap (`width` px). `top_h` marks which part is inside the air.
pub fn path_ahead(
    ring: &Ring,
    top_h: f64,
    (x, y): (f64, f64),
    v: (f64, f64),
    seconds: f64,
    width: f64,
    solid: &dyn Fn(f64, f64) -> bool,
) -> Path {
    let h = ring.height(y);
    let start = Body {
        x,
        h,
        vh: -v.1,
        vx: v.0,
        l: ring.l_of(h, v.0),
    };
    let mut path = Path::default();
    let mut last_vh = start.vh;
    for b in ring.predict(start, seconds) {
        let (px, py) = (b.x, ring.y_at(b.h));
        if (b.x - x).abs() >= width {
            break; // one lap: the rest would draw over itself
        }
        if solid(px, py) {
            path.hits_ground = true;
            break;
        }
        let i = path.points.len();
        // A turning point: the climb speed changes sign between the last tick and this one.
        if last_vh < 0.0 && b.vh >= 0.0 {
            path.lowest = Some((i, b.h));
        } else if last_vh > 0.0 && b.vh <= 0.0 {
            path.highest = Some((i, b.h));
        }
        last_vh = b.vh;
        path.points.push(PathPoint {
            x: px,
            y: py,
            in_air: b.h < top_h,
        });
    }
    path
}

// ---- D4: the glow ----

/// D4: which way a ship's hot (leading) side faces: its direction of motion as a unit vector (world, y down), or
/// None when it's barely moving (no side leads).
pub fn leading_side(v: (f64, f64)) -> Option<(f64, f64)> {
    let speed = (v.0 * v.0 + v.1 * v.1).sqrt();
    (speed > 1.0).then(|| (v.0 / speed, v.1 / speed))
}

#[cfg(test)]
mod tests;
