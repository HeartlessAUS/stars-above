//! The free camera's maths. No input reading here (that's engine-specific); only what happens to the numbers.
//!
//! **Crisp pixels:** zoom only takes whole-number steps (1 world pixel = 1, 2, 3, 4, 6 or 8 screen pixels; or
//! when zoomed out, 1 screen pixel = 2 or 4 world pixels), and the drawn position is rounded to the screen's
//! pixel grid ([`ViewCamera::snapped`]). Without both, pixels would wobble ("shimmer") as you move.
//!
//! **Wrap:** `x` is never wrapped, so it can count laps round the planet; drawing uses [`ViewCamera::wrapped_x`].
//! All screen distances here are in real ("physical") screen pixels.

/// The zoom steps: screen pixels per world pixel.
pub const ZOOMS: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0];

/// Where the camera looks: `x`, `y` are the world pixel at the screen centre (y grows downward).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewCamera {
    pub x: f64,
    pub y: f64,
    pub zoom_index: usize,
}

impl ViewCamera {
    /// A camera at (x, y) with the zoom step nearest `zoom`.
    pub fn new(x: f64, y: f64, zoom: f64) -> ViewCamera {
        ViewCamera {
            x,
            y,
            zoom_index: nearest_zoom_index(zoom),
        }
    }

    /// Screen pixels per world pixel.
    pub fn zoom(&self) -> f64 {
        ZOOMS[self.zoom_index]
    }

    /// x brought inside the strip.
    pub fn wrapped_x(&self, width: f64) -> f64 {
        self.x.rem_euclid(width)
    }

    /// Whole laps round the planet since x = 0 (negative = to the left).
    pub fn laps(&self, width: f64) -> i64 {
        (self.x / width).floor() as i64
    }

    /// Move by a distance measured in screen pixels (e.g. keyboard speed × time, or a mouse drag).
    pub fn pan_screen(&mut self, dx: f64, dy: f64) {
        self.x += dx / self.zoom();
        self.y += dy / self.zoom();
    }

    /// Zoom `steps` steps in (positive) or out (negative), never past `min_index`, keeping the world spot under
    /// the pointer still. `pointer` is the pointer's offset from the screen centre, in screen pixels.
    pub fn zoom_steps(&mut self, steps: i32, min_index: usize, pointer: Option<(f64, f64)>) {
        let new_index = (self.zoom_index as i32 + steps)
            .clamp(min_index as i32, ZOOMS.len() as i32 - 1) as usize;
        if new_index == self.zoom_index {
            return;
        }
        let (old, new) = (self.zoom(), ZOOMS[new_index]);
        if let Some((px, py)) = pointer {
            // The spot under the pointer is at camera + pointer/zoom; keep it the same before and after.
            self.x += px / old - px / new;
            self.y += py / old - py / new;
        }
        self.zoom_index = new_index;
    }

    /// Keep the camera within `margin` world pixels above and below the world.
    pub fn clamp_y(&mut self, height: f64, margin: f64) {
        self.y = self.y.clamp(-margin, height + margin);
    }

    /// A world position rounded to the screen-pixel grid. `screen_px` is the screen's size along that axis: an
    /// odd size puts the centre between two pixels, so it gets a half-pixel nudge.
    pub fn snapped(&self, v: f64, screen_px: u32) -> f64 {
        let nudge = if screen_px % 2 == 1 { 0.5 } else { 0.0 };
        ((v * self.zoom()).round() + nudge) / self.zoom()
    }
}

/// Where the camera should aim when following a player: the player's centre, leaning toward the mouse. The
/// lean grows as you zoom out (none at the closest zoom), scaled by the `camera.look_ahead` setting (0–1).
/// `mouse_off` is the mouse's offset from the screen centre in screen pixels; the result is world pixels.
pub fn follow_target(
    player_centre: (f64, f64),
    mouse_off: (f64, f64),
    zoom: f64,
    look_ahead: f64,
) -> (f64, f64) {
    let max_zoom = ZOOMS[ZOOMS.len() - 1];
    let lean = look_ahead.clamp(0.0, 1.0) * (1.0 - zoom / max_zoom).clamp(0.0, 1.0);
    (
        player_centre.0 + mouse_off.0 / zoom * lean,
        player_centre.1 + mouse_off.1 / zoom * lean,
    )
}

impl ViewCamera {
    /// Glide toward `target` (world pixels; x is taken the short way round the strip of `width`), covering
    /// `rate` of the remaining distance per second (frame-rate independent).
    pub fn glide_to(&mut self, target: (f64, f64), width: f64, dt: f64, rate: f64) {
        let k = 1.0 - (-rate * dt).exp();
        let dx = crate::view::shortest(self.wrapped_x(width), target.0, width);
        self.x += dx * k;
        self.y += (target.1 - self.y) * k;
    }
}

/// The zoom step closest to `z`.
pub fn nearest_zoom_index(z: f64) -> usize {
    (0..ZOOMS.len())
        .min_by(|&a, &b| (ZOOMS[a] - z).abs().total_cmp(&(ZOOMS[b] - z).abs()))
        .unwrap_or(4)
}

/// The furthest zoom-out allowed. Each tile is drawn once, at its copy nearest the camera, so a tile's far edge
/// can be up to half the strip plus half a tile away. The screen may therefore show at most the strip width
/// minus one tile (otherwise the same ground would need drawing twice side by side).
pub fn min_zoom_index(screen_w: f64, world_w: f64) -> usize {
    let most_visible = world_w - crate::view::TILE_PX as f64;
    (0..ZOOMS.len())
        .find(|&i| screen_w / ZOOMS[i] <= most_visible)
        .unwrap_or(ZOOMS.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer_still() {
        let mut c = ViewCamera::new(1000.0, 500.0, 2.0);
        let pointer = (300.0, -120.0);
        let under = |c: &ViewCamera| (c.x + pointer.0 / c.zoom(), c.y + pointer.1 / c.zoom());
        let before = under(&c);
        c.zoom_steps(2, 0, Some(pointer));
        assert_eq!(c.zoom(), 4.0);
        let after = under(&c);
        assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
    }

    #[test]
    fn zoom_stops_at_the_limits() {
        let mut c = ViewCamera::new(0.0, 0.0, 8.0);
        c.zoom_steps(5, 0, None);
        assert_eq!(c.zoom(), 8.0);
        c.zoom_steps(-20, 2, None);
        assert_eq!(c.zoom(), 1.0);
        assert_eq!(nearest_zoom_index(2.6), 4); // 3
    }

    #[test]
    fn snapping_lands_on_whole_screen_pixels() {
        let c = ViewCamera::new(0.0, 0.0, 3.0);
        let s = c.snapped(10.4, 1280); // 10.4 world px × 3 = 31.2 screen px → 31
        assert!((s * 3.0 - 31.0).abs() < 1e-9);
        let zoomed_out = ViewCamera::new(0.0, 0.0, 0.25);
        assert_eq!(zoomed_out.snapped(10.0, 1280) % 4.0, 0.0); // whole groups of 4 world px
    }

    #[test]
    fn looking_ahead_grows_as_you_zoom_out() {
        let near = follow_target((100.0, 100.0), (400.0, 0.0), 8.0, 0.5);
        let far = follow_target((100.0, 100.0), (400.0, 0.0), 1.0, 0.5);
        assert_eq!(near, (100.0, 100.0), "no lean at the closest zoom");
        assert!(far.0 > 250.0, "{far:?}");
        assert_eq!(
            follow_target((100.0, 100.0), (400.0, 0.0), 1.0, 0.0),
            (100.0, 100.0),
            "setting 0 = no lean"
        );
    }

    #[test]
    fn gliding_takes_the_short_way_round() {
        let mut c = ViewCamera::new(8180.0, 0.0, 1.0);
        for _ in 0..120 {
            c.glide_to((20.0, 0.0), 8192.0, 1.0 / 60.0, 10.0);
        }
        assert!(
            (c.wrapped_x(8192.0) - 20.0).abs() < 0.5 && c.x > 8180.0,
            "went right across the seam: {}",
            c.x
        );
    }

    #[test]
    fn laps_and_wrapping() {
        let mut c = ViewCamera::new(8000.0, 0.0, 1.0);
        c.pan_screen(500.0, 0.0);
        assert_eq!(c.laps(8192.0), 1);
        assert!((c.wrapped_x(8192.0) - 308.0).abs() < 1e-9);
        assert_eq!(min_zoom_index(1280.0, 8192.0), 0);
        assert_eq!(min_zoom_index(3840.0, 8192.0), 1); // 4K screens stop at 0.5
        assert_eq!(min_zoom_index(3841.0, 8192.0), 2); // 1 pixel wider than 4K: 0.5 would show 7682 > 7680
    }
}
