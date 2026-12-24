//! # The look: where moving things sit on screen and how they turn (visual bench, plan G-0028, idea I-0140)
//!
//! **What it's for.** Hearty hasn't picked the game's final look yet: Starbound-like (things leave the pixel grid),
//! Terraria-like (the world on the grid, entities smooth) or fully pixel-aligned; and for turning things, smooth,
//! pixel-locked or RotSprite. This file is the engine-free maths behind the F5 **Look** tab, so every choice can be
//! seen live and compared by eye. Four window settings (category Look, `sa_settings` `look.rs`) pick it:
//!
//! ```text
//!   world position (the server's, smooth) ──place(kind)──► snapped world position ──Screen::at──► screen
//!   piece angle ──rotate (look.rotation_steps)──► stepped angle ──look.rotation──► smooth texture turn
//!                                                                              └─► a turned copy of its pixels
//!                                                                                  (pixel_turn: nearest / RotSprite)
//!   camera centre ──camera()──► today's screen-pixel snap | whole world pixels
//! ```
//!
//! **Drawing only.** Nothing here touches the world, the server, physics or saves: the simulation stays smooth and
//! every harness fingerprint stays the same. Snapping happens only when a thing is put on screen.
//!
//! **Defaults are today's look, exactly.** `Look::default()` gives the same numbers the drawing code used before the
//! bench (the player floored to whole pixels, a level piece rounded, everything else where the server puts it, the
//! camera on whole SCREEN pixels); the tests below pin that, so nothing changes until Hearty flips a switch.
//!
//! Why a fourth snap choice, `today`, besides the plan's three: today's drawing already floors the player and rounds
//! a level piece, so it isn't "off" (nothing snapped, Starbound-like). Keeping it as its own choice lets the default
//! be exactly today's look while `off` really is off.

pub mod air_pocket; // M3 run 6a (E-0021): air pockets next to a floating piece drawn as the water they'll be
pub mod attached; // fix run 4 (E-0015): a ship's seat and rider drawn on the hull's own pixel grid
pub mod ground_first; // fix run 4 (E-0012): waves and splash drops never drawn over ground
pub mod picture_stamp; // fix run 6 (E-0019): a new world redraws every cached piece picture
pub mod pixel_turn; // pixel-locked and RotSprite turning (steps 3-4)
pub mod swim_gap; // fix run 15 (E-0085/E-0086): a swimmer's air box drawn as water round a figure drawn a tick behind
pub mod turn_async; // fix run 10c (E-0048/E-0055): the turns on a helper thread, so the window never waits
pub mod turn_fast; // fix run 10b (E-0048): RotSprite with the same pixels in less time (rows in parallel)
pub mod underlay; // fix run 4 (E-0011): what the world sees of a piece, drawn under its picture (no gaps)

use std::f64::consts::TAU;

/// Where moving things may sit (setting `look.snap`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Snap {
    /// Today's drawing (the default): the player on whole world pixels, a level piece rounded, the rest as given.
    #[default]
    Today,
    /// Nothing snapped (Starbound-like): every moving thing drawn at its exact, fractional position.
    Off,
    /// The world, water and particles on the grid; the player and pieces smooth (Terraria-like).
    EntitiesSmooth,
    /// Everything on whole world pixels.
    All,
}

/// How pieces and ships look while turning (setting `look.rotation`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Turn {
    /// Today's turned textures (the graphics card turns the picture; its pixels turn with it).
    #[default]
    Smooth,
    /// Each pixel moved to its nearest grid spot (crisp, but edges jaggy).
    PixelLocked,
    /// RotSprite: scaled up ×8 with an edge-aware rule, turned, scaled back down (cleaner edges, costs time).
    RotSprite,
}

/// How the camera moves (setting `look.camera`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CameraSnap {
    /// Today: the camera moves in whole SCREEN pixels (smooth at every zoom).
    #[default]
    Smooth,
    /// The camera moves in whole WORLD pixels (no shimmer when things are snapped; steps of `zoom` screen pixels).
    WholePixels,
}

/// What kind of thing is being placed: each snap choice treats kinds differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A player (ours, others) on foot.
    Player,
    /// A player riding a ship: today drawn exactly where the server says (unlike a walker), turned with the ship.
    Rider,
    /// A falling piece or a ship; `level` = drawn unturned (today rounds those, see [`Snap::Today`]).
    Piece { level: bool },
    /// A flying pixel particle.
    Particle,
    /// A water surface column (waves).
    Water,
}

/// The whole look: the four settings, read once a frame (`apps/mq_client/src/look_view.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub snap: Snap,
    pub turn: Turn,
    pub camera: CameraSnap,
    /// 0 = any angle; n = angles stepped to n per turn ("rot styled" can also mean stepped angles).
    pub rotation_steps: u32,
}

/// Angles closer to level than this (radians) count as level: today's piece drawing rounds those (`world_view.rs`).
pub const LEVEL_RAD: f64 = 0.01;

/// The pixel styles turn a COPY of the picture, cached per angle step. With `look.rotation_steps` at 0 (any angle)
/// they still step the angle, to this many steps a turn (1°), so a slowly turning piece reuses its pictures. WHY 1°:
/// on a picture under 60 px across, 1° moves its corner pixels by under 1 px, so the step can't be seen.
pub const PIXEL_TURN_STEPS: u32 = 360;

/// How to snap one coordinate pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    Exact,
    Floor,
    Round,
}

/// Which rule a snap choice uses for a kind (the table behind [`Look::place`]).
fn rule(snap: Snap, kind: Kind) -> Rule {
    use Kind::*;
    match (snap, kind) {
        (Snap::Today, Player) => Rule::Floor,
        (Snap::Today, Piece { level: true }) => Rule::Round,
        (Snap::Today, _) => Rule::Exact,
        (Snap::Off, _) => Rule::Exact,
        (Snap::EntitiesSmooth, Particle | Water) => Rule::Round,
        (Snap::EntitiesSmooth, _) => Rule::Exact,
        // WHY floor for the player: today's drawing floors it, so switching between Today and All never moves it.
        (Snap::All, Player) => Rule::Floor,
        // A rider sits on a ship, so it snaps the way the ship does.
        (Snap::All, _) => Rule::Round,
    }
}

impl Look {
    /// The look from the four settings' words (`look.snap`, `look.rotation`, `look.camera`, `look.rotation_steps`).
    /// An unknown word gives that switch's default.
    pub fn from_words(snap: &str, rotation: &str, camera: &str, steps: i64) -> Look {
        Look {
            snap: match snap {
                "off" => Snap::Off,
                "entities_smooth" => Snap::EntitiesSmooth,
                "all" => Snap::All,
                _ => Snap::Today,
            },
            turn: match rotation {
                "pixel_locked" => Turn::PixelLocked,
                "rotsprite" => Turn::RotSprite,
                _ => Turn::Smooth,
            },
            camera: match camera {
                "whole_pixels" => CameraSnap::WholePixels,
                _ => CameraSnap::Smooth,
            },
            rotation_steps: steps.clamp(0, 3600) as u32,
        }
    }

    /// Where to draw a thing of `kind` whose top-left is world pixel (x, y): the same point, or snapped to the
    /// world-pixel grid, as the snap choice says for that kind. World pixels in, world pixels out.
    pub fn place(&self, x: f64, y: f64, kind: Kind) -> (f64, f64) {
        match rule(self.snap, kind) {
            Rule::Exact => (x, y),
            Rule::Floor => (x.floor(), y.floor()),
            Rule::Round => (x.round(), y.round()),
        }
    }

    /// The angle to draw (radians, clockwise +): as given, or stepped to `rotation_steps` per turn.
    pub fn rotate(&self, angle: f64) -> f64 {
        step_angle(angle, self.rotation_steps)
    }

    /// The pixel styles' angle step: (step index in 0..steps, steps per turn). Uses `rotation_steps`, or
    /// [`PIXEL_TURN_STEPS`] when that is 0.
    pub fn turn_step(&self, angle: f64) -> (i64, u32) {
        let steps = if self.rotation_steps > 0 {
            self.rotation_steps
        } else {
            PIXEL_TURN_STEPS
        };
        let index = (angle / (TAU / steps as f64)).round() as i64;
        (index.rem_euclid(steps as i64), steps)
    }

    /// Where the camera's centre goes on one axis (world px), for a screen `screen_px` wide (or tall) at `zoom`.
    /// Smooth = today's `ViewCamera::snapped` (whole SCREEN pixels); whole_pixels = whole WORLD pixels. Both add
    /// half a screen pixel on an odd-sized screen, so world pixels land on screen pixels there too.
    pub fn camera(&self, v: f64, zoom: f64, screen_px: u32) -> f64 {
        let nudge = if screen_px % 2 == 1 { 0.5 } else { 0.0 };
        match self.camera {
            CameraSnap::Smooth => ((v * zoom).round() + nudge) / zoom,
            CameraSnap::WholePixels => v.round() + nudge / zoom,
        }
    }

    /// How to draw a piece (or ship) whose middle is world pixel `centre`, `size` pixels big, turned `angle`
    /// (see [`PiecePlace`]). Smooth: today's picture, turned by the graphics card. Pixel styles: a turned copy of
    /// the picture, its size from [`pixel_turn::turned_size`], drawn unturned.
    pub fn place_piece(&self, centre: (f64, f64), size: (i64, i64), angle: f64) -> PiecePlace {
        let (w, h) = (size.0 as f64, size.1 as f64);
        let angle = self.rotate(angle);
        if self.turn == Turn::Smooth {
            let level = angle.abs() < LEVEL_RAD;
            let (left, top) = self.place(
                centre.0 - w / 2.0,
                centre.1 - h / 2.0,
                Kind::Piece { level },
            );
            return PiecePlace {
                angle,
                left,
                top,
                w,
                h,
                step: None,
            };
        }
        let (index, steps) = self.turn_step(angle);
        let stepped = index as f64 * TAU / steps as f64;
        let (tw, th) =
            pixel_turn::turned_size(size.0.max(0) as usize, size.1.max(0) as usize, stepped);
        let (tw, th) = (tw as f64, th as f64);
        let level = index == 0; // the turned copy IS the picture: round it like today's level piece
        let (left, top) = self.place(
            centre.0 - tw / 2.0,
            centre.1 - th / 2.0,
            Kind::Piece { level },
        );
        PiecePlace {
            angle: stepped,
            left,
            top,
            w: tw,
            h: th,
            step: Some((index, steps)),
        }
    }
}

/// How to draw one piece: the picture's top-left and size (world px), its angle, and for the pixel styles the angle
/// step of the turned copy to draw (then the picture is drawn unturned: its pixels are already turned).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiecePlace {
    /// The angle drawn (smooth: the texture's turn; pixel styles: the turned copy's angle, for seats and riders).
    pub angle: f64,
    pub left: f64,
    pub top: f64,
    pub w: f64,
    pub h: f64,
    /// Pixel styles only: (step index, steps per turn) of the turned copy.
    pub step: Option<(i64, u32)>,
}

impl PiecePlace {
    /// The drawn picture's middle (world px).
    pub fn centre(&self) -> (f64, f64) {
        (self.left + self.w / 2.0, self.top + self.h / 2.0)
    }
}

impl Look {
    /// Where things fixed to a piece (a ship's seats and flame) turn about: the drawn picture's middle, so they stay
    /// on it in every look. Except today's look, which drew them about the piece's exact middle (`centre`, unrounded
    /// even when the picture was rounded); kept so the default stays exactly today's.
    pub fn attached_centre(&self, centre: (f64, f64), at: &PiecePlace) -> (f64, f64) {
        if self.snap == Snap::Today && at.step.is_none() {
            centre
        } else {
            at.centre()
        }
    }
}

/// `angle` stepped to `steps` per turn (0 = unchanged).
pub fn step_angle(angle: f64, steps: u32) -> f64 {
    if steps == 0 {
        return angle;
    }
    let step = TAU / steps as f64;
    (angle / step).round() * step
}

/// Fix run 10c: the turn (radians, clockwise +) from angle `from` to angle `to` the short way round, in (−π, π]. A
/// stand-in ship picture made for `from` is drawn turned by this so it sits at the piece's angle `to`
/// (`world_view.rs`). Exactly 0 when both are the same angle.
pub fn shortest_turn(from: f64, to: f64) -> f64 {
    let d = (to - from).rem_euclid(TAU);
    if d > std::f64::consts::PI { d - TAU } else { d }
}

/// A named look the preset key (F7) cycles through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub look: Look,
}

/// The presets, in the order the key cycles them (plan G-0028). Each sets all four switches (steps back to 0, any
/// angle), so a preset is always the same look whatever was mixed by hand before.
pub const PRESETS: [Preset; 4] = [
    Preset {
        name: "Starbound",
        look: Look {
            snap: Snap::Off,
            turn: Turn::Smooth,
            camera: CameraSnap::Smooth,
            rotation_steps: 0,
        },
    },
    Preset {
        name: "Terraria",
        look: Look {
            snap: Snap::EntitiesSmooth,
            turn: Turn::Smooth,
            camera: CameraSnap::WholePixels,
            rotation_steps: 0,
        },
    },
    Preset {
        name: "Pixel-perfect",
        look: Look {
            snap: Snap::All,
            turn: Turn::RotSprite,
            camera: CameraSnap::WholePixels,
            rotation_steps: 0,
        },
    },
    Preset {
        name: "Today",
        look: Look {
            snap: Snap::Today,
            turn: Turn::Smooth,
            camera: CameraSnap::Smooth,
            rotation_steps: 0,
        },
    },
];

/// The preset after the one `now` matches (a hand-mixed look, matching none, starts at the first).
pub fn next_preset(now: &Look) -> Preset {
    match PRESETS.iter().position(|p| p.look == *now) {
        Some(i) => PRESETS[(i + 1) % PRESETS.len()],
        None => PRESETS[0],
    }
}

/// The setting words for a look: (`look.snap`, `look.rotation`, `look.camera`), as [`Look::from_words`] reads them.
pub fn words(look: &Look) -> (&'static str, &'static str, &'static str) {
    let snap = match look.snap {
        Snap::Today => "today",
        Snap::Off => "off",
        Snap::EntitiesSmooth => "entities_smooth",
        Snap::All => "all",
    };
    let turn = match look.turn {
        Turn::Smooth => "smooth",
        Turn::PixelLocked => "pixel_locked",
        Turn::RotSprite => "rotsprite",
    };
    let camera = match look.camera {
        CameraSnap::Smooth => "smooth",
        CameraSnap::WholePixels => "whole_pixels",
    };
    (snap, turn, camera)
}

#[cfg(test)]
mod tests;
