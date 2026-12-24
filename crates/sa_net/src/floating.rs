//! # Spike 1 M3 "floating, flooding, walking aboard": the commands the F5 Floating tab and scripts send (plan G-0024)
//!
//! **What it's for.** M3 lets a player stand and walk on a moving, rolling ship, makes things float or sink, and
//! lets ships' rooms flood. Like M1's Space tab and M2's Water tab, everything M3 changes on the server travels as
//! ONE appended debug command, [`crate::DebugCmd::Floating`]`(`[`FloatingCmd`]`)`, so the wire shape of every older
//! command stays put. This file holds that command and its choice types; the server side lives in `sa_server`'s
//! `floating/` folder.
//!
//! ```text
//!  a script's Debug(Floating(...)) / (later) the F5 Floating tab ──DebugCmd::Floating(FloatingCmd)──► server
//!     an action (TestPath, PutOnDeck)  ──► the server moves a ship or a player (sa_server floating/test_path.rs)
//!     a setting (Model)                ──► Tuning::apply ──► tuning.floating (sa_server floating/tuning.rs)
//! ```
//!
//! **Slice A (groundwork) adds only the test bench and the model switch**; nothing behaves differently yet. The
//! test bench drives the scenario's first ship along a scripted path (spike 004's `path()`), so a script can check
//! walking on a deck that slides and rolls without needing a pilot. A script writes, for example,
//! `Debug(Floating(TestPath(SlideRoll(lift_px: 80.0, speed: 300.0, roll_deg: 20.0, period_s: 2.0))))` and
//! `Debug(Floating(PutOnDeck(ship: 0, u: 0.0)))`.

use serde::{Deserialize, Serialize};

/// A scripted path for the scenario's first ship (the M3 test bench, A1). While one runs, the server sets the
/// ship's pose AND speed every tick just before the physics step, so the ship moves exactly along it whatever
/// stands on it. Every shape first lifts the ship straight up by `lift_px` from where it was when the path started
/// and holds it there for 1 s. Angles are degrees, clockwise +; speeds px/s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum TestPath {
    /// No path: the ship is left to the physics (and to its rider) again from the next tick.
    #[default]
    Off,
    /// Hover `lift_px` above the start, level, for ever (the baseline for walking on a still deck).
    Hover { lift_px: f64 },
    /// Hover 1 s, then turn steadily to `roll_deg` over 0.5 s and hold that tilt, not moving (walking on a tilted
    /// deck).
    Tilt { lift_px: f64, roll_deg: f64 },
    /// Spike 004's full path: hover 1 s; slide right at `speed` for 4 s; then keep sliding while rolling
    /// ±`roll_deg`, one roll (there and back) every `period_s` seconds, for ever.
    SlideRoll {
        lift_px: f64,
        speed: f64,
        roll_deg: f64,
        period_s: f64,
    },
}

/// Which rules floating things follow (Spike 1 M3, A-0018: an F5 switch, so Hearty can compare). Setting
/// `floating.model`; sent as `DebugCmd::Floating(FloatingCmd::Model(...))`, stored in the server's `tuning.floating`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FloatingModel {
    /// Spike 1 (M3): walking aboard in the ship's own frame, buoyancy from the water a body pushes aside, rooms that
    /// flood (slices B–E; in slice A it changes nothing yet).
    #[default]
    Spike1,
    /// ⚠ Spike 0: everything M3 adds is off, so the game runs exactly as it did before M3 (a moving ship slides out
    /// from under you, for one). For comparing, and for testing the old behaviour.
    Spike0,
}

impl FloatingModel {
    /// Every model, in settings order.
    pub const ALL: [FloatingModel; 2] = [FloatingModel::Spike1, FloatingModel::Spike0];

    /// The model's name in settings files and the harness flag (`--floating-model spike0`).
    pub fn name(self) -> &'static str {
        match self {
            FloatingModel::Spike1 => "spike1",
            FloatingModel::Spike0 => "spike0",
        }
    }

    /// The model with this [`FloatingModel::name`], if any.
    pub fn from_name(name: &str) -> Option<FloatingModel> {
        FloatingModel::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// Where a player standing on a ship is simulated (Spike 1 M3 B3, setting `floating.aboard.frame`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AboardFrame {
    /// In the ship's own frame (default): the deck is always flat under you, so a sliding, rolling ship carries you.
    #[default]
    Ship,
    /// ⚠ In the world, as before M3 (Spike 0): a moving ship slides out from under you (spike 004's "today").
    World,
}

impl AboardFrame {
    /// Every choice, in menu order.
    pub const ALL: [AboardFrame; 2] = [AboardFrame::Ship, AboardFrame::World];

    /// The F5 words.
    pub fn name(self) -> &'static str {
        match self {
            AboardFrame::Ship => "the ship's own frame",
            AboardFrame::World => "the world (Spike 0)",
        }
    }
}

/// What a player keeps of the ship's speed when they leave it (Spike 1 M3 B3, setting `floating.aboard.jump_off`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JumpOff {
    /// Keep all of it (default): jump straight up off a sliding ship and you fly on with it, like a real passenger.
    #[default]
    Keep,
    /// Keep only its upward part: a rising ship throws you up, but you don't fly on sideways with it.
    UpOnly,
    /// Keep none of it: you leave at your own speed across the deck (the ship slides on without you).
    Nothing,
}

impl JumpOff {
    /// Every choice, in menu order.
    pub const ALL: [JumpOff; 3] = [JumpOff::Keep, JumpOff::UpOnly, JumpOff::Nothing];

    /// The F5 words.
    pub fn name(self) -> &'static str {
        match self {
            JumpOff::Keep => "keep its speed",
            JumpOff::UpOnly => "only upward",
            JumpOff::Nothing => "nothing",
        }
    }
}

/// Where E out of a ship's seat puts you (fix run 3, I-0144; setting `floating.aboard.exit_mode`;
/// `sa_server` `ship/exit_aboard.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatExit {
    /// Stand up aboard when the seat's room opens to the outside, otherwise beside the ship (default: fix run 1).
    #[default]
    Auto,
    /// Always stand up aboard where you sat (when walking aboard is on and there's room), even in a walled-in cockpit.
    Aboard,
    /// Always beside the ship (before fix run 1).
    Beside,
}

impl SeatExit {
    /// Every choice, in menu order.
    pub const ALL: [SeatExit; 3] = [SeatExit::Auto, SeatExit::Aboard, SeatExit::Beside];

    /// The F5 words.
    pub fn name(self) -> &'static str {
        match self {
            SeatExit::Auto => "aboard if the room opens outside",
            SeatExit::Aboard => "always aboard (!)",
            SeatExit::Beside => "always beside the ship",
        }
    }
}

/// How a piece's mass is worked out from its pixels (Spike 1 M3 C1, outside review GP-06; setting
/// `floating.density_model`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DensityModel {
    /// Every material's own density (default): a piece of stone and planks is heavy where the stone is, so a stone
    /// keel lowers a boat's centre of mass and rights it.
    #[default]
    PerMaterial,
    /// ⚠ One averaged density over the whole piece (Spike 0): its centre of mass is always its middle, so a boat
    /// with a stone keel is as likely to float upside down.
    Average,
}

impl DensityModel {
    /// Every choice, in menu order.
    pub const ALL: [DensityModel; 2] = [DensityModel::PerMaterial, DensityModel::Average];

    /// The F5 words.
    pub fn name(self) -> &'static str {
        match self {
            DensityModel::PerMaterial => "per material",
            DensityModel::Average => "averaged (Spike 0) (!)",
        }
    }
}

/// The floating commands (Spike 1 M3). Sent as `DebugCmd::Floating(...)`. Actions are done once by the server;
/// settings are stored in `tuning.floating` (sa_server `floating/tuning.rs`). New ones go at the END (the wire
/// numbers of the older ones must not move).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FloatingCmd {
    /// An action: start (or stop, with `Off`) a scripted path for the scenario's first ship (see [`TestPath`]).
    TestPath(TestPath),
    /// An action: put player 0 on the roof of ship number `ship` (0 = the scenario's first), `u` px along the deck
    /// from its middle (right +), standing still. Done in the next tick just after any test path has placed the
    /// ship, so the player lands on the roof where the ship IS, not where it was.
    PutOnDeck { ship: u32, u: f64 },
    /// A setting (A5): which rules floating things follow (see [`FloatingModel`]).
    Model(FloatingModel),
    /// An action (slice C, C5): turn ship number `ship` (0 = the scenario's first) to `deg` degrees (clockwise +)
    /// about its middle, keeping where it is and stopping it; done in the next tick before the physics step. The
    /// `boat-rights-itself` script tips a boat with it and watches it come upright.
    Tip { ship: u32, deg: f64 },
    /// An action (slice D, D3): put `px` water pixels into room `room` of ship number `ship` (a TOOL: the pixels are
    /// made, and written in the nothing-made-or-lost ledger like a pour).
    FillRoom { ship: u32, room: u32, px: u32 },
    /// An action (run 4, D4's test tool until slice E's digging): cut the hull pixels of block (`bx`, `by`) (8 × 8
    /// px, counted from the top-left of the ship's picture, as its layout's letters are) out of ship number `ship`,
    /// so its rooms get an opening there. A TOOL: the pixels leave through the nothing-made-or-lost ledger like dug
    /// pixels. Done at once.
    OpenHole { ship: u32, bx: i64, by: i64 },
    /// An action (room cargo, plan G-0056 slice 1; appended): put `px` grains of `grain` into room `room` of ship
    /// number `ship`, in the room's deepest free pixels (a TOOL, written in the nothing-made-or-lost ledger like a
    /// pour). Room water that no longer fits is taken out through the ledger too (counted). Done at once.
    FillCargo {
        ship: u32,
        room: u32,
        grain: CargoGrain,
        px: u32,
    },
}

/// Room cargo (plan G-0056): which grain `FloatingCmd::FillCargo` puts in. Crumbs of a solid material are its LOOSE
/// form (as mining drops them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CargoGrain {
    #[default]
    Sand,
    Gravel,
    /// Dirt crumbs (the cabin roof's material on the harbour's boat).
    DirtCrumbs,
    StoneCrumbs,
}

/// Run 4 (D6): one ship's room water as a guest is told it: the ship's piece id, the whole-number "down" its water
/// lies along (×256, in the ship's own picture: the server's lagged roll, sent so a guest never works it out from
/// floating-point sines, which can differ between computers), and each room's water pixels (index = room id − 1).
/// The guest lays the pixels out with the shared integer fill (`sa_sim::rooms::fill_cells`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomWaterNews {
    pub ship: u32,
    pub down: (i16, i16),
    pub counts: Vec<u32>,
    /// Fix run 17 (E-0096): the ship's room pixels its loose bodies cover (a crate in the hold), as (first picture
    /// index `y * w + x`, how many) runs (`sa_sim::rooms::covered_runs`). The water fills only the other pixels, on
    /// the host and so on the guest. Empty: nothing covers any (1 byte on the wire); a 16 × 16 crate: about 16 runs.
    pub covered: Vec<(u32, u16)>,
}

impl FloatingCmd {
    /// Is this an action the server carries out (true), rather than a setting it stores (false)?
    pub fn is_action(&self) -> bool {
        matches!(
            self,
            FloatingCmd::TestPath(_)
                | FloatingCmd::PutOnDeck { .. }
                | FloatingCmd::Tip { .. }
                | FloatingCmd::FillRoom { .. }
                | FloatingCmd::OpenHole { .. }
                | FloatingCmd::FillCargo { .. }
        )
    }
}

/// Gravity everywhere, slice S1 (plan G-0049): how floating feels a planet's gravity (setting
/// `floating.gravity_model`). Hearty's reports ("heavy should bob the ship lower, if not sink") expected heavy gravity
/// to press boats down; real physics says the float level stays the same, so both are offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FloatGravityModel {
    /// Real physics (default): the water's push and a body's weight BOTH grow with gravity, so a boat floats at the
    /// same level on every planet; only the timing changes (it bobs slowly on the Moon, quickly on a heavy world).
    #[default]
    Real,
    /// ⚠ Arcade: the water pushes as if at Earth's gravity while weight still grows with it, so heavy planets sink
    /// boats (and planks above 1.43 g) and light ones lift them high. A boat that floats at home may sink elsewhere.
    Arcade,
}

impl FloatGravityModel {
    /// Every choice, in menu order.
    pub const ALL: [FloatGravityModel; 2] = [FloatGravityModel::Real, FloatGravityModel::Arcade];

    /// The F5 words.
    pub fn name(self) -> &'static str {
        match self {
            FloatGravityModel::Real => "real (same level)",
            FloatGravityModel::Arcade => "arcade: heavy sinks (!)",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_bench_commands_are_actions() {
        assert!(FloatingCmd::TestPath(TestPath::Off).is_action());
        assert!(FloatingCmd::PutOnDeck { ship: 0, u: 0.0 }.is_action());
        assert!(FloatingCmd::Tip { ship: 0, deg: 30.0 }.is_action());
        assert!(
            FloatingCmd::FillRoom {
                ship: 0,
                room: 1,
                px: 200
            }
            .is_action()
        );
        assert!(
            !FloatingCmd::Model(FloatingModel::Spike0).is_action(),
            "a setting"
        );
        assert_eq!(TestPath::default(), TestPath::Off);
        // (Scripts name these in RON: `sa_server` `floating/test_path.rs` tests reading them, as space.rs does.)
    }

    /// Every model's name reads back as that model (the settings file and the harness flag use the names), and the
    /// default is Spike 1.
    #[test]
    fn every_model_name_round_trips() {
        for m in FloatingModel::ALL {
            assert_eq!(FloatingModel::from_name(m.name()), Some(m));
        }
        assert_eq!(FloatingModel::from_name("spike2"), None);
        assert_eq!(FloatingModel::default(), FloatingModel::Spike1);
    }
}
