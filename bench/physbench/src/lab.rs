//! The live physics lab: the benchmark's scenes, running on Rapier one fixed 60 Hz step at a time, for the
//! game's front end to draw. Engine-free (it ran under both Bevy and macroquad during the engine choice), so any difference you
//! see or measure between them is drawing, not physics.
//!
//! - [`Lab::update`] is called every frame with the frame time; it runs as many 1/60 s physics steps as are
//!   due (at most 4, so a slow frame can't snowball) and remembers how long they took.
//! - [`Lab::explode`] sets off an explosion where you click: a crater in the ground and a blast that flings
//!   nearby bodies.
//! - Positions are in metres with y up. Front ends convert: 1 m = 16 world pixels (a 0.5 m block = 8 px).

use crate::backend::{Backend, BodyState};
use crate::rapier_backend::RapierBackend;
use crate::scene::{self, Action, BLOCK_M, Kind, Scene};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// World pixels per metre (8 px per 0.5 m block, matching the game's blocks).
pub const PX_PER_M: f32 = 16.0;

/// One block of a body, ready to draw: centre (metres), rotation (radians), and what it belongs to.
#[derive(Clone, Copy, Debug)]
pub struct DrawBlock {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub kind: Kind,
    pub sleeping: bool,
}

/// The running lab.
pub struct Lab {
    pub scenes: Vec<Scene>,
    pub current: usize,
    backend: RapierBackend,
    scene: Scene,
    step: u32,
    left_over: f64,
    pub terrain: HashSet<[i32; 2]>,
    /// Goes up whenever the terrain changes, so front ends rebuild its picture.
    pub terrain_version: u32,
    pub states: Vec<BodyState>,
    blocks_of: HashMap<u32, (Kind, Vec<[f32; 2]>)>,
    /// Milliseconds per physics step, last 60 steps.
    recent_ms: Vec<f64>,
    pending: Vec<Action>,
}

impl Lab {
    /// Start the lab on scene `index` of [`scene::lab_scenes`].
    pub fn new(index: usize) -> Lab {
        let scenes = scene::lab_scenes();
        let index = index.min(scenes.len() - 1);
        let mut lab = Lab {
            scene: scenes[index].clone(),
            scenes,
            current: index,
            backend: RapierBackend::new(4),
            step: 0,
            left_over: 0.0,
            terrain: HashSet::new(),
            terrain_version: 0,
            states: vec![],
            blocks_of: HashMap::new(),
            recent_ms: vec![],
            pending: vec![],
        };
        lab.select(index);
        lab
    }

    /// Load scene `index` from the start.
    pub fn select(&mut self, index: usize) {
        let index = index.min(self.scenes.len() - 1);
        self.current = index;
        self.scene = self.scenes[index].clone();
        self.backend = RapierBackend::new(4); // 4 threads: a mid-range PC's worth
        self.backend.build(&self.scene);
        self.terrain = self.scene.terrain.clone();
        self.terrain_version += 1;
        self.blocks_of = self
            .scene
            .bodies
            .iter()
            .map(|b| (b.id, (b.kind, b.blocks.clone())))
            .collect();
        self.step = 0;
        self.left_over = 0.0;
        self.recent_ms.clear();
        self.states = self.backend.states();
    }

    /// Run the physics steps due after `dt` seconds of real time.
    pub fn update(&mut self, dt: f64) {
        self.left_over = (self.left_over + dt).min(4.0 / 60.0);
        while self.left_over >= 1.0 / 60.0 {
            self.left_over -= 1.0 / 60.0;
            let mut actions = self.scene.actions(self.step);
            actions.append(&mut self.pending);
            for a in &actions {
                if let Action::Dig(v) = a {
                    for voxel in v {
                        self.terrain.remove(voxel);
                    }
                    self.terrain_version += 1;
                }
            }
            let t0 = Instant::now();
            self.backend.apply(&actions);
            self.backend.step();
            self.recent_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            if self.recent_ms.len() > 60 {
                self.recent_ms.remove(0);
            }
            self.step += 1;
        }
        self.states = self.backend.states();
    }

    /// An explosion at (x, y) metres: a crater of `radius` × 0.6 and a blast of `radius`.
    pub fn explode(&mut self, x: f32, y: f32, radius: f32) {
        let crater = scene::crater(&self.terrain, x, y, radius * 0.6);
        if !crater.is_empty() {
            self.pending.push(Action::Dig(crater));
        }
        self.pending.push(Action::Explode {
            x,
            y,
            radius,
            strength: 18.0,
        });
    }

    /// Every body block, ready to draw.
    pub fn blocks(&self) -> Vec<DrawBlock> {
        let mut out = Vec::new();
        for s in &self.states {
            let Some((kind, blocks)) = self.blocks_of.get(&s.id) else {
                continue;
            };
            let (sin, cos) = s.angle.sin_cos();
            for [ox, oy] in blocks {
                out.push(DrawBlock {
                    x: s.x + ox * cos - oy * sin,
                    y: s.y + ox * sin + oy * cos,
                    angle: s.angle,
                    kind: *kind,
                    sleeping: s.sleeping,
                });
            }
        }
        out
    }

    /// The terrain as a picture: one pixel per voxel, RGBA, top row first. Returns (pixels, width, height,
    /// world x of the left edge in metres, world y of the TOP edge in metres).
    pub fn terrain_rgba(&self) -> (Vec<u8>, u32, u32, f32, f32) {
        let (mut x0, mut x1, mut y0, mut y1) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
        for [x, y] in self.scene.terrain.iter() {
            x0 = x0.min(*x);
            x1 = x1.max(*x);
            y0 = y0.min(*y);
            y1 = y1.max(*y);
        }
        let (w, h) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for row in 0..h {
            let j = y1 - row as i32; // top row first
            for col in 0..w {
                let i = x0 + col as i32;
                if !self.terrain.contains(&[i, j]) {
                    continue;
                }
                let exposed = !self.terrain.contains(&[i, j + 1]);
                let rgb = if exposed {
                    [86, 160, 70]
                } else {
                    [118, 104, 92]
                };
                let shade = ((i * 7 + j * 13).rem_euclid(9) - 4) * 3;
                let k = ((row * w + col) * 4) as usize;
                for c in 0..3 {
                    px[k + c] = (rgb[c] + shade).clamp(0, 255) as u8;
                }
                px[k + 3] = 255;
            }
        }
        (px, w, h, x0 as f32 * BLOCK_M, (y1 + 1) as f32 * BLOCK_M)
    }

    /// Where to point the camera, metres: the middle of the bodies across, and halfway between their lowest
    /// start and their average height (so the ground they land on is in view).
    pub fn focus(&self) -> (f32, f32) {
        let n = self.scene.bodies.len().max(1) as f32;
        let x = self.scene.bodies.iter().map(|b| b.x).sum::<f32>() / n;
        let mean_y = self.scene.bodies.iter().map(|b| b.y).sum::<f32>() / n;
        let low_y = self
            .scene
            .bodies
            .iter()
            .map(|b| b.y)
            .fold(f32::MAX, f32::min);
        (x, (low_y + mean_y) / 2.0)
    }

    /// A big explosion under the middle of the bodies (used by the benchmark mode to wake a settled pile).
    pub fn auto_blast(&mut self) {
        let n = self.states.len().max(1) as f32;
        let x = self.states.iter().map(|s| s.x).sum::<f32>() / n;
        let low = self.states.iter().map(|s| s.y).fold(f32::MAX, f32::min);
        self.explode(x, low, 8.0);
    }

    /// Bodies currently awake.
    pub fn awake(&self) -> usize {
        self.states.iter().filter(|s| !s.sleeping).count()
    }

    pub fn scene_name(&self) -> &str {
        &self.scene.name
    }
    /// The scene's description in plain ASCII (the games' built-in fonts lack symbols like × and –).
    pub fn scene_about(&self) -> String {
        self.scene
            .about
            .replace('×', "x")
            .replace(['–', '—'], "-")
            .replace('’', "'")
    }
    /// Seconds simulated so far.
    pub fn time(&self) -> f64 {
        self.step as f64 / 60.0
    }
    /// Average milliseconds per physics step over the last second.
    pub fn physics_ms(&self) -> f64 {
        if self.recent_ms.is_empty() {
            0.0
        } else {
            self.recent_ms.iter().sum::<f64>() / self.recent_ms.len() as f64
        }
    }
    pub fn body_count(&self) -> usize {
        self.states.len()
    }
    pub fn asleep_pct(&self) -> f64 {
        100.0 * self.states.iter().filter(|s| s.sleeping).count() as f64
            / self.states.len().max(1) as f64
    }
}

/// Benchmark mode for the front ends (`--bench-seconds N`): prints one line per second of frame and physics
/// times, sets off an explosion at 9 s to wake a settled pile, and says when to quit. Engine-free, so both
/// front ends report exactly the same way.
pub struct BenchRecorder {
    pub label: String,
    pub seconds: f64,
    elapsed: f64,
    window: f64,
    frames: u32,
    worst_frame: f64,
    blasted: bool,
}

impl BenchRecorder {
    /// From `--bench-seconds N` on the command line, if given.
    pub fn from_args(label: &str) -> Option<BenchRecorder> {
        let args: Vec<String> = std::env::args().collect();
        let i = args.iter().position(|a| a == "--bench-seconds")?;
        let seconds = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(15.0);
        Some(BenchRecorder {
            label: label.into(),
            seconds,
            elapsed: 0.0,
            window: 0.0,
            frames: 0,
            worst_frame: 0.0,
            blasted: false,
        })
    }

    /// Call once per frame. Returns true when it's time to quit.
    pub fn frame(&mut self, dt: f64, lab: &mut Lab) -> bool {
        self.elapsed += dt;
        self.window += dt;
        self.frames += 1;
        self.worst_frame = self.worst_frame.max(dt);
        if !self.blasted && self.elapsed >= 9.0 {
            lab.auto_blast();
            self.blasted = true;
        }
        if self.window >= 1.0 {
            println!(
                "BENCH {} t={:.0}s fps={:.0} frame_ms={:.2} worst_frame_ms={:.2} physics_ms={:.2} awake={} scene={}",
                self.label,
                self.elapsed,
                self.frames as f64 / self.window,
                1000.0 * self.window / self.frames as f64,
                1000.0 * self.worst_frame,
                lab.physics_ms(),
                lab.awake(),
                lab.scene_name()
            );
            self.window = 0.0;
            self.frames = 0;
            self.worst_frame = 0.0;
        }
        self.elapsed >= self.seconds
    }
}

/// Colour of a body block (RGB), by what it is; sleeping bodies are drawn slightly darker.
pub fn block_rgb(b: &DrawBlock) -> [u8; 3] {
    let base = match b.kind {
        Kind::Debris => [150, 140, 128],
        Kind::Cluster => [176, 120, 84],
        Kind::Crate => [196, 160, 90],
        Kind::Ship => [120, 150, 190],
        Kind::Slab => [90, 90, 110],
        Kind::Bullet => [230, 90, 70],
    };
    if b.sleeping {
        base.map(|c| (c as f32 * 0.75) as u8)
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_runs_explodes_and_switches() {
        let mut lab = Lab::new(1); // the collapse
        lab.update(0.5);
        assert!(lab.time() > 0.0 && lab.body_count() > 0);
        let before = lab.terrain.len();
        let (x, y) = lab.focus();
        let _ = y;
        lab.explode(x, 3.0, 4.0); // flat ground's surface is at y = 3 m
        lab.update(1.0 / 60.0);
        assert!(
            lab.terrain.len() < before,
            "the explosion should dig a crater"
        );
        let (px, w, h, _, _) = lab.terrain_rgba();
        assert_eq!(px.len() as u32, w * h * 4);
        lab.select(0);
        assert_eq!(lab.scene_name(), "rubble-1000");
        assert_eq!(lab.blocks().len(), 1000);
    }
}
