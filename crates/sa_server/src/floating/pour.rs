//! # Pouring: water falling into a room through an opening that faces up, and out through one that faces down
//! (fix run 17, items A and B; issues E-0093 and E-0094)
//!
//! **What it's for.** Flooding (`flooding.rs`) moves water through a ship's openings at the LEAK speed: a trickle
//! worked out from how deep the opening lies under the sea, calibrated so a holed boat takes about 20 s to fill. That
//! is right for a hole under the sea, where the water presses in from every side. It was wrong in the air:
//! - water poured onto an open hatch sat in the hatch, and only a few pixels a second leaked in (6 px of 250), and
//!   nothing ever fell through a ship open top and bottom (E-0093);
//! - an upside-down open hold, or an open floor in flight, kept most of its water for seconds (E-0094).
//!
//! Here water that is FREE to fall moves at the pour speed instead (`floating.pour_rate`, px a tick per opening
//! pixel; 1 = one pixel a tick through every pixel of the opening, about as fast as water falls):
//!
//! ```text
//!   each tick, before flooding's leak, each ship, each opening to the outside (sa_sim::rooms):
//!     facing = the opening's way out (a unit step in the picture) · the room water's "down" (both in the picture)
//!              +1 = the way out points straight down, −1 = straight up
//!     the spot = the first world pixel outward from the opening that isn't a piece or a room (12 px at most)
//!
//!     POUR OUT  facing ≥ cos(pour_max_angle_deg)  (the opening is on the room's LOW side)
//!               and the room's water covers the opening pixel
//!               and the spot is AIR (no water outside: with water outside, flooding's leak levels it as before)
//!               ──► one room water pixel becomes a world water pixel at the spot
//!     SPILL     any other facing (sideways, up), with floating.spill_covered on
//!               and the room's water stands 1 px or more over the opening pixel, and that much higher than the water
//!               outside; the spot is AIR; the ship isn't falling freely ──► out it goes, the same way: over the lip
//!     POUR IN   facing ≤ −cos(pour_max_angle_deg)  (the opening is on the room's HIGH side: water lands on it)
//!               and the room's water doesn't reach the opening pixel
//!               and the spot is WATER that isn't under the sea's level beside the ship (a hatch under the sea
//!               still floods at the leak speed: the sea presses on it, it doesn't fall in)
//!               ──► that world water pixel becomes one room water pixel
//!     an opening that pours this tick is left out of flooding's leak (it isn't counted twice)
//! ```
//!
//! Nothing is made or lost: each move takes one pixel from one side and gives it to the other (`WaterTotal` stays
//! exact). WHY the spot right at the opening, not the sea beside the ship: the water that falls in is the water
//! standing in the hatch, and the water that falls out lands under the hole; the world's own falling and levelling
//! do the rest (a hatch keeps filling as the pour above it falls into the hole).
//!
//! WHY at most one pixel a tick per opening pixel: the spot holds one pixel; the next one arrives as the world's water
//! falls. A 2-block hatch (16 opening pixels) takes or gives 16 px a tick, ~1,000 px a second.
//!
//! `floating.pour_rate` 0 (⚠): nothing pours, exactly as before fix run 17 (the leak alone).
//!
//! WHY a spill needs a whole pixel of water over the opening (flooding's dead band): a level hold filled to the brim has
//! its top row right at the hatch, half a pixel under it, and the hatch takes water in again as soon as it is dry. Without
//! the band the same pixels would go out and in every tick for ever.

use super::flooding::{DEAD_BAND_PX, OUT_REACH_PX, head_inside, head_outside, way_out};
use crate::Server;
use crate::piece::Pose;
use crate::ship::to_world;
use sa_sim::rooms::{ShipRooms, Side};
use sa_world::Material;
use std::collections::{BTreeMap, BTreeSet};

/// One opening that may pour this tick (decided from the picture and the room water; the world is asked later).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PourOpening {
    pub room: u16,
    /// The opening pixel (the ship's picture) and its way out of the room (a unit step in the picture).
    pub x: i64,
    pub y: i64,
    pub way: (i64, i64),
    /// True: water may fall IN through it (it faces up); false: room water may fall OUT (it faces down).
    pub into: bool,
    /// Water going out over the lip of an opening that doesn't face down: how far (px) the room's water stands over it.
    pub spill: Option<f64>,
}

/// How much opening `way` (a unit step in the picture) faces along `down` (the room water's whole-number down):
/// +1 straight down, −1 straight up, 0 sideways.
pub(crate) fn facing(way: (i64, i64), down: (i32, i32)) -> f64 {
    let len = ((down.0 as f64).powi(2) + (down.1 as f64).powi(2)).sqrt();
    if len == 0.0 {
        return 0.0;
    }
    (way.0 as f64 * down.0 as f64 + way.1 as f64 * down.1 as f64) / len
}

/// Every opening to the outside that faces down or up enough to pour (see the file header), given each room's
/// water surface (`surface(room)`: the depth of its shallowest water pixel, None = no water) and `cos_limit`
/// (cos of `floating.pour_max_angle_deg`); `spills` (`floating.spill_covered`): water standing 1 px or more over an
/// opening goes out whichever way it faces. Whether the world lets it pour (air or water at its spot) is asked when
/// it moves ([`Server::pour_ship`]).
pub(crate) fn pour_openings(
    rooms: &ShipRooms,
    down: (i32, i32),
    surface: &dyn Fn(u16) -> Option<i64>,
    cos_limit: f64,
    spills: bool,
) -> Vec<PourOpening> {
    let mut out = Vec::new();
    for o in rooms.openings() {
        if o.to != Side::Outside {
            continue; // between rooms: flooding's leak levels them, as before
        }
        let way = way_out(rooms, o.room, o.x, o.y);
        let f = facing(way, down);
        let head = head_inside(surface(o.room), o.x, o.y, down);
        // WHY a small slack: with the limit at 90° (cos 0) an opening facing exactly sideways should not pour.
        let (into, spill) = if f >= cos_limit.max(1e-9) && head > 0.0 {
            (false, None)
        } else if f <= -cos_limit.max(1e-9) && head <= 0.0 {
            (true, None)
        } else if spills && head >= DEAD_BAND_PX {
            (false, Some(head))
        } else {
            continue;
        };
        out.push(PourOpening {
            room: o.room,
            x: o.x,
            y: o.y,
            way,
            into,
            spill,
        });
    }
    out
}

/// What pouring did to one ship this tick: the openings that poured (flooding's leak leaves them out) and the
/// pixels each room took in and gave out (index = room id − 1); of those given out, how many went over a lip.
#[derive(Clone, Debug, Default)]
pub(crate) struct Poured {
    pub(crate) openings: BTreeSet<(u16, i64, i64)>,
    pub(crate) in_px: Vec<u32>,
    pub(crate) out_px: Vec<u32>,
    pub(crate) spill_px: u32,
}

impl Server {
    /// Ship `id`'s pouring this tick (see the file header), before flooding's leak. `sizes`: each room's space
    /// (px), `cap`: the most a room may pour in or out this tick (`floating.leak_cap`).
    pub(crate) fn pour_ship(&mut self, id: u32, sizes: &[u32], cap: u32) -> Poured {
        let mut done = Poured {
            in_px: vec![0; sizes.len()],
            out_px: vec![0; sizes.len()],
            ..Poured::default()
        };
        let f = self.tuning.floating;
        let rate = f.pour_rate.clamp(0.0, 1.0);
        if rate <= 0.0 {
            return done; // ⚠ 0: no pouring, exactly as before fix run 17
        }
        let (Some(piece), Some(rooms)) =
            (self.crumble.pieces().get(&id), self.floating.rooms.get(&id))
        else {
            return done;
        };
        let (pose, bounds) = (piece.pose, piece.bounds());
        let water = self.floating.water.get(&id);
        let counts: Vec<u32> = water.map_or(Vec::new(), |w| w.counts.clone());
        let down = self.openings_down(id);
        let surfaces = self.room_surfaces(id, &counts, down);
        let surface = |r: u16| surfaces.get(r as usize - 1).copied().flatten();
        let cos_limit = f.pour_max_angle_deg.clamp(0.0, 90.0).to_radians().cos();
        // Falling freely, nothing drives water over a lip.
        let spills = f.spill_covered && !self.felt_in(id, pose).weightless;
        let found = pour_openings(rooms, down, &surface, cos_limit, spills);
        if found.is_empty() {
            return done;
        }
        let (w, h) = rooms.size();
        let waterline = self.waterline_of(bounds);
        // Each (room, way) budget: this tick's share plus what was left over (rates under 1 a tick).
        let mut budget: BTreeMap<(u16, bool), f64> = BTreeMap::new();
        for o in &found {
            *budget.entry((o.room, o.into)).or_insert(0.0) += rate;
        }
        if let Some(w) = self.floating.water.get(&id) {
            for (key, b) in budget.iter_mut() {
                *b += w.pour_carry.get(key).copied().unwrap_or(0.0);
            }
        }
        let mut used = vec![0u32; sizes.len()];
        for o in &found {
            let ri = o.room as usize - 1;
            let key = (o.room, o.into);
            if budget[&key] < 1.0 || used.get(ri).is_none_or(|&u| u >= cap) {
                continue;
            }
            let Some(spot) = self.pour_spot(pose, (w, h), o) else {
                continue;
            };
            let outside = || {
                let mid = (
                    o.x as f64 + 0.5 - w as f64 / 2.0,
                    o.y as f64 + 0.5 - h as f64 / 2.0,
                );
                head_outside(&waterline, to_world(pose, mid))
            };
            let moved = if o.into {
                // A hatch under the sea's level floods by the leak (the sea presses on it), not by falling in.
                outside() <= 0.0 && self.pour_in_one(id, ri, sizes, spot)
            } else if o.spill.is_some_and(|head| head - outside() < DEAD_BAND_PX) {
                // WHY: the sea stands as high beside the hull, though this opening is dry for a moment (a wave's
                // trough): nothing drives the water out, and it would only leak back in.
                false
            } else {
                self.pour_out_one(id, ri, spot)
            };
            if moved {
                *budget.get_mut(&key).expect("made above") -= 1.0;
                used[ri] += 1;
                done.openings.insert((o.room, o.x, o.y));
                done.spill_px += o.spill.is_some() as u32;
                let side = if o.into {
                    &mut done.in_px
                } else {
                    &mut done.out_px
                };
                side[ri] += 1;
            }
        }
        self.keep_pour_carry(id, &budget, &done);
        self.note_pour_stats(&done);
        done
    }

    /// The world pixel just outside opening `o` (the first one outward that isn't a piece or a room), or None.
    fn pour_spot(&self, pose: Pose, (w, h): (i64, i64), o: &PourOpening) -> Option<(i64, i64)> {
        let mask = self.crumble.mask();
        (1..=OUT_REACH_PX)
            .map(|k| {
                let local = (
                    (o.x + o.way.0 * k) as f64 + 0.5 - w as f64 / 2.0,
                    (o.y + o.way.1 * k) as f64 + 0.5 - h as f64 / 2.0,
                );
                let (wx, wy) = to_world(pose, local);
                (wx.floor() as i64, wy.floor() as i64)
            })
            .find(|&(wx, wy)| !mask.contains(wx, wy))
    }

    /// One water pixel at world `spot` falls into room index `ri` (false: the spot isn't water, or the room is full).
    fn pour_in_one(&mut self, id: u32, ri: usize, sizes: &[u32], spot: (i64, i64)) -> bool {
        if self.world.get_cell(spot.0, spot.1) != Material::Water as u8 {
            return false;
        }
        let Some(w) = self.floating.water.get(&id) else {
            return self.pour_in_first(id, ri, sizes, spot);
        };
        if w.counts.get(ri).copied().unwrap_or(0) >= sizes.get(ri).copied().unwrap_or(0) {
            return false;
        }
        self.write_pixel(spot.0, spot.1, Material::Air);
        let w = self.floating.water.get_mut(&id).expect("there");
        w.counts.resize(sizes.len().max(w.counts.len()), 0);
        w.counts[ri] += 1;
        w.changed = true;
        true
    }

    /// [`Server::pour_in_one`] for a ship with no room water record yet: make it (lying under the ship's roll).
    fn pour_in_first(&mut self, id: u32, ri: usize, sizes: &[u32], spot: (i64, i64)) -> bool {
        if sizes.get(ri).copied().unwrap_or(0) == 0 {
            return false;
        }
        let angle = self.crumble.pieces().get(&id).map_or(0.0, |p| p.pose.angle);
        self.floating.first_water_roll(id, angle);
        self.floating.water.insert(
            id,
            super::room_water::ShipWater {
                counts: vec![0; sizes.len()],
                ..Default::default()
            },
        );
        self.pour_in_one(id, ri, sizes, spot)
    }

    /// One water pixel of room index `ri` falls out onto world `spot` (false: the room is empty, or the spot isn't
    /// free: not air, or a player is there).
    fn pour_out_one(&mut self, id: u32, ri: usize, spot: (i64, i64)) -> bool {
        let has = (self.floating.water.get(&id))
            .and_then(|w| w.counts.get(ri))
            .is_some_and(|&c| c > 0);
        if !has || !self.free_for_water(spot.0, spot.1) {
            return false;
        }
        self.write_pixel(spot.0, spot.1, Material::Water);
        let w = self.floating.water.get_mut(&id).expect("checked above");
        w.counts[ri] -= 1;
        w.changed = true;
        true
    }

    /// Keep each (room, way)'s left-over budget (under one pixel) for next tick; a way that poured nothing or was
    /// blocked starts again from nothing (so a blocked hatch doesn't save up a burst).
    fn keep_pour_carry(&mut self, id: u32, budget: &BTreeMap<(u16, bool), f64>, done: &Poured) {
        let Some(w) = self.floating.water.get_mut(&id) else {
            return;
        };
        w.pour_carry.clear();
        for (&(room, into), &b) in budget {
            let side = if into { &done.in_px } else { &done.out_px };
            let poured = side.get(room as usize - 1).copied().unwrap_or(0) > 0;
            if poured && (0.0..1.0).contains(&b) && b > 0.0 {
                w.pour_carry.insert((room, into), b);
            }
        }
    }

    /// Pouring's work numbers: this tick's and since the start (`FloodStats`).
    fn note_pour_stats(&mut self, done: &Poured) {
        let (i, o): (u32, u32) = (done.in_px.iter().sum(), done.out_px.iter().sum());
        let st = &mut self.floating.flood.stats;
        st.pour_in_px += i;
        st.pour_out_px += o;
        st.pour_in_total += i as u64;
        st.pour_out_total += o as u64;
        st.spill_px += done.spill_px;
        st.spill_total += done.spill_px as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_sim::rooms::{DOOR, EMPTY, HULL};

    /// A picture from rows of letters: `#` hull, `.` empty, `D` doorway.
    fn picture(rows: &[&str]) -> ShipRooms {
        let (w, h) = (rows[0].len() as i64, rows.len() as i64);
        let kinds: Vec<u8> = (rows.iter())
            .flat_map(|r| r.chars())
            .map(|c| match c {
                '#' => HULL,
                'D' => DOOR,
                _ => EMPTY,
            })
            .collect();
        ShipRooms::build(w, h, &kinds)
    }

    /// A 4 × 3 room with a 2-px hole in its roof and one in its floor (a box with the holes dug into it).
    fn holed_box() -> ShipRooms {
        let mut r = picture(&["######", "#....#", "#....#", "#....#", "######"]);
        r.dig_keeping_outside(&[(2, 0), (3, 0)], true); // the roof: stays outside
        r.dig(&[(2, 4), (3, 4)]); // the floor: joins the room
        r
    }

    /// Facing: straight down +1, straight up −1, sideways 0, whatever the down's length.
    #[test]
    fn facing_is_the_way_out_along_down() {
        assert_eq!(facing((0, 1), (0, 256)), 1.0);
        assert_eq!(facing((0, -1), (0, 256)), -1.0);
        assert_eq!(facing((1, 0), (0, 256)), 0.0);
        assert!(
            (facing((0, -1), (0, -256)) - 1.0).abs() < 1e-12,
            "upside down"
        );
        assert_eq!(facing((1, 0), (0, 0)), 0.0, "no down: nothing faces it");
    }

    /// Level and dry: the roof hole's openings may pour IN, the floor hole's can't pour out (no water); with water,
    /// the floor hole's pour OUT and the roof's (above the water) still may pour in. Upside down, the roof's pour out.
    #[test]
    fn openings_pour_by_which_way_they_face_and_where_the_water_is() {
        let r = holed_box();
        let cos60 = 60f64.to_radians().cos();
        let dry = pour_openings(&r, (0, 256), &|_| None, cos60, true);
        assert!(dry.iter().all(|o| o.into), "{dry:?}");
        assert_eq!(dry.len(), 2, "the roof hole's two pixels: {dry:?}");
        let surface = r.surface(1, 3, (0, 256));
        let wet = pour_openings(&r, (0, 256), &|_| surface, cos60, true);
        let outs: Vec<_> = wet.iter().filter(|o| !o.into).collect();
        assert_eq!(outs.len(), 2, "the floor hole's bottom pixels: {wet:?}");
        assert!(outs.iter().all(|o| o.way == (0, 1)));
        let upside = (0, -256);
        let full = r.surface(1, 14, upside);
        let spill = pour_openings(&r, upside, &|_| full, cos60, true);
        assert!(
            spill.iter().any(|o| !o.into && o.way == (0, -1)),
            "{spill:?}"
        );
    }

    /// A side opening (a level ship's doorway) never pours at the 60° default with spilling off: flooding's leak
    /// levels it as before.
    #[test]
    fn a_sideways_opening_does_not_pour() {
        let r = picture(&["#####", "#...D", "#####"]);
        let surface = r.surface(1, 3, (0, 256));
        let cos60 = 60f64.to_radians().cos();
        assert!(pour_openings(&r, (0, 256), &|_| surface, cos60, false).is_empty());
        assert!(pour_openings(&r, (0, 256), &|_| None, cos60, false).is_empty());
        // Tilted 70° (the doorway now faces down-ish, 70° from sideways = 20° from down): it pours out.
        let a = 70f64.to_radians();
        let down = (
            (a.sin() * 256.0).round() as i32,
            (a.cos() * 256.0).round() as i32,
        );
        let s = r.surface(1, 3, down);
        let tilted = pour_openings(&r, down, &|_| s, cos60, false);
        assert!(tilted.iter().any(|o| !o.into), "{tilted:?}");
    }

    /// Spilling: a level room full to the brim with an open roof spills nothing (and takes nothing in); tilted, the
    /// low side of the hatch spills though it faces up; a side doorway spills only where the water stands a whole pixel
    /// over it. Off: none of it.
    #[test]
    fn water_goes_over_the_lip_only_when_it_stands_a_pixel_over_it() {
        let mut r = picture(&["######", "#....#", "#....#", "#....#", "######"]);
        r.dig_keeping_outside(&[(1, 0), (2, 0), (3, 0), (4, 0)], true);
        let cos60 = 60f64.to_radians().cos();
        let brim = r.surface(1, 12, (0, 256));
        assert!(pour_openings(&r, (0, 256), &|_| brim, cos60, true).is_empty());
        let a = 30f64.to_radians();
        let down = (
            (a.sin() * 256.0).round() as i32,
            (a.cos() * 256.0).round() as i32,
        );
        let tilted = r.surface(1, 12, down);
        let spill = pour_openings(&r, down, &|_| tilted, cos60, true);
        let low: Vec<i64> = spill.iter().map(|o| o.x).collect();
        assert_eq!(low, vec![3, 4], "{spill:?}");
        assert!(spill.iter().all(|o| !o.into && o.spill.is_some()));
        assert!(pour_openings(&r, down, &|_| tilted, cos60, false).is_empty());
        let side = picture(&["#####", "#...#", "#...D", "#####"]);
        let one_row = side.surface(1, 3, (0, 256));
        assert!(pour_openings(&side, (0, 256), &|_| one_row, cos60, true).is_empty());
        let two_rows = side.surface(1, 6, (0, 256));
        assert_eq!(
            pour_openings(&side, (0, 256), &|_| two_rows, cos60, true).len(),
            1
        );
    }
}
