//! # Developer settings: the recorder, the gameplay log and the detectors (report key, plan G-0026)
//!
//! Category **Developer**. The report key (I-0052) records what happened in a session so an agent can replay it, keeps
//! a rolling log of what the player was doing, and notices by itself when something looks wrong (the player inside
//! rock, falling through a boat's deck, jumping position). These are their lengths and how sensitive they are.
//!
//! Run 1 (steps 0–3) uses them in the agent window (`apps/mq_client/src/dev_settings.rs`): the detectors' thresholds,
//! the log's length, and how long a `Record(true)` recording may get. Run 2 (step 4) adds the game's own switches
//! ([`report_defs`]): the report key (F9 by default, `keys.report`), where reports go, the recorder in the game,
//! auto-reports and what a report holds. They are appended after run 1's, so older settings files still load.

use crate::{SettingDef, Value};

/// The Developer settings (chained into [`crate::spike0_defs`]).
pub(crate) fn dev_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.recorder_max_minutes",
            category: "Developer",
            label: "Recorder: longest recording (minutes)",
            help: "How much play a recording keeps from the moment the world loaded. After this the recording stops (a replay ends there); the gameplay log carries on.",
            default: Value::Int(120),
            range: Some((5.0, 600.0)),
            choices: &[],
            risk: Some(
                "Long recordings use more memory: about 0.5 KB per second of play (1.8 MB an hour).",
            ),
        },
        SettingDef {
            key: "dev.flight_log_seconds",
            category: "Developer",
            label: "Gameplay log: seconds kept",
            help: "How many seconds of the player's per-tick history (position, speed, what they stand on, nearby pieces) a report holds.",
            default: Value::Int(60),
            range: Some((10.0, 600.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.flight_log_events",
            category: "Developer",
            label: "Gameplay log: events kept",
            help: "How many events (getting in or out of a ship, landings, pieces breaking off, suspicious moments…) the log keeps; the oldest go first.",
            default: Value::Int(2000),
            range: Some((100.0, 20000.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.suspicious_ticks",
            category: "Developer",
            label: "Detectors: ticks stuck before it counts",
            help: "How many ticks in a row the player's box must be inside rock or a piece before it counts as suspicious (60 ticks = 1 second).",
            default: Value::Int(3),
            range: Some((1.0, 30.0)),
            choices: &[],
            risk: Some(
                "Lower = more false alarms (a planned push out of sand can take a tick or two).",
            ),
        },
        SettingDef {
            key: "dev.teleport_px",
            category: "Developer",
            label: "Detectors: position jump (px)",
            help: "How far the player may move in one tick beyond what their speed explains before it counts as a suspicious jump.",
            default: Value::Float(12.0),
            range: Some((2.0, 200.0)),
            choices: &[],
            risk: Some("Lower = more false alarms; higher misses small glitches."),
        },
        // Fix run 1 (E-0004, plan G-0031): three more detector thresholds, beside the first two (a settings file is
        // read by key, so older files still load).
        SettingDef {
            key: "dev.speed_limit_px_s",
            category: "Developer",
            label: "Detectors: too fast (px/s)",
            help: "A player who isn't flying a ship and moves faster than this counts as suspicious (a fling). The fastest fall is about 1,000 px/s.",
            default: Value::Float(5000.0),
            range: Some((500.0, 50000.0)),
            choices: &[],
            risk: Some(
                "Lower = false alarms on long falls or fast ships you walk on; higher misses flings.",
            ),
        },
        SettingDef {
            key: "dev.exit_jump_px",
            category: "Developer",
            label: "Detectors: getting out lands too far (px)",
            help: "Getting out of a ship should put you beside it. Landing further than this beyond the ship's own half-size from the seat counts as suspicious.",
            default: Value::Float(64.0),
            range: Some((8.0, 1000.0)),
            choices: &[],
            risk: Some(
                "Lower = false alarms when a ship lets you out on its roof or the far side.",
            ),
        },
        SettingDef {
            key: "dev.push_out_px",
            category: "Developer",
            label: "Detectors: push out of a piece (px)",
            help: "A push out of a falling piece counts towards \"inside a piece\" only if it moved the player more than this. A tipping piece nudging you a pixel is normal.",
            default: Value::Float(2.0),
            range: Some((0.0, 32.0)),
            choices: &[],
            risk: Some("0 = every nudge counts (more false alarms)."),
        },
    ]
    .into_iter()
    .chain(report_defs())
    .chain(fix_run_3_defs())
    .chain(m3_run_6a_defs())
    .chain(fix_run_9_defs())
    .chain(fix_run_10a_defs())
    .chain(m3_run_6b_defs())
    .chain(fix_run_11_defs())
    .chain(gravity_s2_defs())
    .chain(gravity_s1_defs())
    .collect()
}

/// Gravity everywhere S2 (G-0049): detector #12's window follows gravity. Appended last, so older settings files
/// still load.
fn gravity_s2_defs() -> Vec<SettingDef> {
    vec![dev_bool(
        "dev.detectors_follow_gravity",
        "Detectors: time windows follow gravity",
        "On (default): detector #12's \"water above the sea\" window is × 1/√g of the gravity where you are (75 ticks on the Moon, 15 at 4 g), because splashed water rises higher and falls back slower on a light planet. Exactly the set ticks at 1 g. Off: the set ticks on every planet.",
        true,
        Some("Off: a big splash on the Moon can warn and file an auto-report (a false alarm)."),
    )]
}

/// Gravity everywhere S1 (G-0049): detector #15, a floating body at rest at the wrong depth for its weight (buoyancy
/// reading a stale or Earth gravity, or something holding it down). Appended last, so older settings files still load.
fn gravity_s1_defs() -> Vec<SettingDef> {
    vec![SettingDef {
        key: "dev.float_depth_pts",
        category: "Developer",
        label: "Detectors: floats at wrong depth (points)",
        help: "Detector #15 warns (and the game files an auto-report), and the gameplay log notes it, when a floating body that has been still for a while (\"depth watch: still for\", F5 Floating) has this many percentage points more or less of itself under water than its weight says: planks 70%, the test boat about 62%, on every planet (the arcade gravity model: that times g). Nobody may be touching it, and nothing resting on it.",
        default: Value::Float(25.0),
        range: Some((2.0, 100.0)),
        choices: &[],
        risk: Some(
            "Low values: a tilted block that fell asleep before it had quite settled (15-18 points off, seen in old test scripts) or a boat resting against a quay can warn (false alarms).",
        ),
    }]
}

/// Fix run 10a (E-0051, E-0065): detector #12, water standing above the sea (pillars and towers). Appended last, so
/// older settings files still load.
fn fix_run_10a_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.water_tower_ticks",
            category: "Developer",
            label: "Detectors: water above the sea (ticks)",
            help: "Detector #12 warns (and the game files an auto-report) when water stands \"Gameplay log: water tower (px)\" or more above the sea, round a floating body or you, for this many ticks in a row (60 = 1 s). Real water spreads out; a pillar or tower standing for half a second is a bug.",
            default: Value::Int(30),
            range: Some((1.0, 3600.0)),
            choices: &[],
            risk: Some(
                "Low values: a splash standing tall for a moment can warn (more false alarms).",
            ),
        },
        SettingDef {
            key: "dev.float_spin_turns",
            category: "Developer",
            label: "Detectors: floating piece spins (turns)",
            help: "Detector #13 warns (and the game files an auto-report), and the gameplay log notes it, when a floating piece has turned this many whole turns one way over the last 10 s or so (a block spinning like a windmill). A boat rocking on waves turns back and forth and never adds up.",
            default: Value::Float(1.0),
            range: Some((0.1, 20.0)),
            choices: &[],
            risk: Some(
                "Low values: a piece rolling over once as it lands can warn (more false alarms).",
            ),
        },
    ]
}

/// M3 run 6b: the gameplay log notes a ship that hangs almost under water without sinking (a holed boat that stays
/// nose-down instead of going down). Appended last, so older settings files still load.
fn m3_run_6b_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.ship_hang_s",
            category: "Developer",
            label: "Gameplay log: ship hanging (s)",
            help: "The gameplay log notes a ship that has been at least the share below under water for this many seconds without counting as sunk: a holed boat hanging nose-down, or resting on a shallow bottom.",
            default: Value::Int(10),
            range: Some((1.0, 300.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.ship_hang_pct",
            category: "Developer",
            label: "Gameplay log: ship hanging (% under)",
            help: "How much of a ship must be under water for the note above. With \"ships can sink\" off a ship stops at its own limit (90% by default), so keep this above that.",
            default: Value::Float(95.0),
            range: Some((50.0, 100.0)),
            choices: &[],
            risk: Some(
                "At or below the \"ships can sink: off\" limit, every flooded unsinkable ship gets the note.",
            ),
        },
    ]
}

/// Fix run 11: the gameplay log's ship lines. D: "sunk" / "back up" and "decks dry again" wait until the new state
/// has held a moment (a rocking boat flipped them every 2-5 ticks). G (Hearty's call, 22 Dec): a boat hanging awash
/// (almost all under, rooms flooded) counts as sunk and says so. Appended last, so older settings files still load.
fn fix_run_11_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.ship_log_hold_ticks",
            category: "Developer",
            label: "Gameplay log: ship line hold (ticks)",
            help: "The gameplay log writes \"ship N sunk\" / \"back up\" and \"ships' decks dry again\" only once the new state has held this many ticks (60 a second). A boat rocking at the line otherwise wrote them every few ticks. 0 = every change.",
            default: Value::Int(30),
            range: Some((0.0, 600.0)),
            choices: &[],
            risk: Some(
                "Long holds: a ship that really sank and came back up quickly isn't told at all.",
            ),
        },
        SettingDef {
            key: "dev.ship_awash_pct",
            category: "Developer",
            label: "Gameplay log: awash = sunk (% under)",
            help: "A ship at least this much under water with its rooms flooded (the share below) counts as sunk in the gameplay log, written \"sunk (hanging awash)\": a holed boat held up nose-down by air in a sealed hold has gone down. The game's own \"sunk\" (its highest pixel under the sea) doesn't change.",
            default: Value::Float(99.0),
            range: Some((50.0, 100.0)),
            choices: &[],
            risk: Some("Low values: a boat floating low with a wet hold is logged as sunk."),
        },
        SettingDef {
            key: "dev.ship_awash_flooded_pct",
            category: "Developer",
            label: "Gameplay log: awash rooms full (%)",
            help: "How full a ship's rooms (all of them added up) must be for the \"hanging awash\" rule above.",
            default: Value::Float(50.0),
            range: Some((0.0, 100.0)),
            choices: &[],
            risk: Some("0: any ship deep enough under counts as sunk, flooded or not."),
        },
    ]
}

/// Fix run 9 (E-0047, E-0051, E-0057, E-0058): the gameplay log notes water standing above the sea beside a floating
/// body. Appended last, so older settings files still load.
fn fix_run_9_defs() -> Vec<SettingDef> {
    vec![SettingDef {
        key: "dev.water_tower_px",
        category: "Developer",
        label: "Gameplay log: water tower (px)",
        help: "The gameplay log notes when water stands this many px or more above the sea beside or over a floating body or round you (the towers fix run 9 removed, the pillars fix run 10a removed), and when it's gone again. Fix run 10a: standing that high for \"Detectors: water above the sea (ticks)\" also warns (detector #12).",
        default: Value::Int(24),
        range: Some((4.0, 512.0)),
        choices: &[],
        risk: Some("Low: more notes while a holed boat pours its water out."),
    }]
}

/// M3 run 6a (E-0025): a cap per kind of gameplay-log event, so one chatty event (a setting flipped every frame) can't
/// push the real story out of a report. Appended last, so older settings files still load.
fn m3_run_6a_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.flight_log_kind_cap",
            category: "Developer",
            label: "Gameplay log: most of one kind of event",
            help: "How many events of one kind (\"driftmail on\", \"ship # sunk\", a detector's warning; numbers don't count) the log keeps in each window below. Past that they are only counted, and one line says how many were left out. 0 = no cap.",
            default: Value::Int(30),
            range: Some((0.0, 2000.0)),
            choices: &[],
            risk: Some(
                "Low: a report may miss repeats of one event you wanted to see (the count still shows). 0: one event repeating every frame can push everything else out of the log.",
            ),
        },
        SettingDef {
            key: "dev.flight_log_kind_window_s",
            category: "Developer",
            label: "Gameplay log: the cap's window (s)",
            help: "The window the cap above counts over, in seconds: at most that many events of one kind in this long.",
            default: Value::Int(10),
            range: Some((1.0, 600.0)),
            choices: &[],
            risk: None,
        },
    ]
}

/// Fix run 3 (I-0144, plan G-0033): the detectors' last built-in numbers and the F9 append window, as settings.
/// Appended after run 2's, so older settings files still load. Defaults = the numbers the code had built in.
fn fix_run_3_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.deck_memory_ticks",
            category: "Developer",
            label: "Detectors: deck memory (ticks)",
            help: "How long after being on a ship (aboard, riding or standing on it) a fall through its deck still counts as suspicious (60 ticks = 1 second).",
            default: Value::Int(60),
            range: Some((1.0, 600.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.deck_sink_px",
            category: "Developer",
            label: "Detectors: feet sunk into a hull (px)",
            help: "How deep the feet must be inside a ship's hull to count as \"fell through a deck\". Standing on a deck touches it by 0-1 px.",
            default: Value::Float(2.0),
            range: Some((1.0, 16.0)),
            choices: &[],
            risk: Some(
                "1: a player standing on a tilting deck may count as sunk into it (false alarms).",
            ),
        },
        SettingDef {
            key: "dev.handover_jump_px",
            category: "Developer",
            label: "Detectors: walking-aboard handover jump (px)",
            help: "Walking on or off a ship keeps your spot; boarding may lift you out of the deck by up to 2 px on purpose. A handover that moves you further than this counts as suspicious.",
            default: Value::Float(2.0),
            range: Some((0.5, 64.0)),
            choices: &[],
            risk: Some("Under 2: every boarding lift counts (false alarms)."),
        },
        SettingDef {
            key: "dev.aboard_lost_px",
            category: "Developer",
            label: "Detectors: lost aboard (px outside the ship)",
            help: "A player aboard a ship but this far outside its picture (in the ship's own frame) counts as lost aboard. You leave a ship's outline by a few px before you're handed back to the world.",
            default: Value::Float(64.0),
            range: Some((8.0, 2000.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.report_append_s",
            category: "Developer",
            label: "F9 after an auto-report adds to it (s)",
            help: "Pressing the report key this soon after an auto-report adds your sentence to that report instead of starting a new one.",
            default: Value::Float(10.0),
            range: Some((0.0, 120.0)),
            choices: &[],
            risk: Some(
                "0: your words always make a new report, apart from the auto-report they describe.",
            ),
        },
    ]
}

/// A Developer on/off setting (saves repeating the empty fields).
fn dev_bool(
    key: &'static str,
    label: &'static str,
    help: &'static str,
    default: bool,
    risk: Option<&'static str>,
) -> SettingDef {
    SettingDef {
        key,
        category: "Developer",
        label,
        help,
        default: Value::Bool(default),
        range: None,
        choices: &[],
        risk,
    }
}

/// Run 2 (plan G-0026 step 4): the report key in the game itself. The defaults are the plan's Settings table.
fn report_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.report_key",
            category: "Developer",
            label: "Report key (bug reports)",
            help: "auto = on only when the project's notes/ folder is beside this build (so the public build has it off); off = never; on = always (falls back to a reports/ folder next to saves/).",
            default: Value::Choice("auto".into()),
            range: None,
            choices: &["auto", "off", "on"],
            risk: Some(
                "on: writes report folders (a few hundred KB to a few MB each) wherever the report folder setting points.",
            ),
        },
        // In the Controls category like every other key (`crate::key`); F9, so it never meets F1 (scenario menu).
        crate::key(
            "keys.report",
            "Report a bug",
            "Opens \"What happened?\": type a sentence and press Enter to save a bug report (Esc cancels).",
            "F9",
        ),
        SettingDef {
            key: "dev.report_folder",
            category: "Developer",
            label: "Report folder",
            help: "issues = the project's notes/issues/incoming/ (agents pick reports up from there); reports = a reports/ folder next to saves/. If notes/ is missing, reports/ is used.",
            default: Value::Choice("issues".into()),
            range: None,
            choices: &["issues", "reports"],
            risk: None,
        },
        SettingDef {
            key: "dev.recorder",
            category: "Developer",
            label: "Recorder in the game",
            help: "since_load = record every input from the moment the world loaded, so a report can be replayed tick for tick; log_only = keep only the gameplay log (a report can't be replayed); off = neither.",
            default: Value::Choice("since_load".into()),
            range: None,
            choices: &["since_load", "log_only", "off"],
            risk: Some(
                "since_load keeps every input in memory: about 0.5 KB per second of play (MBs over hours, up to the longest-recording limit).",
            ),
        },
        dev_bool(
            "dev.auto_report",
            "Auto-reports",
            "When a detector notices something suspicious (inside rock or a piece, through a ship's deck, a position jump), save a report without asking and say so on screen.",
            true,
            None,
        ),
        SettingDef {
            key: "dev.auto_report_cooldown_s",
            category: "Developer",
            label: "Auto-reports: seconds between two",
            help: "After an auto-report, the next waits at least this long, so a glitch that repeats doesn't flood the issues folder.",
            default: Value::Int(120),
            range: Some((10.0, 3600.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.auto_report_max",
            category: "Developer",
            label: "Auto-reports: most per session",
            help: "The most auto-reports one session (one run of the game) saves. 0 = none.",
            default: Value::Int(5),
            range: Some((0.0, 50.0)),
            choices: &[],
            risk: None,
        },
        dev_bool(
            "dev.report_pause",
            "Pause while you type a report",
            "The world stands still while the \"What happened?\" box is open (playing alone only; with guests it keeps running).",
            true,
            None,
        ),
        dev_bool(
            "dev.report_end_save",
            "Reports hold an end save",
            "A report also saves the world at that moment (end.sav), so an agent can look at it as it was.",
            true,
            Some(
                "Saving lands every flying particle at that moment, so the world changes a little when you press the key.",
            ),
        ),
        dev_bool(
            "dev.report_screenshot",
            "Reports hold a screenshot",
            "A report holds a picture of the screen as it was when you pressed the key (before the box appeared).",
            true,
            None,
        ),
        // Fix run 10b (I-0070): Hearty, "the agent test window should load behind everything else".
        dev_bool(
            "dev.agent_window_behind",
            "Agent windows open behind",
            "Agent test windows (--agent) go behind your other windows as soon as they open and hand the keyboard back to the window you were using, so a test run never jumps in front of your work or catches your keys. Their screenshots still work. Off = they open in front like a normal window.",
            true,
            Some(
                "The window still flashes up for a moment while it opens (Windows shows it before the game can move it).",
            ),
        ),
        // Fix run 10c: the free camera's place in recordings (`sa_client` `view_events.rs`).
        SettingDef {
            key: "dev.recorder_view_px",
            category: "Developer",
            label: "Recorder: free camera written every (px)",
            help: "Recordings and the gameplay log note the camera's zoom and the free camera (F4) whenever they change, so a replay in a window shows what you saw. The free camera's place is written again once it has moved this many world pixels.",
            default: Value::Int(64),
            range: Some((1.0, 4096.0)),
            choices: &[],
            risk: Some(
                "Low values write many view lines while you pan the free camera (a bigger recording and a busier gameplay log); high values replay the free camera's place less closely.",
            ),
        },
    ]
}
