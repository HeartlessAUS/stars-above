//! The free camera's maths. No input reading here (that's engine-specific); only what happens to the numbers.
//!
//! **Zoom glides between whole steps** (flight track, plan G-0027 part B, Hearty's I-0139: "the steps cut to instantly
//! instead of smoothly zooming"). The zoom you aim for is still one of the whole steps (1 world pixel = 1, 2, 3, 4, 6 or
//! 8 screen pixels; or zoomed out, 1 screen pixel = 2 or 4 world pixels), so a camera that has arrived draws crisp
//! pixels; the zoom it DRAWS eases toward that step over `camera.zoom_smoothing` seconds (0 = the old instant cut).
//! Drawing, the pointer maths and the lean toward the mouse all use the drawn zoom ([`ViewCamera::zoom`]), so nothing
//! jumps while it glides. The drawn position is rounded to the screen's pixel grid ([`ViewCamera::snapped`]).
//! The wheel, the height rule and the easing are in `camera/zoom.rs`.
//!
//! **Wrap:** `x` is never wrapped, so it can count laps round the planet; drawing uses [`ViewCamera::wrapped_x`].
//! All screen distances here are in real ("physical") screen pixels.
//!
//! **Flying high (Spike 1 M1 run 2, C7, V-0012 #5).** Following you, the camera goes as high as the lost-above line
//! ([`ViewCamera::clamp_y_between`]; Spike 0 stopped 256 px above the world). With "zoom out as you climb" on, the
//! height rule picks how far the camera zooms OUT by itself: the closest step at which the ground below is still on
//! screen, three-quarters of the way down, never further out than the floor (`camera.space_zoom_min`, default ¼:
//! Hearty's choice, so only part of the planet is ever in view). Since the flight track the wheel adds an offset ON TOP
//! of that step, so the two never overwrite each other and you can always zoom all the way back in
//! (`camera/zoom.rs` has the probe that found the fight, and the rule).
//!
//! ```text
//!   how far the ground below is (the client's own world: first solid pixel straight down)
//!        ──► height_zoom_index(chosen, floor, that distance, screen height) ──► the height rule's step
//!   e.g. chosen 3×, a 720 px screen: under 60 px your 3× · 60–90 px 2× · 90–180 px 1× · 180–360 px ½× · higher ¼×
//!   the step aimed at = the height rule's step + the wheel's offset (held inside the limits) ──eased──► drawn zoom
//! ```

mod zoom;
pub use zoom::{WheelSteps, eased_zoom, wheel_per_notch, zoom_limit_index};

/// The zoom steps: screen pixels per world pixel.
pub const ZOOMS: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0];

/// Where the camera looks: `x`, `y` are the world pixel at the screen centre (y grows downward).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewCamera {
    pub x: f64,
    pub y: f64,
    /// The zoom step the camera is heading for (the drawn zoom, [`ViewCamera::zoom`], eases toward it).
    pub zoom_index: usize,
    /// Your own step: what the wheel picks while the height rule isn't running (on foot, the free camera).
    pub chosen_index: usize,
    /// Flight track (B.3): while the height rule runs (riding), the wheel's steps ON TOP of the rule's step (+ = in).
    pub offset: i32,
    /// The height rule's step (how far it zooms out by itself); your own step while it isn't running.
    pub auto_index: usize,
    /// Is the height rule running (riding with zoom out as you climb on)?
    pub following_height: bool,
    /// The zoom drawn this frame (screen pixels per world pixel), easing toward `ZOOMS[zoom_index]`.
    pub drawn: f64,
}

impl ViewCamera {
    /// A camera at (x, y) with the zoom step nearest `zoom`, already arrived there.
    pub fn new(x: f64, y: f64, zoom: f64) -> ViewCamera {
        let zoom_index = nearest_zoom_index(zoom);
        ViewCamera {
            x,
            y,
            zoom_index,
            chosen_index: zoom_index,
            offset: 0,
            auto_index: zoom_index,
            following_height: false,
            drawn: ZOOMS[zoom_index],
        }
    }

    /// Screen pixels per world pixel, as DRAWN now (between two steps while it glides). Drawing and the pointer
    /// maths use this, so nothing jumps.
    pub fn zoom(&self) -> f64 {
        self.drawn
    }

    /// The step the zoom is heading for (screen pixels per world pixel).
    pub fn target_zoom(&self) -> f64 {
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

    /// Zoom `steps` steps in (positive) or out (negative) and ARRIVE at once (no glide), never past `min_index`,
    /// keeping the world spot under the pointer still. `pointer` is the pointer's offset from the screen centre, in
    /// screen pixels. The planet view uses [`ViewCamera::wheel`] and [`ViewCamera::ease`] (`camera/zoom.rs`), which
    /// glide; this is the two in one call (the tests use it).
    pub fn zoom_steps(&mut self, steps: i32, min_index: usize, pointer: Option<(f64, f64)>) {
        self.wheel(steps, min_index);
        self.ease(0.0, 0.0, pointer);
    }

    /// Keep the camera within `margin` world pixels above and below the world.
    pub fn clamp_y(&mut self, height: f64, margin: f64) {
        self.y = self.y.clamp(-margin, height + margin);
    }

    /// Spike 1 M1 run 2 (C7): keep the camera between `top` (world y of the lost-above line: no margin above the world
    /// any more) and `bottom` (world y).
    pub fn clamp_y_between(&mut self, top: f64, bottom: f64) {
        self.y = self.y.clamp(top.min(bottom), bottom);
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

/// Spike 1 M1 run 2 (C7): the step to draw at when following someone `height_px` above the ground (see the file
/// header): starting from `chosen`, step out while the ground would be more than a quarter of the screen's height
/// below the centre (lower than three-quarters of the way down), but never past `floor`. If you chose a step further
/// out than the floor yourself, yours stands.
pub fn height_zoom_index(chosen: usize, floor: usize, height_px: f64, screen_h: f64) -> usize {
    let room = screen_h / 4.0;
    let mut i = chosen;
    while i > floor && height_px.max(0.0) * ZOOMS[i] > room {
        i -= 1;
    }
    i
}

/// The `camera.space_zoom_min` setting's word ("1/4", "1/2", "1") as a zoom step (unknown words: ¼, the default).
pub fn space_zoom_floor(word: &str) -> usize {
    let z = match word {
        "1" => 1.0,
        "1/2" => 0.5,
        _ => 0.25,
    };
    nearest_zoom_index(z)
}

/// Spike 1 M1 run 2 (C7): how far (px) the first solid pixel straight down from (x, y) is, in this client's own copy
/// of the world. The distance to the world's bottom if the column is empty.
/// WHY the real ground, not the height above the average ground: on a hill the average ground is far below you, and
/// the camera would zoom out while you stood still.
/// Spike 1 bridge K7: the sky is real cells too, so a platform up there counts as ground; an unstored sky chunk is all
/// air, so the scan jumps over it 64 px at a time (from 5,000 px up that's under 80 jumps, not 5,000 reads).
pub fn ground_below(world: &sa_world::World, x: f64, y: f64) -> f64 {
    use sa_world::CHUNK_PX;
    let xi = x.floor() as i64;
    let bottom = world.size().height_px();
    let cx = xi.div_euclid(CHUNK_PX);
    let mut yy = (y.floor() as i64).max(world.top_px());
    while yy < bottom {
        let cy = yy.div_euclid(CHUNK_PX);
        if cy < 0 && world.slot(cx, cy).is_none() {
            yy = (cy + 1) * CHUNK_PX; // an unstored sky chunk: all air, skip to the next chunk row
            continue;
        }
        if world.get(xi, yy).is_solid() {
            break;
        }
        yy += 1;
    }
    (yy.min(bottom) as f64 - y).max(0.0)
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

    /// C7: following a ship 4,000 px above the world's top edge keeps it on screen. Spike 0's clamp (256 px above the
    /// world) would leave the camera 3,744 px below it, far off a 720 px screen: checked here too, as the fail-first
    /// proof that this needed changing.
    #[test]
    fn camera_following_y_minus_4000_keeps_the_player_on_screen() {
        let (width, height, screen_h) = (8192.0, 2048.0, 720.0);
        let lost_above_y = 1304.0 - 20_000.0; // the planet's average ground y minus the default lost-above line
        let player = (100.0, -4000.0);
        let follow = |clamp: &dyn Fn(&mut ViewCamera)| {
            let mut c = ViewCamera::new(100.0, 1000.0, 1.0);
            for _ in 0..240 {
                c.glide_to(player, width, 1.0 / 60.0, 12.0);
                clamp(&mut c);
            }
            c
        };
        let on_screen = |c: &ViewCamera| (player.1 - c.y).abs() * c.zoom() < screen_h / 2.0;
        let now = follow(&|c| c.clamp_y_between(lost_above_y, height + 256.0));
        assert!(on_screen(&now), "camera at {:.1}", now.y);
        let spike0 = follow(&|c| c.clamp_y(height, 256.0));
        assert!(
            !on_screen(&spike0),
            "Spike 0's clamp: camera at {:.1}",
            spike0.y
        );
        let mut c = ViewCamera::new(0.0, -30_000.0, 1.0);
        c.clamp_y_between(lost_above_y, height + 256.0);
        assert_eq!(c.y, lost_above_y, "never above the lost-above line");
    }

    /// C7: as you climb, the drawn zoom steps out one step at a time (never jumping two, never stepping back in on the
    /// way up), stops at the floor, and is never closer than the step you chose; coming down it returns to your step.
    #[test]
    fn zoom_follows_height_is_smooth_and_stops_at_the_floor() {
        let (screen_h, chosen) = (720.0, nearest_zoom_index(3.0));
        let floor = space_zoom_floor("1/4");
        assert_eq!(ZOOMS[floor], 0.25);
        let mut last = chosen;
        for h in (0..20_000).step_by(10) {
            let i = height_zoom_index(chosen, floor, h as f64, screen_h);
            assert!(i <= last && last - i <= 1, "at {h} px: step {last} → {i}");
            assert!(i >= floor && i <= chosen);
            last = i;
        }
        assert_eq!(last, floor, "high up it stops at the floor");
        assert_eq!(
            height_zoom_index(chosen, floor, 0.0, screen_h),
            chosen,
            "on the ground: your step"
        );
        assert_eq!(
            height_zoom_index(chosen, floor, 50.0, screen_h),
            chosen,
            "50 px up: still yours"
        );
        // At 1/2 the floor is a step closer; a step you chose further out than the floor stands.
        assert_eq!(
            height_zoom_index(chosen, space_zoom_floor("1/2"), 1e6, screen_h),
            1
        );
        assert_eq!(
            height_zoom_index(0, space_zoom_floor("1"), 1e6, screen_h),
            0
        );
        // Flight track (B.3): the camera aims at the rule's step and the wheel moves from THERE (the old rule moved
        // your hidden step 3× → 4× while the screen stayed at ¼×: the fight `camera/zoom.rs` describes).
        let mut c = ViewCamera::new(0.0, 0.0, 3.0);
        c.follow_height(5000.0, screen_h, floor, 0);
        assert_eq!((c.target_zoom(), ZOOMS[c.chosen_index]), (0.25, 3.0));
        c.wheel(1, 0);
        assert_eq!(
            (c.target_zoom(), ZOOMS[c.chosen_index]),
            (0.5, 3.0),
            "the wheel moves from the step on screen"
        );
    }

    /// C7: the ground below is the first solid pixel straight down (from above the old top edge too).
    #[test]
    fn the_ground_below_is_the_first_solid_pixel_down() {
        use sa_world::{Material, World, WorldSize};
        let mut w = World::new_filled(WorldSize::SPIKE0, 0, Material::Air);
        for x in 0..10 {
            w.set(x, 300, Material::Stone);
        }
        assert_eq!(ground_below(&w, 5.0, 100.0), 200.0);
        assert_eq!(
            ground_below(&w, 5.0, -4000.0),
            4300.0,
            "from above the world"
        );
        let h = w.size().height_px() as f64;
        assert_eq!(ground_below(&w, 50.0, 100.0), h - 100.0, "an empty column");
    }

    /// Spike 1 bridge K7: from 5,000 px above y = 0, the ground below is a sky platform when there's one under you
    /// (before the bridge the scan started at y = 0 and found the planet's ground), the planet's ground when not.
    #[test]
    fn the_ground_below_is_a_sky_platform_when_there_is_one() {
        use sa_world::{Material, World, WorldSize};
        let mut w = World::new_filled(WorldSize::SPIKE0, 0, Material::Air);
        for x in 0..10 {
            w.set(x, 300, Material::Stone); // the planet's ground
            w.set(x, -1200, Material::Stone); // a platform 1,200 px above y = 0
        }
        assert_eq!(ground_below(&w, 5.0, -5000.0), 3800.0, "the platform");
        assert_eq!(
            ground_below(&w, 5.0, -1100.0),
            1400.0,
            "under the platform: the ground"
        );
        assert_eq!(
            ground_below(&w, 50.0, -5000.0),
            w.size().height_px() as f64 + 5000.0
        );
    }
}
