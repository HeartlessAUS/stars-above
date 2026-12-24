//! Drawing the planet: render tiles (512×512 pictures), our player, and the dig/place cursor.
//!
//! - On a new world (or after `data/materials.ron` was reloaded, I-0054) every tile picture is built. After that only changed **chunks** (64×64) are redrawn into
//!   their tile with `update_part`, so digging costs a few small uploads, not whole tiles. **Spike 1 M0 (D1,
//!   I-0074):** at most `graphics.chunk_pictures_per_frame` chunks a frame, nearest the camera first, none starved
//!   (`sa_client::picture_queue`): a big sand fall no longer spends a whole frame repainting the planet.
//! - **Wrap:** each tile is drawn at its copy nearest the camera; the player and cursor likewise.
//! - Positions are floored to whole world pixels before drawing, so sprites sit on the pixel grid. Since the visual
//!   bench (G-0028) every moving thing goes through [`Screen::place`] and the look (`sa_client` `look.rs`): the
//!   default is exactly that rule; F5 → Look and F7 try the other looks.
//! - With the F3 overlay on, the chunks the sand simulation is working on are outlined ([`draw_active_chunks`]).
//! - With the F6 support view on (M4 slice 1), [`SupportLayer`] tints every block by what holds it up: one picture
//!   of the whole planet, one pixel per block, stretched over the world at each copy near the camera (so the wrap
//!   seam needs nothing special), plus grey dots on blocks too weak to count; [`draw_support_legend`] explains the
//!   colours in one line.
//! - Falling pieces (M4 slice 2): [`PieceLayer`] keeps one small picture per piece and draws it turned to the piece's
//!   angle, at the copy nearest the camera. With F5 "show colliders" on, [`draw_colliders`] outlines what the
//!   physics engine sees: piece rectangles, terrain blocks and the seam window's line.
//! - Other players (M7 step C): [`draw_others`] draws them in another suit colour with a `P1` tag, blended between
//!   the positions the server sent.
//! - The sky's stored chunks (Spike 1 bridge K7): changed ones come through the same picture queue; each gets a small
//!   picture of its own in [`WorldView::sky`] (`sky_view.rs`), drawn by `main.rs` after the placeholder planet.

use crate::debug_panel::Tools;
use crate::look_view::{GapLook, SourceKey, Turned, TurnedCache};
use crate::sky_view::SkyLayer;
use crate::texture_pool::{self, TexturePool}; // fix run 12
use macroquad::prelude::*;
use sa_client::camera::ViewCamera;
use sa_client::look::air_pocket; // M3 run 6a (E-0021)
use sa_client::look::picture_stamp::PictureStamp;
use sa_client::look::pixel_turn::Sprite;
use sa_client::look::underlay;
use sa_client::look::{Kind, Look, PiecePlace};
use sa_client::picture_queue::PictureQueue;
use sa_client::session::{ClientPiece, Session};
use sa_client::support_view::{Shade, SupportView};
use sa_client::view::{
    TILE_PX, chunk_in_tile, chunk_rgba_shaded, piece_rgba, shortest, tile_copy_x, tile_counts,
    tile_rgba_shaded,
};
use sa_net::{PlaceTool, RemoveTool};
use sa_server::{DIG_RADIUS_PX, PLAYER_H, PLAYER_W};
use sa_world::{BLOCK_PX, CHUNK_PX, Material};

/// One render tile on the graphics card.
struct TileTex {
    tx: i64,
    ty: i64,
    texture: Texture2D,
}

/// The tile pictures, and which world they show.
#[derive(Default)]
pub struct WorldView {
    tiles: Vec<TileTex>,
    built_generation: u32,
    /// The materials version the pictures were drawn with (a reload of materials.ron redraws them all).
    built_materials: u32,
    /// Changed chunks waiting for their picture (Spike 1 M0, D1: at most the budget a frame, nearest first).
    pub queue: PictureQueue,
    /// Spike 1 bridge K7: the sky's stored chunks, a small picture each (`sky_view.rs`), fed by the same queue.
    pub sky: SkyLayer,
    /// Background walls (G-0039): how bright back walls are drawn (setting `look.background_shade`, set by `main.rs`
    /// every frame) and the value the pictures were built with (a change rebuilds them all).
    pub back_shade: f64,
    built_back_shade: f64,
}

/// A changed chunk that has waited this many frames is rebuilt before nearer ones (Spike 1 M0, D1). WHY half a second:
/// long enough that near chunks stay live during a big fall, short enough that a far chunk never visibly freezes.
const STARVE_FRAMES: u32 = 30;

/// Camera maths shared by everything drawn in world pixels (y down). Since the visual bench (G-0028) it also carries
/// the window's [`Look`]: [`Screen::place`] is the one "put a moving thing on screen" step, and the camera's own
/// snapping follows `look.camera`.
pub struct Screen {
    cam_x: f64,
    cam_y: f64,
    zoom: f64,
    width: f64,
    sw: f32,
    sh: f32,
    look: Look,
}

impl Screen {
    /// Today's screen (the default look). Used for the pointer's world position; drawing uses [`Screen::with_look`].
    pub fn new(cam: &ViewCamera, world_width: f64) -> Screen {
        Screen::with_look(cam, world_width, Look::default())
    }

    /// The screen for drawing with `look`: the camera snapped as `look.camera` says (the default is today's whole
    /// SCREEN pixels, `ViewCamera::snapped`).
    pub fn with_look(cam: &ViewCamera, world_width: f64, look: Look) -> Screen {
        let (sw, sh) = (screen_width(), screen_height());
        Screen {
            cam_x: look.camera(cam.wrapped_x(world_width), cam.zoom(), sw as u32),
            cam_y: look.camera(cam.y, cam.zoom(), sh as u32),
            zoom: cam.zoom(),
            width: world_width,
            sw,
            sh,
            look,
        }
    }

    /// The look this screen draws with.
    pub fn look(&self) -> &Look {
        &self.look
    }

    /// Visual bench (G-0028): a moving thing of `kind` whose top-left is world pixel (wx, wy), snapped as the look
    /// says, → screen position (the copy nearest the camera, like [`Screen::at`]).
    pub fn place(&self, wx: f64, wy: f64, kind: Kind) -> (f32, f32) {
        let (x, y) = self.look.place(wx, wy, kind);
        self.at(x, y)
    }

    /// World pixel → screen position, using the copy of x nearest the camera.
    pub fn at(&self, wx: f64, wy: f64) -> (f32, f32) {
        let near_x = self.cam_x + shortest(self.cam_x, wx, self.width);
        (
            ((near_x - self.cam_x) * self.zoom + self.sw as f64 / 2.0) as f32,
            ((wy - self.cam_y) * self.zoom + self.sh as f64 / 2.0) as f32,
        )
    }

    /// World pixel → screen position, x taken as given (already the copy we want).
    pub fn at_exact(&self, wx: f64, wy: f64) -> (f32, f32) {
        (
            ((wx - self.cam_x) * self.zoom + self.sw as f64 / 2.0) as f32,
            ((wy - self.cam_y) * self.zoom + self.sh as f64 / 2.0) as f32,
        )
    }

    /// Screen position → world pixel (x not wrapped; the server wraps).
    pub fn world_at(&self, sx: f32, sy: f32) -> (f64, f64) {
        (
            self.cam_x + (sx - self.sw / 2.0) as f64 / self.zoom,
            self.cam_y + (sy - self.sh / 2.0) as f64 / self.zoom,
        )
    }

    /// Length in world pixels → screen pixels.
    pub fn len(&self, world_px: f64) -> f32 {
        (world_px * self.zoom) as f32
    }
}

/// Fix run 8 (E-0039): one floating piece's underlay as cached: its texture, the key it was made from, its top-left
/// world pixel and the part of the texture in use (w, h; the texture only grows, see [`upload_grow`]).
type UnderlayPicture = (Texture2D, UnderlayKey, (i64, i64), (u16, u16));

/// Fix run 8 (E-0044): where to draw a picture whose exact screen corners are (`x0`, `y0`) top-left and (`x1`, `y1`)
/// bottom-right: both corners rounded to whole screen pixels, as `(x, y, size)`. WHY: zoomed out, a 512 px tile is
/// e.g. 163.84 screen px wide; rounding only the corner and keeping the fractional width leaves a 1-pixel gap between
/// neighbours on some columns, and the dark backdrop showed through as grid lines in the sky. Callers pass the far
/// corner worked out the SAME way as the neighbour's near corner (not `x0 + width`, which differs by float error), so
/// a picture's right edge is exactly its neighbour's left edge.
pub fn snapped(x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32, Vec2) {
    let (x0, y0) = (x0.round(), y0.round());
    (x0, y0, vec2(x1.round() - x0, y1.round() - y0))
}

impl WorldView {
    /// Bring the pictures up to date with the session's copy of the world: every changed chunk joins the queue, and
    /// at most `budget` of them are rebuilt this frame, nearest the camera (`cam`, world pixels) first, with any that
    /// waited [`STARVE_FRAMES`] going first (Spike 1 M0, D1; setting `graphics.chunk_pictures_per_frame`).
    pub fn sync(&mut self, session: &mut Session, budget: usize, cam: (f64, f64)) {
        // Redraw everything for a new world, or when the materials were reloaded (colours may have changed).
        if self.tiles.is_empty()
            || self.built_generation != session.generation
            || self.built_materials != session.materials_version
            || self.built_back_shade != self.back_shade
        {
            let (across, down) = tile_counts(&session.world);
            let shade = self.back_shade;
            self.tiles = (0..down)
                .flat_map(|ty| (0..across).map(move |tx| (tx, ty)))
                .map(|(tx, ty)| {
                    let t = Texture2D::from_rgba8(
                        TILE_PX as u16,
                        TILE_PX as u16,
                        &tile_rgba_shaded(
                            &session.world,
                            &session.surface,
                            &session.materials,
                            (tx, ty),
                            shade,
                        ),
                    );
                    t.set_filter(FilterMode::Nearest); // crisp pixels, no blur
                    TileTex { tx, ty, texture: t }
                })
                .collect();
            self.built_generation = session.generation;
            self.built_materials = session.materials_version;
            self.built_back_shade = self.back_shade;
            self.sky.rebuild_all(session); // Spike 1 bridge K7
            session.take_redraw();
            self.queue.clear();
            return;
        }
        let across = tile_counts(&session.world).0;
        self.queue.add(session.take_redraw());
        let camera = (cam.0 / CHUNK_PX as f64, cam.1 / CHUNK_PX as f64);
        let chunks_x = session.world.size().chunks_x as i64;
        for (cx, cy) in self
            .queue
            .take(budget.max(1), STARVE_FRAMES, camera, chunks_x)
        {
            if cy < 0 {
                self.sky.update(session, cx, cy); // a sky chunk: its own picture (Spike 1 bridge K7)
                continue;
            }
            let (tx, ty, ox, oy) = chunk_in_tile(cx, cy);
            let image = Image {
                bytes: chunk_rgba_shaded(
                    &session.world,
                    &session.surface,
                    &session.materials,
                    (cx, cy),
                    self.back_shade,
                ),
                width: CHUNK_PX as u16,
                height: CHUNK_PX as u16,
            };
            if let Some(t) = self.tiles.get((ty * across + tx) as usize) {
                t.texture.update_part(
                    &image,
                    ox as i32,
                    oy as i32,
                    CHUNK_PX as i32,
                    CHUNK_PX as i32,
                );
            }
        }
    }

    /// Draw every tile that's on screen.
    pub fn draw(&self, screen: &Screen) {
        let size = screen.len(TILE_PX as f64);
        for tile in &self.tiles {
            let left = tile_copy_x(tile.tx, screen.cam_x, screen.width);
            let (x, y) = screen.at_exact(left, (tile.ty * TILE_PX) as f64);
            if x > screen.sw || y > screen.sh || x + size < 0.0 || y + size < 0.0 {
                continue;
            }
            // Fix run 8 (E-0044): both corners on whole pixels, the far one worked out as the next tile's near one,
            // so neighbouring tiles meet with no gap.
            let (x1, y1) = screen.at_exact(left + TILE_PX as f64, ((tile.ty + 1) * TILE_PX) as f64);
            let (x, y, size) = snapped(x, y, x1, y1);
            let params = DrawTextureParams {
                dest_size: Some(size),
                ..Default::default()
            };
            draw_texture_ex(&tile.texture, x, y, WHITE, params);
        }
    }
}

/// Our player: a placeholder pixel character (boots, suit, helmet with a visor on the facing side). Fix run 15
/// (E-0085/E-0086, `look.swim_gap`): under water, the air box the body has made in the newest tick is first drawn as
/// the water round it, so a figure drawn blended a tick behind never shows an air gap at its feet or front.
pub fn draw_player(screen: &Screen, session: &Session, swim_gap: bool) {
    if crate::ship_view::draw_rider(screen, session) {
        return; // M5: riding, drawn in the seat and tilted with the ship (`ship_view.rs`)
    }
    if swim_gap {
        let me = session.me();
        draw_swim_gap(screen, session, (me.x.floor() as i64, me.y.floor() as i64));
    }
    let (x, y) = session.player_draw_pos();
    draw_figure(screen, (x, y), session.me().facing, SUIT);
}

/// Fix run 15 (E-0085/E-0086): paint the air pixels of the body box with its top-left world pixel at `corner` that
/// have water both sides of their row as that water (`sa_client` `look/swim_gap.rs`; drawing only).
fn draw_swim_gap(screen: &Screen, session: &Session, corner: (i64, i64)) {
    let gap =
        sa_client::look::swim_gap::swim_gap(&session.world, &session.materials, corner, |x, y| {
            world_colour(session, x, y)
        });
    let px = screen.len(1.0).max(1.0);
    for (x, y, [r, g, b]) in gap {
        let (sx, sy) = screen.place(x as f64, y as f64, Kind::Water); // on the world's own pixel grid
        draw_rectangle(sx, sy, px, px, Color::from_rgba(r, g, b, 255));
    }
}

/// Fix run 22 (`look.sand_gap`): the grains fast bodies cleared this tick, painted until the bodies are drawn over them
/// (`sa_client` `session/swept.rs`). Drawn before the bodies.
pub fn draw_swept_grains(screen: &Screen, session: &Session) {
    let px = screen.len(1.0).max(1.0);
    for ((x, y), [r, g, b]) in session.swept_grains() {
        let (sx, sy) = screen.at(x as f64, y as f64); // on the world's own pixel grid
        draw_rectangle(sx, sy, px, px, Color::from_rgba(r, g, b, 255));
    }
}

/// Our suit's colour, and everyone else's (M7: other players are a different colour, with their `P1` tag).
pub(crate) const SUIT: Color = Color::new(96.0 / 255.0, 120.0 / 255.0, 160.0 / 255.0, 1.0);
const OTHER_SUIT: Color = Color::new(196.0 / 255.0, 120.0 / 255.0, 64.0 / 255.0, 1.0);

/// Every other player (M7 step C): the same figure in another colour, blended between the positions the server
/// sent (`Session::others_draw`), with its tag (`P1`) above its head. One riding a ship (M5, `PlayerState::riding`)
/// is drawn in the seat, tilted with the ship (`ship_view.rs`), not as an upright box (the M5 + M7 merge). Fix run 15
/// (`look.swim_gap`): a swimmer's air box drawn as water first, as for our player.
pub fn draw_others(screen: &Screen, session: &Session, swim_gap: bool) {
    let riding: std::collections::HashMap<u32, Option<u32>> = (session.all_players().iter())
        .map(|p| (p.id, p.riding))
        .collect();
    if swim_gap {
        let me = session.me().id;
        for p in session
            .all_players()
            .iter()
            .filter(|p| p.id != me && p.riding.is_none())
        {
            draw_swim_gap(screen, session, (p.x.floor() as i64, p.y.floor() as i64));
        }
    }
    for (id, x, y, facing) in session.others_draw() {
        let ship = riding.get(&id).copied().flatten();
        if !crate::ship_view::draw_other_rider(screen, session, ship, (x, y), facing, OTHER_SUIT) {
            draw_figure(screen, (x, y), facing, OTHER_SUIT);
        }
        let tag = format!("P{id}");
        let w = measure_text(&tag, None, 18, 1.0).width;
        let (sx, sy) = screen.at(x + PLAYER_W as f64 / 2.0, y);
        draw_rectangle(
            sx - w / 2.0 - 3.0,
            sy - 20.0,
            w + 6.0,
            16.0,
            Color::new(0.0, 0.0, 0.0, 0.5),
        );
        draw_text(&tag, sx - w / 2.0, sy - 7.0, 18.0, WHITE);
    }
}

/// A player's figure with its top-left at world pixel (x, y), facing right (≥ 0) or left, in this suit colour. Placed
/// through [`Screen::place`] (visual bench): today on whole pixels (floored), smooth with `look.snap` off.
fn draw_figure(screen: &Screen, (x, y): (f64, f64), facing: i8, suit: Color) {
    let (x, y) = screen.look().place(x, y, Kind::Player);
    let px = |dx: f64, dy: f64, w: f64, h: f64, c: Color| {
        let (sx, sy) = screen.at(x + dx, y + dy);
        draw_rectangle(sx, sy, screen.len(w), screen.len(h), c);
    };
    let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
    px(0.0, 0.0, w, h, Color::from_rgba(28, 30, 40, 255)); // outline
    px(1.0, 7.0, w - 2.0, 9.0, suit); // suit
    px(
        1.0,
        16.0,
        w - 2.0,
        h - 17.0,
        Color::from_rgba(60, 62, 78, 255),
    ); // legs and boots
    px(2.0, 1.0, w - 4.0, 6.0, Color::from_rgba(210, 214, 224, 255)); // helmet
    let visor_x = if facing >= 0 { w - 5.0 } else { 2.0 };
    px(visor_x, 2.0, 3.0, 3.0, Color::from_rgba(70, 190, 220, 255)); // visor
}

/// Outline the chunks the sand and water simulation will work on next tick (F3 overlay): a still world shows none.
pub fn draw_active_chunks(screen: &Screen, session: &Session) {
    let size = screen.len(CHUNK_PX as f64);
    for (cx, cy) in session.active_chunks() {
        let (x, y) = screen.at((cx * CHUNK_PX) as f64, (cy * CHUNK_PX) as f64);
        if x > screen.sw || y > screen.sh || x + size < 0.0 || y + size < 0.0 {
            continue;
        }
        draw_rectangle_lines(x, y, size, size, 1.0, Color::new(1.0, 0.85, 0.2, 0.7));
    }
}

/// M3 run 6a (E-0021): one floating piece's air-pocket picture. Fix run 12 (`graphics.quick_pockets`): a struct, with
/// the part of its (grow-only) texture in use and what it was made from, so an unchanged tick keeps it.
struct PocketPicture {
    /// The picture (None: none made yet, or none kept).
    texture: Option<Texture2D>,
    /// The part of `texture` this tick's pockets fill (w, h; (0, 0) = no pocket to draw).
    size: (u16, u16),
    /// The tick it was made (or last checked) for, and its top-left world pixel.
    tick: u64,
    at: (i64, i64),
    /// Fix run 12: what the quick search read (None when made the old way).
    input: Option<air_pocket::PocketInput>,
}

/// Falling pieces' pictures on the graphics card (M4 slice 2): one small see-through texture per piece, made once
/// when the piece appears ([`sa_client::view::piece_rgba`]) and dropped when it goes. Visual bench (G-0028): with
/// `look.rotation` pixel_locked or rotsprite, a turned piece is drawn from a turned copy instead ([`TurnedCache`]).
///
/// Fix run 4 (E-0011, `look.ship_gaps` = filled): a ship's room pixels (its holds and cabin, which the world keeps
/// dry) are painted in a dark backdrop in its picture, and a piece floating in water gets an underlay: the world
/// pixels the server counts as the piece, drawn under its picture (`sa_client` `look/underlay.rs`), so no sky or
/// cave colour shows between the hull and the water.
#[derive(Default)]
pub struct PieceLayer {
    /// By piece id: the picture, the piece's `version` it was made from, and (run 4, D6) its room water's key
    /// (`Session::room_water_key`: 0 = none).
    textures: std::collections::BTreeMap<u32, (Texture2D, u32, u64)>,
    /// The world, materials version and rooms setting (`look.ship_gaps`) every cached picture here was made for; a
    /// change drops them all. Fix run 6 (E-0019): the world is in it because piece ids start again in every world.
    built: Option<PictureStamp>,
    /// Fix run 4: whether the pictures were made with rooms filled (`look.ship_gaps`), from `built`.
    built_filled: bool,
    /// Fix run 4: each floating piece's underlay, the key it was made from, its top-left world pixel and (fix run 8,
    /// E-0039) the part of its texture in use (w, h): the texture only grows, see [`upload_grow`].
    underlays: std::collections::BTreeMap<u32, UnderlayPicture>,
    /// M3 run 6a (E-0021): each floating piece's air pockets drawn as water (`look/air_pocket.rs`), the tick it was
    /// made for, and its top-left world pixel; and how near a piece pockets count (`look.air_pocket_px`, 0 = off).
    pockets: std::collections::BTreeMap<u32, PocketPicture>,
    pocket_px: i64,
    /// Visual bench: the pixel styles' turned copies, per piece and angle step (bounded, `look_view.rs`).
    pub turned: TurnedCache,
    /// Fix run 12 (E-0048/E-0055, set by `main.rs` every frame): `graphics.quick_pockets` (pockets kept while nothing
    /// they depend on changed, a quicker search, one grow-only texture each) and `graphics.reuse_piece_pictures` (a
    /// piece's new picture written into its old texture when the size is the same). Same pixels either way.
    pub quick_pockets: bool,
    pub reuse_pictures: bool,
    /// Fix run 12: spare textures for air pockets and remade piece pictures (`texture_pool.rs`).
    pool: TexturePool,
}

/// What an underlay was made from: the piece's pixels (version), colours (materials) and its tick pose (bits).
type UnderlayKey = (u32, u32, [u64; 3]);

/// A floating piece gets an underlay only while it moved less than this in the last tick (px, its far corner's
/// travel included). WHY: the underlay sits at the tick's pose (where the world's water is) while the picture is
/// blended between ticks; a fast piece would show the underlay a few pixels behind it. Floating boats, where the
/// gaps show, move well under a pixel a tick.
const UNDERLAY_MAX_MOVE_PX: f64 = 2.0;

impl PieceLayer {
    /// Fix run 12 (E-0048): call once the frame is drawn, just before it is shown: makes the textures the next
    /// pictures will need (`texture_pool.rs`), so no picture has to make one mid-frame. Only with the matching
    /// settings on (with them off the pools are never asked).
    pub fn end_frame(&mut self) {
        if self.quick_pockets || self.reuse_pictures {
            self.pool.refill();
        }
        self.turned.end_frame();
    }

    /// Make pictures for new pieces, drop the ones whose pieces are gone. `gaps.filled` = `look.ship_gaps` is
    /// "filled"; `gaps.air_pocket_px` (M3 run 6a) how near a floating piece air pockets are drawn as water.
    /// A new world, a materials reload or a rooms-setting change drops every cached picture first (the turned copies
    /// too): fix run 6 (E-0019), a new world's piece 1 was drawn with the last world's piece-1 picture, stretched.
    pub fn sync(&mut self, session: &Session, gaps: GapLook) {
        self.pool.next_frame(); // fix run 12: spares rest a few frames before reuse
        let filled = gaps.filled;
        if gaps.air_pocket_px != self.pocket_px {
            self.pockets.clear();
            self.pocket_px = gaps.air_pocket_px;
        }
        let now = PictureStamp::of(session, filled);
        if PictureStamp::must_redraw(self.built, now) {
            self.textures.clear();
            self.underlays.clear();
            self.pockets.clear();
            self.turned.clear();
            self.built = Some(now);
            self.built_filled = filled;
        }
        // Fix run 12 (`graphics.reuse_piece_pictures`): a remade or dropped piece picture's texture goes to the spare
        // pool; a remade picture of the same size takes a rested spare instead of a new texture.
        let (pool, reuse) = (&mut self.pool, self.reuse_pictures);
        self.textures.retain(|id, (t, v, wk)| {
            let keep = (session.pieces.get(id)).is_some_and(|p| p.version == *v)
                && session.room_water_key(*id) == *wk; // run 4 (D6): its room water moved: redraw
            if !keep && reuse {
                pool.give(t.clone());
            }
            keep
        });
        self.underlays
            .retain(|id, _| session.pieces.contains_key(id));
        let (pool, quick) = (&mut self.pool, self.quick_pockets);
        self.pockets.retain(|id, q| {
            let keep = session.pieces.contains_key(id);
            if !keep
                && quick
                && let Some(t) = q.texture.take()
            {
                pool.give(t); // fix run 12: its piece is gone; the texture may serve another pocket
            }
            keep
        });
        for p in session.pieces.values() {
            if self.textures.contains_key(&p.id) || p.w <= 0 || p.h <= 0 {
                continue;
            }
            let started = std::time::Instant::now(); // fix run 10b (E-0048): the remake's time, for the speed CSV
            let bytes = piece_bytes(p, session, filled, true);
            // Fix run 12: the pixels' share of the remake's time.
            crate::speed_log::note_part(
                crate::speed_log::Part::PieceBytesUs,
                started.elapsed().as_micros() as u64,
            );
            // Fix run 10b (E-0048): count the pictures remade, for the agent's speed CSV.
            crate::speed_log::note_part(crate::speed_log::Part::PieceTextures, 1);
            crate::speed_log::note_part(crate::speed_log::Part::PieceTexturePx, (p.w * p.h) as u64);
            let spare = (self.reuse_pictures)
                .then(|| self.pool.take(p.w as u16, p.h as u16, true))
                .flatten();
            let t = picture_texture(spare, p.w as u16, p.h as u16, &bytes);
            let wk = session.room_water_key(p.id);
            self.textures.insert(p.id, (t, p.version, wk));
            let us = started.elapsed().as_micros() as u64;
            crate::speed_log::note_part(crate::speed_log::Part::PieceTextureUs, us);
        }
    }

    /// Fix run 4 (E-0011): draw piece `p`'s underlay if it floats (and moves slowly), making it first if its pixels or
    /// tick pose changed. Drawn on whole world pixels, like the tile pictures the water is in.
    fn draw_underlay(&mut self, screen: &Screen, session: &Session, p: &ClientPiece) {
        if !self.built_filled
            || session.float_info(p.id).is_none()
            || moved_px(session, p) > UNDERLAY_MAX_MOVE_PX
        {
            return;
        }
        let key: UnderlayKey = (
            p.version,
            session.materials_version,
            [
                p.pose.x.to_bits(),
                p.pose.y.to_bits(),
                p.pose.angle.to_bits(),
            ],
        );
        if self
            .underlays
            .get(&p.id)
            .is_none_or(|(_, k, _, _)| *k != key)
        {
            let sprite = piece_sprite(p, session, true, false);
            crate::speed_log::note_part(crate::speed_log::Part::Underlays, 1); // fix run 10b (E-0048)
            let u = underlay::build(&sprite, |_, _| false, (p.pose.x, p.pose.y), p.pose.angle);
            let (w, h) = (u.sprite.w.max(1) as u16, u.sprite.h.max(1) as u16);
            let old = self.underlays.remove(&p.id).map(|(t, _, _, _)| t);
            let t = upload_grow(old, w, h, u.sprite.to_bytes());
            self.underlays
                .insert(p.id, (t, key, (u.left, u.top), (w, h)));
        }
        let Some((t, _, (left, top), (w, h))) = self.underlays.get(&p.id) else {
            return;
        };
        let (sx, sy) = screen.at(*left as f64, *top as f64);
        // Fix run 8 (E-0039): only the top-left w × h of the (grow-only) texture is this tick's underlay.
        let params = DrawTextureParams {
            dest_size: Some(vec2(screen.len(*w as f64), screen.len(*h as f64))),
            source: Some(Rect::new(0.0, 0.0, *w as f32, *h as f32)),
            ..Default::default()
        };
        draw_texture_ex(t, sx.round(), sy.round(), WHITE, params);
    }

    /// M3 run 6a (E-0021): draw piece `p`'s air pockets as water (`look/air_pocket.rs`) if it floats and pockets are
    /// on, remaking them once a tick (the water refills tick by tick). Drawn before every piece, so underlays and
    /// pictures lie on top. Fix run 12 (`graphics.quick_pockets`): kept as they are when nothing they depend on
    /// changed, else the quicker search into the piece's grow-only texture ([`quick_pocket`]).
    fn draw_pockets(&mut self, screen: &Screen, session: &Session, p: &ClientPiece) {
        let Some(info) = session.float_info(p.id).filter(|_| self.pocket_px > 0) else {
            return;
        };
        let Some(server) = session.server_pieces().get(&p.id) else {
            return;
        };
        let tick = session.tick_count();
        if self.pockets.get(&p.id).is_none_or(|q| q.tick != tick) {
            let zone = air_pocket::Zone::around(server.bounds(), self.pocket_px);
            let old = self.pockets.remove(&p.id);
            let mut made = if self.quick_pockets {
                quick_pocket(session, zone, info.waterline, old, &mut self.pool)
            } else {
                slow_pocket(session, zone, info.waterline)
            };
            made.tick = tick;
            self.pockets.insert(p.id, made);
        }
        let Some(PocketPicture {
            texture: Some(t),
            size: (w, h),
            at: (left, top),
            ..
        }) = self.pockets.get(&p.id)
        else {
            return;
        };
        if *w == 0 || *h == 0 {
            return;
        }
        let (sx, sy) = screen.at(*left as f64, *top as f64);
        // Fix run 12: only the top-left w × h of a (grow-only) texture is this tick's picture; the old way's texture
        // is exactly w × h, so the source is the whole of it, as before.
        let params = DrawTextureParams {
            dest_size: Some(vec2(screen.len(*w as f64), screen.len(*h as f64))),
            source: Some(Rect::new(0.0, 0.0, *w as f32, *h as f32)),
            ..Default::default()
        };
        draw_texture_ex(t, sx.round(), sy.round(), WHITE, params);
    }

    /// Draw every piece at its (blended) pose, turned about its centre. WHY snap unturned pieces: a resting piece's
    /// centre can sit a fraction of a pixel off the grid; the server's footprint rounds to whole pixels, so drawing
    /// it rounded too keeps the picture exactly where sand and players feel it. Visual bench (G-0028): where it goes
    /// and how it turns come from the look ([`Look::place_piece`]); the default is exactly the rule above.
    pub fn draw(&mut self, screen: &Screen, session: &Session) {
        use crate::speed_log::{Part, note_part};
        self.turned.begin_frame();
        // M3 run 6a (E-0021): every floating piece's air pockets first, so no pocket is drawn over a neighbour.
        let t = std::time::Instant::now(); // fix run 10b (E-0048): the parts' times, for the agent's speed CSV
        for p in session.pieces.values() {
            self.draw_pockets(screen, session, p);
        }
        note_part(Part::PocketsUs, t.elapsed().as_micros() as u64);
        for p in session.pieces.values() {
            let t = std::time::Instant::now();
            self.draw_underlay(screen, session, p); // fix run 4 (E-0011): before the picture, so it lies under it
            note_part(Part::UnderlaysUs, t.elapsed().as_micros() as u64);
            let Some((t, _, _)) = self.textures.get(&p.id) else {
                continue;
            };
            let pose = session.piece_draw_pose(p);
            let at = screen
                .look()
                .place_piece((pose.x, pose.y), (p.w, p.h), pose.angle);
            let (sx, sy) = screen.at(at.left, at.top);
            let (w, h) = (screen.len(at.w), screen.len(at.h));
            if sx > screen.sw + w + h || sy > screen.sh + w + h || sx + 2.0 * (w + h) < 0.0 {
                continue;
            }
            let Some(step) = at.step else {
                let params = DrawTextureParams {
                    dest_size: Some(vec2(w, h)),
                    rotation: at.angle as f32, // clockwise on screen, like the server's angle
                    pivot: Some(vec2(sx + w / 2.0, sy + h / 2.0)),
                    ..Default::default()
                };
                draw_texture_ex(t, sx, sy, WHITE, params);
                continue;
            };
            // A pixel style: the turned copy, drawn unturned (its pixels are already turned onto the grid).
            let key = SourceKey {
                id: p.id,
                version: p.version,
                materials: session.materials_version,
                rooms_filled: self.built_filled,
                water: session.room_water_key(p.id), // run 4 (D6): a new copy when the room water moves
            };
            let turn = screen.look().turn;
            let filled = self.built_filled;
            let t = std::time::Instant::now();
            let (turned, stand_in) =
                self.turned
                    .get(key, || piece_sprite(p, session, filled, true), turn, step);
            note_part(Part::TurnedUs, t.elapsed().as_micros() as u64);
            if stand_in {
                // Fix run 10c: its new turn is still running on the worker; this is its newest ready picture.
                note_part(Part::TurnStale, 1);
                draw_stand_in(screen, turned, &at);
                continue;
            }
            let params = DrawTextureParams {
                dest_size: Some(vec2(w, h)),
                source: Some(turned.source()), // fix run 12: its corner of a (maybe bigger) texture
                ..Default::default()
            };
            draw_texture_ex(&turned.texture, sx, sy, WHITE, params);
        }
    }
}

/// Fix run 10c (`graphics.turn_async`): draw a stand-in turned picture (a piece's newest ready one, made for an older
/// angle step or older pixels) while the piece's new one turns on the worker. It goes at the piece's CURRENT place
/// (`at`'s middle), turned on the graphics card by the angle between the step it was made for and `at`'s step (one
/// step or so, for a frame or two), so the picture never lags behind the piece or its seats. Same step and size (only
/// the pixels changed, e.g. room water): drawn exactly where the new picture will be.
fn draw_stand_in(screen: &Screen, turned: &Turned, at: &PiecePlace) {
    let (w, h) = (screen.len(turned.w as f64), screen.len(turned.h as f64));
    let delta = sa_client::look::shortest_turn(turned.angle(), at.angle);
    if delta == 0.0 && turned.w as f64 == at.w && turned.h as f64 == at.h {
        let (sx, sy) = screen.at(at.left, at.top);
        let params = DrawTextureParams {
            dest_size: Some(vec2(w, h)),
            source: Some(turned.source()), // fix run 12
            ..Default::default()
        };
        draw_texture_ex(&turned.texture, sx, sy, WHITE, params);
        return;
    }
    let (cx, cy) = at.centre();
    let (sx, sy) = screen.at(cx, cy);
    let params = DrawTextureParams {
        dest_size: Some(vec2(w, h)),
        source: Some(turned.source()), // fix run 12
        rotation: delta as f32,        // clockwise on screen, like the server's angle
        pivot: Some(vec2(sx, sy)),
        ..Default::default()
    };
    draw_texture_ex(&turned.texture, sx - w / 2.0, sy - h / 2.0, WHITE, params);
}

/// Fix run 7 (E-0039): a picture on the graphics card holding `bytes` (`w` × `h`), reusing `old` (filling it in place)
/// rather than making a new texture. WHY: a floating boat's underlay is remade every tick it bobs, and making a new
/// texture each time (and dropping the last one, still in use by the frame the GPU is drawing) cost ~6 ms of the
/// window's frame on tick frames, nearly a whole 144 Hz refresh; filling the same texture costs a fraction of that.
///
/// Fix run 8 (E-0039, the rest): the texture only ever GROWS. Fix run 7 reused it only at exactly the same size, but a
/// rocking boat's underlay changes size by a pixel or two as it tilts, so it was still remade on about 1 frame in 7.
/// Now `bytes` go into the top-left corner of a texture at least that big (drawn with a source rectangle of `w` × `h`),
/// and a new texture is made only when the underlay is bigger than any before: a few times while a boat first rocks,
/// then never. No new number: the size is the biggest seen.
fn upload_grow(old: Option<Texture2D>, w: u16, h: u16, bytes: Vec<u8>) -> Texture2D {
    let image = Image {
        bytes,
        width: w,
        height: h,
    };
    let t = match old {
        Some(t) if t.width() as u16 >= w && t.height() as u16 >= h => t,
        old => {
            // Bigger than any before (or the first): a new texture, as big as both, see-through until filled.
            let (tw, th) = old.map_or((w, h), |t| {
                ((t.width() as u16).max(w), (t.height() as u16).max(h))
            });
            let t = Texture2D::from_rgba8(tw, th, &vec![0; tw as usize * th as usize * 4]);
            t.set_filter(FilterMode::Nearest);
            t
        }
    };
    t.update_part(&image, 0, 0, w as i32, h as i32);
    t
}

/// The colour of world pixel (x, y) as the window's world pictures draw it (what an air pocket's water takes).
fn world_colour(session: &Session, x: i64, y: i64) -> [u8; 3] {
    let height = session.world.size().height_px();
    sa_client::view::pixel_colour(&session.world, &session.materials, x, y, 0, height)
}

/// M3 run 6a (E-0021), the old way (`graphics.quick_pockets` off): the air pockets in `zone` worked out from scratch
/// into a new texture of exactly their size (none when there is no pocket: the usual case for a resting boat).
fn slow_pocket(session: &Session, zone: air_pocket::Zone, waterline: f64) -> PocketPicture {
    use crate::speed_log::{Part, note_part};
    let started = std::time::Instant::now();
    let colour = |x: i64, y: i64| world_colour(session, x, y);
    let u = air_pocket::air_pockets(&session.world, &session.materials, zone, waterline, colour);
    note_part(Part::PocketsSearchUs, started.elapsed().as_micros() as u64); // fix run 12
    let any = u.sprite.px.iter().any(|px| px[3] != 0);
    if !any {
        return PocketPicture {
            texture: None,
            size: (0, 0),
            tick: 0,
            at: (u.left, u.top),
            input: None,
        };
    }
    note_part(Part::Pockets, 1); // fix run 10b (E-0048)
    let started = std::time::Instant::now();
    let (w, h) = (u.sprite.w.max(1) as u16, u.sprite.h.max(1) as u16);
    let t = Texture2D::from_rgba8(w, h, &u.sprite.to_bytes());
    t.set_filter(FilterMode::Nearest);
    note_part(Part::PocketsUploadUs, started.elapsed().as_micros() as u64); // fix run 12
    PocketPicture {
        texture: Some(t),
        size: (w, h),
        tick: 0,
        at: (u.left, u.top),
        input: None,
    }
}

/// Fix run 12 (E-0048/E-0055, `graphics.quick_pockets`): the air pockets in `zone`, the same pixels as
/// [`slow_pocket`] for less time. When everything the search reads ([`air_pocket::PocketInput`]: the pixels in and
/// just round the zone, the waterline, the materials) equals what `old` was made from, `old` is kept as it is: no
/// search, no upload. Otherwise the quicker search ([`air_pocket::air_pockets_from`]), and the picture goes into a
/// rested spare texture from `pool` (`texture_pool.rs`) while `old`'s texture goes back to rest. WHY: in the harbour
/// replays the window spent up to ~7 ms of a tick frame here: making a new texture each time held the window up, and
/// writing into the texture the card was still drawing sometimes held a frame up ~90 ms.
fn quick_pocket(
    session: &Session,
    zone: air_pocket::Zone,
    waterline: f64,
    old: Option<PocketPicture>,
    pool: &mut TexturePool,
) -> PocketPicture {
    use crate::speed_log::{Part, note_part};
    let started = std::time::Instant::now();
    let input =
        air_pocket::PocketInput::read(&session.world, zone, waterline, session.materials_version);
    let old = match old {
        Some(o) if o.input.as_ref() == Some(&input) => {
            note_part(Part::PocketsReused, 1);
            note_part(Part::PocketsSearchUs, started.elapsed().as_micros() as u64);
            return o; // the same input makes the same picture: keep it
        }
        other => other,
    };
    let colour = |x: i64, y: i64| world_colour(session, x, y);
    let u = air_pocket::air_pockets_from(&input, &session.materials, colour);
    note_part(Part::PocketsSearchUs, started.elapsed().as_micros() as u64);
    if let Some(t) = old.and_then(|o| o.texture) {
        pool.give(t);
    }
    let any = u.sprite.px.iter().any(|px| px[3] != 0);
    let (texture, size) = if any {
        note_part(Part::Pockets, 1); // fix run 10b (E-0048)
        let started = std::time::Instant::now();
        let (w, h) = (u.sprite.w.max(1) as u16, u.sprite.h.max(1) as u16);
        let (t, _) = pool.take_or_make(w, h);
        texture_pool::fill_corner(&t, &u.sprite.to_bytes(), w, h);
        note_part(Part::PocketsUploadUs, started.elapsed().as_micros() as u64);
        (Some(t), (w, h))
    } else {
        (None, (0, 0)) // no pocket: nothing to draw
    };
    PocketPicture {
        texture,
        size,
        tick: 0,
        at: (u.left, u.top),
        input: Some(input),
    }
}

/// A piece's picture on the graphics card, `w` × `h` with `bytes`. Fix run 12 (`graphics.reuse_piece_pictures`):
/// `spare` (a rested texture of exactly that size from the pool, when the setting is on and one is there) is filled
/// instead of making a new texture. WHY: a flooding boat's picture is remade every tick its room water moves, and
/// making a new texture held the window up ~5-7 ms each time in the harbour replays. Otherwise a new one, as before.
fn picture_texture(spare: Option<Texture2D>, w: u16, h: u16, bytes: &[u8]) -> Texture2D {
    if let Some(t) = spare {
        crate::speed_log::note_part(crate::speed_log::Part::PieceTexturesReused, 1);
        t.update_from_bytes(w as u32, h as u32, bytes);
        return t;
    }
    let t = Texture2D::from_rgba8(w, h, bytes);
    t.set_filter(FilterMode::Nearest); // crisp pixels, even turned
    t
}

/// Where and how piece `p` is drawn this frame (the same [`PiecePlace`] [`PieceLayer::draw`] uses), so the ship's
/// seats, flames and rider line up with the drawn picture in every look.
pub fn piece_place(screen: &Screen, session: &Session, p: &ClientPiece) -> PiecePlace {
    let pose = session.piece_draw_pose(p);
    screen
        .look()
        .place_piece((pose.x, pose.y), (p.w, p.h), pose.angle)
}

/// A piece's pixels as a [`Sprite`] (the pixel styles' source picture, and the underlay's), coloured exactly as its
/// texture (`water`: with its room water, see [`piece_bytes`]).
fn piece_sprite(p: &ClientPiece, session: &Session, filled: bool, water: bool) -> Sprite {
    let bytes = piece_bytes(p, session, filled, water);
    Sprite::from_bytes(p.w.max(0) as usize, p.h.max(0) as usize, &bytes)
}

/// A piece's picture as RGBA bytes: `view::piece_rgba`, and with `filled` (fix run 4, `look.ship_gaps`) a ship's
/// room pixels in the dark room backdrop (`look/underlay.rs` `ROOM_RGBA`): the world keeps its rooms dry, so
/// see-through rooms showed the air behind as sky (or cave dark below the backdrop line, a level line across a
/// tilted hold). Run 4 (D6): the water in its rooms on top (`underlay::room_water_rgba`), on every window (a guest
/// reads the host's room map and room water), whatever `look.ship_gaps` says: room water is matter, not a look.
/// `water` false: without it (the underlay, which lies hidden under the picture's rooms and needn't redraw).
fn piece_bytes(p: &ClientPiece, session: &Session, filled: bool, water: bool) -> Vec<u8> {
    let mut bytes = piece_rgba(&p.cells, p.w, p.h, p.origin, &session.materials);
    let rooms = filled
        .then(|| session.ship_room_pixels(p.id))
        .flatten()
        .filter(|(w, h, _)| (*w, *h) == (p.w, p.h));
    if let Some((w, h, mask)) = rooms {
        for (i, _) in mask
            .iter()
            .enumerate()
            .filter(|(i, room)| **room && p.cells[*i] == 0)
        {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&underlay::ROOM_RGBA);
        }
        // Run 5a (E1): doorways in the room's dark, part see-through, so a cabin's roof doesn't hover.
        let doors = underlay::doorway_pixels(&p.cells, &mask, w, h);
        for (i, _) in doors.iter().enumerate().filter(|(_, d)| **d) {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&underlay::DOORWAY_RGBA);
        }
    }
    let wet = water
        .then(|| session.room_water_pixels(p.id))
        .flatten()
        .filter(|(w, h, _)| (*w, *h) == (p.w, p.h));
    if let Some((_, _, wet)) = wet {
        let colour = underlay::room_water_rgba(session.materials.colour(sa_world::Material::Water));
        for (i, _) in wet
            .iter()
            .enumerate()
            .filter(|(i, w)| **w && p.cells[*i] == 0)
        {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&colour);
        }
    }
    // Room cargo (plan G-0056 slice 1; the host's window, guests in slice 4): grains lying in the rooms, in their own
    // material's colours (drawn the way the hull's pixels are, so a crumb looks like the ground it came from), on top
    // of the room's dark. Water never lies on a grain (`room_space.rs`), so the order doesn't matter.
    let cargo = water
        .then(|| session.body_cargo(p.id))
        .flatten()
        .filter(|c| (c.w, c.h) == (p.w, p.h));
    if let Some(c) = cargo {
        let grains = piece_rgba(&c.cells, c.w, c.h, p.origin, &session.materials);
        for (i, _) in c
            .cells
            .iter()
            .enumerate()
            .filter(|(i, g)| **g != 0 && p.cells[*i] == 0)
        {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&grains[i * 4..i * 4 + 4]);
        }
    }
    bytes
}

/// How far piece `p` moved in its last tick (px): its middle's travel plus its far corner's turn.
fn moved_px(session: &Session, p: &ClientPiece) -> f64 {
    let width = session.world.size().width_px() as f64;
    let dx = shortest(p.prev.x, p.pose.x, width);
    let dy = p.pose.y - p.prev.y;
    let reach = (p.w.max(p.h) as f64) / 2.0;
    dx.hypot(dy) + (p.pose.angle - p.prev.angle).abs() * reach
}

/// Collider debug drawing (M4 slice 2, F5 Crumble tab): every piece's collider rectangles (cyan), the physics terrain
/// blocks on screen (thin green squares) and the physics seam (a magenta line). Reads the built-in server directly.
pub fn draw_colliders(screen: &Screen, session: &Session) {
    let block = BLOCK_PX as f64;
    if screen.len(block) >= 3.0 {
        let (x0, y0) = screen.world_at(0.0, 0.0);
        let (x1, y1) = screen.world_at(screen.sw, screen.sh);
        let green = Color::new(0.3, 1.0, 0.4, 0.45);
        for by in (y0 / block).floor().max(0.0) as i64..(y1 / block).ceil() as i64 {
            for bx in (x0 / block).floor() as i64..(x1 / block).ceil() as i64 {
                if session.physics_solid_block(bx, by) {
                    let (sx, sy) = screen.at_exact(bx as f64 * block, by as f64 * block);
                    let s = screen.len(block);
                    draw_rectangle_lines(sx, sy, s, s, 1.0, green);
                }
            }
        }
    }
    let cyan = Color::new(0.2, 0.95, 1.0, 0.95);
    for quad in session.piece_outlines() {
        for i in 0..4 {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            let (ax, ay) = screen.at(a.0, a.1);
            // The second corner relative to the first, so a rectangle across the seam stays in one piece.
            let bx = ax + screen.len(shortest(a.0, b.0, screen.width));
            let by = ay + screen.len(b.1 - a.1);
            draw_line(ax, ay, bx, by, 1.5, cyan);
        }
    }
    if let Some(col) = session.physics_seam_col() {
        let (sx, _) = screen.at((col * CHUNK_PX) as f64, 0.0);
        draw_line(sx, 0.0, sx, screen.sh, 2.0, Color::new(1.0, 0.2, 0.9, 0.8));
    }
}

/// A [`Shade`] colour (or any `[r, g, b, a]`) as a macroquad colour.
fn rgba_colour([r, g, b, a]: [u8; 4]) -> Color {
    Color::from_rgba(r, g, b, a)
}

/// The F6 support view's picture on the graphics card (M4 slice 1): one pixel per block of the whole planet
/// (1024 × 256 on Spike 0), uploaded again only when the view's colours change.
#[derive(Default)]
pub struct SupportLayer {
    texture: Option<Texture2D>,
    /// The view's `version` the picture was uploaded from.
    version: u32,
}

impl SupportLayer {
    /// Upload the view's colours if they changed since last time.
    pub fn sync(&mut self, view: &SupportView) {
        let (w, h) = view.size_blocks();
        if w == 0 || (self.texture.is_some() && self.version == view.version) {
            return;
        }
        let image = Image {
            bytes: view.rgba().to_vec(),
            width: w as u16,
            height: h as u16,
        };
        match &self.texture {
            Some(t) if t.width() as i64 == w && t.height() as i64 == h => t.update(&image),
            _ => {
                let t = Texture2D::from_image(&image);
                t.set_filter(FilterMode::Nearest); // hard block edges, no blur between neighbours
                self.texture = Some(t);
            }
        }
        self.version = view.version;
    }

    /// Draw the tints over the world, then a grey dot on each weak block on screen (only when blocks are at least
    /// 4 screen pixels, so a zoomed-out view isn't a carpet of dots).
    pub fn draw(&self, screen: &Screen, view: &SupportView) {
        let Some(t) = &self.texture else {
            return;
        };
        let (wb, hb) = view.size_blocks();
        let block = BLOCK_PX as f64;
        let (w, h) = (screen.len(wb as f64 * block), screen.len(hb as f64 * block));
        // WHY three copies: the camera's x is always inside the strip (0..width), so the copies starting one width
        // to the left, at 0 and one width to the right cover any screen, seam included.
        for k in [-1.0, 0.0, 1.0] {
            let (x, y) = screen.at_exact(k * screen.width, 0.0);
            if x > screen.sw || x + w < 0.0 {
                continue;
            }
            let params = DrawTextureParams {
                dest_size: Some(vec2(w, h)),
                ..Default::default()
            };
            draw_texture_ex(t, x.round(), y.round(), WHITE, params);
        }
        let size = screen.len(block);
        if size < 4.0 {
            return;
        }
        let (x0, y0) = screen.world_at(0.0, 0.0);
        let (x1, y1) = screen.world_at(screen.sw, screen.sh);
        let (bx0, bx1) = ((x0 / block).floor() as i64, (x1 / block).ceil() as i64);
        let (by0, by1) = (
            (y0 / block).floor().max(0.0) as i64,
            (y1 / block).ceil() as i64,
        );
        let dot = (size / 4.0).round().max(2.0);
        let grey = rgba_colour(Shade::dot_colour());
        for by in by0..by1.min(hb) {
            for bx in bx0..bx1 {
                if view.shade(bx, by) == Shade::Weak {
                    // bx is the copy near the camera (not wrapped), so at_exact puts it in the right place.
                    let (sx, sy) =
                        screen.at_exact((bx as f64 + 0.5) * block, (by as f64 + 0.5) * block);
                    draw_rectangle(
                        (sx - dot / 2.0).round(),
                        (sy - dot / 2.0).round(),
                        dot,
                        dot,
                        grey,
                    );
                }
            }
        }
    }
}

/// The F6 view's one-line legend, bottom right: a swatch and a word for each colour, and how many blocks are red.
/// `crumble_on` false: says tracking is off instead.
pub fn draw_support_legend(view: &SupportView, crumble_on: bool) {
    let font = 20.0;
    let mut parts: Vec<(Option<[u8; 4]>, String)> = vec![(None, "F6 support:".to_string())];
    if crumble_on {
        let c = view.counts();
        // The swatches use stronger versions of the tints so they read on the dark strip.
        let solid = |shade: Shade| {
            let [r, g, b, _] = shade.colour();
            Some([r, g, b, 255])
        };
        parts.extend([
            (solid(Shade::Held), "held".to_string()),
            (solid(Shade::HalfMined), "held by half-mined".to_string()),
            (solid(Shade::Falls), format!("will fall ({})", c.falls)),
            (solid(Shade::Heap), "sand resting".to_string()),
            (Some(Shade::dot_colour()), "too weak".to_string()),
        ]);
    } else {
        parts.push((None, "crumble is off (F5 > Crumble)".to_string()));
    }
    let swatch = 12.0;
    let gap = 10.0;
    let width: f32 = parts
        .iter()
        .map(|(sw, text)| {
            measure_text(text, None, font as u16, 1.0).width
                + gap
                + if sw.is_some() { swatch + 4.0 } else { 0.0 }
        })
        .sum();
    let y = screen_height() - 16.0;
    let mut x = (screen_width() - width - 16.0).max(8.0);
    draw_rectangle(
        x - 6.0,
        y - 19.0,
        width + 6.0,
        25.0,
        Color::new(0.0, 0.0, 0.0, 0.7),
    );
    for (sw, text) in parts {
        if let Some(c) = sw {
            draw_rectangle(x, y - swatch, swatch, swatch, rgba_colour(c));
            x += swatch + 4.0;
        }
        draw_text(&text, x, y, font, WHITE);
        x += measure_text(&text, None, font as u16, 1.0).width + gap;
    }
}

/// Where digging and placing will happen. Circle mining: a ring for the bite. Block mining: the block cell being
/// mined, plus a faint box showing how far the random "noise" chips can reach. Vacuum: a pale blue ring for its
/// reach. Then what "place" does: the block cell outline in the colour of the block you'd place, or (Pour) a ring
/// in that colour for the pour radius.
pub fn draw_cursor(
    screen: &Screen,
    session: &Session,
    aim: (f64, f64),
    material: Material,
    tools: Tools,
) {
    let (ax, ay) = session.action_point(aim);
    let (sx, sy) = screen.at(ax, ay);
    let t = session.tuning();
    let [r, g, b] = session.materials.colour(material);
    let place_colour = Color::from_rgba(r, g, b, 200);
    match tools.remove {
        RemoveTool::Vacuum => {
            let ring = screen.len(t.vacuum_radius_px).max(2.0);
            draw_circle_lines(sx, sy, ring, 1.0, Color::new(0.6, 0.85, 1.0, 0.8));
        }
        RemoveTool::Dig => draw_dig_cursor(screen, t, (ax, ay)),
    }
    match tools.place {
        PlaceTool::Pour => {
            let ring = screen.len(t.pour_radius_px).max(2.0);
            draw_circle_lines(sx, sy, ring, 2.0, place_colour);
        }
        // Background walls (G-0039): mining the back wall shows the dig cursor (the same blocks are targeted).
        PlaceTool::MineBack => draw_dig_cursor(screen, t, (ax, ay)),
        PlaceTool::Block | PlaceTool::PlaceBack => {
            let (bx, by) = (
                (ax / BLOCK_PX as f64).floor() * BLOCK_PX as f64,
                (ay / BLOCK_PX as f64).floor() * BLOCK_PX as f64,
            );
            let (cx, cy) = screen.at(bx, by);
            let size = screen.len(BLOCK_PX as f64);
            draw_rectangle_lines(cx, cy, size, size, 2.0, place_colour);
        }
    }
}

/// The dig cursor (see [`draw_cursor`]).
fn draw_dig_cursor(screen: &Screen, t: &sa_server::Tuning, (ax, ay): (f64, f64)) {
    let (sx, sy) = screen.at(ax, ay);
    if t.mining_mode == sa_net::MiningMode::Circle {
        draw_circle_lines(
            sx,
            sy,
            screen.len(DIG_RADIUS_PX),
            1.0,
            Color::new(1.0, 1.0, 1.0, 0.8),
        );
    } else {
        // The 1, 2 or 4 blocks that will be mined (white), and a faint box for the fringe chips' reach.
        let ((c0x, c0y), (c1x, c1y)) = sa_server::mining_cells(ax, ay, t.mining_edge_px);
        let b = BLOCK_PX as f64;
        let f = t.mining_fringe_px as f64;
        let (w, h) = ((c1x - c0x + 1) as f64 * b, (c1y - c0y + 1) as f64 * b);
        let (fx, fy) = screen.at(c0x as f64 * b - f, c0y as f64 * b - f);
        draw_rectangle_lines(
            fx,
            fy,
            screen.len(w + 2.0 * f),
            screen.len(h + 2.0 * f),
            1.0,
            Color::new(1.0, 1.0, 1.0, 0.25),
        );
        for cy in c0y..=c1y {
            for cx in c0x..=c1x {
                let (x, y) = screen.at(cx as f64 * b, cy as f64 * b);
                draw_rectangle_lines(
                    x,
                    y,
                    screen.len(b),
                    screen.len(b),
                    1.0,
                    Color::new(1.0, 1.0, 1.0, 0.7),
                );
            }
        }
    }
}
