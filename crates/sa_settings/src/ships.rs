//! # Ship settings (M5, plan G-0019)
//!
//! **What it's for.** How YOU fly a ship is your choice, so it's a setting (Hearty's rule: options for everything).
//! Hearty chose the controls in Q-0018: "Both, picked in settings, keys by default (W thrust, A/D tilt; or ship faces
//! the mouse); E to get in/out". The numbers that decide how a ship flies (thrust, tilt…) are the world's, in the F5
//! Ship tab (`sa_server` `ship/tuning.rs`), not here.
//!
//! ```text
//!  ships.controls   keys (default) | mouse      ──► PlayerInput.ship_controls
//!  keys.interact    E   get in / get out        ──► PlayerInput.interact
//!  keys.thrust      W   fire the thruster       ──► PlayerInput.thrust
//!  keys.tilt_left   A,  keys.tilt_right  D      ──► PlayerInput.tilt (keys mode only)
//! ```
//!
//! WHY the keys can share with walking ones (A/D also run, W also jumps, E also picks the next block): you are either
//! walking or riding, never both, and the game reads them for whichever you're doing. E is the one key that means
//! two things while walking: next to a ship's seat it gets you in; anywhere else it still picks the next block.

use crate::{KEY_NAMES, SettingDef, Value};

/// The ship settings: the control style, and the keys for getting in and out, thrust and tilt.
pub fn ship_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "ships.controls",
            category: "Ships",
            label: "Ship controls",
            help: "How you steer a ship you're riding. keys: the thrust key pushes, the tilt keys turn it. mouse: the ship turns to face your mouse pointer; the thrust key still pushes.",
            default: Value::Choice("keys".into()),
            range: None,
            choices: &["keys", "mouse"],
            risk: Some(
                "With mouse, moving the pointer to look around also turns the ship, even on the ground.",
            ),
        },
        ship_key(
            "keys.interact",
            "Get in / get out",
            "Next to a ship's seat: get in. Riding: get out beside the ship (if there's room).",
            "E",
            Some(
                "Shares E with Next block by default: next to a ship's seat (or riding), E gets you in or out instead of changing the block.",
            ),
        ),
        ship_key(
            "keys.thrust",
            "Ship thrust",
            "Riding: fire the thruster, pushing the ship along its own up (hold).",
            "W",
            None,
        ),
        ship_key(
            "keys.tilt_left",
            "Ship tilt left",
            "Riding with key controls: turn the ship to the left (hold).",
            "A",
            None,
        ),
        ship_key(
            "keys.tilt_right",
            "Ship tilt right",
            "Riding with key controls: turn the ship to the right (hold).",
            "D",
            None,
        ),
    ]
}

/// A key-binding setting for ships, in the "Controls" category like every other key.
fn ship_key(
    key: &'static str,
    label: &'static str,
    help: &'static str,
    default: &str,
    risk: Option<&'static str>,
) -> SettingDef {
    SettingDef {
        key,
        category: "Controls",
        label,
        help,
        default: Value::Choice(default.into()),
        range: None,
        choices: KEY_NAMES,
        risk,
    }
}

#[cfg(test)]
mod tests {
    use crate::{Settings, spike0_defs};

    #[test]
    fn ships_fly_with_keys_by_default_w_a_d_and_e() {
        let s = Settings::new(spike0_defs());
        assert_eq!(s.choice("ships.controls"), "keys");
        assert_eq!(s.choice("keys.interact"), "E");
        assert_eq!(s.choice("keys.thrust"), "W");
        assert_eq!(s.choice("keys.tilt_left"), "A");
        assert_eq!(s.choice("keys.tilt_right"), "D");
    }
}
