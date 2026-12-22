//! # Simulation thread settings (plan G-0037, step 1 of idea I-0153)
//!
//! Category **Performance** (and one **Developer** number for the gameplay log). The world can tick on a thread of
//! its own while the window draws at the monitor's rate, so a slow tick (the sea levelling, ships flooding) no longer
//! makes a frame late:
//! - `sim.own_thread`: on (the default) or off (today's way: ticks run inside the window's frames);
//! - `sim.max_queued_ticks`: how many ticks may wait to be drawn before the window stops asking for more (the world
//!   then runs a little slower instead of falling further and further behind);
//! - `dev.sim_behind_ticks`: when the gameplay log notes "the simulation thread fell behind", so a bug report shows
//!   it (bug reporting is a living feature).
//!
//! Window settings only: the world plays exactly the same ticks either way (the session's tests check it tick for
//! tick), and the harness never uses the thread, so every fingerprint stays the same. Chained last (append only).

use crate::{SettingDef, Value};

/// The simulation thread's settings (chained into [`crate::spike0_defs`], after every older group).
pub(crate) fn sim_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "sim.own_thread",
            category: "Performance",
            label: "World ticks on its own thread",
            help: "On: the world's 60 ticks a second run on a thread of their own, and the window draws at your monitor's rate from the last finished tick, so a slow tick (lots of water or sand moving) doesn't make a frame late. Drawing is one tick (about 17 ms) behind the newest tick. Off: ticks run inside the window's frames, as before. The world plays exactly the same either way. Playing alone only: hosting and joining always run ticks in the window's frames.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some(
                "Off brings back judder when ticks are slow (on a 144 Hz screen a tick over about 7 ms makes its frame late). On adds about 17 ms between a key press and seeing it.",
            ),
        },
        SettingDef {
            key: "sim.max_queued_ticks",
            category: "Performance",
            label: "Most ticks waiting to be drawn",
            help: "With the world on its own thread: when this many ticks are asked for but not drawn yet (the world can't keep up), the window stops asking for more until it catches up, so the world plays a little slower instead of falling further behind. 4 is about 67 ms.",
            default: Value::Int(4),
            range: Some((1.0, 15.0)),
            choices: &[],
            risk: Some(
                "High values let the picture fall well behind your keys when the world is slow; 1 makes the world run slow whenever a single tick is late.",
            ),
        },
        SettingDef {
            key: "dev.sim_behind_ticks",
            category: "Developer",
            label: "Gameplay log: note the world thread falling behind (ticks)",
            help: "Once a second the window checks how many ticks the simulation thread was behind at worst (1 is normal: drawing is one tick behind). Over this, or if a tick had to wait for room, the gameplay log notes it with the slowest tick's time (at most every 10 s), so a bug report shows it. 0 = never.",
            default: Value::Int(2),
            range: Some((0.0, 15.0)),
            choices: &[],
            risk: None,
        },
    ]
}
