//! # The look in the window: settings, the preset key and turned pictures (visual bench, plan G-0028, I-0140)
//!
//! **What it's for.** The engine-free maths is `sa_client` `look.rs`; this file is the macroquad side:
//! - [`look_from`]: the four Look settings (`sa_settings` `look.rs`) as a [`Look`], read every frame, so an F5 change
//!   shows at once.
//! - [`LookKeys`]: the preset key (F7 by default, `keys.look_preset`): Starbound → Terraria → Pixel-perfect →
//!   Today. It writes the four settings (and saves the settings file, like any F5 window setting), and the preset's
//!   name shows in the middle of the screen for 2 seconds.
//! - [`TurnedCache`]: the pixel styles' turned pictures on the graphics card, one per piece per angle step, so a
//!   piece resting at an angle costs nothing after its first frame.
//!
//! ```text
//!   settings.ron ──look_from──► Look ──► Screen (world_view.rs) ──► every moving thing's place and turn
//!   F7 ──LookKeys──► next preset ──► settings (saved) + 2 s banner
//!   PieceLayer (pixel styles) ──TurnedCache::get(piece, step)──► hit: the texture | miss: pixel_turn ──► texture
//! ```
//!
//! **The cache is bounded** ([`MAX_TURNED`] pictures and [`MAX_TURNED_PX`] pixels on the graphics card, and
//! [`MAX_SOURCES`] source pictures in memory). When it is full the picture used longest ago goes first. WHY those
//! sizes: the bench has a handful of pieces; 256 turned pictures cover every 1° step of a resting or slowly turning
//! piece many times over, and 4 million pixels (16 MB) is small beside the world's own tile pictures.
//!
//! **A new world empties it** ([`TurnedCache::clear`], called by `world_view.rs` `PieceLayer::sync`; fix run 6). Its
//! keys are piece ids, and ids start again in every world, so a kept picture would be drawn for a different piece.

use macroquad::prelude::*;
use sa_client::look::pixel_turn::{self, Sprite};
use sa_client::look::turn_fast; // fix run 10b (E-0048)
use sa_client::look::{Look, Turn, next_preset, words};
use sa_settings::{Settings, Value};
use std::collections::HashMap;
use std::path::Path;

/// The look the settings ask for now.
pub fn look_from(s: &Settings) -> Look {
    Look::from_words(
        s.choice("look.snap"),
        s.choice("look.rotation"),
        s.choice("look.camera"),
        s.int("look.rotation_steps"),
    )
}

/// Everything the F5 Look tab can change (the look, and since fix run 4 the frame-pacing settings; fix run 7 the
/// Performance rows: world thread on/off, ticks waiting, stutter auto-report; M3 run 6a the air pockets), so
/// `main.rs` can tell whether the settings file needs saving after the panel ran.
pub fn window_state(s: &Settings) -> (Look, [bool; 3], [i64; 4], [String; 2], i64, u64) {
    (
        look_from(s),
        [
            s.bool("display.vsync"),
            s.bool("display.spread_pictures"),
            s.bool("sim.own_thread"),
        ],
        [
            s.int("display.max_fps"),
            s.int("display.smooth_frames"),
            s.int("sim.max_queued_ticks"),
            s.int("dev.uneven_frames_report_s"),
        ],
        [
            s.choice("look.ship_gaps").to_string(),
            s.choice("edit.right_click").to_string(), // background walls (G-0039)
        ],
        s.int("look.air_pocket_px"),                // M3 run 6a (E-0021)
        s.float("look.background_shade").to_bits(), // background walls (G-0039); bits so the tuple stays Eq
    )
}

/// Fix run 4 (E-0011): `look.ship_gaps` is "filled" (ships' rooms backdrop and the underlay under floating pieces).
/// M3 run 6a (E-0021): with `look.air_pocket_px`, how near a floating piece air pockets in the water are drawn as
/// water (0 when the gaps aren't filled).
pub fn gaps_filled(s: &Settings) -> GapLook {
    let filled = s.choice("look.ship_gaps") != "see_through";
    GapLook {
        filled,
        air_pocket_px: if filled {
            s.int("look.air_pocket_px").max(0)
        } else {
            0
        },
    }
}

/// How the window fills the gaps between floating things and the water (`world_view.rs` `PieceLayer::sync`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GapLook {
    /// `look.ship_gaps` = filled: ships' rooms in a dark backdrop and the underlay under floating pieces.
    pub filled: bool,
    /// M3 run 6a (E-0021): air pockets this close to a floating piece are drawn as water (0 = off).
    pub air_pocket_px: i64,
}

/// Write `look` into the four settings (the F5 Look tab and the preset key share this).
pub fn set_look(s: &mut Settings, look: &Look) {
    let (snap, turn, camera) = words(look);
    let _ = s.set("look.snap", Value::Choice(snap.into()));
    let _ = s.set("look.rotation", Value::Choice(turn.into()));
    let _ = s.set("look.camera", Value::Choice(camera.into()));
    let _ = s.set(
        "look.rotation_steps",
        Value::Int(look.rotation_steps as i64),
    );
}

/// The F3 overlay's look line: the four switches, the preset key, and the turned pictures built this frame (the
/// pixel styles' cost: 0 once every piece's angle is cached).
pub fn f3_line(s: &Settings, built: usize) -> String {
    format!(
        "Look: snap {} | turn {} | camera {} | steps {} | {}: presets | turned pictures built {}",
        s.choice("look.snap"),
        s.choice("look.rotation"),
        s.choice("look.camera"),
        s.int("look.rotation_steps"),
        crate::input::label(s, "keys.look_preset"),
        built
    )
}

/// How long a preset's name stays on screen, seconds.
const BANNER_S: f64 = 2.0;

/// The preset key and its banner.
#[derive(Default)]
pub struct LookKeys {
    /// The preset's name and when it was chosen (`get_time`), while it shows.
    banner: Option<(String, f64)>,
}

impl LookKeys {
    /// Once a frame: on the preset key, switch to the next preset, save the settings and show its name.
    pub fn frame(&mut self, s: &mut Settings, path: &Path) {
        if !crate::input::pressed(s, "keys.look_preset") {
            return;
        }
        let preset = next_preset(&look_from(s));
        set_look(s, &preset.look);
        let _ = s.save(path);
        self.banner = Some((format!("Look: {}", preset.name), get_time()));
    }

    /// The preset's name, big, in the middle near the top, for [`BANNER_S`] seconds.
    pub fn draw_banner(&mut self) {
        let Some((text, at)) = &self.banner else {
            return;
        };
        if get_time() - at > BANNER_S {
            self.banner = None;
            return;
        }
        let size = 40.0;
        let dims = measure_text(text, None, size as u16, 1.0);
        let (x, y) = ((screen_width() - dims.width) / 2.0, 120.0);
        draw_rectangle(
            x - 14.0,
            y - dims.offset_y - 10.0,
            dims.width + 28.0,
            dims.height + 20.0,
            Color::new(0.0, 0.0, 0.0, 0.65),
        );
        draw_text(text, x, y, size, WHITE);
    }
}

/// The most turned pictures kept on the graphics card.
pub const MAX_TURNED: usize = 256;
/// The most pixels all turned pictures may hold together (4 million = 16 MB of RGBA).
pub const MAX_TURNED_PX: usize = 4_000_000;
/// The most source pictures (and RotSprite's 8× copies) kept in memory.
pub const MAX_SOURCES: usize = 64;

/// What a turned picture is a turned copy of: a piece (its pixels change with `version`, its colours with the
/// materials file's version).
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct SourceKey {
    pub id: u32,
    pub version: u32,
    pub materials: u32,
    /// Fix run 4 (E-0011): made with a ship's rooms filled in (`look.ship_gaps`).
    pub rooms_filled: bool,
    /// Run 4 (D6): the room water it was made with (`Session::room_water_key`; 0 = none).
    pub water: u64,
}

/// One cached turned picture.
pub struct Turned {
    pub texture: Texture2D,
    pub w: usize,
    pub h: usize,
    last_used: u64,
}

/// A source picture and (for RotSprite) its 8× copy, made once per piece version.
struct Source {
    sprite: Sprite,
    big: Option<Sprite>,
    last_used: u64,
}

/// The pixel styles' turned pictures (see the file header).
#[derive(Default)]
pub struct TurnedCache {
    sources: HashMap<SourceKey, Source>,
    turned: HashMap<(SourceKey, Turn, i64, u32), Turned>,
    /// Pixels in all turned pictures.
    turned_px: usize,
    /// Counts frames, for "used longest ago".
    frame: u64,
    /// Turned pictures built this frame (the F3 line and the speed check can show it).
    pub built_this_frame: usize,
    /// Fix run 10b (E-0048): threads that share a RotSprite turn (`graphics.turn_threads`; 0 or 1 = this thread).
    pub threads: usize,
}

impl TurnedCache {
    /// Drop every turned picture and source picture (a new world: its piece ids mean other pieces; fix run 6).
    pub fn clear(&mut self) {
        self.sources.clear();
        self.turned.clear();
        self.turned_px = 0;
    }

    /// Call once a frame before drawing.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.built_this_frame = 0;
    }

    /// The turned picture of `key` in style `turn` at angle step `(index, steps)`; `make` gives the source picture
    /// the first time this piece version is seen.
    pub fn get(
        &mut self,
        key: SourceKey,
        make: impl FnOnce() -> Sprite,
        turn: Turn,
        (index, steps): (i64, u32),
    ) -> &Turned {
        let frame = self.frame;
        let k = (key, turn, index, steps);
        if !self.turned.contains_key(&k) {
            let angle = index as f64 * std::f64::consts::TAU / steps as f64;
            let t = std::time::Instant::now(); // fix run 10b (E-0048): the turn's own time, for the speed CSV
            let sprite = self.turn_source(key, make, turn, angle);
            let us = t.elapsed().as_micros() as u64;
            crate::speed_log::note_part(crate::speed_log::Part::TurnCpuUs, us);
            self.insert(k, sprite);
        }
        let t = self.turned.get_mut(&k).expect("inserted above");
        t.last_used = frame;
        t
    }

    /// Turn the source picture (made or found) by `angle` in style `turn`.
    fn turn_source(
        &mut self,
        key: SourceKey,
        make: impl FnOnce() -> Sprite,
        turn: Turn,
        angle: f64,
    ) -> Sprite {
        if !self.sources.contains_key(&key) {
            evict_oldest(&mut self.sources, MAX_SOURCES - 1, |s| s.last_used);
            let sprite = make();
            self.sources.insert(
                key,
                Source {
                    sprite,
                    big: None,
                    last_used: 0,
                },
            );
        }
        let src = self.sources.get_mut(&key).expect("inserted above");
        src.last_used = self.frame;
        self.built_this_frame += 1;
        // Fix run 10b (E-0048): `turn_fast` gives exactly `pixel_turn`'s pixels in less time (rows in parallel).
        let threads = self.threads.max(1);
        match turn {
            Turn::RotSprite => {
                let big = src
                    .big
                    .get_or_insert_with(|| turn_fast::upscale8(&src.sprite, threads));
                turn_fast::rotsprite_from_big(big, src.sprite.w, src.sprite.h, angle, threads)
            }
            _ => pixel_turn::rotate_nearest(&src.sprite, angle),
        }
    }

    /// Put a turned picture on the graphics card, first making room under both limits.
    fn insert(&mut self, k: (SourceKey, Turn, i64, u32), sprite: Sprite) {
        let px = sprite.w * sprite.h;
        while !self.turned.is_empty()
            && (self.turned.len() >= MAX_TURNED || self.turned_px + px > MAX_TURNED_PX)
        {
            let Some(old) = oldest(&self.turned, |t| t.last_used) else {
                break;
            };
            if let Some(t) = self.turned.remove(&old) {
                self.turned_px -= t.w * t.h;
            }
        }
        let texture = Texture2D::from_rgba8(
            sprite.w.max(1) as u16,
            sprite.h.max(1) as u16,
            &padded_bytes(&sprite),
        );
        texture.set_filter(FilterMode::Nearest); // crisp: the pixels are already where they belong
        self.turned_px += px;
        let (w, h) = (sprite.w, sprite.h);
        let last_used = self.frame;
        self.turned.insert(
            k,
            Turned {
                texture,
                w,
                h,
                last_used,
            },
        );
    }
}

/// The sprite's bytes; an empty sprite becomes one see-through pixel (a texture can't be 0 × 0).
fn padded_bytes(s: &Sprite) -> Vec<u8> {
    if s.w == 0 || s.h == 0 {
        vec![0; 4]
    } else {
        s.to_bytes()
    }
}

/// The key of the entry used longest ago.
fn oldest<K: Copy, V>(map: &HashMap<K, V>, used: impl Fn(&V) -> u64) -> Option<K> {
    map.iter().min_by_key(|(_, v)| used(v)).map(|(k, _)| *k)
}

/// Remove entries used longest ago until at most `keep` are left.
fn evict_oldest<K: Copy + std::hash::Hash + Eq, V>(
    map: &mut HashMap<K, V>,
    keep: usize,
    used: impl Fn(&V) -> u64,
) {
    while map.len() > keep {
        match oldest(map, &used) {
            Some(k) => {
                map.remove(&k);
            }
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_client::look::PRESETS;
    use sa_settings::spike0_defs;

    #[test]
    fn the_default_settings_are_todays_look() {
        assert_eq!(look_from(&Settings::new(spike0_defs())), Look::default());
    }

    #[test]
    fn every_preset_survives_the_settings() {
        let mut s = Settings::new(spike0_defs());
        for p in PRESETS {
            set_look(&mut s, &p.look);
            assert_eq!(look_from(&s), p.look, "{}", p.name);
        }
    }

    #[test]
    fn the_preset_key_is_f7_and_no_other_key_uses_f7() {
        let s = Settings::new(spike0_defs());
        assert_eq!(s.choice("keys.look_preset"), "F7");
        let others: Vec<&str> = (s.defs().iter())
            .filter(|d| d.category == "Controls" && d.key != "keys.look_preset")
            .filter(|d| s.choice(d.key) == "F7")
            .map(|d| d.key)
            .collect();
        assert!(others.is_empty(), "F7 is also {others:?}");
    }

    #[test]
    fn evicting_keeps_the_most_recently_used() {
        let mut m: HashMap<u32, u64> = (0..10).map(|k| (k, k as u64 * 3)).collect();
        evict_oldest(&mut m, 4, |v| *v);
        let mut left: Vec<u32> = m.keys().copied().collect();
        left.sort();
        assert_eq!(left, [6, 7, 8, 9]);
    }
}
