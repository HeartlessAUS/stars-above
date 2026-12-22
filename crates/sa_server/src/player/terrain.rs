//! # What a walking player's body meets: one terrain for the controller (Spike 1 M3 A2; outside review GP-05 step 1)
//!
//! **What it's for.** Until M3 the player controller (`player.rs`) asked the planet's pixels directly whether a box
//! was blocked. M3 lets a player walk inside a ship's own frame (slice B's `ShipTerrain`: the ship's unturned cells),
//! so the controller now asks a [`Terrain`] instead: "is this box blocked?", "is that pixel firm ground?", "which of
//! the box's rows are wet?", "does x wrap round?". [`WorldTerrain`] answers exactly as the code did before (the
//! planet's pixels plus the falling pieces), so nothing changes for anyone today: every script's fingerprint is the
//! same as before this file existed.
//!
//! **Changing the world belongs to the planet only.** Pushing sand aside, sinking into it, struggling up through it,
//! pushing water aside and splashing all change the world's pixels. They run only through [`Terrain::world_mut`],
//! which only [`WorldTerrain`] gives; any other terrain (a ship's frame, the test grid below) answers None, so those
//! rules simply don't happen there.
//!
//! ```text
//!  Player::step_with(world, …) ─► WorldTerrain { world, pieces, falling } ─► Player::step_on(&mut terrain, …)
//!    step_on: unstick, run and jump, gravity, move_x / move_y, step-up, on_ground, swimming
//!             ── ask ──► terrain.blocked / ground_blocked / in_piece / wet_rows / submerged / wraps
//!    the sand rules, pushing water aside, splashes
//!             ── only if ──► terrain.world_mut() is Some (the planet) ──► a WorldTerrain to change
//! ```

use crate::player::{PLAYER_H, box_blocked, box_in_piece};
use crate::tuning::Tuning;
use crate::water_fall::{self, FallRule, FallingContact, FallingNear, Nearby};
use crate::{sand, water};
use sa_sim::PixelMask;
use sa_world::{MaterialTable, World};

/// The most px `unstick` lifts a box in one go (before fix run 7: always this, everywhere).
pub(crate) const UNSTICK_MAX_PX: i64 = 256;
/// Everything the player controller needs to know about what's round the box (see the file header). Positions are
/// the box's top-left, in this terrain's own pixels (the planet's world pixels for [`WorldTerrain`]).
pub(crate) trait Terrain {
    /// Is a player box with its top-left at (x, y) blocked: solid ground, or a piece? (Moving uses this.)
    fn blocked(&self, x: f64, y: f64) -> bool;
    /// Is it blocked by the ground alone, not counting pieces? (`unstick` uses this: the server moves a player out
    /// of a piece itself, to the nearest free spot.)
    fn ground_blocked(&self, x: f64, y: f64) -> bool;
    /// Fix run 7 (E-0037): the most px `unstick` may lift a box at (x, y) this tick (default: 256, at once). A ship's
    /// frame lifts a box out of loose world ground (crumbs, sand) a few px a tick (`floating.aboard.unstick_px`).
    fn unstick_limit_px(&self, _x: f64, _y: f64) -> i64 {
        UNSTICK_MAX_PX
    }
    /// Fix run 11 (E-0072): which way (this terrain's px per step, about 1 px long) `unstick` moves a box at (x, y)
    /// out of the ground. Default: straight up. A ship's own frame lifts a box out of the WORLD's ground along the
    /// world's up turned into the ship's axes: the ship's own "up" on a boat lying at 57° runs along inside a hill.
    fn unstick_step(&self, _x: f64, _y: f64) -> (f64, f64) {
        (0.0, -1.0)
    }
    /// Does the box at (x, y) overlap a piece?
    fn in_piece(&self, x: f64, y: f64) -> bool;
    /// Is pixel (x, y) part of a piece?
    fn piece_at(&self, x: i64, y: i64) -> bool;
    /// Is pixel (x, y) firm for the sand rules: rock-like ground, or a piece?
    fn firm_at(&self, table: &MaterialTable, x: i64, y: i64) -> bool;
    /// Which of the rows of the box with its top-left pixel at (x0, y0) are in water (index 0 = the top row);
    /// `around` = F5 "push water" is on (`water::wet_rows`).
    fn wet_rows(
        &self,
        table: &MaterialTable,
        x0: i64,
        y0: i64,
        around: bool,
    ) -> [bool; PLAYER_H as usize];
    /// How much of that box is in water, 0..1 (`water::submerged`).
    fn submerged(&self, table: &MaterialTable, x0: i64, y0: i64, around: bool) -> f64;
    /// The falling water touching the box at (x0, y0) (fix run 2, E-0007: `water_fall::falling_contact`). Default:
    /// none (a ship's own frame and the test grid have no falling water); only [`WorldTerrain`] answers.
    fn falling_contact(&self, _table: &MaterialTable, _x0: i64, _y0: i64) -> FallingContact {
        FallingContact::default()
    }
    /// The width x wraps round at (the planet's), or None: a ship's own frame doesn't wrap.
    fn wraps(&self) -> Option<i64>;
    /// The planet's pixels to read (the sand rules measure depths in them), or None off the planet.
    fn world(&self) -> Option<&World>;
    /// The planet to change (sand pushed, water pushed aside, splashes), or None: only [`WorldTerrain`] gives one.
    fn world_mut(&mut self) -> Option<WorldTerrain<'_>>;
    /// The pull "down" (px/s², along +y of THIS terrain's frame) on a box whose top is at `y` (Spike 1 M3 B3). On the
    /// planet: the one gravity function, `Tuning::gravity_px_at` (exactly the old read). In a ship's frame: the part
    /// of the felt acceleration that points into the deck (`player/aboard.rs`).
    fn gravity_px(&self, t: &Tuning, y: f64) -> f64 {
        t.gravity_px_at(y)
    }
}

/// The planet as a terrain: its pixels and (M4 slice 2) the falling pieces, which are solid to the body so you can
/// stand on one. Exactly the reads and writes the controller made before M3.
pub(crate) struct WorldTerrain<'a> {
    pub(crate) world: &'a mut World,
    /// Where the pieces are this tick (None = no pieces).
    pub(crate) pieces: Option<&'a PixelMask>,
    /// The simulation's fall counters round the box (fix run 2, E-0007: `water_fall.rs`; None = nothing falling).
    pub(crate) falling: Option<&'a FallingNear>,
    /// Fix run 3 (I-0144): the falling-water rule's distances (`water.body_px`, `.held_look_px`, `.head_look_px`).
    pub(crate) rule: FallRule,
}

impl WorldTerrain<'_> {
    /// What the water rules know besides the pixels: the fall counters and the pieces (`water_fall::Nearby`).
    fn nearby(&self) -> Nearby<'_> {
        Nearby {
            falling: self.falling,
            pieces: self.pieces,
            rule: self.rule,
        }
    }
}

impl Terrain for WorldTerrain<'_> {
    fn blocked(&self, x: f64, y: f64) -> bool {
        box_blocked(self.world, x, y) || self.in_piece(x, y)
    }

    fn ground_blocked(&self, x: f64, y: f64) -> bool {
        box_blocked(self.world, x, y)
    }

    fn in_piece(&self, x: f64, y: f64) -> bool {
        self.pieces.is_some_and(|m| box_in_piece(m, x, y))
    }

    fn piece_at(&self, x: i64, y: i64) -> bool {
        self.pieces.is_some_and(|m| m.contains(x, y))
    }

    /// Review V-0010, H4: the feet push, plough, sink and struggle used to see a piece as air, because its pixels
    /// aren't in the world; so a piece counts as firm.
    fn firm_at(&self, table: &MaterialTable, x: i64, y: i64) -> bool {
        sand::is_firm(table, self.world.get_cell(x, y)) || self.piece_at(x, y)
    }

    fn wet_rows(
        &self,
        table: &MaterialTable,
        x0: i64,
        y0: i64,
        around: bool,
    ) -> [bool; PLAYER_H as usize] {
        water::wet_rows_near(self.world, table, x0, y0, around, &self.nearby())
    }

    fn submerged(&self, table: &MaterialTable, x0: i64, y0: i64, around: bool) -> f64 {
        water::submerged_near(self.world, table, x0, y0, around, &self.nearby())
    }

    fn falling_contact(&self, table: &MaterialTable, x0: i64, y0: i64) -> FallingContact {
        water_fall::falling_contact(self.world, table, &self.nearby(), x0, y0)
    }

    fn wraps(&self) -> Option<i64> {
        Some(self.world.size().width_px())
    }

    fn world(&self) -> Option<&World> {
        Some(self.world)
    }

    fn world_mut(&mut self) -> Option<WorldTerrain<'_>> {
        Some(WorldTerrain {
            world: &mut *self.world,
            pieces: self.pieces,
            falling: self.falling,
            rule: self.rule,
        })
    }
}

/// A test terrain: an in-memory grid of solid pixels and nothing else (no pieces, no water, no world to change, no
/// wrap). Pixels outside the grid are air. The controller on it must walk exactly as on a `World` with the same
/// solid pixels (`the_controller_on_a_test_terrain_matches_the_world`), which proves the controller reads the
/// terrain only through [`Terrain`].
#[cfg(test)]
pub(crate) struct GridTerrain {
    w: i64,
    h: i64,
    solid: Vec<bool>,
}

#[cfg(test)]
impl GridTerrain {
    /// A copy of the solid pixels of `world` in the rectangle x 0..w, y 0..h (`World::any_solid`'s own rule, pixel
    /// by pixel, so both agree on what's solid).
    pub(crate) fn copy_of(world: &World, w: i64, h: i64) -> GridTerrain {
        let solid = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| world.any_solid(x, y, x + 1, y + 1))
            .collect();
        GridTerrain { w, h, solid }
    }

    fn solid_at(&self, x: i64, y: i64) -> bool {
        (0..self.w).contains(&x)
            && (0..self.h).contains(&y)
            && self.solid[(y * self.w + x) as usize]
    }
}

#[cfg(test)]
impl Terrain for GridTerrain {
    fn blocked(&self, x: f64, y: f64) -> bool {
        self.ground_blocked(x, y)
    }

    fn ground_blocked(&self, x: f64, y: f64) -> bool {
        let (x0, y0) = (x.floor() as i64, y.floor() as i64);
        let w = crate::player::PLAYER_W;
        (y0..y0 + PLAYER_H).any(|py| (x0..x0 + w).any(|px| self.solid_at(px, py)))
    }

    fn in_piece(&self, _x: f64, _y: f64) -> bool {
        false
    }

    fn piece_at(&self, _x: i64, _y: i64) -> bool {
        false
    }

    fn firm_at(&self, _table: &MaterialTable, x: i64, y: i64) -> bool {
        self.solid_at(x, y)
    }

    fn wet_rows(&self, _: &MaterialTable, _: i64, _: i64, _: bool) -> [bool; PLAYER_H as usize] {
        [false; PLAYER_H as usize]
    }

    fn submerged(&self, _: &MaterialTable, _: i64, _: i64, _: bool) -> f64 {
        0.0
    }

    fn wraps(&self) -> Option<i64> {
        None
    }

    fn world(&self) -> Option<&World> {
        None
    }

    fn world_mut(&mut self) -> Option<WorldTerrain<'_>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Player;
    use crate::tests::flat_world;
    use crate::tuning::Tuning;
    use sa_net::PlayerInput;
    use sa_world::Material;

    /// What the test player presses on tick `i` of 600: walk right over a 3 px bump, into a 6 px bump (stopped),
    /// jump over it, walk on into a wall, hop on the spot, walk back left into the 6 px bump, jump it, walk on over
    /// the 3 px bump and into the pit, then jump out of the pit's far side.
    fn input_at(i: u32) -> PlayerInput {
        let (move_x, jump) = match i {
            0..=119 => (1, false),
            120..=139 => (1, true),
            140..=259 => (1, false),
            260..=299 => (0, i % 20 < 8),
            300..=359 => (-1, false),
            360..=379 => (-1, true),
            380..=559 => (-1, false),
            _ => (-1, true),
        };
        PlayerInput {
            move_x,
            jump,
            ..Default::default()
        }
    }

    /// A world with something to walk into: the flat ground (top at y 200), a 3 px bump, a 6 px bump, a 4-block wall
    /// and a 2-block-deep pit.
    fn obstacle_world() -> World {
        let mut w = flat_world();
        for x in 140..148 {
            for y in 197..200 {
                w.set(x, y, Material::Stone); // 3 px: walked over
            }
        }
        for x in 190..198 {
            for y in 194..200 {
                w.set(x, y, Material::Stone); // 6 px: needs a jump
            }
        }
        for by in 21..25 {
            w.fill_block(36, by, Material::Stone); // a wall 4 blocks tall at x 288..296
        }
        for bx in 8..10 {
            for by in 25..27 {
                w.fill_block(bx, by, Material::Air); // a pit at x 64..80, 16 px deep
            }
        }
        w
    }

    /// GP-05's test: the controller on an in-memory grid and on a `World` with the same solid pixels takes the same
    /// 600-tick path, tick for tick and bit for bit (position, speed, on the ground).
    #[test]
    fn the_controller_on_a_test_terrain_matches_the_world() {
        let mut world = obstacle_world();
        let mut grid = GridTerrain::copy_of(&world, 400, 300);
        let (t, table) = (Tuning::default(), MaterialTable::builtin());
        let mut on_world = Player::new(0, 100.0, 170.0);
        let mut on_grid = on_world.clone();
        let (mut lowest_x, mut highest_x) = (f64::MAX, f64::MIN);
        for i in 0..600 {
            let input = input_at(i);
            on_world.step_with(&mut world, &table, &input, &t, 1.0 / 60.0, &[]);
            on_grid.step_on(&mut grid, &table, &input, &t, 1.0 / 60.0, &[]);
            let a = (
                on_world.x,
                on_world.y,
                on_world.vx,
                on_world.vy,
                on_world.on_ground,
            );
            let b = (
                on_grid.x,
                on_grid.y,
                on_grid.vx,
                on_grid.vy,
                on_grid.on_ground,
            );
            assert_eq!(a, b, "tick {i}: world {a:?} vs grid {b:?}");
            (lowest_x, highest_x) = (lowest_x.min(a.0), highest_x.max(a.0));
        }
        // The path really went somewhere: over the bumps, against the wall, and down into the pit and out.
        assert!(
            highest_x > 250.0 && lowest_x < 70.0,
            "x {lowest_x}..{highest_x}"
        );
    }
}
