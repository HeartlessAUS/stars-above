//! The physics lab in macroquad (Tab switches to it). The physics is the shared, engine-free `physbench::lab`
//! (Rapier); this file only reads input and draws.
//!
//! Keys in the lab: 1-9 pick a scene, R restarts it, left-click sets off an explosion, camera as usual.

use macroquad::prelude::*;
use physbench::lab::{Lab, PX_PER_M, block_rgb};
use sa_client::camera::ViewCamera;

/// The lab, its camera, and the terrain picture.
pub struct LabView {
    pub lab: Lab,
    pub cam: ViewCamera,
    terrain: Option<(Texture2D, f32, f32, f32, f32)>, // texture, left x (m), top y (m), width (m), height (m)
    terrain_version: u32,
}

impl LabView {
    pub fn new() -> LabView {
        let lab = Lab::new(0);
        let cam = start_camera(&lab);
        LabView {
            lab,
            cam,
            terrain: None,
            terrain_version: u32::MAX,
        }
    }

    /// Switch scene (or restart with the same index) and re-aim the camera.
    pub fn select(&mut self, index: usize) {
        self.lab.select(index);
        self.cam = start_camera(&self.lab);
    }

    /// World pixel (x right, y DOWN) → screen position.
    fn to_screen(&self, wx: f64, wy: f64, sw: f32, sh: f32) -> (f32, f32) {
        let z = self.cam.zoom();
        let cx = self.cam.snapped(self.cam.x, sw as u32);
        let cy = self.cam.snapped(self.cam.y, sh as u32);
        (
            ((wx - cx) * z + sw as f64 / 2.0) as f32,
            ((wy - cy) * z + sh as f64 / 2.0) as f32,
        )
    }

    /// Screen position → physics metres (y up).
    pub fn to_metres(&self, sx: f32, sy: f32) -> (f32, f32) {
        let z = self.cam.zoom();
        let wx = self.cam.x + (sx - screen_width() / 2.0) as f64 / z;
        let wy = self.cam.y + (sy - screen_height() / 2.0) as f64 / z;
        (wx as f32 / PX_PER_M, -wy as f32 / PX_PER_M)
    }

    /// Run due physics steps, then draw terrain and every body block.
    pub fn update_and_draw(&mut self, dt: f32) {
        self.lab.update(dt as f64);
        let (sw, sh) = (screen_width(), screen_height());
        if self.terrain_version != self.lab.terrain_version {
            let (px, w, h, left, top) = self.lab.terrain_rgba();
            let t = Texture2D::from_rgba8(w as u16, h as u16, &px);
            t.set_filter(FilterMode::Nearest);
            self.terrain = Some((t, left, top, w as f32 * 0.5, h as f32 * 0.5));
            self.terrain_version = self.lab.terrain_version;
        }
        let z = self.cam.zoom() as f32;
        if let Some((t, left, top, wm, hm)) = &self.terrain {
            let (x, y) =
                self.to_screen((*left * PX_PER_M) as f64, (-*top * PX_PER_M) as f64, sw, sh);
            let size = vec2(wm * PX_PER_M * z, hm * PX_PER_M * z);
            draw_texture_ex(
                t,
                x,
                y,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(size),
                    ..Default::default()
                },
            );
        }
        let side = 0.5 * PX_PER_M * z;
        for b in self.lab.blocks() {
            let (x, y) = self.to_screen((b.x * PX_PER_M) as f64, (-b.y * PX_PER_M) as f64, sw, sh);
            if x < -side || y < -side || x > sw + side || y > sh + side {
                continue; // off screen
            }
            let [r, g, bl] = block_rgb(&b);
            let params = DrawRectangleParams {
                offset: vec2(0.5, 0.5),
                rotation: -b.angle, // screen y points down, so turning is mirrored
                color: Color::from_rgba(r, g, bl, 255),
            };
            draw_rectangle_ex(x, y, side, side, params);
        }
    }
}

/// Camera on the middle of the scene's bodies, zoom 2.
fn start_camera(lab: &Lab) -> ViewCamera {
    let (x, y) = lab.focus();
    ViewCamera::new((x * PX_PER_M) as f64, (-y * PX_PER_M) as f64, 2.0)
}
