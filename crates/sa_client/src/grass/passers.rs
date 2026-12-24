//! # What passes through the grass
//!
//! **What it's for.** Grass is knocked by whoever goes past, by how fast they go. This turns what the window knows
//! (players, falling pieces, ships) into plain boxes with a speed; `sway.rs` does the pushing.
//!
//! A ship or piece counts as the upright box round it, turned as it is now: close enough for grass, and cheap.

use crate::session::Session;
use sa_server::{PLAYER_H, PLAYER_W};
use sa_world::shortest_dx;

/// A box going somewhere (world pixels, x as given: it may lie past the seam; px/s, y down).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Passer {
    pub x: f64,
    pub y: f64,
    pub half_w: f64,
    pub half_h: f64,
    pub vx: f64,
    pub vy: f64,
}

/// Faster than this (px/s) counts as this: a piece just handed over can seem to leap.
const MOST_PX_S: f64 = 1500.0;

/// Everyone and everything that could stir this window's grass now. A rider sits inside their ship, which counts.
pub fn passers(s: &Session) -> Vec<Passer> {
    let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
    let mut out: Vec<Passer> = (s.all_players().iter())
        .filter(|p| p.riding.is_none())
        .map(|p| Passer {
            x: p.x + w / 2.0,
            y: p.y + h / 2.0,
            half_w: w / 2.0,
            half_h: h / 2.0,
            vx: p.vx.clamp(-MOST_PX_S, MOST_PX_S),
            vy: p.vy.clamp(-MOST_PX_S, MOST_PX_S),
        })
        .collect();
    let width = s.world.size().width_px() as f64;
    out.extend(s.pieces.values().map(|p| {
        let (sin, cos) = p.pose.angle.sin_cos();
        let (w, h) = (p.w as f64 / 2.0, p.h as f64 / 2.0);
        let speed = |d: f64| (d * 60.0).clamp(-MOST_PX_S, MOST_PX_S);
        Passer {
            x: p.pose.x,
            y: p.pose.y,
            half_w: w * cos.abs() + h * sin.abs(),
            half_h: w * sin.abs() + h * cos.abs(),
            vx: speed(shortest_dx(p.prev.x, p.pose.x, width)),
            vy: speed(p.pose.y - p.prev.y),
        }
    }));
    out
}
