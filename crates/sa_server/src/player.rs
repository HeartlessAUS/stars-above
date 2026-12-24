//! Moving a player through the pixel world.
//!
//! The player is a box (10×22 px). Each tick:
//! 1. **Horizontal speed** moves toward the target (run left/right/stop) by the acceleration in [`Tuning`].
//! 2. **Jumping** uses two forgiving timers: coyote time (jump just after leaving a ledge) and a jump buffer
//!    (jump pressed just before landing). Releasing jump early cuts the jump short.
//! 3. **Gravity** pulls down (times the planet's g), up to a top falling speed. Not while standing on the ground.
//! 4. **Moving** happens at most one pixel at a time, checking the box against solid pixels each step, so even fast
//!    movement can't skip through a thin wall. Walking into a small bump (≤ 5 px) steps up onto it.
//!
//! **Water** (M3, Q-0014 B1): with more than half the box in water, run speed, gravity and top falling speed are
//! multiplied by `water_drag`, and holding jump swims up at `swim_speed`. Switch: `swimming`. Since water-lite
//! (G-0014) the body also pushes water aside at the end of each tick (`water.rs`), so pools rise round you; never
//! into another player's box (the server passes every other box in). Switch: `water_displace`.
//! **Leaving the water** (Hearty's play-test, X-0017; [`Player::surface`]): swim up with jump held and the moment
//! your feet leave the water you get a normal jump's height (`water_exit_jump`), every time. Then holding jump at
//! the surface only treads water until you've been fully under again (the dunk), so you can't spam jumps there.
//! Switch: `dunk_to_rearm` (off = the old surface bobbing).
//!
//! **Sand that feels physical** (M3b plan, G-0013; the pixel work is in `sand.rs`). "Depth" is how many rows of
//! loose powder (sand, gravel, crumbs) press on the side of the box you're moving towards, from your feet up:
//!
//! ```text
//!    sand against your side        sideways speed
//!    0 .. sand_feet_px (3)         full: your feet push it aside (it closes in behind you)
//!    .. sand_wall_px (12)          slower the deeper it is
//!    ≥ sand_wall_px                can't move sideways at all
//! ```
//! - **Up always works** (sand never traps you, Q-0014 A1), but roughly. A jump out of sand is weaker, scaled by
//!   how deep the sand round you is. Buried (sand over your head, or as deep as `sand_wall_px` on both sides),
//!   holding jump **struggles** up in uneven bursts: a few pixels, a random pause, again; slower the deeper you are
//!   and on heavier planets. Each pixel up pushes the sand over your head (or beside you) down under your feet.
//!   Once you're no longer buried, the jump you're still holding hops you out.
//! - **Feet sink** into sand you stand on, up to `feet_sink_px` × the planet's gravity, pushing it aside into
//!   small heaps either side (footprints). **Landing** on sand sinks you further (the cushion): more from higher
//!   falls and on heavier planets, all at once instead of stopping dead on the surface. Both stop once your feet are
//!   that far below the sand surface round you, so hopping on the spot doesn't dig you in; and your own footprint
//!   doesn't count as deep sand when you walk or jump out of it.
//! - Falling sand still rests on your head (the sand simulation treats your box as solid). Every sand pixel the
//!   player moves is a swap, so sand is never created or lost. If you ever end up inside solid pixels anyway,
//!   `unstick` pushes you straight up to the nearest free spot.
//! - Switch `sand_buries_player` on: sand acts like rock to your body (no pushing, sinking or struggling; you
//!   dig yourself out).
//!
//! x wraps round the planet like everything else; y is the top of the box, growing downward.
//!
//! **One terrain** (Spike 1 M3 A2, outside review GP-05): the controller never reads the world's pixels directly.
//! It asks a [`Terrain`] (`player/terrain.rs`): is this box blocked, is that pixel firm, which rows are wet, does x
//! wrap. On the planet that's [`WorldTerrain`] (the world plus the falling pieces: exactly the old reads), so
//! nothing changes today; from M3 slice B a player aboard a ship walks on the ship's own cells the same way. The
//! sand rules, pushing water aside and splashes change the world, so they run only where the terrain has one
//! (`Terrain::world_mut`): never in a ship's frame.

use crate::particles::Particle;
use crate::place::Place;
use crate::sand::{self, Burial};
use crate::splash::{self, SplashRule};
use crate::tuning::Tuning;
use crate::water;
use crate::water_fall::{FallingContact, FallingNear};
use crate::wind::WindPlayerModel;
use crate::wind::players::PlayerWind;
use sa_net::{PlayerId, PlayerInput, PlayerState};
use sa_sim::PixelMask;
use sa_world::{BLOCK_PX, MaterialTable, World, noise::hash01};
use std::sync::Arc;

// Saving and loading a player (M6): `player/snapshot.rs`.
pub(crate) mod snapshot;
// Spike 1 M3 (A2): what the controller collides with (`player/terrain.rs`).
mod terrain;
pub(crate) use terrain::{Terrain, WorldTerrain};
// Spike 1 M3 (B3): walking aboard a ship in its own frame (`player/aboard.rs`).
pub(crate) mod aboard;

/// Player box size in pixels.
pub const PLAYER_W: i64 = 10;
pub const PLAYER_H: i64 = 22;

/// The water round a player's box in one tick (see [`Player::surface`]). All zero / false with swimming off.
#[derive(Clone, Copy, Debug, Default)]
struct WaterContact {
    /// How many of the box's 22 rows are in water (`water::wet_rows`).
    rows: i64,
    /// The bottom row (the feet) is in water.
    feet: bool,
    /// More than half the box is in water: swimming (slower; holding jump swims up).
    swimming: bool,
    /// Falling water touching the box (fix run 2, E-0007, `water_fall.rs`): it never counts in the rows above, and
    /// it carries you down.
    falling: FallingContact,
}

/// A player on the server.
#[derive(Clone, Debug)]
pub struct Player {
    pub id: PlayerId,
    /// Top-left of the box, world pixels (x wrapped into the strip).
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    pub facing: i8,
    coyote: f64,
    buffered_jump: f64,
    jump_was_held: bool,
    /// Ticks until the next dig / place is allowed (so holding the button repeats at a steady pace).
    pub(crate) dig_wait: u32,
    pub(crate) place_wait: u32,
    /// Block mining: the blocks being mined (first, last), and pixels "owed" (fractions carry over between ticks).
    pub(crate) mining_cell: Option<((i64, i64), (i64, i64))>,
    pub(crate) mining_budget: f64,
    /// Pour and vacuum tools: pixels "owed" (fractions carry over between ticks).
    pub(crate) pour_budget: f64,
    pub(crate) vacuum_budget: f64,
    /// Every pixel position this player's body changed in the world this tick (sand pushed aside), for the server
    /// to wake the sand simulation there and send the changed chunks.
    pub(crate) touched: Vec<(i64, i64)>,
    /// How many pixels the feet have sunk into the sand at this spot (sinking and the landing cushion). Back to 0
    /// whenever you leave the ground or stand on something firm.
    sunk_px: i64,
    /// Feet sinking: the part of a pixel sunk so far (carried between ticks).
    sink_progress: f64,
    /// Struggling up through sand: ticks until the next burst, and bursts so far (seeds the randomness).
    struggle_wait: u32,
    struggle_count: u64,
    /// Struggled last tick. Then a held jump counts as a fresh press: once you're no longer buried, holding jump
    /// hops you out of the hole instead of leaving you standing in it until you let go and press again.
    struggled: bool,
    /// Leaving the water (X-0017): the next time your feet leave the water while you swim up, you get the exit jump.
    /// Spent by an exit jump; set again by a dunk (fully under) or by standing on dry ground.
    exit_armed: bool,
    /// Swam up last tick (jump held, in water). An exit jump needs it: it's "swimming up" that carries you out.
    swam_up: bool,
    /// Where falling pieces are this tick (M4 slice 2): solid to the body, so you can stand on one. Set by the server
    /// before each step; None = no pieces.
    pub(crate) pieces: Option<Arc<PixelMask>>,
    /// The simulation's fall counters round the box this tick (fix run 2, E-0007, `water_fall.rs`): falling water
    /// never holds you up, and it carries you down. Set by the server before each step; None = nothing falling near.
    pub(crate) falling_near: Option<FallingNear>,
    /// How many water pixels the body pushed aside (or splashed out) last tick (fix run 2: the gameplay log shows it).
    pub(crate) water_pushed: u32,
    /// The falling water touching the box at the start of last tick (fix run 2: the gameplay log shows it).
    pub(crate) falling_contact: FallingContact,
    /// Water this player's body threw out this tick as splash particles (M4 slice 4, `splash.rs`): the server takes
    /// them after the step and flies them.
    pub(crate) splashed: Vec<Particle>,
    /// Where the player is (Spike 1 M3 A3, `place.rs`): on the planet (`x`/`y` in world pixels) or aboard a ship
    /// (`x`/`y` in the ship's own pixels). Changed only by `place::transfer`. Always the planet in slice A.
    pub place: Place,
    /// A push from outside the controller, px/s² (Spike 1 M3 A3): added to the speed before the move each tick.
    /// Slice B: a speeding-up ship's push on a player aboard. (The wind has its own field below.) (0, 0) = none.
    pub extra_accel: (f64, f64),
    /// Spike 1 M4 slice 2: the wind on them this tick (`wind/players.rs`). Set by the server before each step, used up
    /// by it; None = none.
    pub(crate) wind: Option<PlayerWind>,
}

/// Does a player box with its top-left at (x, y) overlap any solid pixel? The box covers whole pixels from
/// (floor x, floor y): positions keep their fractions for smooth speed, but collisions and drawing use pixels.
pub fn box_blocked(world: &World, x: f64, y: f64) -> bool {
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    world.any_solid(x0, y0, x0 + PLAYER_W, y0 + PLAYER_H)
}

/// Does a player box with its top-left at (x, y) overlap any pixel of a falling piece?
pub fn box_in_piece(pieces: &PixelMask, x: f64, y: f64) -> bool {
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    pieces.any_in(x0, y0, x0 + PLAYER_W, y0 + PLAYER_H)
}

/// Move `value` toward `target` by at most `step`.
pub(crate) fn approach(value: f64, target: f64, step: f64) -> f64 {
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

/// Sideways speed multiplier for sand `depth` px deep against the side you're moving towards: 1 up to the feet
/// depth, falling in a straight line to 0 at the wall depth (see the file header).
pub(crate) fn sand_speed_factor(depth: i64, t: &Tuning) -> f64 {
    let (feet, wall) = (t.sand_feet_px, t.sand_wall_px.max(1));
    if depth <= feet {
        1.0
    } else if depth >= wall {
        0.0
    } else {
        (wall - depth) as f64 / (wall - feet).max(1) as f64
    }
}

/// Jump speed multiplier with sand `held` px deep on both sides: sand takes `sand_jump_loss` of the jump at the
/// wall depth, and that share of it at shallower depths.
pub(crate) fn sand_jump_factor(held: i64, t: &Tuning) -> f64 {
    let deep = (held as f64 / t.sand_wall_px.max(1) as f64).min(1.0);
    1.0 - t.sand_jump_loss * deep
}

impl Player {
    pub fn new(id: PlayerId, x: f64, y: f64) -> Player {
        Player {
            id,
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            on_ground: false,
            facing: 1,
            coyote: 0.0,
            buffered_jump: 0.0,
            jump_was_held: false,
            dig_wait: 0,
            place_wait: 0,
            mining_cell: None,
            mining_budget: 0.0,
            pour_budget: 0.0,
            vacuum_budget: 0.0,
            touched: Vec::new(),
            sunk_px: 0,
            sink_progress: 0.0,
            struggle_wait: 0,
            struggle_count: 0,
            struggled: false,
            exit_armed: true,
            swam_up: false,
            pieces: None,
            falling_near: None,
            water_pushed: 0,
            falling_contact: FallingContact::default(),
            splashed: Vec::new(),
            place: Place::Planet,
            extra_accel: (0.0, 0.0),
            wind: None,
        }
    }

    pub fn state(&self) -> PlayerState {
        PlayerState {
            id: self.id,
            x: self.x,
            y: self.y,
            vx: self.vx,
            vy: self.vy,
            on_ground: self.on_ground,
            facing: self.facing,
            ..PlayerState::default() // M5's riding fields: `ship.rs` fills them
        }
    }

    /// The middle of the box.
    pub fn centre(&self) -> (f64, f64) {
        (
            self.x + PLAYER_W as f64 / 2.0,
            self.y + PLAYER_H as f64 / 2.0,
        )
    }

    /// The top-left pixel of the box.
    pub(crate) fn pixel(&self) -> (i64, i64) {
        (self.x.floor() as i64, self.y.floor() as i64)
    }

    /// If the box is inside solid ground (e.g. at spawn), move it straight up until it's free (at most 256 px).
    pub fn unstick(&mut self, world: &World) {
        self.rise_until_free(|x, y| box_blocked(world, x, y));
    }

    /// `unstick` against any ground: while the box at its position is `blocked`, move it up a pixel (at most 256).
    /// (The controller passes its terrain's ground alone, not pieces: the server moves a player out of a piece
    /// itself, to the nearest free spot.)
    fn rise_until_free(&mut self, blocked: impl Fn(f64, f64) -> bool) {
        self.rise_while_blocked(256, blocked);
    }

    /// Fix run 7 (E-0037): [`Player::rise_until_free`], but at most `limit` px this tick (a box still blocked after
    /// that rises on next tick: a gradual push-out instead of a jump).
    fn rise_while_blocked(&mut self, limit: i64, blocked: impl Fn(f64, f64) -> bool) {
        self.rise_while_blocked_along(limit, (0.0, -1.0), blocked);
    }

    /// Fix run 11 (E-0072): [`Player::rise_while_blocked`] moving `step` (px) a time instead of 1 px straight up.
    /// WHY a separate step: aboard a tilted ship the world's up isn't the ship's up (`Terrain::unstick_step`). Straight
    /// up, (0, -1), it changes x by nothing at all, so the planet's unstick is exactly as before.
    fn rise_while_blocked_along(
        &mut self,
        limit: i64,
        step: (f64, f64),
        blocked: impl Fn(f64, f64) -> bool,
    ) {
        for _ in 0..limit.clamp(0, 256) {
            if !blocked(self.x, self.y) {
                return;
            }
            if step.0 != 0.0 {
                self.x += step.0;
            }
            self.y += step.1;
        }
    }

    /// Is the box more than half in water (and swimming switched on)? How deep is measured in `water.rs`.
    pub(crate) fn in_water<T: Terrain>(
        &self,
        terrain: &T,
        table: &MaterialTable,
        t: &Tuning,
    ) -> bool {
        let (x0, y0) = self.pixel();
        t.swimming && terrain.submerged(table, x0, y0, t.sim.water_displace) > 0.5
    }

    /// The water round the box this tick (rows under, feet wet, swimming), from `water.rs`. All empty with swimming
    /// off.
    fn water_contact<T: Terrain>(
        &self,
        terrain: &T,
        table: &MaterialTable,
        t: &Tuning,
    ) -> WaterContact {
        if !t.swimming {
            return WaterContact::default();
        }
        let (x0, y0) = self.pixel();
        let rows = terrain.wet_rows(table, x0, y0, t.sim.water_displace);
        WaterContact {
            rows: rows.iter().filter(|&&w| w).count() as i64,
            feet: rows[PLAYER_H as usize - 1],
            swimming: self.in_water(terrain, table, t),
            falling: terrain.falling_contact(table, x0, y0),
        }
    }

    /// Fix run 2 (E-0007, `water_fall.rs`): falling water touching the box carries you down. After the speed step
    /// (gravity, or swimming up, which SETS the speed), so it acts on swimmers and jumpers alike; it pulls your
    /// falling speed toward the top falling speed by `water.fall_push` × how much falling water is on you × the
    /// planet's g where you are. Fix run 3 (E-0008): aboard a ship too (its terrain reads the world's falling water at
    /// the box's spot in the world); "down" there is into the deck. Fix run 3 (I-0144): the speed it pulls toward is
    /// `top` (`max_fall`, or with `water.fall_push_swim_top` on, `max_fall` × the water's drag when swimming). WHY the
    /// switch: pulling a swimmer toward the dry top speed asks for a speed the next tick's gravity clamp takes away.
    fn carried_by_falling_water<T: Terrain>(
        &mut self,
        terrain: &T,
        t: &Tuning,
        falling: FallingContact,
        top: f64,
        dt: f64,
    ) {
        if !falling.any() || t.water.fall_push <= 0.0 {
            return;
        }
        let g = terrain.gravity_px(t, self.y) / t.gravity.max(1e-9); // the pull here, as a multiple of 1 g
        let share = falling.share();
        self.vy = crate::water_fall::carried_down(self.vy, share, t.water.fall_push, g, top, dt);
    }

    /// The water's surface (Hearty's play-test of water-lite, X-0017; water plan G-0014). Returns the vertical speed
    /// that holding jump in water gives this tick (used instead of gravity), or None for the normal rules. The exit
    /// jump sets `vy` itself and returns None, so gravity acts on it like on any other jump.
    ///
    /// With `dunk_to_rearm` on (default):
    /// - **The dunk**: being fully under water arms the exit jump. So does touching the ground (`grounded`: on the
    ///   ground at the start of this tick), however deep the water, so you're never stuck in a pool you just jumped
    ///   back into. WHY any ground (review V-0010, H6): the old rule only counted the ground with the body less than
    ///   half wet, and a dunk needs water deeper than you are, so a pool 12–16 px deep between walls was a trap:
    ///   treading water overrode the normal jump and nothing re-armed the exit jump.
    /// - **Swimming out**: armed, holding jump and swimming up, you keep swimming up until your feet leave the
    ///   water; that tick your upward speed is SET to `water_exit_jump` × `jump_speed`, the same height every time.
    ///   That spends it.
    /// - **Treading water**: not armed (and not touching the ground), holding jump rises only to the half-way line
    ///   (head out) and holds you there: no hop, however long you hold or however often you tap.
    ///
    /// Off: the old rule only (more than half under + jump held = swim up), for comparing.
    #[allow(clippy::too_many_arguments)]
    fn surface<T: Terrain>(
        &mut self,
        terrain: &T,
        table: &MaterialTable,
        t: &Tuning,
        input: &PlayerInput,
        water: WaterContact,
        grounded: bool,
        dt: f64,
    ) -> Option<f64> {
        if !t.dunk_to_rearm {
            self.swam_up = false;
            return (water.swimming && input.jump).then_some(-t.swim_speed);
        }
        if water.rows >= PLAYER_H || grounded {
            self.exit_armed = true; // the dunk (or the ground under you)
        }
        if !input.jump {
            self.swam_up = false;
            return None;
        }
        if self.exit_armed && self.swam_up && !water.feet {
            // Your feet just left the water while you swam up: the exit jump.
            self.sit_on_water(terrain, table, t, dt);
            self.vy = -t.water_exit_jump * t.jump_speed;
            self.exit_armed = false;
            self.swam_up = false;
            return None;
        }
        if self.exit_armed && (water.swimming || (self.swam_up && water.feet)) {
            self.swam_up = true;
            return Some(-t.swim_speed); // swimming up, all the way out
        }
        self.swam_up = false;
        if self.exit_armed || !water.feet {
            return None;
        }
        // Treading water: rise to the half-way line, never past it (WHY not just "swim up while more than half
        // under", the old rule: at 2 px a tick you overshot the line, fell back under it and swam up again, a
        // jittery bob), then hold still there.
        let over = water.rows - PLAYER_H / 2;
        if over > 0 {
            Some(-(t.swim_speed.min(over as f64 / dt)))
        } else if over >= -1 && self.vy <= 0.0 {
            Some(0.0)
        } else {
            None
        }
    }

    /// Just before an exit jump: put the box back down (by at most the distance one tick of swimming covers) to
    /// the lowest spot where its feet are still out of the water.
    ///
    /// WHY: swimming moves you 2 px a tick, so your feet leave the water anywhere from 0 to 2 px above the surface.
    /// Starting the jump from exactly the surface makes every exit jump the same height (the script checks ±1 px).
    fn sit_on_water<T: Terrain>(
        &mut self,
        terrain: &T,
        table: &MaterialTable,
        t: &Tuning,
        dt: f64,
    ) {
        self.y = self.y.floor();
        let most = (t.swim_speed * dt).ceil().max(0.0) as i64;
        for _ in 0..most {
            let (x0, y0) = self.pixel();
            let lower = terrain.wet_rows(table, x0, y0 + 1, t.sim.water_displace);
            if lower[PLAYER_H as usize - 1] || terrain.blocked(self.x, self.y + 1.0) {
                break;
            }
            self.y += 1.0;
        }
    }

    /// One tick of movement, with the built-in material table and no other players (tests use this).
    pub fn step(&mut self, world: &mut World, input: &PlayerInput, t: &Tuning, dt: f64) {
        self.step_with(world, &MaterialTable::builtin(), input, t, dt, &[]);
    }

    /// One tick of movement. `table` says which pixels are water and which are loose powder. `others` are the
    /// top-left pixels of every other player's box (water this body pushes aside never lands inside one). The world
    /// is changed only where the player's body pushes sand or water (each change is a swap; positions listed in
    /// `touched`). On the planet: the world plus this tick's falling pieces ([`WorldTerrain`]), then
    /// [`Player::step_on`].
    pub fn step_with(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        input: &PlayerInput,
        t: &Tuning,
        dt: f64,
        others: &[(i64, i64)],
    ) {
        // A second handle on this tick's piece mask (cheap: it's shared), so the terrain can borrow it while the
        // controller changes the player.
        let pieces = self.pieces.clone();
        let falling = self.falling_near.take();
        let mut terrain = WorldTerrain {
            world,
            pieces: pieces.as_deref(),
            falling: falling.as_ref(),
            rule: crate::water_fall::FallRule::of(t), // fix run 3 (I-0144)
        };
        self.step_on(&mut terrain, table, input, t, dt, others);
        self.falling_near = falling;
    }

    /// One tick of movement on any [`Terrain`] (Spike 1 M3 A2): the planet's (through [`Player::step_with`]) or, from
    /// M3 slice B, a ship's own frame. The steps are the file header's; the sand rules, pushing water aside and
    /// splashes happen only where the terrain has a world to change ([`Terrain::world_mut`]).
    pub(crate) fn step_on<T: Terrain>(
        &mut self,
        terrain: &mut T,
        table: &MaterialTable,
        input: &PlayerInput,
        t: &Tuning,
        dt: f64,
        others: &[(i64, i64)],
    ) {
        // Unstick (fix run 7, E-0037: at most the terrain's limit a tick: aboard, out of crumbs gradually). Fix run 11
        // (E-0072): in the terrain's own direction (aboard a tilted ship: the world's up, see `Terrain::unstick_step`).
        let limit = terrain.unstick_limit_px(self.x, self.y);
        let step = terrain.unstick_step(self.x, self.y);
        self.rise_while_blocked_along(limit, step, |x, y| terrain.ground_blocked(x, y));
        let start = self.pixel(); // where the box was, for which way water is pushed (step 6)
        self.water_pushed = 0; // step 6 counts it again (the gameplay log, fix run 2)
        let water = self.water_contact(terrain, table, t);
        let swimming = water.swimming;
        // In water everything is slower: running, gravity's pull and the top falling speed.
        let drag = if swimming { t.water_drag } else { 1.0 };
        // Sand rules are on unless "sand buries you" makes sand act like rock to your body; and only where there's
        // a world to push sand about in (a ship's frame has none).
        let sand = (!t.sand_buries_player && terrain.world().is_some()).then_some(table);
        let (x0, y0) = self.pixel();
        let mut around = match (sand, terrain.world()) {
            (Some(table), Some(world)) => sand::burial(world, table, x0, y0),
            _ => Burial::default(),
        };
        // Your own footprint doesn't hold you: the side depths count from where your feet were before they sank.
        // (Without this, sinking 3 px into a sand bed plus the little heaps it pushed up made a wall round you.)
        around.left = (around.left - self.sunk_px).max(0);
        around.right = (around.right - self.sunk_px).max(0);
        // Buried: sand over your head, or as deep as the wall depth on both sides. Then jump means struggle.
        let buried = sand.is_some() && (around.above > 0 || around.held() >= t.sand_wall_px);

        // 0. A push from outside (`extra_accel`: aboard a ship, the felt pull along its deck; M4: wind), BEFORE the
        //    speed step (Spike 1 M3 B3), so ground braking holds a standing player against it (on a deck rolled 20°
        //    the pull along it is g sin 20° = 308 px/s², and braking is 1,800 px/s²).
        //    WHY only when there is one: adding 0.0 turns a −0.0 speed into +0.0, and a sign check later could then
        //    go the other way; skipping it keeps today's numbers identical to the last bit.
        if self.extra_accel != (0.0, 0.0) {
            self.vx += self.extra_accel.0 * dt;
            self.vy += self.extra_accel.1 * dt;
        }

        // 1. Horizontal speed toward the target (slower with sand ahead of you).
        let dir = input.move_x.signum() as f64;
        let in_sand = sand_speed_factor(around.ahead(dir), t);
        let target = dir * t.run_speed * drag * if sand.is_some() { in_sand } else { 1.0 };
        let accel = match (self.on_ground, target != 0.0) {
            (true, true) => t.ground_accel,
            (true, false) => t.ground_decel,
            (false, true) => t.air_accel,
            (false, false) => t.air_decel,
        };
        // Spike 1 M4 slices 2 and 2b: the wind on you (`wind/players.rs`), never in water or under sand. None in calm and
        // in anything weaker than a heavy storm, so nothing below changes then. On foot it only makes a walk slower or
        // faster; in the air (or ⚠ always) it carries you. WHY not just `on_ground`: walking down a slope the feet
        // leave the ground for a few ticks at every step.
        let wind = (self.wind.take()).filter(|_| !swimming && !buried);
        let on_foot = wind.is_some()
            && (self.on_ground
                || (self.vy >= 0.0 && terrain.blocked(self.x, self.y + BLOCK_PX as f64)));
        let carried = wind.filter(|w| w.always || !on_foot); // sideways
        let (target, accel) = match (&carried, &wind) {
            (Some(w), _) => w.steer(target, accel, dir != 0.0),
            (None, Some(w)) => (w.walk(target), accel),
            (None, None) => (target, accel),
        };
        let wind = wind.filter(|w| w.always || !self.on_ground); // up and down, from here on
        if let Some(w) = carried.filter(|w| w.model == WindPlayerModel::Force) {
            self.vx += w.push.0 * dt; // ⚠ force: a push, before the speed step, as step 0's
        }
        self.vx = approach(self.vx, target, accel * dt);
        if input.move_x != 0 {
            self.facing = input.move_x.signum();
        }

        // 2. Jumping, with coyote time and a jump buffer. Out of sand the jump is weaker; buried, there's no jump
        //    (holding jump struggles instead, below).
        let grounded = self.on_ground; // before a jump this tick lifts you off it (the water's surface needs it)
        self.coyote = if self.on_ground {
            t.coyote_time
        } else {
            (self.coyote - dt).max(0.0)
        };
        let pressed = input.jump && (!self.jump_was_held || self.struggled);
        self.jump_was_held = input.jump;
        self.buffered_jump = if pressed {
            t.jump_buffer
        } else {
            (self.buffered_jump - dt).max(0.0)
        };
        if self.buffered_jump > 0.0 && self.coyote > 0.0 && !buried {
            let weaker = if sand.is_some() {
                sand_jump_factor(around.held(), t)
            } else {
                1.0
            };
            self.vy = -t.jump_speed * weaker;
            self.buffered_jump = 0.0;
            self.coyote = 0.0;
            self.on_ground = false;
        }
        let cut = match &wind {
            Some(w) => w.jump_cut(t.jump_cut_speed),
            None => t.jump_cut_speed,
        };
        if !input.jump && self.vy < -cut {
            self.vy = -cut; // let go early: short hop
        }

        // 2b. The water's surface (Hearty's play-test, X-0017): the exit jump, treading water, the dunk. See
        //     `surface` for the rules; it decides what holding jump does in water this tick.
        let swim = self.surface(terrain, table, t, input, water, grounded, dt);

        // 3. Gravity (scaled by this planet's g). Standing on the ground, gravity is skipped: otherwise it drags
        //    the box a fraction of a pixel into the ground every tick and the collision pushes it back out, a tiny
        //    up-and-down jitter (found by Hearty, 2026-12-10).
        //    In water, holding jump swims up instead (or, treading water at the surface, holds you still).
        if let Some(vy) = swim {
            self.vy = vy;
        } else if self.on_ground && self.vy >= 0.0 {
            self.vy = 0.0;
        } else {
            // The pull where the player is: the one gravity function (Spike 1 M0), asked of the terrain (Spike 1 M3
            // B3: in a ship's frame it's the felt pull into the deck).
            let pull = terrain.gravity_px(t, self.y) * drag;
            self.vy = (self.vy + pull * dt).min(t.max_fall * drag);
            if let Some(w) = &wind {
                self.vy = w.lift(self.vy, pull, t.air_decel, dt); // a fan or vent under you (M4 slice 2)
            }
        }
        // 3a. Falling water on you carries you down (fix run 2, E-0007; `water_fall.rs`). Fix run 3 (I-0144): with
        //     `water.fall_push_swim_top` on, a swimmer only up to the water's top speed (see the function).
        self.falling_contact = water.falling;
        let top = if t.water.fall_push_swim_top {
            t.max_fall * drag
        } else {
            t.max_fall
        };
        self.carried_by_falling_water(terrain, t, water.falling, top, dt);

        // 3b. Buried and holding jump: struggle up in bursts (sand rules on means there's a world to struggle in).
        match (sand, terrain.world_mut()) {
            (Some(table), Some(mut w)) if buried && input.jump && self.on_ground => {
                self.struggle(&mut w, table, t, around, dt);
                self.struggled = true;
            }
            _ => {
                self.struggle_wait = 0; // the first burst comes as soon as you start struggling
                self.struggled = false;
            }
        }

        // 4. Move, one pixel at most per check. A hard landing on sand sinks in a little first (the cushion).
        let cushion = match sand {
            Some(_) if !self.on_ground && self.vy > 0.0 => self.landing_cushion(t),
            _ => 0,
        };
        let vx = match &carried {
            Some(w) => self.vx + w.drift(), // `drift`: carried along besides your own speed
            None => self.vx,
        };
        self.move_x(terrain, sand, t, vx * dt);
        self.move_y(terrain, sand, self.vy * dt, cushion);
        if let Some(width) = terrain.wraps() {
            self.x = self.x.rem_euclid(width as f64);
        }
        self.on_ground = terrain.blocked(self.x, self.y + 1.0);

        // 5. Feet sink into sand you stand on. Not with sand over your head (then you're under the sand, not
        //    standing on it), and not while struggling: sinking undid each struggle burst straight away (found by
        //    the struggle tests: up 1 px, then the feet sank 1 px back).
        let struggling = buried && input.jump;
        if !self.on_ground {
            self.sunk_px = 0; // off the ground: the next landing starts fresh
        } else if let Some(table) = sand
            && around.above == 0
            && !struggling
            && let Some(mut w) = terrain.world_mut()
        {
            self.sink_feet(&mut w, table, t, dt);
        }

        // 6. Water-lite (G-0014): push the water out of the space the body now fills, so the pool rises round you.
        //    Never ahead of the body (see water::displace), so it needs this tick's move; never into another
        //    player's box. Only where there's a world to change.
        if t.sim.water_displace
            && let Some(mut w) = terrain.world_mut()
        {
            self.push_water_aside(&mut w, table, t, start, dt, others);
        }
    }

    /// Step 6 of the tick on the planet: splash (moving fast, part of the water the box now fills flies out), then
    /// push the rest of it aside. `start` is where the box was at the start of the tick (which way it moved).
    fn push_water_aside(
        &mut self,
        w: &mut WorldTerrain<'_>,
        table: &MaterialTable,
        t: &Tuning,
        start: (i64, i64),
        dt: f64,
        others: &[(i64, i64)],
    ) {
        let (x1, y1) = self.pixel();
        let width = w.world.size().width_px();
        let mut dx = x1 - start.0;
        if dx.abs() > width / 2 {
            dx -= width * dx.signum(); // crossed the wrap seam: the short way round
        }
        // Splash (M4 slice 4, `splash.rs`): moving fast, part of the water the box now fills flies out instead.
        let speed = (dx as f64 / dt, (y1 - start.1) as f64 / dt);
        let rule = SplashRule::new(&t.particles, ((x1 as u64) << 32) ^ (y1 as u64))
            .with_depth(t.water.splash_depth()) // Spike 1: only near the surface (GP-04)
            .at_gravity(
                &t.gravity_here(x1 as f64, y1 as f64), // gravity everywhere S2: speeds × √g here
                t.water.splashes_follow_gravity,
            )
            .speed_at_most(t.particles.splash_speed); // ...but your top fall speed doesn't follow g
        let drops =
            splash::from_player_box(w.world, table, &rule, (x1, y1), speed, &mut self.touched);
        let thrown = drops.len();
        self.splashed.extend(drops);
        let body = water::Body {
            corner: (x1, y1),
            moved: (dx, y1 - start.1),
            reach: t.displace_lift_px,
            others,
            pieces: w.pieces,
            flows_past: t.water.flows_past, // fix run 2 (I-0135)
            flows_past_px: t.water.flows_past_px.max(0), // fix run 3 (I-0144)
            // Fix run 10a (E-0051/E-0065): never a pillar on the sea over you (`water::sea_ceiling`).
            sea_ceiling: water::sea_ceiling(
                w.world,
                table,
                w.pieces,
                (x1, y1),
                (t.water.push_rise_px(), t.displace_lift_px),
            ),
        };
        let pushed = water::displace(w.world, table, &body, &mut self.touched);
        // Fix run 9 (E-0049): standing still, water still goes round you (`water_round.rs`). Only while the box
        // didn't move this tick: moving, `flows_past` already sends the water behind you, and a jump out of a pool
        // must find the water exactly as before (`water-exit-jump`).
        let still = dx == 0 && y1 == start.1;
        let round = crate::water_round::flow_round_box(
            w.world,
            table,
            (x1, y1),
            others,
            w.pieces,
            if still { t.water.flows_round_px } else { 0 },
            &mut self.touched,
        );
        self.water_pushed = (thrown + pushed + round) as u32; // for the gameplay log (fix run 2)
    }

    /// Move sideways by `dx`, one pixel at most per check. With sand rules on (`sand` = the material table), sand
    /// in the way is pushed aside by your feet, or ploughed through slowly, unless it's wall-deep.
    fn move_x<T: Terrain>(
        &mut self,
        terrain: &mut T,
        sand: Option<&MaterialTable>,
        t: &Tuning,
        dx: f64,
    ) {
        let n = dx.abs().ceil().max(1.0);
        let step = dx / n;
        for _ in 0..n as i64 {
            let nx = self.x + step;
            if !terrain.blocked(nx, self.y) {
                self.x = nx;
                continue;
            }
            // Sand at your feet (up to the feet depth, or one pixel up a sand slope): push it, full speed. This
            // comes before stepping up, so walking on sand doesn't climb on top of it every pixel (that bobbed).
            // Never into a falling piece, though.
            let piece_ahead = terrain.in_piece(nx, self.y);
            if let Some(table) = sand
                && !piece_ahead
                && let Some(mut w) = terrain.world_mut()
                && self.push_with_feet(&mut w, table, t, nx)
            {
                continue;
            }
            // A small firm bump: step up onto it if we're on the ground and there's room.
            let up = if self.on_ground {
                (1..=t.step_up_px).find(|s| !terrain.blocked(nx, self.y - *s as f64))
            } else {
                None
            };
            if let Some(s) = up {
                self.x = nx;
                self.y -= s as f64;
                continue;
            }
            // A piece ahead that's too tall to step onto is a wall (review V-0010, H4). WHY stop here: ploughing
            // looks only at the world's pixels, and a piece's pixels aren't in the world, so it would walk you into
            // the piece and Rapier would shove the piece along with unlimited force.
            if piece_ahead {
                self.vx = 0.0;
                return;
            }
            // Deeper sand: plough through it (the speed was already cut by its depth) unless it's wall-deep.
            if let Some(table) = sand
                && let Some(mut w) = terrain.world_mut()
                && self.plough(&mut w, table, t, nx)
            {
                continue;
            }
            self.vx = 0.0;
            return;
        }
    }

    /// The pixel column the box enters by moving to `nx`, and the column it leaves (whose pixels are free, since
    /// the box was there).
    fn columns_for(&self, nx: f64) -> (i64, i64) {
        let (old, new) = (self.x.floor() as i64, nx.floor() as i64);
        if new > old {
            (new + PLAYER_W - 1, old) // moving right: enter on the right, leave on the left
        } else {
            (new, old + PLAYER_W - 1)
        }
    }

    /// Try to move to `nx` pushing sand with the feet: the column entered may hold powder only in its bottom
    /// `sand_feet_px` rows (and nothing firm), at the same height or one pixel up (walking up a sand slope, on the
    /// ground). That powder goes to the same rows of the column just left, so sand closes in behind you.
    fn push_with_feet(
        &mut self,
        w: &mut WorldTerrain<'_>,
        table: &MaterialTable,
        t: &Tuning,
        nx: f64,
    ) -> bool {
        let (enter, leave) = self.columns_for(nx);
        let (_, y0) = self.pixel();
        let nx0 = nx.floor() as i64;
        let feet = t.sand_feet_px.clamp(0, PLAYER_H - 1);
        let lifts: &[i64] = if self.on_ground { &[0, 1] } else { &[0] };
        for &lift in lifts {
            let top = y0 - lift;
            // Lifting: the row above the head must be clear all the way across.
            if lift > 0
                && (w.world.any_solid(nx0, top, nx0 + PLAYER_W, y0)
                    || (nx0..nx0 + PLAYER_W).any(|x| w.piece_at(x, top)))
            {
                continue;
            }
            let rows = top..top + PLAYER_H;
            let first_foot_row = top + PLAYER_H - feet;
            let ok = rows.clone().all(|r| {
                let c = w.world.get_cell(enter, r);
                !w.firm_at(table, enter, r) && (r >= first_foot_row || !sand::is_powder(table, c))
            });
            if !ok {
                continue;
            }
            for r in rows {
                if sand::is_powder(table, w.world.get_cell(enter, r)) {
                    sand::swap(w.world, (enter, r), (leave, r), &mut self.touched);
                }
            }
            self.x = nx;
            self.y -= lift as f64;
            return true;
        }
        false
    }

    /// Plough sideways into deeper sand: the column entered holds powder and nothing firm, and its depth (from
    /// the feet up) is less than the wall depth. All its powder goes to the column just left.
    fn plough(
        &mut self,
        w: &mut WorldTerrain<'_>,
        table: &MaterialTable,
        t: &Tuning,
        nx: f64,
    ) -> bool {
        let (enter, leave) = self.columns_for(nx);
        let (_, y0) = self.pixel();
        let rows = y0..y0 + PLAYER_H;
        if rows.clone().any(|r| w.firm_at(table, enter, r)) {
            return false;
        }
        let depth =
            sand::depth_up(w.world, table, enter, y0 + PLAYER_H - 1, PLAYER_H) - self.sunk_px;
        if depth >= t.sand_wall_px {
            return false; // wall-deep: sideways is impossible (your own footprint doesn't count)
        }
        for r in rows {
            if sand::is_powder(table, w.world.get_cell(enter, r)) {
                sand::swap(w.world, (enter, r), (leave, r), &mut self.touched);
            }
        }
        self.x = nx;
        true
    }

    /// Move up or down by `dy`, one pixel at most per check. Going up, sand is a ceiling (only struggling gets
    /// through it). Landing on sand with a `cushion` sinks up to that many pixels into it at once.
    fn move_y<T: Terrain>(
        &mut self,
        terrain: &mut T,
        sand: Option<&MaterialTable>,
        dy: f64,
        cushion: i64,
    ) {
        let n = dy.abs().ceil().max(1.0);
        let step = dy / n;
        for _ in 0..n as i64 {
            let ny = self.y + step;
            if !terrain.blocked(self.x, ny) {
                self.y = ny;
                continue;
            }
            if step > 0.0 {
                self.y = self.y.floor(); // landed: sit exactly on the pixel grid
                let on_piece = terrain.in_piece(self.x, ny);
                if let Some(table) = sand
                    && !on_piece
                    && let Some(mut w) = terrain.world_mut()
                {
                    self.sink(&mut w, table, cushion, cushion);
                }
            }
            self.vy = 0.0;
            return;
        }
    }

    /// How many pixels a landing at the current falling speed sinks into sand: `landing_cushion_px` at 300 px/s
    /// and 1 g, in proportion to the speed and the gravity here, never as deep as the wall depth. Gravity
    /// everywhere (S0): the gravity at the player from the one source (exactly `planet_g` below the hold height).
    fn landing_cushion(&self, t: &Tuning) -> i64 {
        let g = t.gravity_here(self.x, self.y).g;
        let px = t.landing_cushion_px * (self.vy / 300.0) * g;
        (px.round() as i64).clamp(0, (t.sand_wall_px - 1).max(0))
    }

    /// Sink up to `px` pixels straight down into the loose sand under the box, pushing it aside, but never further
    /// than `deepest` px below the sand surface round you ([`sand::surround_depth`]). Stops early at anything firm
    /// (or if there's nowhere to push the sand). Returns how many pixels it sank.
    ///
    /// WHY the surface limit: without it, every landing sank you afresh, so hopping on the spot dug you a few
    /// pixels deeper each time until you were buried. Now a second landing in your own footprint sinks no further.
    fn sink(
        &mut self,
        w: &mut WorldTerrain<'_>,
        table: &MaterialTable,
        px: i64,
        deepest: i64,
    ) -> i64 {
        let mut sank = 0;
        while sank < px {
            let (x0, y0) = self.pixel();
            let below = y0 + PLAYER_H;
            if sand::surround_depth(w.world, table, x0, y0) >= deepest
                || (x0..x0 + PLAYER_W).any(|x| w.piece_at(x, below))
                || !sand::clear_row_below(w.world, table, w.pieces, x0, y0, &mut self.touched)
            {
                break;
            }
            self.y += 1.0;
            self.sunk_px += 1;
            sank += 1;
        }
        sank
    }

    /// Feet sink into sand while you stand (or walk) on it: at `sink_speed` × g, down to `feet_sink_px` × g
    /// (rounded; never as deep as the wall depth). Only onto loose powder: anything firm under you stops it.
    fn sink_feet(&mut self, w: &mut WorldTerrain<'_>, table: &MaterialTable, t: &Tuning, dt: f64) {
        let (x0, y0) = self.pixel();
        if (x0..x0 + PLAYER_W).any(|x| w.firm_at(table, x, y0 + PLAYER_H)) {
            self.sunk_px = 0; // standing on something firm: a fresh start when you next stand on sand
            self.sink_progress = 0.0;
            return;
        }
        let g = t.gravity_here(self.x, self.y).g; // gravity everywhere (S0): the one source, at the player
        let limit =
            ((t.feet_sink_px as f64 * g).round() as i64).clamp(0, (t.sand_wall_px - 1).max(0));
        if self.sunk_px >= limit {
            self.sink_progress = 0.0;
            return;
        }
        self.sink_progress += t.sink_speed * g * dt;
        let whole = (self.sink_progress.floor() as i64).min(limit - self.sunk_px);
        if whole > 0 {
            self.sink_progress -= whole as f64;
            if self.sink(w, table, whole, limit) < whole {
                self.sink_progress = 0.0; // couldn't go further (rock below, or walled in)
            }
        }
    }

    /// Buried and holding jump: every so often a burst lifts you a few pixels (1 to `struggle_burst_px`, at
    /// random), then a random pause: about `struggle_gap_s`, times the planet's gravity, longer the deeper you are.
    fn struggle(
        &mut self,
        w: &mut WorldTerrain<'_>,
        table: &MaterialTable,
        t: &Tuning,
        around: Burial,
        dt: f64,
    ) {
        if self.struggle_wait > 0 {
            self.struggle_wait -= 1;
            return;
        }
        self.struggle_count += 1;
        // Copies, so the dice don't hold on to `self` while the bursts below move it.
        let (count, id) = (self.struggle_count, self.id as i64);
        let roll = |k: i64| hash01(count, id, k);
        let burst = 1 + (roll(1) * t.struggle_burst_px.max(1) as f64) as i64;
        for _ in 0..burst {
            if !self.struggle_up_one(w, table) {
                break;
            }
        }
        let depth = (around.above + around.left.max(around.right)) as f64;
        let g = t.gravity_here(self.x, self.y).g; // gravity everywhere (S0): the one source, at the player
        let gap_s = t.struggle_gap_s * g * (1.0 + depth / t.struggle_depth_px.max(1.0));
        let uneven = 0.5 + roll(2); // half to one and a half times the average
        self.struggle_wait = (gap_s * uneven / dt).round().max(0.0) as u32;
    }

    /// Climb one pixel up out of sand. Sand over the head goes down to the row under the feet (it flows round
    /// you). With nothing over the head, the top pixel of the sand beside you on each side goes under your feet
    /// instead, so you have something to stand on. False if rock is over your head or there's no sand to use.
    fn struggle_up_one(&mut self, w: &mut WorldTerrain<'_>, table: &MaterialTable) -> bool {
        let (x0, y0) = self.pixel();
        let (above, bottom) = (y0 - 1, y0 + PLAYER_H - 1);
        let row: Vec<u8> = (x0..x0 + PLAYER_W)
            .map(|x| w.world.get_cell(x, above))
            .collect();
        if (x0..x0 + PLAYER_W).any(|x| w.firm_at(table, x, above)) {
            return false;
        }
        if row.iter().any(|&c| sand::is_powder(table, c)) {
            for (i, &c) in row.iter().enumerate() {
                if sand::is_powder(table, c) {
                    let x = x0 + i as i64;
                    sand::swap(w.world, (x, above), (x, bottom), &mut self.touched);
                }
            }
        } else {
            let mut found = false;
            for (side, under) in [(x0 - 1, x0), (x0 + PLAYER_W, x0 + PLAYER_W - 1)] {
                let d = sand::depth_up(w.world, table, side, bottom, PLAYER_H);
                if d > 0 {
                    sand::swap(
                        w.world,
                        (side, bottom - d + 1),
                        (under, bottom),
                        &mut self.touched,
                    );
                    found = true;
                }
            }
            if !found {
                return false;
            }
        }
        self.y -= 1.0;
        // `sunk_px` is NOT lowered here on purpose: the sand you climb onto is packed under you, so your feet
        // don't sink back into it. (Lowering it made the feet sink 1 px straight back after every burst, and
        // struggling never got anywhere; found by the struggle tests.)
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::Material;

    /// Fix run 3 (I-0144 review point): with `water.fall_push_swim_top` on, a swimmer sinking under falling water is
    /// carried down no faster than the water's top speed (`max_fall` × `water_drag`). Off (the default, today's rule)
    /// falling water pulls them toward the DRY top speed, a speed the next tick's gravity clamp takes away again.
    #[test]
    fn falling_water_carries_a_swimmer_down_no_faster_than_the_water_top_speed() {
        let table = MaterialTable::builtin();
        let mut w = flat_world(); // dirt from y 200 down
        let width = w.size().width_px();
        for y in 60..200 {
            for x in 40..160 {
                w.set_cell(x, y, Material::Water as u8); // a deep pool, held up by the floor
            }
        }
        // Falling counters over the box's own columns only (a stream onto the head; the pool beside stays a body).
        let mut falling = sa_sim::water::Falling::new(w.size());
        for y in (0..200).rev() {
            // bottom up: `fell` moves the counter from (x, y - 1) to (x, y), so going down would carry one along
            for x in 100..100 + PLAYER_W {
                falling.fell(x, y - 1, width, 1, 1, false);
            }
        }
        let fastest_with = |swim_top: bool| {
            let mut t = Tuning::default();
            t.water.fall_push_swim_top = swim_top;
            let (mut w, mut p) = (w.clone(), Player::new(0, 100.0, 70.0));
            let (mut fastest, mut felt): (f64, bool) = (0.0, false);
            for _ in 0..30 {
                let rule = crate::water_fall::FallRule::default();
                p.falling_near = FallingNear::round_box(&falling, width, p.pixel(), &rule);
                p.step_with(&mut w, &table, &PlayerInput::default(), &t, 1.0 / 60.0, &[]);
                felt |= p.falling_contact.any();
                fastest = fastest.max(p.vy);
            }
            assert!(felt, "the stream touched the swimmer");
            fastest
        };
        let d = Tuning::default();
        let top = d.max_fall * d.water_drag;
        let on = fastest_with(true);
        assert!(
            on <= top + 1e-9,
            "{on:.1} px/s, the water's top speed is {top:.1}"
        );
        assert!(on > 0.8 * top, "carried down: {on:.1} px/s");
        // Off (today): past the water's top speed (measured 312.5 px/s, 21 Dec).
        assert!(fastest_with(false) > top + 10.0);
    }

    fn run(p: &mut Player, w: &mut World, input: PlayerInput, ticks: u32) {
        let t = Tuning::default();
        for _ in 0..ticks {
            p.step(w, &input, &t, 1.0 / 60.0);
        }
    }

    #[test]
    fn jump_height_matches_the_tuning() {
        let mut w = flat_world();
        let mut p = Player::new(0, 100.0, 170.0);
        run(&mut p, &mut w, PlayerInput::default(), 60); // land
        let ground_y = p.y;
        let t = Tuning::default();
        let mut highest = ground_y;
        let held = PlayerInput {
            jump: true,
            ..Default::default()
        };
        for _ in 0..60 {
            p.step(&mut w, &held, &t, 1.0 / 60.0);
            highest = highest.min(p.y);
        }
        let rise = ground_y - highest;
        let expected = t.jump_speed * t.jump_speed / (2.0 * t.gravity * t.planet_g);
        assert!(
            (rise - expected).abs() < 4.0,
            "rose {rise:.1} px, expected about {expected:.1}"
        );
    }

    #[test]
    fn standing_still_does_not_jitter() {
        let mut w = flat_world();
        let t = Tuning::default();
        let mut p = Player::new(0, 100.0, 170.0);
        run(&mut p, &mut w, PlayerInput::default(), 60);
        let rest = p.y;
        for _ in 0..30 {
            p.step(&mut w, &PlayerInput::default(), &t, 1.0 / 60.0);
            assert_eq!(
                p.y, rest,
                "the player must stay exactly still on the ground"
            );
            assert!(p.on_ground);
        }
        assert_eq!(rest.fract(), 0.0, "resting on a whole pixel");
    }

    #[test]
    fn lower_gravity_jumps_higher() {
        let peak = |g: f64| {
            let mut w = flat_world();
            let t = Tuning {
                planet_g: g,
                ..Tuning::default()
            };
            let mut p = Player::new(0, 100.0, 170.0);
            for _ in 0..240 {
                p.step(&mut w, &PlayerInput::default(), &t, 1.0 / 60.0);
            }
            let start = p.y;
            let mut top = start;
            for _ in 0..240 {
                p.step(
                    &mut w,
                    &PlayerInput {
                        jump: true,
                        ..Default::default()
                    },
                    &t,
                    1.0 / 60.0,
                );
                top = top.min(p.y);
            }
            start - top
        };
        let (earth, moonish, heavy) = (peak(1.0), peak(0.5), peak(2.0));
        assert!(
            (moonish / earth - 2.0).abs() < 0.2,
            "half the gravity, twice the height: {earth:.1} vs {moonish:.1}"
        );
        assert!(
            (earth / heavy - 2.0).abs() < 0.3,
            "double the gravity, half the height: {earth:.1} vs {heavy:.1}"
        );
    }

    #[test]
    fn a_short_tap_jumps_lower_than_holding() {
        let t = Tuning::default();
        let peak = |hold_ticks: u32| {
            let mut w = flat_world();
            let mut p = Player::new(0, 100.0, 170.0);
            run(&mut p, &mut w, PlayerInput::default(), 60);
            let start = p.y;
            let mut top = start;
            for i in 0..60 {
                let jump = i < hold_ticks;
                p.step(
                    &mut w,
                    &PlayerInput {
                        jump,
                        ..Default::default()
                    },
                    &t,
                    1.0 / 60.0,
                );
                top = top.min(p.y);
            }
            start - top
        };
        assert!(
            peak(3) < peak(40) * 0.6,
            "tap {} vs hold {}",
            peak(3),
            peak(40)
        );
    }

    #[test]
    fn walls_stop_you_but_small_bumps_dont() {
        let mut w = flat_world();
        // A 5-px bump at x 140..148 (walkable) and a 2-block wall at x 200.
        for x in 140..148 {
            for y in 195..200 {
                w.set(x, y, Material::Dirt);
            }
        }
        w.fill_block(25, 23, Material::Stone);
        w.fill_block(25, 24, Material::Stone);
        let mut p = Player::new(0, 100.0, 170.0);
        run(
            &mut p,
            &mut w,
            PlayerInput {
                move_x: 1,
                ..Default::default()
            },
            180,
        );
        assert!(p.x > 150.0, "should have stepped over the bump, at {}", p.x);
        // The box occupies whole pixels from floor(x) (that's what collision and drawing use).
        assert!(
            p.x.floor() as i64 + PLAYER_W <= 200,
            "the wall must stop us, at {}",
            p.x
        );
        assert!(!box_blocked(&w, p.x, p.y), "never inside the ground");
    }

    #[test]
    fn a_six_pixel_bump_needs_a_jump() {
        let mut w = flat_world();
        for x in 140..148 {
            for y in 194..200 {
                w.set(x, y, Material::Dirt);
            }
        }
        let mut p = Player::new(0, 100.0, 170.0);
        run(
            &mut p,
            &mut w,
            PlayerInput {
                move_x: 1,
                ..Default::default()
            },
            120,
        );
        assert!(
            p.x.floor() as i64 + PLAYER_W <= 140,
            "6 px is more than the 5 px step-up, at {}",
            p.x
        );
    }

    #[test]
    fn walking_across_the_seam_wraps() {
        let mut w = flat_world();
        let width = w.size().width_px() as f64;
        let mut p = Player::new(0, width - 30.0, 170.0);
        run(
            &mut p,
            &mut w,
            PlayerInput {
                move_x: 1,
                ..Default::default()
            },
            60,
        );
        assert!(p.x < 100.0, "should have wrapped to the start, at {}", p.x);
        assert!(p.on_ground);
    }

    // ---- Sand (M3b plan, G-0013) ----

    const SAND: u8 = Material::Sand as u8;

    /// Fill a rectangle (ends excluded) with sand.
    fn sand_rect(w: &mut World, x0: i64, y0: i64, x1: i64, y1: i64) {
        for y in y0..y1 {
            for x in x0..x1 {
                w.set_cell(x, y, SAND);
            }
        }
    }

    fn sand_count(w: &World) -> usize {
        (0..260)
            .flat_map(|y| (0..400).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == SAND)
            .count()
    }

    /// Stand at x 100 on the flat world, then run right for `ticks`. Returns the player and the distance run.
    fn run_right(w: &mut World, t: &Tuning, ticks: u32) -> (Player, f64) {
        let mut p = Player::new(0, 100.0, 178.0);
        for _ in 0..30 {
            p.step(w, &PlayerInput::default(), t, 1.0 / 60.0);
        }
        let x0 = p.x;
        let right = PlayerInput {
            move_x: 1,
            ..Default::default()
        };
        for _ in 0..ticks {
            p.step(w, &right, t, 1.0 / 60.0);
        }
        let ran = p.x - x0;
        (p, ran)
    }

    #[test]
    fn the_speed_factor_follows_the_depth_table() {
        let t = Tuning::default(); // feet 3, wall 12
        assert_eq!(sand_speed_factor(0, &t), 1.0);
        assert_eq!(sand_speed_factor(3, &t), 1.0);
        assert!((sand_speed_factor(8, &t) - 4.0 / 9.0).abs() < 1e-9);
        assert_eq!(sand_speed_factor(12, &t), 0.0);
        assert_eq!(sand_speed_factor(30, &t), 0.0);
    }

    #[test]
    fn shallow_sand_is_pushed_aside_by_your_feet_at_full_speed() {
        let t = Tuning::default();
        let (_, on_rock) = run_right(&mut flat_world(), &t, 60);
        let mut w = flat_world();
        sand_rect(&mut w, 120, 197, 260, 200); // 3 px of sand on the ground
        let before = sand_count(&w);
        let (p, in_sand) = run_right(&mut w, &t, 60);
        assert!(
            (in_sand - on_rock).abs() < 3.0,
            "full speed: {in_sand:.1} vs {on_rock:.1} on bare ground"
        );
        assert_eq!(sand_count(&w), before, "sand is conserved");
        assert!(!box_blocked(&w, p.x, p.y), "never inside the sand");
    }

    #[test]
    fn sand_between_feet_and_wall_depth_slows_you() {
        let t = Tuning::default();
        let (_, on_rock) = run_right(&mut flat_world(), &t, 60);
        let mut w = flat_world();
        sand_rect(&mut w, 112, 192, 300, 200); // 8 px deep from x 112
        let before = sand_count(&w);
        let (p, ran) = run_right(&mut w, &t, 60);
        assert!(
            ran > 10.0 && ran < on_rock * 0.7,
            "slowed by 8 px of sand: {ran:.1} vs {on_rock:.1}"
        );
        assert_eq!(sand_count(&w), before);
        assert!(!box_blocked(&w, p.x, p.y));
    }

    #[test]
    fn sand_as_deep_as_the_wall_depth_stops_you_sideways() {
        let t = Tuning::default();
        let mut w = flat_world();
        sand_rect(&mut w, 140, 170, 160, 200); // 30 px tall
        let before = w.fingerprint();
        let (p, _) = run_right(&mut w, &t, 90);
        assert_eq!(
            p.x.floor() as i64 + PLAYER_W,
            140,
            "stopped right at the sand: x {}",
            p.x
        );
        assert_eq!(w.fingerprint(), before, "nothing was pushed");
        // Exactly the wall depth stops you too; one less lets you plough in (slowly).
        let mut w = flat_world();
        sand_rect(&mut w, 140, 188, 160, 200); // 12 px
        assert_eq!(run_right(&mut w, &t, 90).0.x.floor() as i64 + PLAYER_W, 140);
        let mut w = flat_world();
        sand_rect(&mut w, 140, 189, 160, 200); // 11 px
        assert!(run_right(&mut w, &t, 90).0.x.floor() as i64 + PLAYER_W > 140);
    }

    #[test]
    fn walking_up_a_sand_slope_works() {
        let t = Tuning::default();
        let mut w = flat_world();
        for x in 120..200 {
            let h = (x - 119).min(40); // a 45-degree slope, 1 px up per px across
            sand_rect(&mut w, x, 200 - h, x + 1, 200);
        }
        let before = sand_count(&w);
        let start_y = 178.0;
        let (p, ran) = run_right(&mut w, &t, 60);
        assert!(ran > 50.0, "walked up the slope: {ran:.1}");
        assert!(p.y < start_y - 20.0, "and rose with it: y {}", p.y);
        assert_eq!(sand_count(&w), before);
    }

    #[test]
    fn with_sand_burying_you_a_sand_wall_stops_you_like_rock() {
        let mut w = flat_world();
        sand_rect(&mut w, 140, 190, 160, 200); // only 10 px: you could plough into it normally
        let t = Tuning {
            sand_buries_player: true,
            ..Tuning::default()
        };
        let before = w.fingerprint();
        let (p, _) = run_right(&mut w, &t, 90);
        assert!(
            p.x.floor() as i64 + PLAYER_W <= 140,
            "stopped at the sand: x {}",
            p.x
        );
        assert_eq!(w.fingerprint(), before);
    }

    #[test]
    fn fixed_sand_is_firm_ground_not_something_to_push() {
        let mut w = flat_world();
        for x in 140..160 {
            for y in 197..200 {
                w.set_cell(x, y, Material::Sand as u8 | sa_world::FIXED);
            }
        }
        let t = Tuning {
            step_up_px: 0,
            ..Tuning::default()
        };
        let (p, _) = run_right(&mut w, &t, 90);
        assert!(p.x.floor() as i64 + PLAYER_W <= 140, "x {}", p.x);
    }

    /// A sand bed from row 180 down to the dirt (row 200), x 40..300; the player dropped onto it at x 100 from
    /// `drop` px above the surface, then left standing for 2 s. Returns how far the feet ended below the surface.
    fn feet_below_surface(t: &Tuning, drop: f64) -> (i64, World) {
        let mut w = flat_world();
        sand_rect(&mut w, 40, 180, 300, 200);
        let mut p = Player::new(0, 100.0, 180.0 - PLAYER_H as f64 - drop);
        for _ in 0..240 {
            p.step(&mut w, &PlayerInput::default(), t, 1.0 / 60.0);
        }
        (p.y.floor() as i64 + PLAYER_H - 180, w)
    }

    #[test]
    fn feet_sink_into_sand_and_leave_heaps_either_side() {
        let t = Tuning {
            landing_cushion_px: 0.0,
            ..Tuning::default()
        };
        let mut w = flat_world();
        sand_rect(&mut w, 40, 180, 300, 200);
        let before = sand_count(&w);
        let (sunk, w2) = feet_below_surface(&t, 0.0);
        assert_eq!(sunk, 3, "feet sink 3 px at 1 g");
        assert_eq!(sand_count(&w2), before, "pushed aside, never lost");
        let heap = |x0: i64, x1: i64| {
            (x0..x1)
                .flat_map(|x| (170..180).map(move |y| (x, y)))
                .filter(|&(x, y)| w2.get_cell(x, y) == SAND)
                .count()
        };
        assert!(
            heap(90, 100) > 0 && heap(110, 120) > 0,
            "footprint heaps on both sides"
        );
        assert!(w.get_cell(100, 178) == 0);
    }

    #[test]
    fn heavier_planets_sink_you_deeper_and_the_moon_hardly_at_all() {
        let at = |g: f64| {
            let t = Tuning {
                planet_g: g,
                landing_cushion_px: 0.0,
                ..Tuning::default()
            };
            feet_below_surface(&t, 0.0).0
        };
        assert_eq!(at(1.0), 3);
        assert_eq!(at(2.5), 8, "3 × 2.5 = 7.5, rounded");
        assert_eq!(at(0.16), 0, "3 × 0.16 = 0.48, rounded");
        assert_eq!(at(5.0), 11, "never as deep as the wall depth");
    }

    #[test]
    fn landing_on_sand_cushions_more_from_higher_falls() {
        let t = Tuning::default();
        let (low, _) = feet_below_surface(&t, 2.0);
        let (high, w) = feet_below_surface(&t, 120.0);
        assert_eq!(low, 3, "a small drop: just the feet");
        assert!(
            high > low + 2,
            "a 120 px fall sinks deeper: {high} vs {low}"
        );
        let mut fresh = flat_world();
        sand_rect(&mut fresh, 40, 180, 300, 200);
        assert_eq!(sand_count(&w), sand_count(&fresh), "sand is conserved");
        let off = Tuning {
            landing_cushion_px: 0.0,
            ..Tuning::default()
        };
        assert_eq!(feet_below_surface(&off, 120.0).0, 3, "cushion off");
    }

    /// The highest point (px above the start) of one held jump.
    fn jump_peak(w: &mut World, p: &mut Player, t: &Tuning) -> f64 {
        let start = p.y;
        let mut top = start;
        let jump = PlayerInput {
            jump: true,
            ..Default::default()
        };
        for _ in 0..60 {
            p.step(w, &jump, t, 1.0 / 60.0);
            top = top.min(p.y);
        }
        start - top
    }

    #[test]
    fn hopping_on_the_spot_does_not_dig_you_in() {
        let t = Tuning::default();
        let mut w = flat_world();
        sand_rect(&mut w, 40, 160, 300, 200); // a deep bed, surface at row 160
        let mut p = Player::new(0, 100.0, 160.0 - PLAYER_H as f64);
        run(&mut p, &mut w, PlayerInput::default(), 60);
        let first = p.y.floor() as i64 + PLAYER_H - 160;
        for _ in 0..8 {
            jump_peak(&mut w, &mut p, &t); // one held jump, landing back in the same footprint
            run(&mut p, &mut w, PlayerInput::default(), 30);
        }
        let after = p.y.floor() as i64 + PLAYER_H - 160;
        assert_eq!(first, 3, "feet sink 3 px");
        assert!(
            after <= first + 3,
            "eight hops later the feet are {after} px down (first {first}): no digging in"
        );
        assert!(p.on_ground);
    }

    #[test]
    fn a_jump_out_of_sand_is_lower_than_from_rock() {
        let t = Tuning::default();
        let mut rock = flat_world();
        let mut p = Player::new(0, 100.0, 178.0);
        run(&mut p, &mut rock, PlayerInput::default(), 30);
        let from_rock = jump_peak(&mut rock, &mut p, &t);
        let mut w = flat_world();
        sand_rect(&mut w, 40, 180, 300, 200);
        let mut q = Player::new(0, 100.0, 158.0);
        run(&mut q, &mut w, PlayerInput::default(), 60);
        let from_sand = jump_peak(&mut w, &mut q, &t);
        assert!(
            from_sand < from_rock * 0.9 && from_sand > from_rock * 0.4,
            "weaker, but still a jump: {from_sand:.1} vs {from_rock:.1}"
        );
    }

    /// The player standing on the ground (feet on row 199) with sand from row `top` down to the ground, `side` px
    /// either side of the box and over the head (the box itself is empty).
    fn buried(top: i64, side: i64) -> (World, Player) {
        let mut w = flat_world();
        sand_rect(&mut w, 100 - side, top, 110 + side, 200);
        for y in 178..200 {
            for x in 100..110 {
                w.set_cell(x, y, 0);
            }
        }
        let mut p = Player::new(0, 100.0, 178.0);
        p.on_ground = true;
        (w, p)
    }

    #[test]
    fn buried_you_struggle_up_in_uneven_bursts_and_get_out() {
        let t = Tuning::default();
        let (mut w, mut p) = buried(150, 20); // 28 px of sand over the head, 20 px either side
        let before = sand_count(&w);
        let jump = PlayerInput {
            jump: true,
            ..Default::default()
        };
        let start = p.y;
        let mut ys = vec![p.y];
        for _ in 0..30 {
            p.step(&mut w, &jump, &t, 1.0 / 60.0);
            ys.push(p.y);
        }
        let risen = start - p.y;
        assert!(
            risen > 1.0 && risen < 12.0,
            "a struggle, not a jump: {risen} px in half a second"
        );
        let still_ticks = ys.windows(2).filter(|w| w[1] == w[0]).count();
        let bursts = ys
            .windows(3)
            .filter(|w| w[1] == w[0] && w[2] < w[1])
            .count();
        assert!(
            still_ticks > 15,
            "mostly pausing: {still_ticks} of 30 ticks"
        );
        assert!(bursts >= 2, "several separate bursts: {bursts}");
        for _ in 0..900 {
            p.step(&mut w, &jump, &t, 1.0 / 60.0);
        }
        assert_eq!(
            sand::sand_above(&w, &MaterialTable::builtin(), p.x as i64, p.y as i64, 64),
            0,
            "out: nothing over the head after 15 s"
        );
        assert!(!box_blocked(&w, p.x, p.y));
        assert_eq!(sand_count(&w), before, "sand is conserved");
    }

    #[test]
    fn deep_sand_on_both_sides_with_nothing_above_still_lets_you_climb_out() {
        let t = Tuning::default();
        let (mut w, mut p) = buried(178, 20); // sand to the top of the head, both sides; none above
        let before = sand_count(&w);
        let jump = PlayerInput {
            jump: true,
            ..Default::default()
        };
        let start = p.y;
        let mut highest = start;
        for _ in 0..600 {
            p.step(&mut w, &jump, &t, 1.0 / 60.0);
            highest = highest.min(p.y);
        }
        // Out: the struggle lifted you more than half your height on its own, and from there a held jump plus
        // right hops you out sideways (the way a player gets out of a hole).
        assert!(start - highest > 10.0, "climbed: {} px", start - highest);
        let x_before = p.x;
        let right = PlayerInput {
            move_x: 1,
            jump: true,
            ..Default::default()
        };
        for _ in 0..3 {
            p.step(&mut w, &PlayerInput::default(), &t, 1.0 / 60.0); // let go, then press again
            for _ in 0..40 {
                p.step(&mut w, &right, &t, 1.0 / 60.0);
            }
        }
        assert!(p.x - x_before > 5.0, "walked out: {:.1} px", p.x - x_before);
        assert_eq!(sand_count(&w), before);
    }

    #[test]
    fn struggling_is_slower_on_heavy_planets_and_deeper_down() {
        let climb = |g: f64, top: i64| {
            let t = Tuning {
                planet_g: g,
                ..Tuning::default()
            };
            let (mut w, mut p) = buried(top, 20);
            let jump = PlayerInput {
                jump: true,
                ..Default::default()
            };
            let start = p.y;
            let mut highest = start;
            for _ in 0..120 {
                p.step(&mut w, &jump, &t, 1.0 / 60.0);
                highest = highest.min(p.y);
            }
            start - highest // how far up you got (a hop at the end may drop you back a little)
        };
        let (earth, heavy) = (climb(1.0, 160), climb(2.5, 160));
        assert!(heavy < earth * 0.7, "heavy {heavy} vs Earth {earth}");
        let (shallow, deep) = (climb(1.0, 170), climb(1.0, 120));
        assert!(deep < shallow, "deep {deep} vs shallow {shallow}");
    }

    #[test]
    fn with_sand_burying_you_jumping_into_sand_gets_nowhere() {
        let t = Tuning {
            sand_buries_player: true,
            ..Tuning::default()
        };
        let (mut w, mut p) = buried(150, 20);
        let before = w.fingerprint();
        let jump = PlayerInput {
            jump: true,
            ..Default::default()
        };
        let start = p.y;
        for _ in 0..120 {
            p.step(&mut w, &jump, &t, 1.0 / 60.0);
        }
        assert_eq!(p.y, start);
        assert_eq!(w.fingerprint(), before);
    }

    /// The flat world with water from row 150 down to the ground (row 200), everywhere.
    fn flooded() -> World {
        let mut w = flat_world();
        for x in 0..w.size().width_px() {
            for y in 150..200 {
                w.set(x, y, Material::Water);
            }
        }
        w
    }

    #[test]
    fn water_slows_falling_and_running() {
        let (dry, wet) = (flat_world(), flooded());
        let t = Tuning::default();
        // Each run gets its own copy of the world (the player may now change it, pushing sand).
        let fall = |w: &World| {
            let mut w = w.clone();
            let mut p = Player::new(0, 100.0, 160.0);
            run(&mut p, &mut w, PlayerInput::default(), 10);
            p.y - 160.0
        };
        assert!(
            fall(&wet) < fall(&dry) * 0.7,
            "sinks slower than it falls: {} vs {}",
            fall(&wet),
            fall(&dry)
        );
        let speed = |w: &World| {
            let mut w = w.clone();
            let mut p = Player::new(0, 100.0, 178.0);
            run(&mut p, &mut w, PlayerInput::default(), 30); // land
            let x0 = p.x;
            run(
                &mut p,
                &mut w,
                PlayerInput {
                    move_x: 1,
                    ..Default::default()
                },
                60,
            );
            p.x - x0
        };
        let (on_land, in_water) = (speed(&dry), speed(&wet));
        assert!(
            (in_water / on_land - t.water_drag).abs() < 0.1,
            "runs at about half speed: {on_land:.1} vs {in_water:.1}"
        );
    }

    #[test]
    fn holding_jump_in_water_swims_up_and_switching_swimming_off_sinks_you() {
        let mut w = flooded();
        let jump = PlayerInput {
            jump: true,
            ..Default::default()
        };
        let mut p = Player::new(0, 100.0, 178.0);
        run(&mut p, &mut w, PlayerInput::default(), 30); // on the bottom, under 50 px of water
        let bottom = p.y;
        run(&mut p, &mut w, jump, 30); // half a second of swimming
        assert!(bottom - p.y > 30.0, "swam up {} px", bottom - p.y);
        let off = Tuning {
            swimming: false,
            ..Tuning::default()
        };
        let mut q = Player::new(0, 100.0, 178.0);
        for _ in 0..30 {
            q.step(&mut w, &PlayerInput::default(), &off, 1.0 / 60.0);
        }
        let mut top = q.y;
        for _ in 0..60 {
            q.step(&mut w, &jump, &off, 1.0 / 60.0);
            top = top.min(q.y);
        }
        assert!(
            q.y - top > 0.0 && q.on_ground,
            "without swimming, a jump is just a jump"
        );
    }

    #[test]
    fn spawning_inside_the_ground_pops_you_out() {
        let w = flat_world();
        let mut p = Player::new(0, 100.0, 210.0); // inside the dirt
        p.unstick(&w);
        assert!(!box_blocked(&w, p.x, p.y));
        assert_eq!(p.y as i64 + PLAYER_H, 200);
    }
}
