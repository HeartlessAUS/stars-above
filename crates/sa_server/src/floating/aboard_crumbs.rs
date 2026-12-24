//! # Crumbs a ship carries into a player aboard: pushed out, not climbed (fix run 15, issue E-0084)
//!
//! **What it's for.** World crumbs (mining crumbs, sand) don't move with a ship: they lie in the WORLD, on its deck or
//! on a player's head (the sand simulation holds them up on the player's world box). A player aboard moves with the
//! ship. So when the ship bobs up a fraction of a pixel, the box it carries rises into the crumbs resting on the
//! player's head. Until this fix the controller's unstick then lifted the player "out of the ground" (3 px a tick,
//! `floating.aboard.unstick_px`) until the box was FREE: right through the whole 22 px body, to stand on top of the
//! crumbs. Hearty saw it in the harbour (E-0084): digging the cabin wall beside your head drops crumbs onto it, and you
//! rise again and again on a thin column of crumbs above the roof.
//!
//! **The rule** (before the controller steps, so its unstick sees the result):
//! ```text
//!   the upright world box the ship-frame box meets the world in (`world_box_corner`, as ShipTerrain reads it)
//!     ├─ crumbs in its bottom `floating.aboard.crumbs_lift_px` rows (4): left alone. You stand on them: the unstick
//!     │    lifts you onto them, as on the ground (a 1-2 px layer under your feet).
//!     └─ crumbs higher up (on your head, against your body): each one moves out of the box, up its own column
//!          past any crumbs stacked above it to the first air (the head lifts the heap it carries), else sideways
//!          to the nearest air beside the box on its own row; at most `floating.aboard.crumb_push_px` (32) away.
//!          Nowhere to go: it stays, and the unstick lifts you as before (counted).
//! ```
//! A move is a swap with an air pixel, so nothing is made or lost. Air inside a piece (the ship's own hull and rooms,
//! in the pieces' mask) or inside another player's box is never a destination. Rooms: before room cargo they held
//! only water, so crumbs never went into them; with room cargo on (plan G-0056) a free room pixel of the player's own
//! ship on the same search path takes the crumb as cargo (`aboard_cargo.rs`: inside a cabin there is no air near).
//!
//! WHY push the crumbs rather than refuse the lift: a crumb left inside the box blocks every move the controller tries
//! (its collision test counts world crumbs as rock), so the player would be stuck in place instead.
//!
//! `floating.aboard.push_crumbs` off = before fix run 15 (the lift through the body).
//!
//! I-0161 run 2 S1 finish: when the feet's grains are about to lift the body N px, N rows over the head are cleared the
//! same way (`floating.aboard.lift_headroom`), so a heap on the head no longer turns a 1 px lift into a 3 px one.

use crate::player::{PLAYER_H, PLAYER_W};
use crate::sand;
use sa_sim::PixelMask;
use sa_world::{Material, World, is_loose};

/// What one push did: crumbs moved out of the box, and crumbs that had nowhere to go (left for the unstick); of the
/// moved ones, how many went into the ship's rooms as cargo (room cargo, `aboard_cargo.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CrumbPush {
    pub(crate) pushed: u32,
    pub(crate) stuck: u32,
    pub(crate) into_rooms: u32,
}

impl CrumbPush {
    /// Add this push to the walking-aboard counts (`AboardStats::crumbs_pushed`, `crumbs_stuck`).
    pub(crate) fn note_in(self, floating: &mut super::FloatingState) {
        floating.stats.crumbs_pushed += u64::from(self.pushed);
        floating.stats.crumbs_stuck += u64::from(self.stuck);
    }
}

/// The settings and surroundings the push needs.
pub(crate) struct PushRule<'a> {
    /// `floating.aboard.crumbs_lift_px`: crumbs this close above the feet stay (you stand on them).
    pub(crate) lift_px: i64,
    /// `floating.aboard.crumb_push_px`: how far (px) a crumb may be moved.
    pub(crate) reach_px: i64,
    /// Where the pieces are (the ship itself included): never a destination.
    pub(crate) pieces: Option<&'a PixelMask>,
    /// Every OTHER player's box (top-left world pixels): never a destination.
    pub(crate) others: &'a [(i64, i64)],
    /// `floating.aboard.push_sand`: plain sand and gravel are pushed as well as crumbs.
    pub(crate) sand: bool,
    /// `floating.aboard.push_crumbs_into_water`: under water a crumb may go into a water pixel (they swap; the water
    /// lands in the box, which the player's water push empties). Off: only into air, so under water nothing moves.
    pub(crate) into_water: bool,
    /// `floating.aboard.lift_headroom`: when grains under the feet are about to lift the body, clear that much room over
    /// the head first (I-0161 run 2 S1 finish). Off: the head meets the heap on it and the lift runs to its limit.
    pub(crate) headroom: bool,
    /// Room cargo (plan G-0056, `aboard_cargo.rs`): with cargo on, "may this crumb go into the room pixel at this
    /// world cell?" (it books it when yes). None: rooms are never a destination, as before.
    pub(crate) rooms: Option<&'a dyn Fn((i64, i64), u8) -> bool>,
}

/// Where a pushed crumb goes: a world cell (air, or water it swaps with), or into the ship's room as cargo.
enum Dest {
    World((i64, i64)),
    Room,
}

/// Is world pixel (x, y) a grain the push moves: a crumb (loose, solid, not water: water has its own push), or with
/// `sand` the world's plain sand or gravel?
fn is_crumb(world: &World, x: i64, y: i64, sand: bool) -> bool {
    let cell = world.get_cell(x, y);
    let m = Material::from_u8(cell);
    if is_loose(cell) {
        return m != Material::Water && m.is_solid();
    }
    sand && matches!(m, Material::Sand | Material::Gravel)
}

/// Is (x, y) inside the box whose top-left is `corner` (x wraps round a planet `width` px wide)?
fn in_box((bx, by): (i64, i64), x: i64, y: i64, width: i64) -> bool {
    (x - bx).rem_euclid(width) < PLAYER_W && y >= by && y < by + PLAYER_H
}

/// Can a crumb go to (x, y): plain air (or, with `into_water`, water: the two swap), held in the world, not in a
/// piece, not in any player's box?
fn free(world: &World, rule: &PushRule<'_>, boxes: &[(i64, i64)], x: i64, y: i64) -> bool {
    let width = world.size().width_px();
    let cell = world.get_cell(x, y);
    let open = cell == Material::Air as u8
        || (rule.into_water && Material::from_u8(cell) == Material::Water);
    world.holds_row(y)
        && open
        && !rule
            .pieces
            .is_some_and(|m| m.contains(x.rem_euclid(width), y))
        && !boxes
            .iter()
            .chain(rule.others)
            .any(|&b| in_box(b, x, y, width))
}

/// Where the crumb at (x, y) goes: up its column past stacked crumbs to the first air above the box top `top`, else
/// the nearest air beside the box (`left` / `right`: the first columns outside it) on its own row. With room cargo on,
/// only when there is no such air: a free room pixel of the ship on that same path (`aboard_cargo.rs`). WHY air first
/// over the whole path: every crumb fix run 15 could already push goes exactly where it went before; only the ones it
/// left stuck (walled in by hull and rooms) go into a room. None: nowhere.
fn destination(
    world: &World,
    rule: &PushRule<'_>,
    boxes: &[(i64, i64)],
    (x, y): (i64, i64),
    (top, left, right): (i64, i64, i64),
) -> Option<Dest> {
    let open = |cx: i64, cy: i64| free(world, rule, boxes, cx, cy);
    if let Some(to) = along_the_path(world, rule, (x, y), (top, left, right), open) {
        return Some(Dest::World(to));
    }
    let width = world.size().width_px();
    let cell = world.get_cell(x, y);
    // A room pixel: never inside a player's box (this one's or another's), as for air.
    let room = |cx: i64, cy: i64| {
        rule.rooms.is_some_and(|take| {
            !boxes
                .iter()
                .chain(rule.others)
                .any(|&b| in_box(b, cx, cy, width))
                && take((cx.rem_euclid(width), cy), cell)
        })
    };
    along_the_path(world, rule, (x, y), (top, left, right), room).map(|_| Dest::Room)
}

/// The first cell on the crumb's search path (see [`destination`]) that `ok` accepts: up its column (past stacked
/// crumbs only), then beside the box on its own row, nearest first.
fn along_the_path(
    world: &World,
    rule: &PushRule<'_>,
    (x, y): (i64, i64),
    (top, left, right): (i64, i64, i64),
    ok: impl Fn(i64, i64) -> bool,
) -> Option<(i64, i64)> {
    for up in (top - rule.reach_px..top).rev() {
        if ok(x, up) {
            return Some((x, up));
        }
        if !is_crumb(world, x, up, rule.sand) {
            break; // rock, water or a piece above: the heap can't be lifted this way
        }
    }
    (0..rule.reach_px)
        .flat_map(|d| [(left - d, y), (right + d, y)])
        .find(|&(cx, cy)| ok(cx, cy))
}

/// Push the crumbs out of the box(es) `boxes` (top-left world pixels; the first is the one the controller collides
/// with, any others are the same body as the rest of the world sees it) above the bottom `lift_px` rows. Every move
/// is a swap with air (or water, `into_water`), listed in `touched` (the server wakes the sand there). See the file
/// header.
pub(crate) fn push_crumbs_out(
    world: &mut World,
    rule: &PushRule<'_>,
    boxes: &[(i64, i64)],
    touched: &mut Vec<(i64, i64)>,
) -> CrumbPush {
    let mut out = CrumbPush::default();
    let Some(&(bx, by)) = boxes.first() else {
        return out;
    };
    let width = world.size().width_px();
    let top = boxes.iter().map(|b| b.1).min().unwrap_or(by);
    let lift = rule.lift_px.clamp(0, PLAYER_H);
    // The feet's rows are left alone (you stand on those crumbs: the unstick lifts you onto them), but only when the
    // box has room to rise that far. Under a cabin roof or another body it hasn't, and a lift would push the head into
    // the hull (the unstick then threw the box up through the roof at once), so those crumbs are pushed out too.
    let roof = (top - lift..top).any(|y| {
        (bx..bx + PLAYER_W).any(|x| {
            rule.pieces
                .is_some_and(|m| m.contains(x.rem_euclid(width), y))
        })
    });
    let keep_from = if roof {
        by + PLAYER_H
    } else {
        by + PLAYER_H - lift
    };
    // Top row first: the highest crumb goes up first, so the ones under it stack below it, as a lifted heap would.
    clear_rows(
        world,
        rule,
        boxes,
        bx,
        (top, top..keep_from),
        touched,
        &mut out,
    );
    // I-0161 run 2 S1 finish: grains left under the feet are about to lift the body `rise` px. Clear that much room
    // over the head first, so it rises by the grains' height. WHY: a heap on the head stopped the first pixel of the
    // lift, the unstick went on to its 3 px limit, and 22-30 grains were then inside the body: one grain landing at
    // the feet lifted Hearty's recording 3 px, four times over (`crumbs-under-water`).
    let grain_in =
        |y: i64| (bx..bx + PLAYER_W).any(|x| is_crumb(world, x.rem_euclid(width), y, rule.sand));
    if rule.headroom
        && let Some(first) = (keep_from..by + PLAYER_H).find(|&y| grain_in(y))
    {
        let rise = by + PLAYER_H - first;
        let lifted: Vec<(i64, i64)> = boxes.iter().map(|&(x, y)| (x, y - rise)).collect();
        clear_rows(
            world,
            rule,
            &lifted,
            bx,
            (top - rise, top - rise..top),
            touched,
            &mut out,
        );
    }
    out
}

/// Move every crumb in world rows `rows` of the box whose left column is `bx` (one of `boxes`) to its
/// [`destination`], top row first; `top` is the highest box's top row. Counted in `out`.
fn clear_rows(
    world: &mut World,
    rule: &PushRule<'_>,
    boxes: &[(i64, i64)],
    bx: i64,
    (top, rows): (i64, std::ops::Range<i64>),
    touched: &mut Vec<(i64, i64)>,
    out: &mut CrumbPush,
) {
    let width = world.size().width_px();
    for y in rows {
        for x in bx..bx + PLAYER_W {
            let x = x.rem_euclid(width);
            if !boxes.iter().any(|&b| in_box(b, x, y, width)) || !is_crumb(world, x, y, rule.sand) {
                continue;
            }
            let sides = (bx - 1, bx + PLAYER_W);
            match destination(world, rule, boxes, (x, y), (top, sides.0, sides.1)) {
                Some(Dest::World(to)) => {
                    sand::swap(world, (x, y), to, touched);
                    out.pushed += 1;
                }
                Some(Dest::Room) => {
                    // Room cargo: the grain is booked into the ship's grid (`aboard_cargo.rs`); its cell goes empty.
                    world.set_cell(x, y, Material::Air as u8);
                    touched.push((x, y));
                    out.pushed += 1;
                    out.into_rooms += 1;
                }
                None => out.stuck += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{LOOSE, WorldSize};

    /// A small air world with a stone floor at row 60.
    fn world() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 1, Material::Air);
        for x in 0..w.size().width_px() {
            w.set(x, 60, Material::Stone);
        }
        w
    }

    fn crumb(w: &mut World, x: i64, y: i64) {
        w.set_cell(x, y, Material::Dirt as u8 | LOOSE);
    }

    fn rule() -> PushRule<'static> {
        PushRule {
            lift_px: 4,
            reach_px: 32,
            pieces: None,
            others: &[],
            sand: true,
            into_water: true,
            headroom: true,
            rooms: None,
        }
    }

    /// E-0084's moment: two crumbs that rested on the head are now in the box's top row. They go up their own
    /// columns to just above the box, and nothing is made or lost.
    #[test]
    fn crumbs_on_the_head_go_up_out_of_the_box() {
        let mut w = world();
        let (bx, by) = (20, 30);
        crumb(&mut w, 25, 30);
        crumb(&mut w, 28, 30);
        crumb(&mut w, 28, 29); // a second crumb stacked above: the heap is lifted, the lower one goes on top
        let before = w.material_counts();
        let mut touched = Vec::new();
        let r = push_crumbs_out(&mut w, &rule(), &[(bx, by)], &mut touched);
        assert_eq!(
            r,
            CrumbPush {
                pushed: 2,
                stuck: 0,
                into_rooms: 0
            }
        );
        assert!(
            is_crumb(&w, 25, 29, true) && is_crumb(&w, 28, 29, true) && is_crumb(&w, 28, 28, true)
        );
        assert!(
            !w.any_solid(bx, by, bx + PLAYER_W, by + PLAYER_H),
            "the box is free"
        );
        assert_eq!(w.material_counts(), before, "nothing made or lost");
        assert_eq!(touched.len(), 4, "two swaps, both ends listed");
    }

    /// Crumbs at the feet stay: you stand on them (the unstick lifts you a pixel or two, as on the ground).
    #[test]
    fn crumbs_at_the_feet_stay_for_the_unstick() {
        let mut w = world();
        let (bx, by) = (20, 30);
        crumb(&mut w, 22, by + PLAYER_H - 1);
        crumb(&mut w, 23, by + PLAYER_H - 4);
        let r = push_crumbs_out(&mut w, &rule(), &[(bx, by)], &mut Vec::new());
        assert_eq!(r, CrumbPush::default());
        assert!(
            is_crumb(&w, 22, by + PLAYER_H - 1, true) && is_crumb(&w, 23, by + PLAYER_H - 4, true)
        );
    }

    /// Rock over the head: a crumb against the body goes sideways to the nearest air beside the box instead; with
    /// rock all round it stays (counted) and the unstick deals with it as before.
    #[test]
    fn blocked_above_goes_sideways_and_walled_in_stays() {
        let mut w = world();
        let (bx, by) = (20, 30);
        for x in 10..40 {
            w.set(x, by - 1, Material::Stone);
        }
        crumb(&mut w, 21, 35);
        let r = push_crumbs_out(&mut w, &rule(), &[(bx, by)], &mut Vec::new());
        assert_eq!(r.pushed, 1);
        assert!(
            is_crumb(&w, bx - 1, 35, true),
            "moved to the first column left of the box"
        );
        // Walled in: stone both sides of the box on every row.
        let mut w = world();
        for y in by - 1..by + PLAYER_H {
            for x in [bx - 1, bx + PLAYER_W] {
                w.set(x, y, Material::Stone);
            }
        }
        for x in bx - 1..=bx + PLAYER_W {
            w.set(x, by - 1, Material::Stone);
        }
        let mut rr = rule();
        rr.reach_px = 1;
        crumb(&mut w, 21, 35);
        let r = push_crumbs_out(&mut w, &rr, &[(bx, by)], &mut Vec::new());
        assert_eq!(
            r,
            CrumbPush {
                pushed: 0,
                stuck: 1,
                into_rooms: 0
            }
        );
    }

    /// Room cargo (plan G-0056, `aboard_cargo.rs`): inside a cabin, walled in by hull and room, a crumb against the
    /// body goes into a free room pixel beside the box as cargo (the world cell goes empty, the grain is booked);
    /// with no room rule it stays stuck as before. A full room (`take` says no) is never used.
    #[test]
    fn walled_in_by_rooms_the_crumb_goes_into_a_room() {
        let walled = || {
            let mut w = world();
            let (bx, by) = (20, 30);
            // Two columns each side and a roof: they stand in for the hull and the room pixels (all in the mask).
            for y in by - 1..by + PLAYER_H {
                for x in [bx - 2, bx - 1, bx + PLAYER_W, bx + PLAYER_W + 1] {
                    w.set(x, y, Material::Stone);
                }
            }
            for x in bx - 2..=bx + PLAYER_W + 1 {
                w.set(x, by - 1, Material::Stone);
            }
            crumb(&mut w, 21, 35);
            w
        };
        let (bx, by) = (20, 30);
        let near = PushRule {
            reach_px: 2,
            ..rule()
        };
        let booked = std::cell::RefCell::new(Vec::new());
        // The room: the second column left of the box (behind the hull column), rows of the box.
        let take = |(x, y): (i64, i64), cell: u8| {
            let ok = x == bx - 2 && (by..by + PLAYER_H).contains(&y);
            if ok {
                booked.borrow_mut().push((x, y, cell));
            }
            ok
        };
        let mut w = walled();
        let r = push_crumbs_out(
            &mut w,
            &PushRule {
                rooms: Some(&take),
                ..near
            },
            &[(bx, by)],
            &mut Vec::new(),
        );
        assert_eq!((r.pushed, r.stuck, r.into_rooms), (1, 0, 1));
        assert_eq!(
            w.get_cell(21, 35),
            Material::Air as u8,
            "its world cell is empty"
        );
        assert_eq!(
            *booked.borrow(),
            vec![(bx - 2, 35, Material::Dirt as u8 | LOOSE)]
        );
        // No room rule (cargo off), or a full room: stuck, as before.
        let mut w = walled();
        let r = push_crumbs_out(&mut w, &near, &[(bx, by)], &mut Vec::new());
        assert_eq!((r.pushed, r.stuck, r.into_rooms), (0, 1, 0));
        let full = |_: (i64, i64), _: u8| false;
        let mut w = walled();
        let r = push_crumbs_out(
            &mut w,
            &PushRule {
                rooms: Some(&full),
                ..near
            },
            &[(bx, by)],
            &mut Vec::new(),
        );
        assert_eq!((r.pushed, r.stuck, r.into_rooms), (0, 1, 0));
    }

    /// I-0161 run 2 S1 finish (`crumbs-under-water`): a heap rests on the head and one grain has landed in the feet's
    /// bottom row. The feet's grain stays (you stand on it) and the row over the head is cleared, so the box one pixel
    /// up is free and the lift is 1 px. Without the headroom that box is still blocked: the lift goes on to its limit.
    #[test]
    fn a_grain_underfoot_clears_as_much_room_over_the_head() {
        let run = |headroom: bool| {
            let mut w = world();
            let (bx, by) = (20, 30);
            for y in by - 5..by {
                for x in bx..bx + PLAYER_W {
                    crumb(&mut w, x, y); // the heap on the head
                }
            }
            crumb(&mut w, bx + 9, by + PLAYER_H - 1);
            let r = PushRule { headroom, ..rule() };
            let out = push_crumbs_out(&mut w, &r, &[(bx, by)], &mut Vec::new());
            let free_1_up = !w.any_solid(bx, by - 1, bx + PLAYER_W, by - 1 + PLAYER_H);
            let crumbs = (0..60)
                .flat_map(|y| (0..w.size().width_px()).map(move |x| (x, y)))
                .filter(|&(x, y)| is_crumb(&w, x, y, true))
                .count();
            assert_eq!(crumbs, 51, "nothing made or lost");
            assert!(is_crumb(&w, bx + 9, by + PLAYER_H - 1, true), "stood on");
            (out.pushed, out.stuck, free_1_up)
        };
        assert_eq!(run(true), (10, 0, true));
        assert_eq!(run(false), (0, 0, false), "before: into the heap");
    }

    /// Another player's box above is never a destination.
    #[test]
    fn never_into_another_players_box() {
        let mut w = world();
        let (bx, by) = (20, 30);
        crumb(&mut w, 24, 31);
        let above = [(20, by - PLAYER_H)];
        let r = push_crumbs_out(
            &mut w,
            &PushRule {
                others: &above,
                ..rule()
            },
            &[(bx, by)],
            &mut Vec::new(),
        );
        assert_eq!(r.pushed, 1);
        assert!(
            is_crumb(&w, bx - 1, 31, true) || is_crumb(&w, bx + PLAYER_W, 31, true),
            "beside, not up"
        );
    }

    /// Fix run 15 (pillar-over-sunk-ship): a swimmer under water comes aboard with a crumb heap on their head. With
    /// `into_water` the crumbs swap with the water above the box (it lands in the box, for the water push to empty);
    /// without it there's no air anywhere near, so they're stuck and the unstick would lift the swimmer through them.
    #[test]
    fn under_water_crumbs_swap_with_the_water() {
        let run = |into_water: bool| {
            let mut w = world();
            for y in 0..60 {
                for x in 0..w.size().width_px() {
                    w.set(x, y, Material::Water); // deep water over the stone floor
                }
            }
            let (bx, by) = (20, 30);
            for y in by..by + PLAYER_H {
                for x in bx..bx + PLAYER_W {
                    w.set(x, y, Material::Air); // the swimmer's dry box
                }
            }
            crumb(&mut w, 24, 30);
            crumb(&mut w, 25, 31);
            let r = PushRule {
                into_water,
                ..rule()
            };
            let total = |w: &World, m: Material| {
                (0..60)
                    .flat_map(|y| (0..w.size().width_px()).map(move |x| (x, y)))
                    .filter(|&(x, y)| Material::from_u8(w.get_cell(x, y)) == m)
                    .count()
            };
            let before = (total(&w, Material::Water), total(&w, Material::Dirt));
            let out = push_crumbs_out(&mut w, &r, &[(bx, by)], &mut Vec::new());
            let after = (total(&w, Material::Water), total(&w, Material::Dirt));
            assert_eq!(before, after, "nothing made or lost");
            let in_box = (by..by + PLAYER_H)
                .flat_map(|y| (bx..bx + PLAYER_W).map(move |x| (x, y)))
                .filter(|&(x, y)| is_crumb(&w, x, y, true))
                .count();
            (out.pushed, out.stuck, in_box)
        };
        assert_eq!(run(true), (2, 0, 0), "both crumbs out of the box");
        assert_eq!(run(false), (0, 2, 2), "before: stuck in the box");
    }
}
