//! The small interface each physics engine adapter implements. Everything crosses it as plain numbers, so the
//! harness never touches engine types.

use crate::scene::{Action, Scene};

/// One body's state after a step (metres, radians, y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyState {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub vx: f32,
    pub vy: f32,
    pub spin: f32,
    pub sleeping: bool,
}

impl BodyState {
    pub fn speed(&self) -> f32 {
        (self.vx * self.vx + self.vy * self.vy).sqrt()
    }
}

/// A physics engine, seen through the harness.
pub trait Backend {
    /// e.g. "rapier 0.36.1".
    fn name(&self) -> &'static str;
    /// Create the terrain and bodies of a scene.
    fn build(&mut self, scene: &Scene);
    /// Apply this step's script actions (forces last exactly one step; terrain edits are permanent).
    fn apply(&mut self, actions: &[Action]);
    /// Advance by 1/60 s.
    fn step(&mut self);
    /// All dynamic bodies, sorted by id.
    fn states(&mut self) -> Vec<BodyState>;
    /// Wake every body (used by the "is anything floating?" check).
    fn wake_all(&mut self);
    /// Turn on/off waking bodies near dug terrain (what the game will do). On by default.
    fn set_wake_on_dig(&mut self, on: bool);
}
