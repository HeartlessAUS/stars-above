//! # Ships' back walls (background walls, plan G-0039 step 7)
//!
//! **What it's for.** A ship's cabin and holds have a back wall: every ROOM pixel of the ship (`sa_sim` `rooms.rs`)
//! has one, so a cabin reads as a closed room, not a window onto the sky. It is drawn as the rooms' dark backdrop
//! (the backdrop the ships already had, now with holes where the back wall was mined). Right click (mine the back
//! wall) on a ship's room mines it, pixel by pixel, at block mining's speed, in the SHIP's own block grid (so the
//! hole lines up with the ship however it's turned), as `floating/dig.rs` does for the hull in front.
//!
//! **Water** (Hearty: "ships only"): a mined back-wall pixel of a room is an opening to the sea behind the ship, like
//! a hole in the hull: `floating/flooding.rs` (`back_hole_flows`) lets water in through it when it lies below the
//! waterline beside the ship, and out when the ship is lifted. Water is moved pixel for pixel, so `WaterTotal` stays
//! exact.
//!
//! ```text
//!   mine_back held, the aim inside a ship's room ──► ShipBackTarget (the world's back wall is NOT mined this tick)
//!      ──► budget += mining speed × tick ──► room pixels of the targeted ship block, nearest first ──► holes
//!      ──► due ──► end of tick: ServerMsg::ShipBack { ship, holes } to every guest (the host reads the server)
//!   holes ──► the room mask drawn as backdrop loses them (sa_client `sim_thread.rs`, `ships.rs`) ──► the sea shows
//!   holes ──► flooding: each hole pixel is an opening to the outside
//! ```
//!
//! WHY holes, not a stored back-wall picture: a ship's back wall is exactly its rooms, which the ship already keeps;
//! only what was mined is news. WHY no ledger entry: a ship's back wall isn't counted as world matter yet (Part B's
//! crumbs will carry what is mined); the running total is on F3 and the flight log.

use crate::edit::aim_point;
use crate::ship::to_local;
use crate::{Server, TICK_DT};
use sa_net::{PlayerId, PlayerInput, ServerMsg};
use sa_world::{BLOCK_PX, ID_MASK, Material};
use std::collections::{BTreeMap, BTreeSet};

/// Where one player's back-wall mining lands on a ship this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShipBackTarget {
    pub ship: u32,
    /// The ship block (its own grid) the aim point is in.
    pub block: (i64, i64),
    /// The aim point in the ship's picture (px from its top-left corner).
    pub at: (f64, f64),
}

/// One player's back-wall mining on a ship in progress: its target and the budget saved up.
#[derive(Clone, Copy, Debug)]
struct ShipBackDig {
    target: ShipBackTarget,
    budget: f64,
}

/// Every ship's mined back wall, and the mining in progress.
#[derive(Clone, Debug, Default)]
pub(crate) struct ShipBacks {
    /// Per ship (piece id): the room pixels (its picture, px from the top-left) whose back wall is mined.
    pub(crate) holes: BTreeMap<u32, BTreeSet<(i64, i64)>>,
    digs: BTreeMap<PlayerId, ShipBackDig>,
    /// Ships whose holes changed this tick (guests are told at the end of it).
    due: BTreeSet<u32>,
    /// Ship back-wall pixels mined since the start (F3, the flight log).
    pub(crate) mined_total: u64,
}

impl Server {
    /// Does player `i` mine a ship's back wall this tick? Some = the aim point is inside one of a ship's rooms.
    pub(crate) fn ship_back_target(&self, i: usize, input: &PlayerInput) -> Option<ShipBackTarget> {
        if !input.mine_back() {
            return None;
        }
        let width = self.world.size().width_px() as f64;
        let centre = self.players.get(i)?.world_centre(self.crumble.places());
        let aim = aim_point(centre, (input.aim_x, input.aim_y), width);
        (self.bodies_with_rooms().iter()).find_map(|&id| self.back_target_on(id, aim, width))
    }

    /// The ship block under world point `aim`, if the point is in one of ship `id`'s rooms.
    fn back_target_on(&self, id: u32, aim: (f64, f64), width: f64) -> Option<ShipBackTarget> {
        let piece = self.crumble.pieces().get(&id)?;
        let rooms = self.ship_rooms(id)?;
        let b = &piece.bitmap;
        let (u, v) = to_local(piece.pose, aim, width);
        let at = (u + b.w as f64 / 2.0, v + b.h as f64 / 2.0);
        let (x, y) = (at.0.floor() as i64, at.1.floor() as i64);
        if !(0..b.w).contains(&x) || !(0..b.h).contains(&y) || rooms.room_at(x, y) == 0 {
            return None;
        }
        Some(ShipBackTarget {
            ship: id,
            block: (x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)),
            at,
        })
    }

    /// Player `who`'s back-wall mining on a ship this tick (`target`; None forgets any in progress).
    pub(crate) fn mine_ship_back(&mut self, who: PlayerId, target: Option<ShipBackTarget>) {
        let Some(target) = target else {
            self.back.ships.digs.remove(&who);
            return;
        };
        let speed = self.tuning.mining_speed;
        let dig = (self.back.ships.digs.entry(who)).or_insert(ShipBackDig {
            target,
            budget: 0.0,
        });
        if (dig.target.ship, dig.target.block) != (target.ship, target.block) {
            dig.budget = 0.0; // a new block starts from scratch, as block mining does
        }
        dig.target = target;
        dig.budget += speed * TICK_DT;
        let budget = dig.budget;
        let (cut, left) = self.pick_back_pixels(target, budget);
        if let Some(d) = self.back.ships.digs.get_mut(&who) {
            d.budget = left;
        }
        if cut.is_empty() {
            return;
        }
        let ships = &mut self.back.ships;
        ships.mined_total += cut.len() as u64;
        ships.holes.entry(target.ship).or_default().extend(cut);
        ships.due.insert(target.ship);
    }

    /// The room pixels of the target block whose back wall is still there and whose front is empty, nearest the
    /// aim first (ties by position), that `budget` pays for; and the budget left.
    fn pick_back_pixels(&self, t: ShipBackTarget, mut budget: f64) -> (Vec<(i64, i64)>, f64) {
        let (Some(piece), Some(rooms)) =
            (self.crumble.pieces().get(&t.ship), self.ship_rooms(t.ship))
        else {
            return (Vec::new(), 0.0);
        };
        let holes = self.back.ships.holes.get(&t.ship);
        let (bx, by) = t.block;
        let mut candidates: Vec<(f64, i64, i64)> = (by * BLOCK_PX..(by + 1) * BLOCK_PX)
            .flat_map(|y| (bx * BLOCK_PX..(bx + 1) * BLOCK_PX).map(move |x| (x, y)))
            .filter(|&(x, y)| rooms.room_at(x, y) > 0 && piece.bitmap.get(x, y) == 0)
            .filter(|p| holes.is_none_or(|h| !h.contains(p)))
            .map(|(x, y)| {
                let d2 = (x as f64 + 0.5 - t.at.0).powi(2) + (y as f64 + 0.5 - t.at.1).powi(2);
                (d2, x, y)
            })
            .collect();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.2, a.1).cmp(&(b.2, b.1))));
        let m = self.ship_back_material(t.ship);
        let speed = self.materials.get(m).mining_speed;
        if speed <= 0.0 {
            return (Vec::new(), budget);
        }
        let cost = 1.0 / speed;
        let mut cut = Vec::new();
        for &(_, x, y) in &candidates {
            if budget < cost {
                break;
            }
            budget -= cost;
            cut.push((x, y));
        }
        if candidates.is_empty() {
            budget = budget.min(1.0); // nothing left to mine here: don't bank it
        }
        (cut, budget)
    }

    /// What ship `id`'s back wall is made of: the material of its picture's first pixel (planks for the harbour
    /// boats, hull metal for the tiny ship). It sets how fast it mines.
    pub(crate) fn ship_back_material(&self, id: u32) -> Material {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return Material::Hull;
        };
        let b = &piece.bitmap;
        (0..b.h)
            .flat_map(|y| (0..b.w).map(move |x| (x, y)))
            .map(|(x, y)| b.get(x, y) & ID_MASK)
            .find(|&c| c != 0)
            .map_or(Material::Hull, Material::from_u8)
    }

    /// Ship `id`'s mined back-wall pixels (its picture, px from the top-left), in order.
    pub fn ship_back_holes(&self, id: u32) -> Vec<(i64, i64)> {
        (self.back.ships.holes.get(&id)).map_or(Vec::new(), |h| h.iter().copied().collect())
    }

    /// Ship back-wall pixels mined since the start, all ships (F3, the flight log).
    pub fn ship_back_mined(&self) -> u64 {
        self.back.ships.mined_total
    }

    /// Ship `id`'s holes as a message for guests.
    fn ship_back_message(&self, id: u32) -> ServerMsg {
        ServerMsg::ShipBack {
            ship: id,
            holes: self
                .ship_back_holes(id)
                .into_iter()
                .map(|(x, y)| (x as u16, y as u16))
                .collect(),
        }
    }

    /// End of a tick: guests get the holes of every ship whose back wall changed; ships that have gone are forgotten.
    pub(crate) fn send_ship_back_news(&mut self) {
        let gone: Vec<u32> = (self.back.ships.holes.keys())
            .filter(|id| !self.crumble.pieces().contains_key(id))
            .copied()
            .collect();
        for id in gone {
            self.back.ships.holes.remove(&id);
            self.back.ships.due.remove(&id);
        }
        for id in std::mem::take(&mut self.back.ships.due) {
            let m = self.ship_back_message(id);
            self.tell_guests(m);
        }
    }

    /// A guest has just joined: every ship's holes.
    pub(crate) fn welcome_ship_backs(&mut self, guest: PlayerId) {
        let msgs: Vec<ServerMsg> = (self.back.ships.holes.keys())
            .map(|&id| self.ship_back_message(id))
            .collect();
        if let Some(v) = self.clients.get_mut(guest) {
            for m in msgs {
                v.push_must(m);
            }
        }
    }

    /// The saved ships' holes (section `!background`).
    pub(crate) fn ship_backs_to_save(&self) -> Vec<sa_save::ShipBackSave> {
        (self.back.ships.holes.iter())
            .filter(|(_, h)| !h.is_empty())
            .map(|(&ship, h)| sa_save::ShipBackSave {
                ship,
                holes: h.iter().map(|&(x, y)| (x as u16, y as u16)).collect(),
            })
            .collect()
    }

    /// After a load: the saved ships' holes (for ships that exist).
    pub(crate) fn lay_ship_backs(&mut self, saved: &[sa_save::ShipBackSave]) {
        for s in saved {
            if self.crumble.pieces().contains_key(&s.ship) {
                let holes = s.holes.iter().map(|&(x, y)| (x as i64, y as i64));
                self.back
                    .ships
                    .holes
                    .entry(s.ship)
                    .or_default()
                    .extend(holes);
            }
        }
    }
}
