//! # Digging a ship's hull (Spike 1 M3 run 5a, E0; plan G-0024)
//!
//! **What it's for.** Hearty's try-it: "aim at the hull just below the waterline and dig. Water pours into the bow
//! hold, the bow dips ... and the boat sinks." Before this file a ship's pixels weren't the world's, so digging at a
//! hull did nothing (scripts used the `OpenHole` tool instead). Now aiming at a ship's hull and holding dig mines it
//! the way block mining mines the world: the 8 × 8 block (or 2 or 4 blocks near an edge, `mining_cells`) is picked in
//! the SHIP's own grid, so the hole lines up with the ship's blocks however the ship is turned, and each pixel costs
//! 1 ÷ its material's mining speed (planks go faster than hull metal).
//!
//! ```text
//!  each tick, per player (lib.rs move_players_and_edit):
//!    dig held, Dig tool, Spike 1, `floating.ships_diggable`?  ──no──► the world's own digging, as before
//!      │ yes
//!      ▼
//!    the aim point (pulled in to reach) turned into each ship's own picture: inside it, and the targeted block(s)
//!    hold hull pixels? ──no──► the world's own digging
//!      │ yes: this ship (ShipTarget); the world is NOT dug this tick (the hull is in front of it)
//!      ▼
//!    budget += mining speed × tick; every `floating.dig_every_ticks` ticks, spend it on the block's pixels, nearest
//!    the cursor first (a little noise so the edge is ragged)
//!      ▼
//!    cut_ship_pixels: the pixels leave through the ledger (a tool) ─► the body is reshaped ─► the dug pixels join the
//!    room they touch (sa_sim rooms::dig) ─► the room mask is renewed ─► guests get the new picture and room map
//! ```
//!
//! WHY the world isn't dug while you aim at a hull: you'd otherwise mine through the ship into the sea floor behind
//! it. WHY no fringe chips (block mining nicks a few pixels round the hole): on a hull every nick could be an opening
//! that floods a room nobody aimed at.
//!
//! `OpenHole` (the scripts' one-block tool, `floating/actions.rs`) uses the same `cut_ship_pixels`.

use crate::Server;
use crate::edit::{aim_point, mining_cells};
use crate::piece::Bitmap;
use crate::ship::{to_local, to_world};
use sa_net::{PlayerId, PlayerInput, RemoveTool};
use sa_world::{BLOCK_PX, ID_MASK, MATERIAL_IDS, Material, noise::hash01};

/// The block cells a dig targets in a ship's picture: (first cell, last cell), as `edit::mining_cells` gives them.
type Cells = ((i64, i64), (i64, i64));

/// Where one player's dig lands on a ship this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShipTarget {
    /// The ship's piece id.
    pub ship: u32,
    /// The targeted block cells in the ship's picture.
    pub cells: Cells,
    /// The aim point in the ship's picture (px from its top-left corner), for "nearest the cursor first".
    pub at: (f64, f64),
}

/// One player's dig into a ship in progress: what they aim at, the mining budget saved up (pixels' worth at speed
/// 1), and ticks since it started (a cut every `dig_every_ticks`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShipDig {
    target: ShipTarget,
    budget: f64,
    ticks: u32,
}

/// Digging ships' numbers (harness, flight log): pixels dug out of ships and cuts made (since the start), and the
/// last cut's ship and block (its top-left cell). Fix run 10a (E-0059): rooms that stopped being rooms because their
/// walls were dug away.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShipDigStats {
    pub px: u64,
    pub cuts: u64,
    pub last: Option<(u32, i64, i64)>,
    pub rooms_gone: u64,
}

impl Server {
    /// Run 5a (E0): does player number `i` dig into a ship this tick (see the file header)? None: they dig the
    /// world as before (or aren't digging).
    pub(crate) fn ship_dig_target(&self, i: usize, input: &PlayerInput) -> Option<ShipTarget> {
        if !(input.dig
            && input.remove_tool == RemoveTool::Dig
            && self.tuning.floating.ships_dig_on())
        {
            return None;
        }
        let width = self.world.size().width_px() as f64;
        let centre = self.players.get(i)?.world_centre(self.crumble.places());
        let aim = aim_point(centre, (input.aim_x, input.aim_y), width);
        (self.diggable_bodies().iter()).find_map(|&id| self.target_on(id, aim, width))
    }

    /// The block(s) of ship `id` under world point `aim`, if the point is inside its picture and they hold hull.
    fn target_on(&self, id: u32, aim: (f64, f64), width: f64) -> Option<ShipTarget> {
        let piece = self.crumble.pieces().get(&id)?;
        let b = &piece.bitmap;
        let (u, v) = to_local(piece.pose, aim, width);
        let at = (u + b.w as f64 / 2.0, v + b.h as f64 / 2.0);
        if !(0.0..b.w as f64).contains(&at.0) || !(0.0..b.h as f64).contains(&at.1) {
            return None;
        }
        let cells = mining_cells(at.0, at.1, self.tuning.mining_edge_px);
        (hull_in_cells(b, cells).next().is_some()).then_some(ShipTarget {
            ship: id,
            cells,
            at,
        })
    }

    /// Run 5a (E0): player `who`'s dig into a ship this tick (`target`; None = not digging a ship, which forgets any
    /// dig in progress). Mines at block mining's speed; the pixels go every `floating.dig_every_ticks` ticks.
    pub(crate) fn dig_ship(&mut self, who: PlayerId, target: Option<ShipTarget>) {
        let Some(target) = target else {
            self.floating.digs.remove(&who);
            return;
        };
        let every = self.tuning.floating.dig_every_ticks.max(1) as u32;
        let speed = self.dig_speed(target.cells);
        let dig = (self.floating.digs.entry(who)).or_insert(ShipDig {
            target,
            budget: 0.0,
            ticks: 0,
        });
        if (dig.target.ship, dig.target.cells) != (target.ship, target.cells) {
            // A new target starts from scratch, as block mining does.
            (dig.budget, dig.ticks) = (0.0, 0);
        }
        dig.target = target;
        dig.budget += speed * crate::TICK_DT;
        dig.ticks += 1;
        if !dig.ticks.is_multiple_of(every) {
            return;
        }
        let budget = dig.budget;
        let (cut, left) = self.pick_ship_pixels(target, budget);
        if let Some(d) = self.floating.digs.get_mut(&who) {
            d.budget = left;
        }
        if cut.is_empty() {
            return;
        }
        let (bx, by) = target.cells.0;
        let st = &mut self.floating.dig_stats;
        (st.px, st.cuts, st.last) = (
            st.px + cut.len() as u64,
            st.cuts + 1,
            Some((target.ship, bx, by)),
        );
        self.wake_round_cut(target.ship, &cut);
        self.cut_ship_pixels(target.ship, &cut);
    }

    /// Block mining's pixels a second for these cells (split over them by default, as `edit.rs` does).
    fn dig_speed(&self, ((x0, y0), (x1, y1)): Cells) -> f64 {
        let t = &self.tuning;
        if t.mining_split_speed {
            t.mining_speed
        } else {
            t.mining_speed * ((x1 - x0 + 1) * (y1 - y0 + 1)) as f64
        }
    }

    /// The hull pixels `budget` pays for in the target's cells, nearest the aim first (with a little noise so the
    /// edge is ragged), and the budget left. Each pixel costs 1 ÷ its material's mining speed.
    fn pick_ship_pixels(&self, target: ShipTarget, mut budget: f64) -> (Vec<(i64, i64)>, f64) {
        let Some(piece) = self.crumble.pieces().get(&target.ship) else {
            return (Vec::new(), 0.0);
        };
        let b = &piece.bitmap;
        let mut candidates: Vec<(f64, i64, i64)> = hull_in_cells(b, target.cells)
            .map(|(x, y)| {
                let d2 =
                    (x as f64 + 0.5 - target.at.0).powi(2) + (y as f64 + 0.5 - target.at.1).powi(2);
                (d2 + hash01(self.tick, x, y) * 1.5, x, y)
            })
            .collect();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut cut = Vec::new();
        for &(_, x, y) in &candidates {
            let m = Material::from_u8(b.get(x, y) & ID_MASK);
            let speed = self.materials.get(m).mining_speed;
            let cost = 1.0 / speed.max(1e-3);
            if speed <= 0.0 || budget < cost {
                break; // unbreakable, or can't afford the next pixel yet
            }
            budget -= cost;
            cut.push((x, y));
        }
        if cut.len() == candidates.len() {
            budget = budget.fract(); // nothing left to spend it on: don't bank it (as block mining)
        }
        (cut, budget)
    }

    /// Wake the sand and water simulation round where `cut` (pixels of ship `id`'s picture) are in the world, so
    /// water beside a new hole outside every room can flow into it.
    fn wake_round_cut(&mut self, id: u32, cut: &[(i64, i64)]) {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let (pose, hw, hh) = (
            piece.pose,
            piece.bitmap.w as f64 / 2.0,
            piece.bitmap.h as f64 / 2.0,
        );
        let width = self.world.size().width_px();
        let spots: Vec<(i64, i64)> = (cut.iter())
            .map(|&(x, y)| to_world(pose, (x as f64 + 0.5 - hw, y as f64 + 0.5 - hh)))
            .map(|(wx, wy)| ((wx.floor() as i64).rem_euclid(width), wy.floor() as i64))
            .collect();
        for (x, y) in spots {
            self.sim.wake_around(x, y);
        }
    }

    /// Cut the pixels `cut` (of ship `id`'s picture) out of its hull: they leave through the ledger like dug pixels
    /// (a tool), the body is reshaped, the rooms adopt the holes (so each is an opening wherever it reaches the
    /// outside), the room mask is renewed and guests are told the new room map. Used by digging and by `OpenHole`.
    pub(crate) fn cut_ship_pixels(&mut self, id: u32, cut: &[(i64, i64)]) {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let mut bitmap = piece.bitmap.clone();
        let mut ledger = [0i64; MATERIAL_IDS];
        for &(x, y) in cut {
            let cell = bitmap.get(x, y);
            if cell != 0 {
                ledger[(cell & ID_MASK) as usize] -= 1;
                bitmap.set(x, y, 0);
            }
        }
        self.note_ledger(&ledger);
        let hold = self.tuning.support.hold_px;
        self.crumble.cut_piece(id, bitmap, &self.materials, hold);
        if let Some(rooms) = self.floating.rooms.get_mut(&id) {
            // Fix run 9 (E-0029/E-0056): a hole dug in from outside joins no room (`ShipRooms::dig_keeping_outside`).
            rooms.dig_keeping_outside(cut, self.tuning.floating.dug_holes_stay_outside);
        }
        self.dissolve_wall_less_rooms(id); // fix run 10a (E-0059)
        self.refresh_room_mask(id);
        self.room_map_changed(id); // D6: guests get the new room map (`room_news.rs`)
    }

    /// Fix run 10a (E-0059): ship `id`'s rooms with no walls left (no hull beside or above them: a cabin whose roof
    /// is dug away, its sides only doorways) and no room water in them stop being rooms, so they stop drawing dark
    /// and stop keeping the sea out (`ShipRooms::wall_less`). WHY only dry ones: a room's water is a count with
    /// nowhere else to go; a wall-less room's water runs out through its openings (flooding) and the room goes at the
    /// next dig. Off (`floating.wall_less_rooms_go`): rooms stay for ever, as before. (Plan G-0045 slice 2: chips and
    /// crushing on a body with rooms use it too, `floating/body_settle.rs`.)
    pub(super) fn dissolve_wall_less_rooms(&mut self, id: u32) {
        if !self.tuning.floating.wall_less_rooms_go {
            return;
        }
        let water = self.room_water(id);
        let Some(rooms) = self.floating.rooms.get_mut(&id) else {
            return;
        };
        for room in rooms.wall_less() {
            if water.get(room as usize - 1).copied().unwrap_or(0) == 0 {
                rooms.dissolve(room);
                self.floating.dig_stats.rooms_gone += 1;
            }
        }
    }

    /// Run 5a (E0): digging ships' numbers so far.
    pub fn ship_dig_stats(&self) -> ShipDigStats {
        self.floating.dig_stats
    }
}

/// The hull pixels (non-empty) of `b` inside the block cells `cells`, row by row.
fn hull_in_cells(b: &Bitmap, ((x0, y0), (x1, y1)): Cells) -> impl Iterator<Item = (i64, i64)> + '_ {
    let rows = (y0 * BLOCK_PX).max(0)..((y1 + 1) * BLOCK_PX).min(b.h);
    rows.flat_map(move |y| {
        let cols = (x0 * BLOCK_PX).max(0)..((x1 + 1) * BLOCK_PX).min(b.w);
        cols.map(move |x| (x, y))
    })
    .filter(|&(x, y)| b.get(x, y) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::ShipPlan;
    use sa_net::{ClientMsg, PlayerInput};
    use sa_world::{World, WorldSize};

    /// A flat stone floor at y 200 (a 4 × 4-chunk world) with the tiny ship standing on it at (64, 160), and player
    /// 0 standing beside it on the floor, left of the ship.
    fn ship_on_a_floor() -> (Server, u32) {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        for y in 200..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut s = Server::new(w);
        let plan = ShipPlan {
            top_left: (64, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        s.add_player(0, 40.0, 200.0 - crate::player::PLAYER_H as f64);
        (s, id)
    }

    /// Hold dig at world point `aim` for `ticks` ticks.
    fn dig_at(s: &mut Server, aim: (f64, f64), ticks: u32) {
        for _ in 0..ticks {
            let input = PlayerInput {
                dig: true,
                aim_x: aim.0,
                aim_y: aim.1,
                ..PlayerInput::default()
            };
            s.handle(ClientMsg::Input(0, input));
            s.tick();
        }
    }

    /// E0, fail-first: aiming at the tiny ship's left wall (its block (0, 2): hull metal) and holding dig mines that
    /// whole block in about 64 px ÷ (80 px/s × 0.5) = 1.6 s, and nothing else: the ship loses exactly 64 pixels, the
    /// ledger says a tool removed them (the material totals still add up), and the hole opens the cockpit to the
    /// outside. Before run 5a digging at a ship did nothing to it.
    #[test]
    fn digging_at_a_hull_block_mines_it_out_of_the_ship() {
        let (mut s, id) = ship_on_a_floor();
        s.tick();
        let before = s.crumble.pieces()[&id].bitmap.count();
        let open = |s: &Server| s.ship_rooms(id).unwrap().breached(1);
        assert!(!open(&s), "the cockpit is sealed to start with");
        // Block (0, 2) of the picture is world x 64..72, y 176..184: aim at its middle.
        dig_at(&mut s, (68.0, 180.0), 150);
        let after = s.crumble.pieces()[&id].bitmap.count();
        assert_eq!(before - after, 64, "exactly one block of hull");
        for y in 16..24 {
            for x in 0..8 {
                assert_eq!(
                    s.crumble.pieces()[&id].bitmap.get(x, y),
                    0,
                    "({x}, {y}) dug"
                );
            }
        }
        assert!(open(&s), "the hole opens the cockpit to the outside");
        assert_eq!(s.ship_dig_stats().px, 64);
        let report = s.conservation();
        assert!(report.mismatches.is_empty(), "{:?}", report.mismatches);
        assert_eq!(
            report.ledger[Material::Hull as usize],
            -64,
            "a tool removed the hull's pixels"
        );
    }

    /// E0: the switch. With `floating.ships_diggable` off (or Spike 0's floating) digging at the hull leaves the ship
    /// whole, as before run 5a.
    #[test]
    fn with_digging_ships_off_the_hull_stays_whole() {
        for spike0 in [false, true] {
            let (mut s, id) = ship_on_a_floor();
            if spike0 {
                s.tuning.floating.model = sa_net::FloatingModel::Spike0;
            } else {
                s.tuning.floating.ships_diggable = false;
            }
            let before = s.crumble.pieces()[&id].bitmap.count();
            dig_at(&mut s, (68.0, 180.0), 150);
            assert_eq!(
                s.crumble.pieces()[&id].bitmap.count(),
                before,
                "spike0 {spike0}"
            );
        }
    }

    /// E0: the digging speed doesn't depend on how often the pixels are cut: after 60 ticks the same number of hull
    /// pixels are gone with a cut every tick and every 6 ticks (60 is a multiple of both).
    #[test]
    fn the_cut_interval_doesnt_change_the_speed() {
        let dug = |every: i64| {
            let (mut s, id) = ship_on_a_floor();
            s.tuning.floating.dig_every_ticks = every;
            let before = s.crumble.pieces()[&id].bitmap.count();
            dig_at(&mut s, (68.0, 180.0), 60);
            before - s.crumble.pieces()[&id].bitmap.count()
        };
        let (a, b) = (dug(1), dug(6));
        assert!(a > 30 && a < 50, "about 40 hull px a second: {a}");
        assert!(a.abs_diff(b) <= 1, "every tick {a}, every 6 ticks {b}");
    }
}
