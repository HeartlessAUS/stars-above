//! # Getting out of a ship's seat onto its own deck (fix run 1, E-0001; plan G-0031)
//!
//! **What it's for.** Before this fix, E out of a seat always put the player BESIDE the ship, in world pixels. On the
//! floating test boat that went badly wrong (E-0001): a player who had walked into the cabin and sat down still had
//! the ship's own frame as their place, so the world pixels the seat wrote were read as ship-frame numbers and the
//! player was thrown about 3,700 px. `board_ship` now always moves a new rider onto the planet first (`transfer`),
//! and this file adds the friendlier exit a boat needs: **stand up where you sat, aboard**, when the seat's room
//! opens to the outside (the boat's cabin has a doorway each side), so getting off the seat never drops you into the
//! water beside the boat.
//!
//! ```text
//!  E out ─► walking aboard on? seat spot free of the hull and of rock? seat's room opens to the outside?
//!             yes ─► aboard the ship, standing where the rider sat, still on the deck (ship's own frame)
//!             no  ─► the old exit: beside the ship, the far side, or the roof (`Server::exit_spot`), or refused
//! ```
//!
//! WHY "opens to the outside": the tiny ship's cockpit is walled in (`H S . H`). Standing up inside it would trap
//! the player, so a closed cockpit keeps the old exit beside the ship. The check is geometric (a flood fill of the
//! spots a player's box fits in, from the seat), so it needs no saved flag and works the same after a load. It
//! ignores gravity: a doorway you'd have to jump up to still counts as a way out.

use crate::Piece;
use crate::piece::Bitmap;
use crate::place::Place;
use crate::player::aboard::hull_in_box;
use crate::player::{PLAYER_H, PLAYER_W, box_blocked};
use crate::ship::Ship;
use crate::{Server, tuning::Tuning};
use sa_net::{AboardFrame, FloatingModel, SeatExit};
use std::collections::{BTreeSet, VecDeque};

/// Is walking aboard on (Spike 1 floating, the ship's own frame)? The same rule as `floating/aboard_tick.rs`.
fn aboard_on(t: &Tuning) -> bool {
    t.floating.model == FloatingModel::Spike1 && t.floating.aboard.frame == AboardFrame::Ship
}

/// The top-left (ship's own pixels) of the rider's box in ship `s`'s seat: the seat is the box's middle.
pub(crate) fn seat_box(s: &Ship) -> (f64, f64) {
    (
        s.seat.0 - PLAYER_W as f64 / 2.0,
        s.seat.1 - PLAYER_H as f64 / 2.0,
    )
}

/// Can a player's box get from `start` (top-left, ship's own pixels) out of the ship's picture through spots free of
/// its pixels, moving a pixel at a time up, down, left or right? (See the file header for why.)
pub(crate) fn opens_outside(bitmap: &Bitmap, start: (f64, f64)) -> bool {
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    // Whole-pixel spots, as `hull_in_box` floors them: (column, row) of the box's top-left in the picture.
    let to_cell = |(x, y): (f64, f64)| ((x + hw).floor() as i64, (y + hh).floor() as i64);
    let free = |(c, r): (i64, i64)| !hull_in_box(bitmap, c as f64 - hw, r as f64 - hh);
    let fully_inside = |(c, r): (i64, i64)| {
        c >= 0 && r >= 0 && c + PLAYER_W <= bitmap.w && r + PLAYER_H <= bitmap.h
    };
    let first = to_cell(start);
    if !free(first) {
        return false;
    }
    let mut seen = BTreeSet::from([first]);
    let mut todo = VecDeque::from([first]);
    while let Some((c, r)) = todo.pop_front() {
        if !fully_inside((c, r)) {
            return true; // the box pokes out of the picture with nothing in its way: it's outside
        }
        for next in [(c - 1, r), (c + 1, r), (c, r - 1), (c, r + 1)] {
            if free(next) && seen.insert(next) {
                todo.push_back(next);
            }
        }
    }
    false
}

impl Server {
    /// Where a rider getting out of ship `s` (piece `p`) stands up aboard it: the seat's spot in the ship's own frame
    /// (top-left of the box), if walking aboard is on, the spot is free of the hull and of world rock, and the seat's
    /// room opens to the outside. None: use the exit beside the ship (`exit_spot`).
    ///
    /// Fix run 3 (I-0144, `floating.aboard.exit_mode`): "always beside" never stands up aboard; "always aboard" ⚠
    /// skips the opens-to-the-outside test (a walled-in cockpit then traps you, which is why it isn't the default).
    /// WHY no `can_leave_at` test here (the beside exit has one): standing up inside your own ship above the edge of
    /// space keeps you in the ship, not out in space; that is wanted (I-0144 review point, decided in fix run 3).
    pub(super) fn exit_aboard(&self, s: &Ship, p: &Piece) -> Option<(f64, f64)> {
        let mode = self.tuning.floating.aboard.exit_mode;
        if !aboard_on(&self.tuning) || mode == SeatExit::Beside {
            return None;
        }
        let spot = seat_box(s);
        let walled_in_ok = mode == SeatExit::Aboard;
        if hull_in_box(&p.bitmap, spot.0, spot.1)
            || !(walled_in_ok || opens_outside(&p.bitmap, spot))
        {
            return None;
        }
        // Rock: the upright world box round the spot's middle, exactly as the ship's frame will test it once the
        // player stands there (`player/aboard.rs` `world_box_corner`). Fix run 7 (E-0030): this used to test the
        // upright box standing on the spot's FEET; on a ship lying tilted in a sand pile the two boxes differ, so a
        // spot that looked free put the player inside the sand, and the unstick then carried them 245 px through it.
        let width = self.world.size().width_px() as f64;
        let frame = crate::place::Frame {
            pose: p.pose,
            ..Default::default()
        };
        let corner = crate::player::aboard::world_box_corner(&frame, width, spot.0, spot.1);
        (!box_blocked(&self.world, corner.0, corner.1)).then_some(spot)
    }
}

/// Put a rider's `player` aboard ship `ship` at `spot` (ship's own pixels), standing still on the deck: their world
/// speed is the deck's, as it was in the seat.
pub(crate) fn stand_up_aboard(player: &mut crate::player::Player, ship: u32, spot: (f64, f64)) {
    player.place = Place::Ship(ship);
    (player.x, player.y) = spot;
    (player.vx, player.vy) = (0.0, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::read_layout;

    fn shape(rows: &[&str]) -> crate::ship::layout::Shape {
        read_layout(&rows.iter().map(|r| r.to_string()).collect::<Vec<_>>()).unwrap()
    }

    /// The test boat's cabin has doorways: the seat opens to the outside. The tiny ship's cockpit is walled in: it
    /// doesn't (standing up there would trap you, so you get out beside it as before).
    #[test]
    fn a_cabin_with_a_doorway_opens_outside_a_closed_cockpit_does_not() {
        let boat = shape(&[
            "......WWWWW......",
            "......D...D......",
            "......D...D......",
            "......DS..D......",
            "WWWWWWWWWWWWWWWWW",
            "W.......W.......W",
            "W.......W.......W",
            "W.......W.......W",
            "WKKKKKKKTKKKKKKKW",
        ]);
        let seat = |s: &crate::ship::layout::Shape| {
            seat_box(&Ship {
                id: 0,
                seat: s.seat,
                thruster: s.thruster,
                has_seat: true,
                has_thruster: true,
            })
        };
        assert!(!hull_in_box(&boat.bitmap, seat(&boat).0, seat(&boat).1));
        assert!(opens_outside(&boat.bitmap, seat(&boat)));
        let tiny = shape(&crate::ship::TINY_SHIP);
        assert!(!opens_outside(&tiny.bitmap, seat(&tiny)));
    }

    /// E-0001 on a whole server: a player standing ON the tiny ship (aboard, the ship's own frame) gets into its seat
    /// and out again. Before the fix their place stayed "aboard" while riding, so the world pixels the seat wrote were
    /// read as ship-frame numbers on the way out (thousands of px away). Now they get out beside the ship (its
    /// cockpit is walled in), on the planet, close to the seat, and slower than a fall.
    #[test]
    fn getting_out_after_sitting_down_from_the_deck_stays_by_the_ship() {
        use crate::tests::flat_world;
        use sa_net::{ClientMsg, PlayerInput};
        let mut s = Server::new(flat_world());
        let plan = crate::ship::ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        // On the roof (top at y 160), right above the seat (its box: x 209..219): its middle 31 px from the seat's.
        s.add_player(0, 209.0, 160.0 - PLAYER_H as f64);
        let tick = |s: &mut Server, interact: bool, n: u32| {
            for _ in 0..n {
                let input = PlayerInput {
                    interact,
                    ..PlayerInput::default()
                };
                s.handle(ClientMsg::Input(0, input));
                s.tick();
            }
        };
        tick(&mut s, false, 30);
        assert_eq!(s.player_place(0), Some(Place::Ship(ship)), "on the roof");
        tick(&mut s, true, 1);
        tick(&mut s, false, 10);
        assert_eq!(s.riding(0), Some(ship), "in the seat");
        let seat = s.players()[0];
        tick(&mut s, true, 1);
        tick(&mut s, false, 1);
        assert_eq!(s.riding(0), None, "out");
        assert_eq!(
            s.player_place(0),
            Some(Place::Planet),
            "beside the walled-in cockpit"
        );
        let p = s.players()[0];
        let far = (p.x - seat.x).hypot(p.y - seat.y);
        assert!(far < 64.0, "{far:.1} px from the seat");
        assert!(p.vx.hypot(p.vy) < 1000.0, "speed {:?}", (p.vx, p.vy));
    }

    /// Fix run 3 (I-0144): `floating.aboard.exit_mode`. The tiny ship's walled-in cockpit: the default (auto) puts you
    /// beside it (the test above); "always aboard" stands you up inside it, in the ship's own frame; "always beside"
    /// is the auto answer here too.
    #[test]
    fn the_exit_mode_setting_decides_where_you_stand_up() {
        use crate::tests::flat_world;
        use sa_net::{ClientMsg, PlayerInput};
        let place_after_exit = |mode: SeatExit| {
            let mut s = Server::new(flat_world());
            s.tuning.floating.aboard.exit_mode = mode;
            let plan = crate::ship::ShipPlan {
                top_left: (200, 160),
                with_crate: false,
                layout: Vec::new(),
            };
            let (ship, _) = s.add_ship(&plan).unwrap();
            s.add_player(0, 209.0, 160.0 - PLAYER_H as f64);
            let mut tick = |interact: bool, n: u32| {
                for _ in 0..n {
                    let input = PlayerInput {
                        interact,
                        ..PlayerInput::default()
                    };
                    s.handle(ClientMsg::Input(0, input));
                    s.tick();
                }
            };
            tick(false, 30);
            tick(true, 1);
            tick(false, 10);
            tick(true, 1);
            tick(false, 1);
            assert_eq!(s.riding(0), None, "{mode:?}: out of the seat");
            (s.player_place(0), ship)
        };
        let (auto, ship) = place_after_exit(SeatExit::Auto);
        assert_eq!(auto, Some(Place::Planet));
        assert_eq!(
            place_after_exit(SeatExit::Aboard).0,
            Some(Place::Ship(ship))
        );
        assert_eq!(place_after_exit(SeatExit::Beside).0, Some(Place::Planet));
    }

    /// Fix run 7 (E-0030, Hearty's ship in a sand pile): with every usual spot beside the tiny ship blocked (here by
    /// bedrock all round it), E leaves you seated (counted as refused) instead of sending you far away; with one
    /// player-sized pocket of air up and to the left of the seat (within `floating.aboard.exit_search_px`), E puts you
    /// there: close to the seat and not below it.
    #[test]
    fn a_buried_ship_lets_you_out_only_into_room_near_the_seat() {
        use crate::tests::flat_world;
        use sa_net::{ClientMsg, PlayerInput};
        use sa_world::Material;
        let mut s = Server::new(flat_world());
        let plan = crate::ship::ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        s.add_player(0, 209.0, 160.0 - PLAYER_H as f64);
        let tick = |s: &mut Server, interact: bool, n: u32| {
            for _ in 0..n {
                let input = PlayerInput {
                    interact,
                    ..PlayerInput::default()
                };
                s.handle(ClientMsg::Input(0, input));
                s.tick();
            }
        };
        tick(&mut s, false, 30);
        tick(&mut s, true, 1);
        tick(&mut s, false, 10);
        assert_eq!(s.riding(0), Some(ship), "in the seat");
        // The seat's box in the world (the ship stands level on the floor at y 200).
        let sh = s.ships()[0];
        let pose = s.crumble.pieces()[&ship].pose;
        let (cx, cy) = crate::ship::to_world(pose, sh.seat);
        let seat = (
            (cx - PLAYER_W as f64 / 2.0).round(),
            (cy - PLAYER_H as f64 / 2.0).round(),
        );
        let pocket = (seat.0 as i64 - 24, seat.1 as i64 - 8);
        let in_pocket = |x: i64, y: i64| {
            (pocket.0..pocket.0 + PLAYER_W).contains(&x)
                && (pocket.1..pocket.1 + PLAYER_H).contains(&y)
        };
        let in_ship = |x: i64, y: i64| (200..256).contains(&x) && (160..200).contains(&y);
        for y in 100..200 {
            for x in 150..310 {
                if !in_ship(x, y) && !in_pocket(x, y) {
                    s.world.set(x, y, Material::Bedrock);
                }
            }
        }
        // The pocket filled too: nowhere to go, so you stay in the seat.
        for y in pocket.1..pocket.1 + PLAYER_H {
            for x in pocket.0..pocket.0 + PLAYER_W {
                s.world.set(x, y, Material::Bedrock);
            }
        }
        tick(&mut s, true, 1);
        tick(&mut s, false, 1);
        assert_eq!(s.riding(0), Some(ship), "no room: still seated");
        assert_eq!(s.ship_stats().exits_refused, 1);
        // Open the pocket: out into it, 25 px from the seat, not below it.
        for y in pocket.1..pocket.1 + PLAYER_H {
            for x in pocket.0..pocket.0 + PLAYER_W {
                s.world.set(x, y, Material::Air);
            }
        }
        tick(&mut s, true, 1);
        assert_eq!(s.riding(0), None, "out");
        let p = s.players().iter().find(|p| p.id == 0).copied().unwrap();
        assert_eq!(s.player_place(0), Some(Place::Planet));
        let far = (p.x - seat.0).hypot(p.y - seat.1);
        assert!(far <= 32.0, "{far:.1} px from the seat");
        assert!(
            p.y <= seat.1 + 1.0,
            "not below the seat: {} vs {}",
            p.y,
            seat.1
        );
    }
}
