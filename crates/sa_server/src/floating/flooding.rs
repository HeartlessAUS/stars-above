//! # Flooding: water in and out of a ship's rooms through its openings (Spike 1 M3, D4; plan G-0024)
//!
//! **What it's for.** A boat with a hole below the waterline fills up, lists toward the hole and (in run 5) sinks; a
//! flooded room lifted out of the water drains back out. Rooms keep their water as a count (`room_water.rs`), and
//! the world keeps its water as pixels; this file moves pixels between the two, one at a time, so nothing is ever
//! made or lost (`WaterTotal` = world + particles + room water stays exact).
//!
//! ```text
//!   each tick, before the physics step (floating_before_physics), each ship with openings (sa_sim::rooms):
//!     at every opening pixel (a room pixel beside the outside, a doorway or another room):
//!        head outside = how far it lies under the waterline BESIDE the ship (C2, floating/waterline.rs), but only
//!                       if world water touches the opening from outside (a deck's doorway with no water on the
//!                       deck lets nothing in, however low the deck dips)
//!        head inside  = how far it lies under its room's water surface, from the SAME lagged fill that sets the
//!                       water's weight (room_water.rs; the run 4 spec's design gap 8(1))
//!        rate = leak_k × leak_speed × √(difference × g ÷ 1 g)   water px a tick (+ in, − out), 0 inside the dead band
//!     per room and side: add the rates up, carry the fraction, move the whole pixels (at most leak_cap a room):
//!        IN:  take the top water pixel of the water beside the ship (the waterline's own column, nearest side)
//!        OUT: put a water pixel in the first free world spot outward from the opening (never in a piece, a ship's
//!             rooms or a player); none free: on top of the water beside the ship; still none: no flow
//!        between rooms: move the count from one room to the other
//! ```
//!
//! WHY a square root: water leaving a tank through a hole runs at √(2 g h) (Torricelli), so a deep hole floods fast
//! and the flow slows as the levels meet. WHY pixels taken from the surface beside the ship, not at the hole: the
//! hole is under the water, where every pixel is surrounded by more water; taking the top pixel lets M2's levelling
//! and the pixel step refill the dip the way they refill any dip (the plan's choice). WHY the inside level from the
//! weight's own fill: if the two used different levels a ship could take water in and push it out at the same time.
//!
//! Spike 0 (`floating.model`), or `floating.leak_speed` 0: nothing flows, exactly as before run 4.

use super::waterline::{Side as WaterSide, WaterView, Waterline, waterline_beside};
use crate::Server;
use crate::piece::Pose;
use crate::player::{PLAYER_H, PLAYER_W};
use crate::ship::to_world;
use sa_sim::rooms::{HULL, ShipRooms, Side, depth};
use sa_sim::water::liquid_lut;
use sa_world::Material;
use std::collections::BTreeMap;

/// One g in pixels a second squared (the planet's surface pull at `planet_g` 1): the head is scaled by g ÷ 1 g.
pub const ONE_G_PX: f64 = 900.0;

/// How close (px of head) the two sides of an opening may be and still not flow. WHY not a setting: a room's
/// surface moves a whole pixel row at a time (its count is whole pixels), so without this a room at the outside
/// level would trade a fraction of a pixel in and out every tick for ever. It's the grain of the pixels, not feel.
pub(crate) const DEAD_BAND_PX: f64 = 1.0;

/// How far (px) outward from an opening a draining pixel may be put. WHY 12: past a hull's wall (8 px) and a
/// doorway's depth, close enough that the water visibly comes out of the hole. (Fix run 17: pouring looks for its
/// spot as far.)
pub(crate) const OUT_REACH_PX: i64 = 12;

/// How many columns outward from the waterline's own column an incoming pixel is looked for, and how far below the
/// waterline. WHY: the column next to the hull may have been emptied this tick; the same water a little further out
/// is the same sea, and M2's levelling evens it.
const SOURCE_COLUMNS: i64 = 8;
const SOURCE_DEPTH_PX: i64 = 24;

/// What one opening does this tick (see the file header).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OpeningFlow {
    pub room: u16,
    pub to: Side,
    /// Water pixels a tick, + = INTO `room` (from the outside, or from room `to`).
    pub rate: f64,
    /// The opening pixel (the ship's picture) and the way out of the room there (a unit step in the picture).
    pub x: i64,
    pub y: i64,
    pub out: (i64, i64),
}

/// What [`opening_flows`] reads about one ship.
pub(crate) struct FloodInput<'a> {
    pub rooms: &'a ShipRooms,
    /// Each room's water (index = room id − 1).
    pub counts: &'a [u32],
    /// The whole-number "down" the room water lies along (`room_down.rs`).
    pub down: (i32, i32),
    pub pose: Pose,
    pub waterline: &'a Waterline,
    /// The pull at the ship, px/s².
    pub g: f64,
    /// `leak_k` × `leak_speed`.
    pub k: f64,
    /// Is there world water touching opening pixel (x, y) from outside, along its way out (a unit step)? WHY: the
    /// sea's level says how hard water presses, but only where it can REACH the opening. A doorway in the middle of
    /// a deck sits under the sea's level whenever the deck dips a pixel below it, yet no water is on the deck to come
    /// in. (Tests that don't care pass `&|_, _, _| true`.)
    pub wet_outside: &'a dyn Fn(i64, i64, (i64, i64)) -> bool,
    /// Fix run 17 (E-0096): each room's water surface (index = room id − 1) worked out in its FREE pixels, round any
    /// bodies in it (`room_space.rs`). None: from the whole room (tests that have no bodies).
    pub surfaces: Option<&'a [Option<i64>]>,
}

/// Room `r`'s water surface for [`opening_flows`] (see [`FloodInput::surfaces`]).
fn surface_for(inp: &FloodInput, r: u16) -> Option<i64> {
    match inp.surfaces {
        Some(s) => s.get(r as usize - 1).copied().flatten(),
        None => {
            let n = inp.counts.get(r as usize - 1).copied().unwrap_or(0);
            inp.rooms.surface(r, n, inp.down)
        }
    }
}

/// How far (px) the middle of picture pixel (x, y) lies under the surface of water whose shallowest pixel has depth
/// `surface` along `down` (0: above it, or no water). Measured to the top edge of that shallowest pixel.
pub(crate) fn head_inside(surface: Option<i64>, x: i64, y: i64, down: (i32, i32)) -> f64 {
    let Some(s) = surface else {
        return 0.0;
    };
    let d = depth(x, y, down);
    if d < s {
        return 0.0;
    }
    let len = ((down.0 as f64).powi(2) + (down.1 as f64).powi(2))
        .sqrt()
        .max(1.0);
    (d - s) as f64 / len + 0.5
}

/// How far (px) world point `at` lies under the waterline beside the ship (0: above it, or no water beside).
pub(crate) fn head_outside(wl: &Waterline, at: (f64, f64)) -> f64 {
    wl.y_at(at.0)
        .map_or(0.0, |surface| (at.1 - surface).max(0.0))
}

/// The flow through one opening pixel (water px a tick, + = in) with `outside` and `inside` px of water over it,
/// `k` the rate at 1 px and 1 g, and the pull `g` (see the file header).
pub(crate) fn leak_rate(outside: f64, inside: f64, k: f64, g: f64) -> f64 {
    let dh = outside - inside;
    if dh.abs() < DEAD_BAND_PX {
        return 0.0;
    }
    let speed = k * (dh.abs() * g.max(0.0) / ONE_G_PX).sqrt();
    if dh > 0.0 && outside > 0.0 {
        speed
    } else if dh < 0.0 && inside > 0.0 {
        -speed
    } else {
        0.0
    }
}

/// The way out of room `room` at its opening pixel (x, y): the first neighbour that isn't hull and isn't the room
/// (the outside, a doorway or another room), as a unit step in the picture. (Fix run 17: pouring reads it too.)
pub(crate) fn way_out(rooms: &ShipRooms, room: u16, x: i64, y: i64) -> (i64, i64) {
    [(-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .find(|&(dx, dy)| {
            rooms.kind(x + dx, y + dy) != HULL && rooms.room_at(x + dx, y + dy) != room
        })
        .unwrap_or((0, 1))
}

/// Every opening that flows this tick (see the file header). An opening between two rooms is looked at once, from
/// the lower-numbered room's pixel.
pub(crate) fn opening_flows(inp: &FloodInput) -> Vec<OpeningFlow> {
    let rooms = inp.rooms;
    let (w, h) = rooms.size();
    let surfaces: Vec<Option<i64>> = (1..=rooms.count()).map(|r| surface_for(inp, r)).collect();
    let surface = |r: u16| surfaces.get(r as usize - 1).copied().flatten();
    let mut out = Vec::new();
    for o in rooms.openings() {
        if matches!(o.to, Side::Room(r2) if r2 < o.room) {
            continue; // the same opening, seen from the other room
        }
        let inside = head_inside(surface(o.room), o.x, o.y, inp.down);
        let way = way_out(rooms, o.room, o.x, o.y);
        let outside = match o.to {
            Side::Outside => {
                let mid = (
                    o.x as f64 + 0.5 - w as f64 / 2.0,
                    o.y as f64 + 0.5 - h as f64 / 2.0,
                );
                let head = head_outside(inp.waterline, to_world(inp.pose, mid));
                // Only water that reaches the opening presses on it (see `wet_outside`); asked last, as it reads
                // the world.
                if head > 0.0 && (inp.wet_outside)(o.x, o.y, way) {
                    head
                } else {
                    0.0
                }
            }
            Side::Room(r2) => head_inside(surface(r2), o.x, o.y, inp.down),
        };
        let rate = leak_rate(outside, inside, inp.k, inp.g);
        if rate != 0.0 {
            out.push(OpeningFlow {
                room: o.room,
                to: o.to,
                rate,
                x: o.x,
                y: o.y,
                out: way,
            });
        }
    }
    out
}

/// Background walls (G-0039; Hearty: "a submerged cabin with a hole in its back wall floods through it"): each mined
/// back-wall pixel of a room (`holes`, the ship's picture) is an opening onto the sea BEHIND the ship, flowing by the
/// same rule as a hole in the hull, scaled by `scale` (`floating.back_hole_rate`, part B: every back-wall hole pixel
/// is an opening, where a hull hole opens only along its edge). The head outside is its depth under the waterline
/// beside the ship (the sea behind is the same sea, so no "is water touching it" test); a draining pixel leaves
/// sideways, toward the nearer end of the ship (the usual "first free spot outward, else on top of the water beside").
pub(crate) fn back_hole_flows(
    inp: &FloodInput,
    holes: &[(i64, i64)],
    scale: f64,
) -> Vec<OpeningFlow> {
    let rooms = inp.rooms;
    let (w, h) = rooms.size();
    let mut out = Vec::new();
    for &(x, y) in holes {
        let room = rooms.room_at(x, y);
        if room == 0 {
            continue; // not a room pixel any more (can't happen: rooms only grow); nothing to open
        }
        let inside = head_inside(surface_for(inp, room), x, y, inp.down);
        let mid = (
            x as f64 + 0.5 - w as f64 / 2.0,
            y as f64 + 0.5 - h as f64 / 2.0,
        );
        let outside = head_outside(inp.waterline, to_world(inp.pose, mid)).max(0.0);
        let rate = leak_rate(outside, inside, inp.k, inp.g) * scale.max(0.0);
        if rate != 0.0 {
            let way = if x < w / 2 { (-1, 0) } else { (1, 0) };
            out.push(OpeningFlow {
                room,
                to: Side::Outside,
                rate,
                x,
                y,
                out: way,
            });
        }
    }
    out
}

/// Flooding's work numbers: this tick's (F3, the flight log) and since the start (harness).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloodStats {
    /// Openings looked at this tick (over every ship), and how many flowed.
    pub openings_checked: u32,
    pub openings_flowing: u32,
    /// Water pixels this tick: into rooms from the world, out of rooms into the world, between rooms.
    pub in_px: u32,
    pub out_px: u32,
    pub between_px: u32,
    /// Since the start: the same, and the times a pixel couldn't move (no water beside to take, no free spot).
    pub in_total: u64,
    pub out_total: u64,
    pub no_source: u64,
    pub no_spot: u64,
    /// Since the start: room water that left the world with its ship (run 4, finding 5; exported in the ledger).
    pub left_with_ship: u64,
    /// Fix run 17 (`floating/pour.rs`): water pixels that POURED this tick (into rooms through openings facing up,
    /// out through openings facing down into air), and since the start. They are also in `in_px`/`out_px` and the
    /// totals above (pouring is flooding through an open hole).
    pub pour_in_px: u32,
    pub pour_out_px: u32,
    pub pour_in_total: u64,
    pub pour_out_total: u64,
    /// Fix run 18 (E-0100): bodies flooding outside every player's zone that the simulation zone took in this tick
    /// (`zone.flooding_near_ticks`), and the ticks since the start when there was at least one.
    pub kept_near: u32,
    pub kept_near_ticks: u64,
    /// Ship tests S4: of `pour_out_px` and its total, the pixels that went over the lip of an opening that doesn't face
    /// down (`floating.spill_covered`).
    pub spill_px: u32,
    pub spill_total: u64,
    /// Ship tests S4: which way is down inside the ships (`room_down.rs`): the pull their water and sand feel.
    pub down: super::room_down::RoomDownStats,
    /// Ship tests S4: `RoomWaterNews` messages sent to guests since the start (`room_news.rs`).
    pub news_sent: u64,
}

/// One room's flooding this tick (the flight log and F3): water now, pixels in and out (world and other rooms), and
/// its openings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomFlow {
    pub room: u16,
    pub count: u32,
    pub size: u32,
    pub in_px: u32,
    pub out_px: u32,
    pub openings: u32,
    pub breached: bool,
}

/// What flooding keeps between ticks: the work numbers and each ship's rooms' last tick.
#[derive(Clone, Debug, Default)]
pub(crate) struct FloodState {
    pub(crate) stats: FloodStats,
    pub(crate) last: BTreeMap<u32, Vec<RoomFlow>>,
    /// Fix run 18 (E-0100): each ship's last tick with water moving between it and the world (`zone.rs` reads it).
    /// WHY not saved: it only says which chunks step every tick for the next `zone.flooding_near_ticks`, and a
    /// flooding ship flows again on the first tick after a load (flooding runs before the simulation).
    pub(crate) flowed_at: BTreeMap<u32, u64>,
}

/// One (room, side) pair's flow for the tick: the summed rate, and the opening that flows the most (where a
/// draining pixel leaves, and which side's water an incoming one comes from).
#[derive(Clone, Copy, Debug)]
struct PairFlow {
    rate: f64,
    lead: OpeningFlow,
}

impl Server {
    /// D4, before the physics step (after the slosh lag, before the water's weight): every ship's openings move
    /// water between its rooms and the world (see the file header).
    pub(crate) fn flood_rooms(&mut self) {
        let st = &mut self.floating.flood.stats;
        (st.openings_checked, st.openings_flowing) = (0, 0);
        (st.in_px, st.out_px, st.between_px) = (0, 0, 0);
        (st.pour_in_px, st.pour_out_px, st.spill_px) = (0, 0, 0); // fix run 17 (`floating/pour.rs`)
        self.floating.flood.last.clear();
        let f = self.tuning.floating;
        if !f.rooms_on() {
            return;
        }
        let k = f.leak_k.max(0.0) * f.leak_speed.max(0.0);
        let ids: Vec<u32> = self.floating.rooms.keys().copied().collect();
        for id in ids {
            self.flood_ship(id, k, f.leak_cap.max(1) as u32);
        }
    }

    /// Ship `id`'s flooding this tick.
    fn flood_ship(&mut self, id: u32, k: f64, cap: u32) {
        if !self.crumble.pieces().contains_key(&id) || !self.floating.rooms.contains_key(&id) {
            return;
        }
        // Fix run 17 (E-0096): a room's space is its pixels no loose body covers (`room_space.rs`).
        let sizes = self.room_sizes(id);
        let mut report = self.room_report(id, &sizes);
        // Fix run 17 (E-0093, E-0094): water free to fall through an opening pours first (`pour.rs`); the openings
        // that poured are left out of the leak below.
        let poured = self.pour_ship(id, &sizes, cap);
        self.note_poured(&poured, &mut report);
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let (pose, bounds) = (piece.pose, piece.bounds());
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return;
        };
        let water = self.floating.water.get(&id);
        let counts: Vec<u32> = water.map_or(Vec::new(), |w| w.counts.clone());
        let down = self.openings_down(id);
        let surfaces = self.room_surfaces(id, &counts, down);
        let waterline = self.waterline_of(bounds);
        let has_water = counts.iter().any(|&c| c > 0);
        let back_holes = self.ship_back_holes(id); // background walls (G-0039): mined back-wall pixels
        let flows: Vec<OpeningFlow> = if k > 0.0 && (has_water || waterline.touches_water()) {
            let (w, h) = rooms.size();
            let lut = liquid_lut(&self.materials);
            let mask = self.crumble.mask();
            let world = &self.world;
            // The first world pixel outward from the opening that isn't the ship's (or another piece's): water?
            let wet_outside = |x: i64, y: i64, way: (i64, i64)| -> bool {
                (1..=OUT_REACH_PX)
                    .map(|k| {
                        let local = (
                            (x + way.0 * k) as f64 + 0.5 - w as f64 / 2.0,
                            (y + way.1 * k) as f64 + 0.5 - h as f64 / 2.0,
                        );
                        let (wx, wy) = to_world(pose, local);
                        (wx.floor() as i64, wy.floor() as i64)
                    })
                    .find(|&(wx, wy)| !mask.contains(wx, wy))
                    .is_some_and(|(wx, wy)| lut[world.get_cell(wx, wy) as usize])
            };
            let input = FloodInput {
                rooms,
                counts: &counts,
                down,
                pose,
                waterline: &waterline,
                g: self.tuning.gravity_px_at(pose.y),
                k,
                wet_outside: &wet_outside,
                surfaces: Some(&surfaces),
            };
            opening_flows(&input)
                .into_iter()
                // Fix run 17: an opening that poured this tick doesn't leak too.
                .filter(|fl| {
                    fl.to != Side::Outside || !poured.openings.contains(&(fl.room, fl.x, fl.y))
                })
                // Background walls (G-0039): holes in the ship's back wall are openings to the sea behind it.
                .chain(back_hole_flows(
                    &input,
                    &back_holes,
                    self.tuning.floating.back_hole_rate,
                ))
                .collect()
        } else {
            Vec::new()
        };
        let openings = rooms.openings().len() as u32;
        self.floating.flood.stats.openings_checked += openings;
        self.floating.flood.stats.openings_flowing += flows.len() as u32;
        let mut pairs: BTreeMap<(u16, Side), PairFlow> = BTreeMap::new();
        for fl in flows {
            let e = pairs.entry((fl.room, fl.to)).or_insert(PairFlow {
                rate: 0.0,
                lead: fl,
            });
            e.rate += fl.rate;
            if fl.rate.abs() > e.lead.rate.abs() {
                e.lead = fl;
            }
        }
        // Fix run 18 (E-0100): remember the last tick water moved between this ship and the world, so the simulation
        // zone keeps the sea round it at full speed while it floods (`zone.rs`, `zone.flooding_near_ticks`). Here for
        // water that poured; the leaks below say so once they have moved a pixel.
        if poured.in_px.iter().chain(&poured.out_px).any(|&n| n > 0) {
            self.floating.flood.flowed_at.insert(id, self.tick);
        }
        if pairs.is_empty() {
            if let Some(w) = self.floating.water.get_mut(&id) {
                w.carry.clear();
            }
            let now = self.room_water(id);
            for r in report.iter_mut() {
                r.count = now.get(r.room as usize - 1).copied().unwrap_or(r.count); // after any pour
            }
            self.floating.flood.last.insert(id, report);
            return;
        }
        if !self.floating.water.contains_key(&id) {
            self.floating.first_water_roll(id, pose.angle);
        }
        let w = self.floating.water.entry(id).or_default();
        w.counts.resize(sizes.len().max(w.counts.len()), 0);
        w.carry.retain(|key, _| pairs.contains_key(key));
        let mut used = vec![0u32; sizes.len()];
        let crossed_hull = |st: &FloodStats| st.in_total + st.out_total;
        let before = crossed_hull(&self.floating.flood.stats);
        for (key, pair) in pairs {
            self.move_pair(
                id,
                key,
                pair,
                &sizes,
                cap,
                &mut used,
                &waterline,
                pose,
                &mut report,
            );
        }
        // Fix run 21: "still flooding" means a pixel really crossed the hull. WHY not "an opening has a flow rate": the
        // sea presses on a sunk wreck's hole for ever, though its full rooms take nothing in, so by the rate every
        // wreck kept the sea round it at full speed for ever.
        if crossed_hull(&self.floating.flood.stats) > before {
            self.floating.flood.flowed_at.insert(id, self.tick);
        }
        let now = self.room_water(id);
        for r in report.iter_mut() {
            r.count = now.get(r.room as usize - 1).copied().unwrap_or(0); // after this tick's flow
        }
        self.floating.flood.last.insert(id, report);
    }

    /// The waterline beside a body with these bounds (C2), as the floating step reads it.
    pub(super) fn waterline_of(&self, bounds: (i64, i64, i64, i64)) -> Waterline {
        let lut = liquid_lut(&self.materials);
        let mask = self.crumble.mask();
        let view = WaterView {
            world: &self.world,
            liquid: &lut,
            mask: &mask,
            bodies: self.water.bodies.as_ref(),
            springs: Some(&self.water.waves.springs),
            // Fix run 17 (E-0097): flooding still counts falling water beside a hull (a pour onto a doorway).
            falling: None,
            falling_dry: None,
        };
        waterline_beside(&view, bounds)
    }

    /// Fix run 17: what pouring moved this tick, added to the rooms' report and to flooding's in/out numbers
    /// (pouring is flooding through an open hole; `pour.rs` also keeps its own totals).
    fn note_poured(&mut self, poured: &super::pour::Poured, report: &mut [RoomFlow]) {
        let st = &mut self.floating.flood.stats;
        for (i, r) in report.iter_mut().enumerate() {
            let (i_px, o_px) = (
                poured.in_px.get(i).copied().unwrap_or(0),
                poured.out_px.get(i).copied().unwrap_or(0),
            );
            (r.in_px, r.out_px) = (r.in_px + i_px, r.out_px + o_px);
            (st.in_px, st.out_px) = (st.in_px + i_px, st.out_px + o_px);
            (st.in_total, st.out_total) = (st.in_total + i_px as u64, st.out_total + o_px as u64);
        }
    }

    /// Ship `id`'s rooms as the flight log reports them, before this tick's flow (counts, sizes, openings, breached).
    fn room_report(&self, id: u32, sizes: &[u32]) -> Vec<RoomFlow> {
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return Vec::new();
        };
        let counts = self.room_water(id);
        (1..=rooms.count())
            .map(|r| RoomFlow {
                room: r,
                count: counts.get(r as usize - 1).copied().unwrap_or(0),
                size: sizes.get(r as usize - 1).copied().unwrap_or(0),
                in_px: 0,
                out_px: 0,
                openings: rooms.openings().iter().filter(|o| o.room == r).count() as u32,
                breached: rooms.breached(r),
            })
            .collect()
    }

    /// Carry one (room, side) pair's flow and move its whole pixels (see the file header), within the room's cap
    /// (`used`: what each room has moved this tick) and the room's space.
    #[allow(clippy::too_many_arguments)] // one tick's context for one pair, spelled out
    fn move_pair(
        &mut self,
        id: u32,
        key: (u16, Side),
        pair: PairFlow,
        sizes: &[u32],
        cap: u32,
        used: &mut [u32],
        wl: &Waterline,
        pose: Pose,
        report: &mut [RoomFlow],
    ) {
        let (room, side) = key;
        let ri = room as usize - 1;
        let w = self
            .floating
            .water
            .get_mut(&id)
            .expect("made by flood_ship");
        let carry = w.carry.entry(key).or_insert(0.0);
        *carry += pair.rate;
        let want = carry.trunc() as i64;
        let other = match side {
            Side::Room(r2) => Some(r2 as usize - 1),
            Side::Outside => None,
        };
        let room_cap = cap.saturating_sub(used[ri]);
        let pair_cap = other.map_or(room_cap, |o| room_cap.min(cap.saturating_sub(used[o])));
        let n = want.unsigned_abs().min(pair_cap as u64) as u32;
        let mut moved = 0u32;
        for _ in 0..n {
            let ok = if want > 0 {
                self.flow_in(id, ri, other, sizes, wl, pose, &pair.lead)
            } else {
                self.flow_out(id, ri, other, sizes, wl, pose, &pair.lead)
            };
            if !ok {
                break;
            }
            moved += 1;
        }
        used[ri] += moved;
        if let Some(o) = other {
            used[o] += moved;
        }
        let w = self
            .floating
            .water
            .get_mut(&id)
            .expect("made by flood_ship");
        let carry = w.carry.entry(key).or_insert(0.0);
        if moved < n || n < want.unsigned_abs() as u32 {
            *carry = 0.0; // blocked (no water, no room, no spot, or the cap): don't let it pile up
        } else {
            *carry -= want.signum() as f64 * moved as f64;
        }
        if moved > 0 {
            w.changed = true;
        }
        let st = &mut self.floating.flood.stats;
        let (into, from) = match (want > 0, other) {
            (true, None) => {
                (st.in_px, st.in_total) = (st.in_px + moved, st.in_total + moved as u64);
                (Some(ri), None)
            }
            (false, None) => {
                (st.out_px, st.out_total) = (st.out_px + moved, st.out_total + moved as u64);
                (None, Some(ri))
            }
            (true, Some(o)) => {
                st.between_px += moved;
                (Some(ri), Some(o))
            }
            (false, Some(o)) => {
                st.between_px += moved;
                (Some(o), Some(ri))
            }
        };
        if let Some(r) = into.and_then(|i| report.get_mut(i)) {
            r.in_px += moved;
        }
        if let Some(r) = from.and_then(|i| report.get_mut(i)) {
            r.out_px += moved;
        }
    }

    /// One pixel INTO room index `ri`: from room index `other`, or from the water beside the ship. False: it can't
    /// (the room is full, the other room is empty, or there's no water beside to take).
    #[allow(clippy::too_many_arguments)]
    fn flow_in(
        &mut self,
        id: u32,
        ri: usize,
        other: Option<usize>,
        sizes: &[u32],
        wl: &Waterline,
        pose: Pose,
        lead: &OpeningFlow,
    ) -> bool {
        let w = &self.floating.water[&id];
        if w.counts[ri] >= sizes[ri] {
            return false;
        }
        match other {
            Some(o) => {
                if w.counts[o] == 0 {
                    return false;
                }
                let w = self.floating.water.get_mut(&id).expect("there");
                (w.counts[o], w.counts[ri]) = (w.counts[o] - 1, w.counts[ri] + 1);
                true
            }
            None => {
                let at = self.opening_world(id, pose, lead);
                if !self.take_water_beside(wl, at.0) {
                    self.floating.flood.stats.no_source += 1;
                    return false;
                }
                self.floating.water.get_mut(&id).expect("there").counts[ri] += 1;
                true
            }
        }
    }

    /// One pixel OUT of room index `ri`: into room index `other`, or into the world outward from the opening. False:
    /// it can't (the room is empty, the other room is full, or there's no free spot).
    #[allow(clippy::too_many_arguments)]
    fn flow_out(
        &mut self,
        id: u32,
        ri: usize,
        other: Option<usize>,
        sizes: &[u32],
        wl: &Waterline,
        pose: Pose,
        lead: &OpeningFlow,
    ) -> bool {
        let w = &self.floating.water[&id];
        if w.counts[ri] == 0 {
            return false;
        }
        match other {
            Some(o) => {
                if w.counts[o] >= sizes[o] {
                    return false;
                }
                let w = self.floating.water.get_mut(&id).expect("there");
                (w.counts[o], w.counts[ri]) = (w.counts[o] + 1, w.counts[ri] - 1);
                true
            }
            None => {
                if !self.put_water_outside(id, pose, lead, wl) {
                    self.floating.flood.stats.no_spot += 1;
                    return false;
                }
                self.floating.water.get_mut(&id).expect("there").counts[ri] -= 1;
                true
            }
        }
    }

    /// The middle of an opening pixel in the world.
    fn opening_world(&self, id: u32, pose: Pose, o: &OpeningFlow) -> (f64, f64) {
        let (w, h) = self.floating.rooms.get(&id).map_or((0, 0), |r| r.size());
        to_world(
            pose,
            (
                o.x as f64 + 0.5 - w as f64 / 2.0,
                o.y as f64 + 0.5 - h as f64 / 2.0,
            ),
        )
    }

    /// Take one water pixel from the top of the water beside the ship, on the waterline's side nearer world x `near`
    /// (see [`SOURCE_COLUMNS`]). False: none found.
    fn take_water_beside(&mut self, wl: &Waterline, near: f64) -> bool {
        let lut = liquid_lut(&self.materials);
        let mask = self.crumble.mask();
        for (side, step) in sides_nearest_first(wl, near) {
            for k in 0..SOURCE_COLUMNS {
                let x = side.x + k * step;
                let Some(mut y) = surface_rows(&side)
                    .find(|&y| lut[self.world.get_cell(x, y) as usize] && !mask.contains(x, y))
                else {
                    continue;
                };
                while lut[self.world.get_cell(x, y - 1) as usize] && !mask.contains(x, y - 1) {
                    y -= 1;
                }
                self.write_pixel(x, y, Material::Air);
                return true;
            }
        }
        false
    }

    /// Put one water pixel into the world outward from the opening `o` of ship `id` (at most [`OUT_REACH_PX`]), else
    /// on top of the water beside the ship. False: no free spot.
    fn put_water_outside(&mut self, id: u32, pose: Pose, o: &OpeningFlow, wl: &Waterline) -> bool {
        let (w, h) = self.floating.rooms.get(&id).map_or((0, 0), |r| r.size());
        for k in 1..=OUT_REACH_PX {
            let (u, v) = (
                (o.x + o.out.0 * k) as f64 + 0.5 - w as f64 / 2.0,
                (o.y + o.out.1 * k) as f64 + 0.5 - h as f64 / 2.0,
            );
            let (wx, wy) = to_world(pose, (u, v));
            let (x, y) = (wx.floor() as i64, wy.floor() as i64);
            if self.free_for_water(x, y) {
                self.write_pixel(x, y, Material::Water);
                return true;
            }
        }
        let at = self.opening_world(id, pose, o);
        let lut = liquid_lut(&self.materials);
        for (side, _) in sides_nearest_first(wl, at.0) {
            let top = surface_rows(&side).find(|&y| lut[self.world.get_cell(side.x, y) as usize]);
            if let Some(y) = top
                && self.free_for_water(side.x, y - 1)
            {
                self.write_pixel(side.x, y - 1, Material::Water);
                return true;
            }
        }
        false
    }

    /// Is world pixel (x, y) free for a water pixel: air, no piece or ship room there, no player's box?
    pub(super) fn free_for_water(&self, x: i64, y: i64) -> bool {
        if self.world.get_cell(x, y) != 0 || self.crumble.mask().contains(x, y) {
            return false;
        }
        let width = self.world.size().width_px();
        let places = self.crumble.places();
        !self.players.iter().any(|p| {
            let (px, py) = p.world_box(places);
            (x - px).rem_euclid(width) < PLAYER_W && y >= py && y < py + PLAYER_H
        })
    }

    /// Write one world pixel for flooding (x unwrapped is fine) and tell the simulation and the guests. (Plan G-0045
    /// slice 2: the room finder and wet settling's sibling files write water the same way.)
    pub(super) fn write_pixel(&mut self, x: i64, y: i64, m: Material) {
        let x = x.rem_euclid(self.world.size().width_px());
        if self.world.set(x, y, m) {
            self.sim.pixel_written(x, y, m as u8);
            self.sim.wake_around(x, y);
            self.dirty.insert(self.world.chunk_of(x, y));
        }
    }

    /// Flooding's work numbers (F3, the flight log, the harness).
    pub fn flood_stats(&self) -> FloodStats {
        FloodStats {
            down: self.floating.down_stats,
            news_sent: self.floating.news.water_sent_count,
            ..self.floating.flood.stats
        }
    }

    /// Fix run 18 (E-0100): each ship's last tick with water moving between it and the world (`zone.rs`).
    pub(crate) fn flooding_flowed_at(&self) -> &BTreeMap<u32, u64> {
        &self.floating.flood.flowed_at
    }

    /// Fix run 18 (E-0100): the zone took in `kept` far flooding bodies this tick (`FloodStats::kept_near`); and forget
    /// ships that last flowed more than `forget_after` ticks ago or have gone.
    pub(crate) fn note_flooding_kept_near(&mut self, kept: u32, forget_after: u64) {
        let st = &mut self.floating.flood.stats;
        st.kept_near = kept;
        st.kept_near_ticks += u64::from(kept > 0);
        let (tick, pieces) = (self.tick, self.crumble.pieces());
        (self.floating.flood.flowed_at)
            .retain(|id, t| pieces.contains_key(id) && tick.saturating_sub(*t) <= forget_after);
    }

    /// Ship `id`'s rooms this tick: water, pixels in and out, openings (the flight log; empty: not a ship with
    /// rooms, or flooding is off).
    pub fn room_flows(&self, id: u32) -> Vec<RoomFlow> {
        self.floating
            .flood
            .last
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }
}

/// The world rows to look for the water's surface in beside the ship: from 4 px above the side's reading, at most
/// [`SOURCE_DEPTH_PX`]. WHY saturating: a side can read `i64::MAX` (`Bodies::surface_above`: a body of water that is all
/// roofed over has no highest surface). A plain `+` panicked there; now the rows are empty: no water found.
fn surface_rows(side: &WaterSide) -> std::ops::Range<i64> {
    let y0 = side.y.floor() as i64;
    if y0 == i64::MAX {
        return 0..0;
    }
    let y0 = y0.saturating_sub(4);
    y0..y0.saturating_add(SOURCE_DEPTH_PX)
}

/// The waterline's sides with water, the one nearer world x `near` first, each with its outward step (−1 left, +1
/// right).
fn sides_nearest_first(wl: &Waterline, near: f64) -> Vec<(WaterSide, i64)> {
    let mut sides: Vec<(WaterSide, i64)> = [(wl.left, -1), (wl.right, 1)]
        .into_iter()
        .filter_map(|(s, step)| s.map(|s| (s, step)))
        .collect();
    sides.sort_by(|a, b| {
        let da = (a.0.x as f64 + 0.5 - near).abs();
        let db = (b.0.x as f64 + 0.5 - near).abs();
        da.total_cmp(&db)
    });
    sides
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wreck_cost; // fix run 21: what a sunken wreck costs (a measurement, run by hand)
