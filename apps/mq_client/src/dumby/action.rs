//! # Running one Dumby action: which keys to hold, and when it's done
//!
//! **What it's for.** A menu line (`command.rs`) becomes a [`Running`] action. Every frame the window asks it for the
//! keys to hold ([`Running::input`]) and whether it has finished ([`Running::finished`]); finishing sends the reply.
//! Actions are measured in SERVER TICKS (60 a second), not frames, so "walk right 60" walks one second whatever the
//! screen's rate, like a person holding a key; the game itself runs in real time, as in Hearty's window.
//!
//! ```text
//!  start (tick T0) ──► each frame: input(where the player is) ──► the game ticks with those keys
//!                  └─► each frame: finished(tick now)? ── tick ≥ T0 + ticks ──► "done" + note
//!  walk_to: held towards the target; done when within 4 px, blocked (no progress for 90 ticks) or out of time;
//!           after 20 ticks without progress it also holds jump (a person hops over a step).
//! ```
//!
//! Engine-free on purpose (plain numbers in, a `PlayerInput` out), so the rules are unit-tested below.

use super::command::{Command, PLACE_TICKS, Side};
use sa_net::{PlaceTool, PlayerInput, RemoveTool};
use sa_world::Material;

/// walk_to: close enough (px).
const ARRIVED_PX: f64 = 4.0;
/// walk_to: "progress" means getting this much closer (px) than the best so far.
const PROGRESS_PX: f64 = 2.0;
/// walk_to: hop after this many ticks without progress; give up ("blocked") after this many.
const HOP_AFTER_TICKS: u64 = 20;
const BLOCKED_AFTER_TICKS: u64 = 90;
/// board / leave: E is pressed once, then the action waits this long for the ship to take (or let go of) you.
const INTERACT_WAIT_TICKS: u32 = 30;
/// drop_block: how far above your middle (px) the block is put, in open air.
const DROP_HEIGHT_PX: i64 = 40;
/// dig_hull without a tick count and without the setting at hand (the window passes `dev.dumby_dig_hull_ticks`).
/// WHY 70: the first model night's 30-tick digs never opened a hull; a ship block takes about a second.
pub const DIG_HULL_TICKS: u32 = 70;

/// Where the player is this frame, as an action needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Here {
    /// The player's middle, world px.
    pub centre: (f64, f64),
    /// The scenario's start point, world px (walk_to's x is measured from it).
    pub start: (f64, f64),
    /// The planet's width (px), for the wrap seam.
    pub width: f64,
    /// The server tick now.
    pub tick: u64,
    /// Riding a ship now.
    pub riding: bool,
    /// dig_hull (stage 1b): where the hull pixel it's digging is this frame, px from the player's middle (y down);
    /// None when no dig_hull is running or its boat has gone.
    pub hull_aim: Option<(f64, f64)>,
}

/// An action in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub cmd: Command,
    /// The tick it started on, and how many ticks it may hold its keys.
    pub start_tick: u64,
    pub ticks: u32,
    /// board / leave: E has been pressed (it's a press, not a hold).
    pressed: bool,
    /// walk_to: the closest it got (px) and the tick it last got closer.
    best: f64,
    best_tick: u64,
}

impl Running {
    /// Start `cmd` at `here`. `max_ticks` (the setting) bounds walk_to's time. Report, reset and the driver-only
    /// lines aren't held actions: the caller handles them.
    pub fn start(cmd: Command, here: &Here, max_ticks: u32) -> Running {
        let ticks = match &cmd {
            Command::Walk { ticks, .. }
            | Command::Jump { ticks }
            | Command::DigAt { ticks, .. }
            | Command::MineBackAt { ticks, .. }
            | Command::Swim { ticks, .. }
            | Command::Thrust { ticks }
            | Command::Tilt { ticks, .. }
            | Command::Wait { ticks } => *ticks,
            Command::DigHull { ticks } => ticks.unwrap_or(DIG_HULL_TICKS),
            Command::PlaceAt { .. } | Command::DropBlock { .. } => PLACE_TICKS,
            Command::Board | Command::Leave => INTERACT_WAIT_TICKS,
            Command::WalkTo { .. } => max_ticks,
            _ => 0,
        };
        Running {
            best: f64::INFINITY,
            best_tick: here.tick,
            cmd,
            start_tick: here.tick,
            ticks,
            pressed: false,
        }
    }

    /// The keys to hold this frame (aim included). WalkTo also learns how close it got.
    pub fn input(&mut self, here: &Here) -> PlayerInput {
        let aim_at = |dx: i64, dy: i64| (here.centre.0 + dx as f64, here.centre.1 + dy as f64);
        let mut i = PlayerInput {
            aim_x: here.centre.0,
            aim_y: here.centre.1,
            place_material: Material::Stone as u8,
            ..Default::default()
        };
        match &self.cmd {
            Command::WalkTo { x } => {
                let dx = self.walk_to_dx(*x, here);
                let d = dx.abs();
                if d + PROGRESS_PX < self.best {
                    (self.best, self.best_tick) = (d, here.tick);
                }
                i.move_x = if d <= ARRIVED_PX {
                    0
                } else {
                    dx.signum() as i8
                };
                i.jump = here.tick.saturating_sub(self.best_tick) >= HOP_AFTER_TICKS;
            }
            Command::Walk { side, .. } => i.move_x = side_sign(*side),
            Command::Jump { .. } => i.jump = true,
            Command::Swim { up, .. } => i.jump = *up,
            Command::DigAt { dx, dy, .. } => {
                (i.aim_x, i.aim_y) = aim_at(*dx, *dy);
                i.dig = true;
                i.remove_tool = RemoveTool::Dig;
            }
            // Stage 1b: aim at the hull pixel where the boat is NOW (it bobs); nothing to aim at = no dig.
            Command::DigHull { .. } => {
                if let Some((dx, dy)) = here.hull_aim {
                    (i.aim_x, i.aim_y) = (here.centre.0 + dx, here.centre.1 + dy);
                    i.dig = true;
                    i.remove_tool = RemoveTool::Dig;
                }
            }
            Command::PlaceAt { dx, dy, material } => {
                (i.aim_x, i.aim_y) = aim_at(*dx, *dy);
                place(&mut i, material.as_deref());
            }
            Command::DropBlock { dx, material } => {
                (i.aim_x, i.aim_y) = aim_at(*dx, -DROP_HEIGHT_PX);
                place(&mut i, material.as_deref());
            }
            Command::MineBackAt { dx, dy, .. } => {
                (i.aim_x, i.aim_y) = aim_at(*dx, *dy);
                i.place = true;
                i.place_tool = PlaceTool::MineBack;
            }
            Command::Board | Command::Leave => {
                // One press only: the server acts when E goes down (a held E would get in and straight out again).
                i.interact = !self.pressed;
                self.pressed = true;
            }
            Command::Thrust { .. } => i.thrust = true,
            Command::Tilt { side, .. } => i.tilt = side_sign(*side),
            _ => {}
        }
        i
    }

    /// Has it finished at `here`? Returns the reply's note ("arrived", "blocked at x +40", "riding ship 1"…).
    pub fn finished(&self, here: &Here) -> Option<String> {
        let held = here.tick.saturating_sub(self.start_tick);
        if let Command::WalkTo { x } = &self.cmd {
            let off = (here.centre.0 - here.start.0).round();
            if self.walk_to_dx(*x, here).abs() <= ARRIVED_PX {
                return Some(format!("arrived at x {off:+}"));
            }
            if here.tick.saturating_sub(self.best_tick) >= BLOCKED_AFTER_TICKS {
                return Some(format!("blocked at x {off:+} (no progress for 1.5 s)"));
            }
            if held >= self.ticks as u64 {
                return Some(format!("out of time at x {off:+}"));
            }
            return None;
        }
        if held < self.ticks as u64 {
            return None;
        }
        Some(match &self.cmd {
            Command::Board | Command::Leave => {
                if here.riding {
                    "riding a ship now".into()
                } else {
                    "not riding".into()
                }
            }
            _ => format!("held {held} ticks"),
        })
    }

    /// walk_to: how far (px, + = right) the target is from the player's middle, the short way round the planet.
    fn walk_to_dx(&self, x: i64, here: &Here) -> f64 {
        let target = here.start.0 + x as f64;
        wrap_delta(target - here.centre.0, here.width)
    }
}

/// The short way round a planet `width` px wide (`width` 0 = no wrap).
pub fn wrap_delta(d: f64, width: f64) -> f64 {
    if width <= 0.0 {
        return d;
    }
    let mut d = d % width;
    if d > width / 2.0 {
        d -= width;
    } else if d < -width / 2.0 {
        d += width;
    }
    d
}

fn side_sign(side: Side) -> i8 {
    match side {
        Side::Left => -1,
        Side::Right => 1,
    }
}

/// Hold place with a whole block of `material` (stone when none is named).
fn place(i: &mut PlayerInput, material: Option<&str>) {
    let m = material
        .and_then(Material::from_name)
        .unwrap_or(Material::Stone);
    i.place = true;
    i.place_tool = PlaceTool::Block;
    i.place_material = m as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(x: f64, tick: u64) -> Here {
        Here {
            centre: (x, 100.0),
            start: (1000.0, 100.0),
            width: 65536.0,
            tick,
            riding: false,
            hull_aim: None,
        }
    }

    #[test]
    fn walk_holds_its_side_for_its_ticks() {
        let cmd = Command::Walk {
            side: Side::Left,
            ticks: 60,
        };
        let mut r = Running::start(cmd, &here(1000.0, 10), 600);
        assert_eq!(r.input(&here(1000.0, 10)).move_x, -1);
        assert_eq!(r.finished(&here(990.0, 69)), None);
        assert_eq!(
            r.finished(&here(980.0, 70)).as_deref(),
            Some("held 60 ticks")
        );
    }

    #[test]
    fn walk_to_arrives_or_gives_up() {
        let mut r = Running::start(Command::WalkTo { x: 50 }, &here(1000.0, 0), 600);
        assert_eq!(r.input(&here(1000.0, 0)).move_x, 1);
        assert_eq!(r.finished(&here(1020.0, 20)), None);
        assert!(
            r.finished(&here(1048.0, 40))
                .unwrap()
                .starts_with("arrived")
        );
        // Stuck against a wall: hops after 20 ticks, gives up after 90.
        let mut r = Running::start(Command::WalkTo { x: -300 }, &here(1000.0, 0), 600);
        r.input(&here(1000.0, 0));
        assert!(!r.input(&here(1000.0, 10)).jump);
        assert!(r.input(&here(1000.0, 25)).jump);
        assert!(
            r.finished(&here(1000.0, 90))
                .unwrap()
                .starts_with("blocked")
        );
    }

    #[test]
    fn walk_to_takes_the_short_way_over_the_seam() {
        assert_eq!(wrap_delta(65000.0, 65536.0), -536.0);
        assert_eq!(wrap_delta(-65000.0, 65536.0), 536.0);
        assert_eq!(wrap_delta(10.0, 0.0), 10.0);
    }

    #[test]
    fn dig_aims_from_the_middle() {
        let cmd = Command::DigAt {
            dx: 8,
            dy: 20,
            ticks: 30,
        };
        let mut r = Running::start(cmd, &here(1000.0, 0), 600);
        let i = r.input(&here(1000.0, 0));
        assert!(i.dig);
        assert_eq!((i.aim_x, i.aim_y), (1008.0, 120.0));
    }

    /// Stage 1b: dig_hull holds dig for its ticks (70 by default) at the hull pixel the window found, wherever the
    /// boat has bobbed to; without a hull to aim at it holds nothing.
    #[test]
    fn dig_hull_aims_where_the_hull_is_now() {
        let mut r = Running::start(Command::DigHull { ticks: None }, &here(1000.0, 0), 600);
        assert_eq!(r.ticks, DIG_HULL_TICKS);
        let mut h = here(1000.0, 5);
        h.hull_aim = Some((-30.0, 24.0));
        let i = r.input(&h);
        assert!(i.dig);
        assert_eq!((i.aim_x, i.aim_y), (970.0, 124.0));
        assert!(!r.input(&here(1000.0, 6)).dig, "no hull: no dig");
        assert_eq!(r.finished(&here(1000.0, 69)), None);
        assert!(r.finished(&here(1000.0, 70)).is_some());
        let r = Running::start(Command::DigHull { ticks: Some(90) }, &here(1000.0, 0), 600);
        assert_eq!(r.ticks, 90);
    }

    #[test]
    fn board_presses_e_once() {
        let mut r = Running::start(Command::Board, &here(1000.0, 0), 600);
        assert!(r.input(&here(1000.0, 0)).interact);
        assert!(!r.input(&here(1000.0, 1)).interact);
        let mut riding = here(1000.0, 30);
        riding.riding = true;
        assert_eq!(r.finished(&riding).as_deref(), Some("riding a ship now"));
    }

    #[test]
    fn drop_block_places_above_in_the_named_material() {
        let cmd = Command::DropBlock {
            dx: 0,
            material: Some("sand".into()),
        };
        let mut r = Running::start(cmd, &here(1000.0, 0), 600);
        let i = r.input(&here(1000.0, 0));
        assert!(i.place);
        assert_eq!(i.aim_y, 60.0);
        assert_eq!(i.place_material, Material::Sand as u8);
    }
}
