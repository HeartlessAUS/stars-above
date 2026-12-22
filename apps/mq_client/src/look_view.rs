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
//!
//! **Turns off the window's thread** (fix run 10c, `graphics.turn_async`, on by default): a missing picture is asked
//! of the turn worker (`sa_client` `look/turn_async.rs`) and the piece's newest ready picture is drawn meanwhile, at
//! the piece's CURRENT place and angle (`world_view.rs` turns the stand-in by the small difference), so the window
//! never waits for a turn and a picture never lags behind the piece. The finished picture is swapped in at the start
//! of a later frame (usually the next). The pixels are the same either way: both run `turn_async::turn`.
//!
//! **Spare textures** (fix run 12, `graphics.reuse_piece_pictures`, on): a turned picture leaving the cache (pushed
//! out, or replaced by a picture of the piece's newer pixels) hands its texture to a pool (`texture_pool.rs`); the next
//! turned picture is written into a rested spare instead of a new texture. WHY: in the harbour replays, making a new
//! texture for a finished turn held the window up ~5-7 ms each time (the graphics driver waits). Same pixels.

use crate::texture_pool::{self, TexturePool}; // fix run 12
use macroquad::prelude::*;
use sa_client::look::pixel_turn::Sprite;
use sa_client::look::turn_async::{self, TurnJob, TurnWorker}; // fix run 10c (E-0048/E-0055)
use sa_client::look::{Look, Turn, next_preset, words};
use sa_settings::{Settings, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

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
/// `main.rs` can tell whether the settings file needs saving after the panel ran. Fix run 10c: the last part holds
/// the Performance rows added since (fix run 10b's stutter rule, its number and the turn threads, which weren't
/// saved when changed on the tab, and 10c's off-the-window turns). Fix run 12: its quick pockets and reused piece
/// pictures, the last part.
pub type WindowState = (
    Look,
    [bool; 3],
    [i64; 4],
    [String; 2],
    i64,
    u64,
    (String, i64, i64, bool),
    [bool; 2],
);

/// See [`WindowState`].
pub fn window_state(s: &Settings) -> WindowState {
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
        (
            s.choice("dev.uneven_frames_rule").to_string(),
            s.int("dev.uneven_frames_missed"),
            s.int("graphics.turn_threads"),
            s.bool("graphics.turn_async"), // fix run 10c
        ),
        [
            s.bool("graphics.quick_pockets"),        // fix run 12
            s.bool("graphics.reuse_piece_pictures"), // fix run 12
        ],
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

/// One turned picture's place in the cache: its source, the style and the angle step (index, steps per turn).
pub type TurnKey = (SourceKey, Turn, i64, u32);

/// One cached turned picture.
pub struct Turned {
    pub texture: Texture2D,
    pub w: usize,
    pub h: usize,
    last_used: u64,
    /// Fix run 10c: the angle step (index, steps per turn) it was turned to, so a stand-in (see
    /// [`TurnedCache::get`]) can be drawn at the piece's current angle.
    pub step: (i64, u32),
}

impl Turned {
    /// The angle (radians, clockwise) this picture was turned to.
    pub fn angle(&self) -> f64 {
        self.step.0 as f64 * std::f64::consts::TAU / self.step.1.max(1) as f64
    }

    /// Fix run 12: the part of `texture` holding this picture (its top-left `w` × `h`; with
    /// `graphics.reuse_piece_pictures` the texture may be bigger). Drawing with it shows exactly the old pixels.
    pub fn source(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w as f32, self.h as f32)
    }
}

/// A source picture and (for RotSprite) its 8× copy, made once per piece version. Fix run 10c: shared (`Arc`) so
/// the turn worker can read them while the window goes on.
struct Source {
    sprite: Arc<Sprite>,
    big: Option<Arc<Sprite>>,
    last_used: u64,
}

/// The pixel styles' turned pictures (see the file header).
#[derive(Default)]
pub struct TurnedCache {
    sources: HashMap<SourceKey, Source>,
    turned: HashMap<TurnKey, Turned>,
    /// Pixels in all turned pictures.
    turned_px: usize,
    /// Counts frames, for "used longest ago".
    frame: u64,
    /// Turned pictures built this frame (the F3 line and the speed check can show it).
    pub built_this_frame: usize,
    /// Fix run 10b (E-0048): threads that share a RotSprite turn (`graphics.turn_threads`; 0 or 1 = this thread).
    pub threads: usize,
    /// Fix run 10c (E-0048/E-0055): turn on the helper thread and draw a stand-in meanwhile (`graphics.turn_async`).
    /// Off = the old way: the window turns each picture itself and waits for it.
    pub async_turns: bool,
    /// Fix run 10c: the turn worker (`sa_client` `look/turn_async.rs`), and per piece id the newest picture drawn for
    /// it (the stand-in while its next one turns), and the frame each picture still turning was first asked for.
    worker: TurnWorker<TurnKey>,
    newest: HashMap<u32, TurnKey>,
    asked: HashMap<TurnKey, u64>,
    /// Fix run 12 (`graphics.reuse_piece_pictures`, set by `main.rs` every frame): hand the textures of turned
    /// pictures leaving the cache to `spare` and take the next turned picture's texture from it (`texture_pool.rs`).
    pub reuse_textures: bool,
    spare: TexturePool,
    /// Fix run 12: each piece's source key as last drawn ([`TurnedCache::get`]), so a finished picture of those
    /// pixels can retire the piece's pictures of older pixels ([`TurnedCache::retire_older`]).
    current: HashMap<u32, SourceKey>,
}

impl TurnedCache {
    /// Drop every turned picture and source picture (a new world: its piece ids mean other pieces; fix run 6). Fix
    /// run 10c: pictures still turning for the old world are thrown away when they come back.
    pub fn clear(&mut self) {
        self.sources.clear();
        // Fix run 12: the textures are only graphics-card memory (no pixels that matter), so they stay as spares.
        for (_, t) in std::mem::take(&mut self.turned) {
            self.keep_spare(t.texture);
        }
        self.turned_px = 0;
        self.worker.next_epoch();
        self.newest.clear();
        self.asked.clear();
        self.current.clear(); // fix run 12
    }

    /// Fix run 12: once the frame is drawn, make the textures the next turned pictures will need
    /// (`texture_pool.rs`, only with `graphics.reuse_piece_pictures` on).
    pub fn end_frame(&mut self) {
        if self.reuse_textures {
            self.spare.refill();
        }
    }

    /// Call once a frame before drawing. Fix run 10c: the pictures the worker finished since the last frame go into
    /// the cache now (and the speed CSV notes how many frames late they came and the worker's time).
    /// Fix run 12: call [`TurnedCache::end_frame`] once the frame is drawn.
    pub fn begin_frame(&mut self) {
        use crate::speed_log::{Part, note_part};
        self.frame += 1;
        self.built_this_frame = 0;
        self.spare.next_frame(); // fix run 12: spares rest a few frames before reuse
        let started = std::time::Instant::now(); // the finished pictures' uploads count as turned-copy time too
        for done in self.worker.poll() {
            if let (Some(big), Some(src)) = (done.made_big, self.sources.get_mut(&done.key.0)) {
                src.big.get_or_insert(big);
            }
            if let Some(asked) = self.asked.remove(&done.key) {
                note_part(Part::TurnLateFrames, self.frame.saturating_sub(asked));
            }
            note_part(Part::TurnWorkerUs, done.us);
            if !self.turned.contains_key(&done.key) {
                let step = (done.key.2, done.key.3);
                self.insert(done.key, done.sprite, step);
            }
        }
        note_part(Part::TurnedUs, started.elapsed().as_micros() as u64);
    }

    /// The turned picture of `key` in style `turn` at angle step `(index, steps)`; `make` gives the source picture
    /// the first time this piece version is seen. The flag says whether it is a **stand-in** (fix run 10c): with
    /// `async_turns` on, a picture not made yet is asked of the turn worker, and meanwhile the piece's newest ready
    /// picture comes back (the caller draws it at the piece's current place and angle). A piece with no picture yet
    /// (its first frame) is turned here, as before.
    pub fn get(
        &mut self,
        key: SourceKey,
        make: impl FnOnce() -> Sprite,
        turn: Turn,
        (index, steps): (i64, u32),
    ) -> (&Turned, bool) {
        let frame = self.frame;
        let k = (key, turn, index, steps);
        self.current.insert(key.id, key); // fix run 12: the piece's pixels as drawn now
        let mut shown = k;
        if !self.turned.contains_key(&k) {
            let angle = index as f64 * std::f64::consts::TAU / steps as f64;
            let job = self.job(k, make, angle);
            match self.stand_in(key.id) {
                Some(old) if self.worker.submit(job.clone()) => {
                    self.asked.entry(k).or_insert(frame);
                    shown = old;
                }
                _ => self.turn_here(k, &job),
            }
        }
        if shown == k {
            self.newest.insert(key.id, k);
        }
        let t = self.turned.get_mut(&shown).expect("inserted above");
        t.last_used = frame;
        (t, shown != k)
    }

    /// Fix run 10c: piece `id`'s newest picture still in the cache, when turns run on the worker.
    fn stand_in(&self, id: u32) -> Option<TurnKey> {
        let old = *self.newest.get(&id)?;
        (self.async_turns && self.turned.contains_key(&old)).then_some(old)
    }

    /// The job that turns `k`'s source picture (made now with `make` if this piece version is new) by `angle`.
    fn job(&mut self, k: TurnKey, make: impl FnOnce() -> Sprite, angle: f64) -> TurnJob<TurnKey> {
        let key = k.0;
        if !self.sources.contains_key(&key) {
            evict_oldest(&mut self.sources, MAX_SOURCES - 1, |s| s.last_used);
            let sprite = Arc::new(make());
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
        TurnJob {
            key: k,
            group: key.id,
            source: src.sprite.clone(),
            big: src.big.clone(),
            style: k.1,
            angle,
            threads: self.threads.max(1),
        }
    }

    /// Turn `job` on this thread and put it in the cache (the old wait; a piece's first picture).
    fn turn_here(&mut self, k: TurnKey, job: &TurnJob<TurnKey>) {
        self.built_this_frame += 1;
        // Fix run 10b (E-0048): `turn_fast` gives exactly `pixel_turn`'s pixels in less time (rows in parallel); fix
        // run 10c: through `turn_async::turn`, the same function the worker runs.
        let done = turn_async::turn(job, self.worker.epoch());
        crate::speed_log::note_part(crate::speed_log::Part::TurnCpuUs, done.us);
        if let (Some(big), Some(src)) = (done.made_big, self.sources.get_mut(&k.0)) {
            src.big.get_or_insert(big);
        }
        self.insert(k, done.sprite, (k.2, k.3));
    }

    /// Put a turned picture on the graphics card, first making room under both limits.
    fn insert(&mut self, k: TurnKey, sprite: Sprite, step: (i64, u32)) {
        self.retire_older(k); // fix run 12
        let px = sprite.w * sprite.h;
        while !self.turned.is_empty()
            && (self.turned.len() >= MAX_TURNED || self.turned_px + px > MAX_TURNED_PX)
        {
            let Some(old) = oldest(&self.turned, |t| t.last_used) else {
                break;
            };
            if let Some(t) = self.turned.remove(&old) {
                self.turned_px -= t.w * t.h;
                self.keep_spare(t.texture); // fix run 12
            }
        }
        let texture = self.texture_for(&sprite); // fix run 12: a spare one of the same size, or a new one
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
                step,
            },
        );
    }

    /// Fix run 12 (`graphics.reuse_piece_pictures`): when `k` is a picture of its piece's pixels as drawn now, the
    /// piece's pictures of OLDER pixels (an earlier version or room water) leave the cache and their textures go to
    /// the spare pool, ready for the next turned pictures (a flooding boat makes a new set every tick). The piece's
    /// stand-in (`newest`) stays until a later picture replaces it. WHY: the cache only pushes pictures out when it is
    /// full, so without this nearly every turned picture got a brand-new texture, and each one held the window up.
    /// Nothing drawn changes: a retired picture only comes back if its exact pixels come back, and then it is turned
    /// again (with turns off the window, the stand-in shows meanwhile, as for any new picture).
    fn retire_older(&mut self, k: TurnKey) {
        let id = k.0.id;
        if !self.reuse_textures || self.current.get(&id) != Some(&k.0) {
            return;
        }
        let keep = self.newest.get(&id).copied();
        let older: Vec<TurnKey> = (self.turned.keys())
            .filter(|o| o.0.id == id && o.0 != k.0 && Some(**o) != keep)
            .copied()
            .collect();
        for o in older {
            if let Some(t) = self.turned.remove(&o) {
                self.turned_px -= t.w * t.h;
                self.keep_spare(t.texture);
            }
        }
    }

    /// Fix run 12: hand `texture` (a turned picture just leaving the cache) to the spare pool while the setting is on
    /// (it rests there a few frames before reuse: `texture_pool.rs`); otherwise let it go.
    fn keep_spare(&mut self, texture: Texture2D) {
        if self.reuse_textures {
            self.spare.give(texture);
        }
    }

    /// Fix run 12: a texture holding `sprite`'s pixels in its top-left corner (drawn with [`Turned::source`]). With
    /// `graphics.reuse_piece_pictures` on: a rested spare it fits in, else a new one with room to spare
    /// (`texture_pool.rs`). Off: a new texture of exactly its size, as before. Same pixels either way.
    fn texture_for(&mut self, sprite: &Sprite) -> Texture2D {
        use crate::speed_log::{Part, note_part};
        let (w, h) = (sprite.w.max(1) as u16, sprite.h.max(1) as u16);
        let bytes = padded_bytes(sprite);
        if !self.reuse_textures {
            note_part(Part::TurnedTexturesNew, 1);
            let texture = Texture2D::from_rgba8(w, h, &bytes);
            texture.set_filter(FilterMode::Nearest); // crisp: the pixels are already where they belong
            return texture;
        }
        let (texture, new) = self.spare.take_or_make(w, h);
        let part = if new {
            Part::TurnedTexturesNew
        } else {
            Part::TurnedTexturesReused
        };
        note_part(part, 1);
        texture_pool::fill_corner(&texture, &bytes, w, h);
        texture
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
