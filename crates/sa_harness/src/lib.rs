//! # sa_harness: the AGENT TEST HARNESS (idea I-0058, built 2026-12-11)
//!
//! **What it's for.** Agents need to *play* the game to test it, the way Hearty does, but repeatably and
//! without touching Hearty's window. A **script** (a small text file in `scripts/`) says what to press and when
//! ("hold Right for 60 ticks, aim below your feet, hold Dig for 90 ticks") and what should be true afterwards
//! ("the player moved right", "there's a hole"). The harness plays it through the **real** game code: the same
//! [`Session`] and built-in server the game uses, just without a window.
//!
//! **Why it's repeatable.** The world comes from the scenario's seed, the server is deterministic, and the
//! harness runs exactly one 60 Hz tick per step ([`Session::step`]), never following the clock. So a script gives
//! the same result every run, on any PC. Every bug Hearty reports can become a script that fails until it's fixed.
//!
//! **Two ways to run a script:**
//! - **Headless** (this crate): `cargo run -p sa_harness -- dig-hole` (or `--all`), and inside `cargo test`, which
//!   runs every script in `scripts/`. Prints a summary and writes a report to `target/agent/reports/`.
//! - **Agent window** (`mq_client --agent --script dig-hole`): the same [`Runner`] drives the game window, so
//!   `Screenshot` steps save pictures. Agents build that into `target/agent`, never Hearty's `target/play`.
//!
//! **Script format** (RON, like the scenarios): see `scripts/README.md` and the example scripts.
//!
//! **Cost gates** (V-0007): timings in µs change from PC to PC, so a script can't fail on them. `ChunkSteps` counts
//! the simulation's work instead (chunks simulated, added up over the ticks), which is exactly repeatable. The support
//! check (M4) has two more: `SupportVisits` (blocks its searches looked at) and `FullSweeps`.
//!
//! **Views for screenshots** (agent window only): `SupportView(true)` switches the F6 support view on, so a
//! `Screenshot` can show it. Headless runs ignore it.
//!
//! **Saves** (M6, `saves.rs`): `Save("name")` / `Load("name")` use the game's own saving, into a folder of the
//! script's own under `target/agent/harness-saves/`; `SameAsSaved` checks a load gave back exactly the saved moment.
//!
//! **Bytes** (M7): the PASS line shows what every client was sent (total, the busiest second, the average), and the
//! outboxes' time per tick. `net.rs` has the counting and, from step B, the two-client mode.

pub mod net;
mod saves;

use net::{NetBytes, agree_text, bytes_text, net_bytes};
use sa_client::session::Session;
use sa_client::support_view::SupportView;
use sa_net::{DebugCmd, PlaceTool, PlayerInput, PlayerState, RemoveTool};
use sa_server::{PLACEABLE, PLAYER_H, PLAYER_W};
use sa_world::{BLOCK_PX, Material, is_loose, shortest_dx};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod particle_checks;
// Spike 1 M0: nothing made or lost, checked on every tick (`conservation_checks.rs`).
mod conservation_checks;
// M5: the ship checks (`ship_checks.rs`).
mod ship_checks;
mod wait_until; // outside review P-05 rule 4: `WaitUntil(check, ticks)`
pub use ship_checks::Body;
// Spike 1 M2: the water checks (`water_checks.rs`).
mod water_checks;
// Spike 1 M1: the orbit checks (`Laps`, `OrbitDrift`, `LostAbove`…).
mod space_checks;
// Spike 1 M3: the walking-aboard checks (`FeetSlip`, `OnGroundShare`, `FeetMoved`…).
mod floating_checks;
// Background walls (G-0039): the `Background` check.
mod back_checks;
// Background walls part B (G-0039): the mining-crumb checks (`Collected`, `CrumbsDropped`, `CrumbsFlying`).
mod crumb_checks;
pub use floating_checks::FloatBody; // run 3: which body `Submerged` and `Bob` look at
// Spike 1 bridge: the sky checks (`SkyChunks`; run 3 adds `OrbitingPieces`, `SupportBand`).
mod sky_checks;
// Report key (G-0026 step 2): `Record`, `Replay` and `start_save` (`replay_steps.rs`).
mod replay_steps;
// Flight track run 1 (G-0027 B): the agent window's drawn zoom (`DrawnZoom`).
mod camera_checks;
// Report key run 2 (G-0026 step 4): `FileReport`, `ReportBox` and `ReportWritten` (`report_steps.rs`).
pub mod report_steps;
// Report key run 2 (G-0026 step 6): `--replay <report> --to-script <name>` (`to_script.rs`).
pub mod to_script;
// Fix run 5: `--to-script` adds its own script to publish.json's exclude list (recordings stay private).
pub mod publish_guard;
// Spike 1 M3 run 5b: where the ticks' time went over a run (`--replay`, `--cost`).
pub mod tick_costs;
// Spike 1 M3 run 6b: a guest watching the harbour boat; the soak's floating counts (`harbour_checks.rs`).
mod harbour_checks;
// Plan G-0045 slice 2 (one kind of body): rooms by shape for any body (`body_checks.rs`).
mod body_checks;

// ------------------------------------------------------------------------------------------------------------
// The script file
// ------------------------------------------------------------------------------------------------------------

/// One test script: which scenario to start, then the steps, in order.
#[derive(Clone, Debug, Deserialize)]
pub struct Script {
    /// Shown in reports.
    #[serde(default)]
    pub title: String,
    /// What this script checks, in a sentence or two.
    #[serde(default)]
    pub description: String,
    /// Which scenario (`scenarios/<name>.ron`) to start in.
    pub scenario: String,
    /// M7: how many clients: 1 (the default) = the session alone, as before; 2 or more = the session hosts and
    /// clients 1, 2… join it through renet's in-memory pair (no sockets). A client with a `Join(n)` step joins then;
    /// the others join at the start.
    #[serde(default = "one_client")]
    pub clients: u32,
    pub steps: Vec<Step>,
    /// Spike 1 M3: a script written fail-first, before the feature it checks exists, says so here (see
    /// [`ExpectFail`]); None (the default) for every other script.
    #[serde(default)]
    pub expect_fail: Option<ExpectFail>,
    /// Report key (G-0026 step 2): start from this save file (`.sav`, from the project folder) instead of a fresh
    /// `scenario` (the save's own scenario is used). None (the default): a fresh scenario, as always.
    #[serde(default)]
    pub start_save: Option<String>,
}

/// A script that is EXPECTED to fail for now (Spike 1 M3: `walk-on-moving-ship` fails on today's game until slice B
/// simulates a player aboard in the ship's own frame). Its run counts as expected (`XFAIL`, not a failure of
/// `--all` or `cargo test`) only if it fails, and only on the checks named here. Any other failure (nothing made or
/// lost, a check not listed, a broken scenario) is a real `FAIL`. And if it PASSES, that is a `FAIL` too, saying
/// "remove `expect_fail`": the marker can't quietly outlive the feature. WHY not leave the script out of `--all`:
/// then nobody would see its numbers move, or notice the day it starts to pass.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ExpectFail {
    /// Until when, in words: "M3 slice B (walking aboard in the ship's own frame)".
    pub until: String,
    /// The checks allowed to fail, by name (each failure line starts with its check's name): `["FeetSlip"]`.
    pub checks: Vec<String>,
}

/// Scripts run one client unless they say otherwise.
fn one_client() -> u32 {
    1
}

/// The buttons a script can hold down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Key {
    Left,
    Right,
    Jump,
    Dig,
    Place,
    // ---- M5: ships ----
    /// E: get into a ship (next to its seat) or out of it.
    Interact,
    /// W while riding: fire the thruster.
    Thrust,
    /// A / D while riding with key controls: tilt the ship left / right.
    TiltLeft,
    TiltRight,
    // ---- Background walls (G-0039) ----
    /// Mine the back wall at the aim (right click's default job in a window, setting `edit.right_click`).
    MineBack,
    /// Build a back wall of the selected block at the aim (`edit.right_click` = place_background).
    PlaceBack,
}

/// One step. Steps that take time (`Wait`, `WatchStill`) run ticks; every other step happens instantly.
#[derive(Clone, Debug, Deserialize)]
pub enum Step {
    /// Let this many ticks pass (60 ticks = 1 second), holding whatever is held.
    Wait(u32),
    /// Start holding a button (stays held until `Release`).
    Hold(Key),
    Release(Key),
    /// Point the "mouse" at a spot measured from the player's centre, in pixels (x right, y DOWN). The aim
    /// follows the player as it moves. Example: `Aim(0, 20)` = just below your feet.
    Aim(f64, f64),
    /// Point at a fixed world pixel instead.
    AimWorld(f64, f64),
    /// Point at a spot measured from the scenario's START corner (the top-left of the start block on the ground
    /// row; scenario structures are measured from there too), in pixels, y DOWN. Doesn't follow the player.
    AimStart(f64, f64),
    /// Which block to place: "dirt", "stone", "sand", "gravel" or "water".
    Select(String),
    /// What "place" does (F5 "Tools" tab): `PlaceTool(Block)` (default) or `PlaceTool(Pour)` (a stream of pixels).
    PlaceTool(PlaceTool),
    /// What "dig" does (F5 "Tools" tab): `RemoveTool(Dig)` (default) or `RemoveTool(Vacuum)` (only loose stuff).
    RemoveTool(RemoveTool),
    /// A debug-panel command (F5), e.g. `Debug(Gravity(0.38))` or `Debug(MiningMode(Circle))`.
    Debug(DebugCmd),
    /// Remember where the player and the world are now; `Moved…` and `World…` checks compare against the
    /// latest mark. (The script starts with an automatic mark called "start".)
    Mark(String),
    /// Check something is true now. A failed check is recorded and the script carries on.
    Check(Check),
    /// Run `ticks` ticks and check the player's height never varies by more than `tolerance` pixels (catches
    /// jitter while standing).
    WatchStill {
        ticks: u32,
        tolerance: f64,
    },
    /// Write the player's state into the report under this label.
    Report(String),
    /// Save a picture (agent window only; headless runs just note it).
    Screenshot(String),
    /// Agent window only: switch the F6 support view on or off, so a `Screenshot` shows it. (There's no step for the
    /// F5 panel: macroquad draws its panels after the screenshot is taken, so a picture could never show it.)
    SupportView(bool),
    /// Agent window only: switch the collider debug drawing on or off (F5 Crumble "show colliders", M4 slice 2):
    /// piece rectangles in cyan, physics terrain blocks in green, the physics seam in magenta.
    Colliders(bool),
    /// Save the world as the game does when you quit (M6), under this name (into the harness's own folder under
    /// `target/`, never `saves/`). `SameAsSaved` after a `Load` compares with this moment. Flying particles land
    /// first (M4 slices 3–4: a save holds none in mid-air), so "this moment" is the world just after they landed.
    Save(String),
    /// Load what `Save` wrote under this name, in place of the current world (M6).
    Load(String),
    /// Spike 1 M1 run 2 (C9): use the F5 preset `presets/<name>.ron` from now on (as the F5 "Load preset" button).
    Preset(String),
    // ---- Two clients (M7; scripts with `clients: 2`) ----
    /// The following `Hold`/`Release`/`Aim…`/`Select`/`…Tool` steps drive client n (`As(0)` = the host again).
    As(u32),
    /// Client n joins now (a late join; without a `Join(n)` step it joins at the start).
    Join(u32),
    /// Client n leaves now (closes its window).
    Leave(u32),
    /// Run ticks until every client's world and pieces equal the server's; fails if that takes longer than this
    /// many ticks. The log says how long it took.
    WaitUntilAgree(u32),
    /// Run ticks until the check holds, at most this many: `WaitUntil(Pieces(min: 0, max: 0), 1800)`. The PASS line
    /// says how many ticks it took. Use it instead of an exact count at a fixed tick after chaotic physics (outside
    /// review P-05 rule 4, `wait_until.rs`).
    WaitUntil(Check, u32),
    // ---- M4 slices 3–4 ----
    /// Land every flying particle at once, each in its nearest free cell (what a save does first, M6; M4 slices 3–4).
    LandParticles,
    // ---- M5: ships ----
    /// How the driven client steers a ship (the `ships.controls` setting): `ShipControls(Keys)` (default) or
    /// `ShipControls(Mouse)` (the ship turns its up towards the aim).
    ShipControls(sa_net::ShipControls),
    // ---- Report key (G-0026 step 2; `replay_steps.rs`) ----
    /// Switch the game's recorder on (`Record(true)`, before the first tick: a recording starts right after a load)
    /// or off.
    Record(bool),
    /// Replay a recording in a session of its own that then replaces the script's: `Replay("self")` (this script's
    /// own recording so far) or `Replay("<path>")` (a `.rec` file, or a folder holding one: a report's `inputs.rec` or
    /// `--record`'s `recording.rec`). Runs one tick
    /// per step of the script; passes only if every tick's check hash and the end fingerprint are equal.
    Replay(String),
    /// Fix run 1 (G-0031): like `Replay`, but only the recording's INPUTS must play to the end; a tick that differs
    /// is reported, not failed. For a bug report's script once the bug is fixed (the fix is meant to change what
    /// happens): swap its `Replay` for `ReplayInputs` and its own checks say whether the bug is gone.
    ReplayInputs(String),
    // ---- Flight track run 1 (G-0027 B): the zoom ----
    /// Agent window only: turn the mouse wheel this many notches (+ = in, − = out), as a player would. Headless runs
    /// have no camera and only note it. Check the result with `DrawnZoom` (`camera_checks.rs`).
    Zoom(i32),
    // ---- Report key run 2 (G-0026 step 4; `report_steps.rs`) ----
    /// Write a bug report as F9 + Enter would, with these words, into `target/agent/reports/incoming/` (never
    /// `notes/`). Check it with `Check(ReportWritten)`.
    FileReport(String),
    /// Agent window only: show the "What happened?" box with these words typed (for a `Screenshot`); a later
    /// `FileReport` closes it. Headless runs only note it.
    ReportBox(String),
    // ---- Scenario menu (G-0029) ----
    /// Agent window only: drive the scenario menu as a player would, one command per step: `Menu("open")`,
    /// `Menu("close")`, `Menu("type sand")`, `Menu("clear")` (empty the search), `Menu("up")` / `"down"` / `"left"` /
    /// `"right"`, `Menu("group Water")` (click a group by its name), `Menu("favourite")` (the star on the selected
    /// row), `Menu("enter")` (load the selected scenario: saves are off in agent mode, then the new world replaces the
    /// script's, as the number keys would). The window carries a command out at the start of its next frame, so put a
    /// `Wait(2)` before a `Screenshot`. Headless runs have no menu and ignore it.
    Menu(String),
    /// Fix run 10b (E-0061; appended): a click shorter than one tick, the way a fast screen sends it. One tick runs
    /// through the session's frame clock (`Session::update`) as two frames: the first with `key` down, the second
    /// with it up again, so the press is remembered (latched) until the tick uses it. Plain `Hold`/`Release` steps
    /// never show this, because the harness gives every tick its own frame. Host only (no guests).
    /// Example: `Select("water"), Aim(0, -40), Tap(MineBack)`.
    Tap(Key),
}

/// Things a script can check.
#[derive(Clone, Debug, Deserialize)]
pub enum Check {
    /// The player is (true) or isn't (false) standing on something.
    OnGround(bool),
    /// The player moved this far sideways since the last `Mark` (pixels; positive = right, wraps correctly).
    MovedX { min: f64, max: f64 },
    /// The player moved this far up/down since the last `Mark` (pixels; positive = DOWN).
    MovedY { min: f64, max: f64 },
    /// The HIGHEST the player got since the last `Mark`, in pixels UP: above where the box was at the mark (default,
    /// `from: Player`), or the feet's height above the start corner (`from: Start`). Catches jumps and launches that
    /// a check at one moment would miss. Example: `Peak(min: 83, max: 85, from: Start)` (water exit jump, X-0017).
    Peak {
        min: f64,
        max: f64,
        #[serde(default)]
        from: At,
    },
    /// Some pixel of the world changed since the last `Mark`.
    WorldChanged,
    /// Nothing in the world changed since the last `Mark`.
    WorldUnchanged,
    /// The client's copy of the world is exactly the server's (the multiplayer promise).
    ClientMatchesServer,
    /// Count solid pixels in a square of half-size `radius` around a point measured from the player's centre.
    SolidAround {
        dx: f64,
        dy: f64,
        radius: i64,
        min: usize,
        max: usize,
    },
    /// Count pixels of a kind (`what`) in a rectangle: centre at (dx, dy) from the player's centre (or from the
    /// start corner with `from: Start`), reaching `rx` px left and right and `ry` px up and down (so it's
    /// 2·rx+1 wide). Example: `CountAround(what: Material("sand"), dx: 0, dy: -20, rx: 8, ry: 8, min: 1, max: 999)`.
    CountAround {
        what: Pixels,
        dx: f64,
        dy: f64,
        rx: i64,
        ry: i64,
        min: usize,
        max: usize,
        #[serde(default)]
        from: At,
    },
    /// Is the surface of `what` level? In the same kind of rectangle as `CountAround`, find the top pixel of `what`
    /// in every column that has one; the highest and lowest may differ by at most `max_diff` px.
    Level {
        what: Pixels,
        dx: f64,
        dy: f64,
        rx: i64,
        ry: i64,
        max_diff: i64,
        #[serde(default)]
        from: At,
    },
    /// The player's box overlaps solid pixels (true) or is free (false). `InsideSolid(false)` = not stuck inside
    /// sand or rock.
    InsideSolid(bool),
    /// How many chunks the sand simulation will look at next tick. `ActiveChunks(min: 0, max: 0)` = everything has
    /// settled and the simulation costs nothing. `within: Some((rx, ry))` counts only chunks at most rx columns and
    /// ry rows from the start corner's chunk (M4 slice 2: a cave collapse far below a test area is not the test's).
    ActiveChunks {
        min: usize,
        max: usize,
        #[serde(default)]
        within: Option<(i64, i64)>,
    },
    /// The simulation's work since the last `Mark`: every tick, the number of chunks it simulated, added up (a
    /// "chunk step" is one chunk simulated for one tick). Unlike the µs timings this is exactly the same on every
    /// run and every PC, so it can gate cost: `ChunkSteps(min: 0, max: 900)` (V-0007, finding 1).
    ChunkSteps { min: u64, max: u64 },
    /// Count the strong blocks nothing holds up (red in the F6 view) whose 8 × 8 cell overlaps a rectangle: the same
    /// kind of rectangle as `CountAround` (centre dx, dy from the player, or from the start corner with
    /// `from: Start`; ±rx, ±ry px). `at:` works as well as `from:`. Example:
    /// `Unsupported(dx: 28, dy: -24, rx: 3, ry: 23, min: 5, max: 5, from: Start)` (M4).
    Unsupported {
        dx: f64,
        dy: f64,
        rx: i64,
        ry: i64,
        min: usize,
        max: usize,
        #[serde(default, alias = "at")]
        from: At,
    },
    /// The support check's work since the last `Mark`: blocks its searches looked at, added up over the ticks.
    /// Exactly repeatable, like `ChunkSteps`, so it can gate cost: `SupportVisits(min: 1, max: 3000)` (M4).
    SupportVisits { min: u64, max: u64 },
    /// Full support sweeps since the last `Mark` (a threshold change, a tick over the search budget, or the F5
    /// button). `FullSweeps(min: 0, max: 0)` = the searches did all the work (M4).
    FullSweeps { min: u64, max: u64 },
    /// The client's own answer (the full sweep the F6 view shows, on the client's copy of the world) equals the
    /// server's, block for block (M4).
    ClientSupportMatches,
    // ---- Falling pieces (M4 slice 2) ----
    /// How many pieces there are now (falling or resting).
    Pieces { min: usize, max: usize },
    /// How many pieces broke off since the last `Mark`.
    BrokenOff { min: u64, max: u64 },
    /// How many pieces cover at least one pixel of a rectangle (the same kind as `CountAround`). Example: the
    /// tower's piece lies on the ground: `PiecesIn(dx: 40, dy: -4, rx: 40, ry: 4, min: 1, max: 1, from: Start)`.
    PiecesIn {
        dx: f64,
        dy: f64,
        rx: i64,
        ry: i64,
        min: usize,
        max: usize,
        #[serde(default, alias = "at")]
        from: At,
    },
    /// Pixels inside every piece together (its own bitmap; not the world).
    PiecePixels { min: usize, max: usize },
    /// Pieces Rapier still has moving (0 = everything has come to rest).
    PiecesAwake { min: usize, max: usize },
    /// The most any piece is tilted, in degrees (0 = level; a piece on its side counts as level too, so 0..45).
    PieceTilt { min: f64, max: f64 },
    /// One material's pixels, counted in the whole world, inside every piece AND every flying particle (slices 3–4):
    /// `PixelsTotal(material: "stone", min: 1000, max: 1000)`.
    PixelsTotal {
        material: String,
        min: u64,
        max: u64,
    },
    /// Every material's total (world + pieces + particles) is exactly what it was at the last `Mark`: nothing made or
    /// lost.
    PixelsConserved,
    /// Spike 1 M0 (A3): on EVERY tick of the script so far, each material's total (world + pieces + particles), less
    /// what tools made and removed (the server's ledger: dig, place, pour, vacuum, crumb fade), equalled its total at
    /// the start. Unlike `PixelsConserved` the tools are allowed; anything else making or losing a pixel fails it.
    MaterialTotal,
    /// The same as `MaterialTotal`, for water only (Spike 1 M2's water scripts build on it).
    WaterTotal,
    /// The player's box overlaps a piece right now (true) or doesn't (false).
    InPiece(bool),
    /// The player's box hasn't overlapped a piece on any tick since the last `Mark`.
    NeverInPiece,
    /// The client's pieces are exactly the server's (same ids, same pixels, same poses).
    ClientPiecesMatch,
    /// Pieces the server had to freeze because they fell out of the bottom of the world (review V-0010, H1: a safety
    /// net that should never fire). `LostPieces(min: 0, max: 0)`.
    LostPieces { min: u64, max: u64 },
    // ---- Saves (M6) ----
    /// After a `Load`: the world is exactly as at the matching `Save` (every pixel, every piece and its pose, every
    /// player's position and speed, every material's total, the tick).
    SameAsSaved,
    /// The last `Save` held this many chunks (only chunks changed since generation are saved). With
    /// `near: Some((dx, dy, r))` every saved chunk must also overlap the square of radius `r` px round the point
    /// (dx, dy) from the player's centre: "digging one hole saves only the chunks it touched".
    SaveChunks {
        min: usize,
        max: usize,
        #[serde(default)]
        near: Option<(f64, f64, i64)>,
    },
    /// The last `Save`'s file size in bytes: `SaveBytes(min: 1, max: 10240)` = under 10 KB.
    SaveBytes { min: u64, max: u64 },
    // ---- Bytes and two clients (M7) ----
    /// Every client's world copy and pieces equal the server's now.
    ClientsAgree,
    /// The most payload bytes sent to `client` in any 60 ticks in a row since the last `Mark`.
    BytesPerSecond { client: u32, max: u64 },
    /// Payload bytes sent to `client` since the last `Mark`.
    BytesTotal { client: u32, min: u64, max: u64 },
    /// `client`'s outbox now: chunks waiting, and the oldest wait in ticks.
    Backlog {
        client: u32,
        max_chunks: usize,
        max_age: u64,
    },
    /// No chunk within `radius` chunks of `client`'s player waited longer than `max_age` ticks since the last `Mark`.
    NearChunksFresh {
        client: u32,
        radius: u32,
        max_age: u64,
    },
    /// Likewise for pieces: no new piece or pose within `radius` chunks of `client`'s player waited longer than
    /// `max_age` ticks since the last `Mark` (V-0010 M5: "poses still near-first").
    NearPiecesFresh {
        client: u32,
        radius: u32,
        max_age: u64,
    },
    /// How many players the server has now.
    Players { min: usize, max: usize },
    /// `client` knows where `player` is (it has been sent that player's position).
    SeesPlayer { client: u32, player: u32 },
    // ---- Settling and pixel particles (M4 slices 3–4) ----
    /// How many pixel particles are flying right now. `Particles(min: 0, max: 0)` = every one has landed.
    Particles { min: usize, max: usize },
    /// Particles made since the last `Mark`, of every kind (settle clashes, chips, splashes, flying crumbs).
    ParticlesMade { min: u64, max: u64 },
    /// Splash particles (water thrown by pieces and players) made since the last `Mark`.
    Splashed { min: u64, max: u64 },
    /// Pixels knocked off pieces by hard landings since the last `Mark`.
    Chipped { min: u64, max: u64 },
    /// Pieces that settled back into pixels since the last `Mark`.
    Settled { min: u64, max: u64 },
    /// Settled pixels that became rubble (their block couldn't be held) since the last `Mark`.
    Rubble { min: u64, max: u64 },
    /// The angle the LAST piece settled at, in degrees off level (0..45; like `PieceTilt`).
    SettleTilt { min: f64, max: f64 },
    /// The most flying particles client n drew at once since the last `Mark` (from the particle frames its outbox
    /// sent it; client 0 = the host's own view). Merge of slices 3–4 with M7: a guest sees particles too.
    SeesParticles { client: u32, min: usize, max: usize },
    // ---- M7 step D ----
    /// How many player boxes the physics world holds now (`net-leave`: a player who left leaves none behind).
    PlayerBoxes { min: usize, max: usize },
    /// The host's every tick since the last `Mark` took at most `max_ms` milliseconds (its server and outboxes; a
    /// guest's own work, such as building the planet when it joins, happens in its own window; `collapse-budget`).
    /// 16.7 ms is one tick at 60 a second. Unlike `ChunkSteps` this is a time, so it depends on the PC: keep the
    /// bound for "inside the budget", not for small differences.
    TickBudget { max_ms: f64 },
    // ---- Ships (M5; `ship_checks.rs`). They look at the scenario's first ship and first crate. ----
    /// The player is (true) or isn't (false) riding a ship.
    RidingShip(bool),
    /// A ship's seat is (true) or isn't (false) within reach, so E would get the player in.
    CanBoard(bool),
    /// `inner`'s middle is inside `outer`, in a hollow of its picture: `PieceInside(inner: Crate, outer: Ship)` =
    /// the crate is in the hold (not outside the hull, not stuck in it).
    PieceInside { inner: Body, outer: Body },
    /// The ship moved this far sideways since the last `Mark` (px, right +, the short way round the planet).
    ShipMovedX { min: f64, max: f64 },
    /// The ship moved this far up/down since the last `Mark` (px, DOWN +: `ShipMovedY(min: -999, max: -50)` = it
    /// rose at least 50 px).
    ShipMovedY { min: f64, max: f64 },
    /// The ship's tilt now, in degrees, clockwise + (so tilting right is positive), −180..180.
    ShipTilt { min: f64, max: f64 },
    /// The ship turns no faster than this, in degrees per second (its spin has died down).
    ShipSpin { max: f64 },
    /// The ship's up points at most this many degrees away from where the driven client aims.
    ShipFacesAim { max_deg: f64 },
    /// The crate moved at least this far inside the ship (in the ship's own frame) since the last `Mark`: it slid
    /// or tumbled in the hold.
    CrateMoved { min: f64 },
    /// The crate has continuous collision on (true) or off (false).
    CrateCcd(bool),
    /// How many times the crate safety net put a crate thrown out through the hull back in its hold since the last
    /// `Mark` (`sa_server` `ship/crates.rs`). `CratesPutBack(min: 0, max: 0)` = it never had to.
    CratesPutBack { min: u64, max: u64 },
    /// `client` shows `player` riding a ship (true) or walking (false): the riding state travels in `PlayerState`.
    SeesRiding {
        client: u32,
        player: u32,
        riding: bool,
    },
    // ---- Spike 1 M2: water (`water_checks.rs`). "Since the last `Mark`" unless it says now. ----
    /// How much higher the highest water in rectangle `a` is than in rectangle `b`, px (positive = a higher). Each
    /// rectangle is (dx, dy, rx, ry), measured like `CountAround` (from the player, or the start with `from: Start`).
    /// A U-bend's arms have levelled: `SurfaceDiff(a: (-40, -60, 4, 60), b: (40, -60, 4, 60), min: -2, max: 2, from: Start)`.
    SurfaceDiff {
        a: (f64, f64, i64, i64),
        b: (f64, f64, i64, i64),
        min: i64,
        max: i64,
        #[serde(default)]
        from: At,
    },
    /// Pixels the leveller moved (exactly repeatable).
    Levelled { min: u64, max: u64 },
    /// Water chunks whose bodies were worked out again (exactly repeatable, a cost gate like `ChunkSteps`).
    BodyRescans { min: u64, max: u64 },
    /// The most water chunks rescanned in one tick (the cap is `water.rescans_per_tick`, 24).
    RescanPeak { max: usize },
    /// The longest a changed water chunk waited for its rescan, ticks.
    RescanWait { max: u64 },
    /// How many bodies of water there are now.
    Bodies { min: usize, max: usize },
    /// The fastest falling water went, px/s (Spike 0: 210 at 1 g; Spike 1's top speed: 600).
    FallSpeedPeak { min: i64, max: i64 },
    // ---- Spike 1 M2 run 2 (`water_checks.rs`) ----
    /// Full builds of the bodies of water INSIDE ticks (exactly repeatable). `BodyBuilds(min: 0, max: 0)` after a
    /// `Load` = the build happened at load time, not as a hitch in the first tick (run 1's open issue 1).
    BodyBuilds { min: u64, max: u64 },
    /// Surface springs moving on the server now (0 = the water is calm).
    Springs { min: usize, max: usize },
    /// The most surface springs moving at once.
    SpringsPeak { min: usize, max: usize },
    /// The biggest crest or trough, px.
    WaveHeightPeak { min: f64, max: f64 },
    /// Current-map blocks (8 × 8 px) with any current now (0 = still water costs nothing).
    CurrentBlocks { min: usize, max: usize },
    /// The strongest current, px/s.
    CurrentPeak { min: i64, max: i64 },
    /// The most springs client `client` had moving at once (0 = the host's window): it saw the waves.
    SeesWaves { client: u32, min: usize },
    /// Bytes of wave kicks sent to client `client`, per second on average: at most `max_per_s`.
    WaveBytes { client: u32, max_per_s: u64 },
    /// Client `client`'s springs equal the server's, bit for bit, on every tick (the local window: always).
    WavesMatch { client: u32 },
    // ---- Spike 1 M1: space (`space_checks.rs`). They look at the flown ship: the one ridden, else the first. ----
    /// The flown ship's middle is this high now (px above the average ground).
    ShipHeight { min: f64, max: f64 },
    /// Laps the flown ship finished since the last `Mark` (one world width each, either way round). Put the `Mark`
    /// after a `SetOrbit`: that starts the count again.
    Laps { min: usize, max: usize },
    /// Those laps' average time (s).
    LapTime { min: f64, max: f64 },
    /// Each of those laps' lowest and highest points stays within `max_pct` % of the first one's (P5: 1.0).
    OrbitDrift { max_pct: f64 },
    /// Pieces with no rider frozen at the lost-above line (`space.lost_above_px`) since the last `Mark`.
    LostAbove { min: u64, max: u64 },
    /// Times the seam window had to fall back to ghost terrain since the last `Mark` (`sa_server` `physics.rs`).
    SeamFallbacks { min: u64, max: u64 },
    // ---- Spike 1 M1 run 2: slice C and driftmail (`space_checks.rs`) ----
    /// The flown ship's re-entry heat now, 0 (cold) – 1.
    Heat { min: f64, max: f64 },
    /// The hottest the flown ship has been since the last `Mark` (checked every tick).
    HeatPeak { min: f64, max: f64 },
    /// Pieces sent off as driftmail (written into the outbox and taken out of the world) since the last `Mark`.
    Exported { min: u64, max: u64 },
    /// Driftmail files in this script's own outbox (`target/agent/harness-saves/…/outbox/`), all told.
    OutboxFiles { min: usize, max: usize },
    /// Times E was pressed to get out above the edge of space (and refused) since the last `Mark`.
    ExitRefused { min: u64, max: u64 },
    /// Ticks the flown ship spent at the pieces' top speed since the last `Mark` (V-0012 #22).
    TopSpeedTicks { min: u64, max: u64 },
    /// The flown ship's speed now, px/s.
    ShipSpeed { min: f64, max: f64 },
    /// The lowest point of the flown ship's coasting path from here (px above the average ground; the ring maths'
    /// apsides). A path that escapes passes.
    OrbitLowest { min: f64, max: f64 },
    // ---- Spike 1 M1 run 3: slice E (`space_checks.rs`, `lib.rs`) ----
    /// The hottest the flown ship has looked to client `client` (0 = the host's window) since the last `Mark` (a
    /// guest's comes from the server's `ShipHeat` news; checked every tick).
    SeesHeat { client: u32, min: f64, max: f64 },
    /// Average payload bytes per second sent to client `client` since the last `Mark` (P2: orbit flight ≤ 15,000).
    BytesAverage { client: u32, max: u64 },
    // ---- Spike 1 M1 run 4: gentle scripted landings (`space_checks.rs`) ----
    /// How fast the flown ship is falling now, px/s: the up-and-down part of its speed only (down +, rising −),
    /// whatever it does sideways. With `WaitUntil` a script brakes for a landing: thrust until
    /// `ShipFallSpeed(min: -9999, max: 40)`. (`ShipSpeed` can't: it adds in the sideways speed.)
    ShipFallSpeed { min: f64, max: f64 },
    // ---- Spike 1 M3: walking aboard (`floating_checks.rs`). Player 0's feet in the scenario's FIRST ship's own
    //      frame (u along the deck, right +); "since the last `Mark`" unless it says now. ----
    /// The worst whole second (60 ticks) with no move key held in which the feet slid along the deck, px/s (P8: under
    /// 1; a still stretch shorter than a second counts by its average). Today's game, on a ship sliding at 300 px/s:
    /// 300 (the ship slides out from under you).
    FeetSlip { max_px_s: f64 },
    /// The share of ticks the player stood on something, percent (P8: at least 95).
    OnGroundShare { min_pct: f64 },
    /// How far the feet moved along the deck, px (right +): 12 ticks of walking cover 15–19 px (spike 004: 16.3–17.6).
    FeetMoved { min: f64, max: f64 },
    // ---- Spike 1 bridge: the sky as stored world (`sky_checks.rs`) ----
    /// How many sky chunks (above y = 0) are stored now: the server's world (a guest: its own copy). An untouched sky
    /// stores none; a chunk is stored once something is written into it.
    SkyChunks { min: usize, max: usize },
    /// Bridge run 3 (L3): how many pieces are orbiting now (above the edge of space, moving sideways faster than half
    /// the circular speed at their height: Q-0030's wreckage keeps orbiting). The host's count.
    OrbitingPieces { min: usize, max: usize },
    /// Bridge run 3 (L2): how many block rows above y = 0 support's band covers now (0 = not made: no sky chunk
    /// below the edge of space, or `sky.blocks_hold` = anywhere). The host's count.
    SupportBand { min_rows: i64, max_rows: i64 },
    // ---- Spike 1 M3 run 3, slice C: floating (`floating_checks.rs`). `body` = `Ship` (the scenario's first ship)
    //      or `Piece(n)` (its loose piece number n, 0 = the first). ----
    /// The share of the body under the waterline beside it NOW, percent (planks: about 70).
    Submerged {
        body: floating_checks::FloatBody,
        min_pct: f64,
        max_pct: f64,
    },
    /// How far the body rose and fell since the last `Mark`: its highest y minus its lowest, px (a wave makes a
    /// floating plank bob).
    Bob {
        body: floating_checks::FloatBody,
        min_px: f64,
        max_px: f64,
    },
    // ---- Spike 1 M3 run 3, slice D: rooms (`floating_checks.rs`) ----
    /// The water in room `room` (1 = the first, numbered by their top-left pixel) of the scenario's first ship NOW,
    /// pixels.
    RoomWater { room: u16, min: u32, max: u32 },
    // ---- Report key (G-0026 step 3): the detectors (`sa_client`'s `detectors.rs`), counted since the last `Mark` ----
    /// The player's box wasn't inside solid world pixels on ANY tick since the last `Mark` (on the planet, not riding).
    NeverInsideSolid,
    /// At most this many suspicious events since the last `Mark` (inside solid or a piece, fell through a deck, a
    /// position jump, a handover jump, not a number).
    Suspicious { max: usize },
    // ---- Flight track run 1 (G-0027 B): the zoom (`camera_checks.rs`) ----
    /// Agent window only: the zoom the window DRAWS now (screen px per world px, between two steps while it glides),
    /// as of the last frame. Headless runs have no camera: the check is noted as skipped and passes.
    DrawnZoom { min: f64, max: f64 },
    // ---- Report key run 2 (G-0026 step 4; `report_steps.rs`) ----
    /// The last `FileReport`'s folder follows the issues contract (13 frontmatter keys, every linked file there), and
    /// its `inputs.rec`, if any, replays tick for tick to the same end fingerprint.
    ReportWritten,
    // ---- Fix run 3 (E-0010): pieces against the player's box (`sa_client`'s `flight_log::facts`) ----
    /// The deepest (px) any piece's pixels reached into player 0's box on any tick since the last `Mark` (1 = only
    /// its outer ring: resting contact; aboard, the ship itself isn't counted). `min: 1` proves the contact happened.
    PieceDepthPeak { min: u8, max: u8 },
    // ---- Spike 1 M3 run 4: flooding (`floating_checks.rs`) ----
    /// The most water in room `room` of the scenario's first ship on any tick since the last `Mark` (room 0 = all its
    /// rooms added up), pixels. `RoomWaterPeak(room: 3, min: 0, max: 0)` = the stern hold stayed dry every tick.
    RoomWaterPeak { room: u16, min: u32, max: u32 },
    /// The furthest the first ship's room water's lagged roll was from the ship's own roll on any tick since the last
    /// `Mark`, degrees, the short way round (run 4, wrap-up finding 1: past upside down it swung the long way).
    /// Gravity everywhere S1: and at least `min_deg` (optional, 0 if left out): the Moon's slower slosh lags further.
    RoomWaterLagPeak {
        max_deg: f64,
        #[serde(default)]
        min_deg: f64,
    },
    /// Run 4 (D6): client `client` (0 = the host's window) draws between `min` and `max` pixels of room water in the
    /// first ship now, and with `exact`, exactly the pixels the host's server lays out (a guest's news is at most 4
    /// ticks old, so ask for `exact` only once the water is still).
    SeesRoomWater {
        client: u32,
        min: u32,
        max: u32,
        exact: bool,
    },
    // ---- Spike 1 M3 run 5b (E-0023): guests a few ticks behind a world that never stops moving (`net.rs`) ----
    /// Every guest is in the game, has every piece the server has (pixels exact; poses may lag), and every chunk its
    /// copy has different from the server's is one the server knows is still on its way (waiting in that guest's
    /// outbox) for at most `max_ticks`. WHY beside `ClientsAgree`: near a bobbing boat a few water pixels change every
    /// tick for ever, and a guest gets a chunk at most every `net.chunk_gap` ticks, so the two worlds are never equal
    /// on the same tick; this proves the guest is only that far behind and that everything it was sent is exact.
    GuestsBehind { max_ticks: u64 },
    // ---- Spike 1 M3 run 5a: digging ships and sinking (`floating_checks.rs`); the scenario's FIRST ship ----
    /// Its rooms' opening pixels NOW (room pixels next to the outside, a doorway or another room, all rooms added
    /// up): 0 for a sealed ship; a dug hole makes some.
    Openings { min: u32, max: u32 },
    /// Fix run 9 (E-0029/E-0056): how many pixels room `room` of the scenario's first ship has NOW (its size; a hole
    /// dug in from outside no longer adds to it).
    RoomSize { room: u16, min: u32, max: u32 },
    /// It is sunk now (its highest pixel under the waterline beside it): `ShipSunk(true)`; with `WaitUntil` a script
    /// measures how long a holed boat takes to go down.
    ShipSunk(bool),
    /// Pixels players dug out of ships' hulls since the last `Mark` (all ships).
    ShipDug { min: u64, max: u64 },
    /// The share of ticks since the last `Mark` player 0 was aboard a ship (in its own frame), percent.
    AboardShare { min_pct: f64, max_pct: f64 },
    /// The most of it that was under water on any tick since the last `Mark`, percent (sinking off: at most 90).
    SubmergedPeak { min_pct: f64, max_pct: f64 },
    /// Run 5a: the flight log holds an event whose text contains this (e.g. `FlightLogged("sunk")`): the story a bug
    /// report would tell.
    FlightLogged(String),
    /// The most water in all rooms of ALL the scenario's ships added up, on any tick since the last `Mark` (the
    /// harbour's sealed boat is its second ship: `AllShipsRoomWaterPeak(max: 0)` = no ship took a pixel).
    AllShipsRoomWaterPeak { max: u32 },
    /// Fix run 8 (E-0041, E-0034): the most water pixels standing on ALL floating ships' decks and roofs (above the
    /// sea beside them; `floating/deck_water.rs`) on any tick since the last `Mark`: `DeckWaterPeak(min: 0, max: 0)`
    /// = the decks stayed dry.
    DeckWaterPeak { min: u64, max: u64 },
    /// Fix run 9 (E-0047/E-0051/E-0057/E-0058): the tallest water standing above the sea right beside any floating
    /// body (px; `floating/beside_ceiling.rs`) NOW: `WaterAboveSea(max: 8)` = no tower or plateau.
    WaterAboveSea { max: u64 },
    /// Fix run 9: the same, the most on any tick since the last `Mark`.
    WaterAboveSeaPeak { max: u64 },
    // ---- Background walls (G-0039; `back_checks.rs`) ----
    /// Back-wall pixels in a rectangle `x, y` (top-left) `w × h`, in pixels from the scenario's start corner (y
    /// down): at least `min`, at most `max`. `built: true` counts only BUILT back walls (the ones that hold up the
    /// block in front). Example: `Background(x: 0, y: 8, w: 8, h: 8, min: 0, max: 0)` = that block's back wall is gone.
    Background {
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        min: usize,
        max: usize,
        #[serde(default)]
        built: bool,
    },
    // ---- Background walls part B: mining crumbs (G-0039; `crumb_checks.rs`) ----
    /// Blocks' worth (or, `px: true`, pixels) of `material` ("" = all) in a player's collected tally: the host's own
    /// (`client: 0`, the default) or guest `client`'s copy. Example: `Collected(material: "dirt", min: 1, max: 1)`.
    Collected {
        #[serde(default)]
        client: u32,
        #[serde(default)]
        material: String,
        min: u64,
        max: u64,
        #[serde(default)]
        px: bool,
    },
    /// Crumbs mining dropped since the start, of `material` ("" = all), or with `back: true` those from back walls.
    CrumbsDropped {
        #[serde(default)]
        material: String,
        min: u64,
        max: u64,
        #[serde(default)]
        back: bool,
    },
    /// Crumbs being pulled into a player right now.
    CrumbsFlying { min: u32, max: u32 },
    // ---- Fix run 10a (E-0051/E-0065; `floating_checks.rs`) ----
    /// The most water stood above the sea round a floating body or a player on any tick since the last `Mark` was at
    /// least `min` px: a guard script's proof that a switched-off bound lets pillars grow again.
    WaterAboveSeaPeakAtLeast { min: u64 },
    // ---- Spike 1 M3 run 6b: a guest watching the harbour boat, and the soak's counts (`harbour_checks.rs`) ----
    /// Guest `client`'s window draws player 0 (standing aboard the first ship for 10+ ticks, on the server) with their
    /// feet at most `max_px` from the deck of ITS OWN drawn copy of that ship, on every such tick since the last
    /// `Mark` (and draws them aboard on all of them). Fails if no tick was measured.
    GuestFeetOnDeck { client: u32, max_px: f64 },
    /// Of the ticks since the last `Mark` that player 0 stood aboard (10+ ticks), the share in which guest `client`'s
    /// copy of player 0 says aboard too, percent.
    SeesAboard { client: u32, min_pct: f64 },
    /// On every tick since the last `Mark`, guest `client`'s room water per room in the first ship equals the host's
    /// from that tick or at most `max_ticks` before (D6: room water news goes out at most every 4 ticks a ship).
    /// Fails if the host had no room water at all since the mark.
    SeesRoomWaterWithin { client: u32, max_ticks: usize },
    /// The most bodies the floating pass looked at (in water) on one tick since the last `Mark`: a count that repeats
    /// exactly run to run (the soak's cost gate; its line also prints the floating work's µs, not gated).
    FloatingBodies { min: usize, max: usize },
    /// Room openings flooding looked at since the last `Mark`, all ships, added up over the ticks (the soak's cost
    /// gate; its line also prints the most in one tick).
    OpeningsChecked { min: u64, max: u64 },
    /// The most water in all rooms of the scenario's ship number `ship` (0 = the first, as listed) on any tick since
    /// the last `Mark`: `ShipRoomWaterPeak(ship: 1, max: 0)` = the harbour's sealed boat stayed dry.
    ShipRoomWaterPeak { ship: usize, max: u32 },
    /// The scenario's first ship has gone down and stays down NOW: it rests on the ground (a hull pixel within 2 px
    /// above solid world ground), its rooms hold at least `min_flooded_pct` of their size in water, and it moved less
    /// than 1 px and 1° over the last `still_ticks` ticks since the last `Mark`. Beside `ShipSunk` (whose meaning is
    /// kept: its highest pixel under the waterline): a holed boat resting bow-down on the harbour floor with a dry
    /// sealed hold keeping its stern out of the water has gone down too. Example:
    /// `WaitUntil(ShipWrecked(min_flooded_pct: 50, still_ticks: 120), 3600)`.
    ShipWrecked {
        min_flooded_pct: f64,
        still_ticks: usize,
    },
    // ---- Crumbs rumble (idea I-0162; `crumb_checks.rs`) ----
    /// Crumb moves the crumbs rumble made since the start (one per crumb per shake; the server's count), and with
    /// `strays: true` instead the mining points it was handed for players who weren't mining (always 0).
    CrumbsRumbled {
        min: u64,
        max: u64,
        #[serde(default)]
        strays: bool,
    },
    /// Fix run 11 (G, Hearty's call 22 Dec: "a is fine"): the scenario's first ship hangs AWASH now: at least
    /// `min_under_pct` of it under water (its own floating reading), its rooms at least `min_flooded_pct` full (all
    /// added up) and it moved less than 1 px and 1° over the last `still_ticks` ticks since the last `Mark`. A holed
    /// boat held up bow-down by the air in a sealed hold has gone down, whether or not it touches the bottom.
    /// `ShipSunk` keeps its meaning and the physics doesn't change. Example:
    /// `WaitUntil(ShipAwash(min_under_pct: 99, min_flooded_pct: 50, still_ticks: 120), 3600)`.
    ShipAwash {
        min_under_pct: f64,
        min_flooded_pct: f64,
        still_ticks: usize,
    },
    // ---- Gravity everywhere S2 (the water surface; `water_checks.rs`) ----
    /// How far (px, along the surface) a VISIBLE ripple (a spring at least 1 px high or low) got from where the first
    /// ripple since the last `Mark` started (the middle of its first springs), on the server. Ripples run √g as fast:
    /// `RippleReach(min_px: 0, max_px: 20)` 20 ticks after a jump-in on the Moon.
    RippleReach { min_px: i64, max_px: i64 },
    /// Guest `client`'s springs equal the server's AT THE TICK THEY HAD STEPPED TO, on every tick since the last
    /// `Mark` that could be compared (`WavesMatch` compares the same moment, which a guest, a tick or two behind,
    /// never matches mid-ripple). Fails if nothing was compared. Exact for the host's window (`client: 0`); a guest's
    /// world lags the host's near the player, so its springs drift a little anyway (looks only): use `WaveGravity`.
    WavesMatchLate { client: u32 },
    /// Window `client` stepped its springs at the same gravity as the server's, at the tick they had stepped to, on
    /// every tick since the last `Mark` that could be compared (the `Waves` message carries it). Fails if nothing was
    /// compared.
    WaveGravity { client: u32 },
    /// Gravity everywhere S1 (G-0049): how long one bob of `body` takes, seconds, since the last `Mark`: the time
    /// between its turning points (its middle's y going down, then up; a turn counts only once it has come back
    /// 0.25 px, so a pixel of wave noise isn't a bob), × 2. Fails with fewer than two turns (no bob at all: the Moon's
    /// boat before S1). Real physics: the period grows with 1/√g (Moon 2.5× Earth's). Example:
    /// `BobPeriod(body: Ship, min_s: 2.5, max_s: 4.0)`.
    BobPeriod {
        body: floating_checks::FloatBody,
        min_s: f64,
        max_s: f64,
    },
    // ---- Plan G-0045 slice 2 (one kind of body): rooms by shape for ANY body (`body_checks.rs`). `body` = `Ship` or
    //      `Piece(n)` (the scenario's loose piece n); the `Peak` ones sample Piece(0..3) every tick. ----
    /// How many rooms (with pixels) `body` has now. A sealed raft: `BodyRooms(body: Piece(0), min: 1, max: 1)`.
    BodyRooms {
        body: floating_checks::FloatBody,
        min: u16,
        max: u16,
    },
    /// Water pixels in all of `body`'s rooms now.
    BodyRoomWater {
        body: floating_checks::FloatBody,
        min: u32,
        max: u32,
    },
    /// The most water pixels in all of `body`'s rooms on any tick since the last `Mark` (a sealed raft: 0..0).
    BodyRoomWaterPeak {
        body: floating_checks::FloatBody,
        min: u32,
        max: u32,
    },
    /// The most of `body` under water on any tick since the last `Mark`, percent (an unsinkable raft: ≤ 90).
    BodySubmergedPeak {
        body: floating_checks::FloatBody,
        min_pct: f64,
        max_pct: f64,
    },
    /// How many bodies (ships and others) have rooms now.
    BodiesWithRooms { min: usize, max: usize },
    /// Bodies the room finder has pre-checked since the start (exact run to run).
    RoomPrechecks { min: u64, max: u64 },
    /// Room builds since the start, and never more than `per_tick_max` in one tick (the queue's promise).
    RoomBuilds {
        min: u64,
        max: u64,
        per_tick_max: u32,
    },
    /// Pockets the room finder left as no room since the start (sand, gravel, rock or another body inside).
    RoomsRefused { min: u64, max: u64 },
    /// `body`'s roll now, degrees (clockwise +, −180..180): a holed raft lists toward the hole.
    BodyTilt {
        body: floating_checks::FloatBody,
        min: f64,
        max: f64,
    },
    /// `body` is (or isn't) sunk now (`floating/sinking.rs`'s word, as `ShipSunk` for a ship).
    BodySunk {
        body: floating_checks::FloatBody,
        sunk: bool,
    },
    /// `body` is (true) or isn't (false: settled back into blocks, or never made) a body now.
    BodyIsPiece {
        body: floating_checks::FloatBody,
        piece: bool,
    },
    /// Bodies that settled into blocks with their room water since the start (`bodies.wet_settle`).
    WetSettled { min: u64, max: u64 },
    /// World water pixels that became room water when the room finder found a room round them, since the start
    /// (the matter-inside rule: a flooded chunk that breaks off keeps its water).
    RoomWaterIn { min: u64, max: u64 },
}

/// Which pixels a count looks for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub enum Pixels {
    /// Anything you can't walk through (not air, not water).
    Solid,
    /// Loose crumbs, of any material.
    Loose,
    /// One material by name, crumbs of it included: `Material("sand")`, `Material("water")`.
    Material(String),
    /// One material by name, NOT counting loose crumbs of it: `Firm("dirt")` (e.g. a block that crumbs packed into).
    Firm(String),
}

/// What a position in a check is measured from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum At {
    /// The player's centre (moves with the player).
    #[default]
    Player,
    /// The scenario's start corner (fixed; where structures are measured from).
    Start,
}

/// Read a script from its text.
pub fn parse(text: &str) -> Result<Script, String> {
    ron::from_str(text).map_err(|e| format!("script couldn't be read: {e}"))
}

/// Load `scripts/<name>.ron` (or a path ending in `.ron`).
pub fn load(dir: &Path, name: &str) -> Result<Script, String> {
    let path = if name.ends_with(".ron") {
        PathBuf::from(name)
    } else {
        dir.join(format!("{name}.ron"))
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("no script '{name}' ({}: {e})", path.display()))?;
    parse(&text).map_err(|e| format!("{name}: {e}"))
}

/// The plain name a script's report and screenshots are saved under (E-0073): a script given as a path
/// (`scripts/dig-hole.ron`, `C:\Users\example\probe.ron`) becomes its file name without `.ron` (`dig-hole`), and any
/// character Windows can't put in a file name becomes `-`. WHY: the report used to be saved as
/// `target/agent/reports/<name>.window.ron` with the name as typed, so `--script scripts/x.ron` asked for a
/// `reports/scripts/` folder that was never made, and every such run ended "couldn't save the report: os error 3".
pub fn report_name(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = file.strip_suffix(".ron").unwrap_or(file);
    let safe: String = (stem.chars())
        .map(|c| if "<>:\"|?*".contains(c) { '-' } else { c })
        .collect();
    if safe.is_empty() {
        "script".to_string()
    } else {
        safe
    }
}

/// Names of every script in `dir`, alphabetical.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    e.file_name()
                        .to_str()
                        .and_then(|n| n.strip_suffix(".ron"))
                        .map(String::from)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Start the session a script asks for. A missing scenario is an error here (the game would quietly fall back
/// to the default, but a test must not test the wrong world).
///
/// Scripts start with F5 "break off at load" OFF (M4 slice 2): blocks the planet was generated unsupported (in
/// caves) wait until something changes next to them, instead of collapsing in the first ticks. WHY: two of those
/// collapses start cave sandfalls near the start that run for ~25 s, which broke every script's "everything has
/// settled" and cost checks. A script can switch it back on with `Debug(BreakOffAtLoad(true))` as its first step.
pub fn start_session(script: &Script, scenario_dir: &Path) -> Result<Session, String> {
    let (mut session, problem) = Session::start(scenario_dir.to_path_buf(), &script.scenario);
    if let Some(p) = problem {
        return Err(p);
    }
    // Report key (G-0026 step 2): a script may start from a save instead. WHY before the debug below: loading puts a
    // fresh link in place, so a command sent before it would be lost.
    if let Some(path) = &script.start_save {
        replay_steps::load_start_save(&mut session, path)?;
    }
    session.debug(DebugCmd::BreakOffAtLoad(false));
    Ok(session)
}

// ------------------------------------------------------------------------------------------------------------
// Running a script
// ------------------------------------------------------------------------------------------------------------

/// What one call to [`Runner::advance`] did.
#[derive(Clone, Debug, PartialEq)]
pub enum Advance {
    /// One tick ran.
    Ticked,
    /// The script wants a picture of the screen NOW (before the next tick). Headless runs ignore it.
    Screenshot(String),
    /// The script has finished.
    Done,
}

/// Where the script is pointing.
#[derive(Clone, Copy, Debug)]
enum Aim {
    FromPlayer(f64, f64),
    World(f64, f64),
    FromStart(f64, f64),
}

/// What one client is holding and pointing at: the buttons, the aim, the block to place, and the tools chosen with
/// `PlaceTool(...)` / `RemoveTool(...)` (like the F5 "Tools" tab).
#[derive(Clone, Debug)]
struct Controls {
    held: Vec<Key>,
    aim: Aim,
    material: u8,
    place_tool: PlaceTool,
    remove_tool: RemoveTool,
    /// M5: keys or mouse (`ShipControls(...)`).
    ship_controls: sa_net::ShipControls,
}

impl Default for Controls {
    fn default() -> Controls {
        Controls {
            held: Vec::new(),
            aim: Aim::FromPlayer(0.0, 0.0),
            material: PLACEABLE[0] as u8,
            place_tool: PlaceTool::default(),
            remove_tool: RemoveTool::default(),
            ship_controls: sa_net::ShipControls::default(),
        }
    }
}

/// The player and world at a `Mark`, and the highest the player has been since (for `Peak`).
#[derive(Clone, Debug)]
struct Mark {
    name: String,
    x: f64,
    y: f64,
    world: u64,
    /// The smallest y (highest point; y grows downward) the player's box has had since this mark.
    top_y: f64,
    /// Every material's total, world + pieces (for `PixelsConserved`), and the pieces made so far (`BrokenOff`).
    totals: [u64; 64],
    broken_off: u64,
    /// The particles' and the pieces' slice 3–4 counters at the mark (the checks count from here).
    particles: sa_server::ParticleStats,
    crumble: sa_server::CrumbleStats,
    /// M5: where the ship was and where its crate sat in it (`ship_checks.rs`).
    ship: ship_checks::ShipMark,
    /// Spike 1 M1: the flown ship's laps so far (`space_checks.rs`).
    space: space_checks::SpaceMark,
    /// Spike 1 M3: player 0's feet on the first ship at the mark, and every tick's sample since (`floating_checks.rs`).
    floating: floating_checks::FloatMark,
    /// Spike 1 M3 run 6b: a guest's view of player 0 aboard, the floating counts (`harbour_checks.rs`).
    harbour: harbour_checks::HarbourMark,
    /// Plan G-0045 slice 2: every tick's room water and depth of the first four loose pieces (`body_checks.rs`).
    bodies: body_checks::BodyMark,
}

/// A labelled snapshot for the report.
#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub label: String,
    pub tick: u64,
    pub x: f64,
    pub y: f64,
    pub on_ground: bool,
}

/// What the agent window should show, as set by the script's `SupportView` / `Colliders` steps. Headless runs ignore
/// it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    /// The F6 support view is on.
    pub support_view: bool,
    /// The F5 Crumble tab's collider debug drawing is on (M4 slice 2).
    pub colliders: bool,
    /// Flight track (G-0027 B): wheel notches the script turned (`Zoom(n)`) that the window hasn't used yet.
    pub zoom_notches: i32,
    /// Flight track (G-0027 B): the zoom the window drew last frame (None headless), for `DrawnZoom`.
    pub drawn_zoom: Option<f64>,
    /// Report key run 2: the "What happened?" box's words to show (`ReportBox`), and the folder name of the last
    /// `FileReport` (the window shows "Report saved: <folder>").
    pub report_box: Option<String>,
    pub report_saved: Option<String>,
    /// Scenario menu (G-0029): `Menu(...)` commands the window hasn't carried out yet ("open", "type sand"…).
    pub menu: Vec<String>,
    /// Fix run 10c: the newest view (zoom, free camera) a replay reached that the window hasn't applied yet.
    pub replay_view: Option<sa_client::view_events::ViewEvent>,
}

/// Plays a script against a session, one tick at a time. Keeps the log, the check results and tick timings.
pub struct Runner {
    script: Script,
    next: usize,
    /// Ticks left in the current `Wait` / `WatchStill`.
    ticks_left: u32,
    /// Fix run 10b (E-0061): a `Tap(key)` waiting for its tick (that tick runs as a press frame and a release frame).
    tap: Option<Key>,
    /// Height range seen during a `WatchStill`: (lowest y, highest y, tolerance).
    watching: Option<(f64, f64, f64)>,
    /// What each client is holding and pointing at (index = client; 0 = the host's own player), and which client
    /// the script's `Hold`/`Aim`/`Select`… steps drive now (`As(n)`, M7).
    ctl: Vec<Controls>,
    driving: usize,
    /// M7 two-client mode: the guests, joined to this session through renet's in-memory pair (`net.rs`).
    guests: net::Guests,
    /// A `WaitUntilAgree` in progress: the tick count when it started.
    agree_from: Option<u64>,
    /// A `WaitUntil` in progress, and what each finished one waited for and how long it took (`wait_until.rs`).
    until: Option<wait_until::Until>,
    waited: Vec<String>,
    mark: Option<Mark>,
    pub log: Vec<String>,
    pub failures: Vec<String>,
    pub checks_passed: u32,
    pub ticks: u64,
    tick_times: Vec<Duration>,
    /// The host's own part of each tick (M7 step D, `TickBudget`): its server and outboxes, not the guests' work.
    host_tick_times: Vec<Duration>,
    /// The sand simulation's time per tick (µs) and the most chunks it had awake.
    sim_times: Vec<u64>,
    max_active_chunks: usize,
    /// Chunk steps (chunks simulated, added up over the ticks): in the whole run, and since the latest `Mark`.
    chunk_steps: u64,
    chunk_steps_since_mark: u64,
    /// The support check (M4): its time per tick (µs); block visits in the whole run and since the latest `Mark`;
    /// full sweeps likewise; and the server's sweep counter after the last tick (to see how many each tick ran).
    support_times: Vec<u64>,
    support_visits: u64,
    support_visits_since_mark: u64,
    full_sweeps: u64,
    full_sweeps_since_mark: u64,
    sweeps_seen: u64,
    /// Falling pieces (M4 slice 2): ticks the player's box overlapped a piece since the latest `Mark`; the pieces'
    /// time per tick (µs: physics step + footprints + break-off) and the physics step alone; the most pieces at once;
    /// and the bytes the piece messages would take.
    in_piece_ticks_since_mark: u64,
    /// The server's count of players moved out of pieces, after the last tick.
    players_moved_seen: u64,
    crumble_times: Vec<u64>,
    physics_times: Vec<u64>,
    max_pieces: usize,
    piece_bytes: u64,
    /// M7: bytes sent to each client every tick (index = client: 0 = this session's own player), so `BytesPerSecond`
    /// can look at any 60 ticks since a `Mark`; the outboxes' time per tick; per client, the longest any chunk had
    /// waited, by its distance in chunks from that player, since the latest `Mark` (`NearChunksFresh`); and how many
    /// ticks each `WaitUntilAgree` took.
    net_bytes: Vec<Vec<u64>>,
    net_times: Vec<u64>,
    chunk_waits: Vec<Vec<u64>>,
    piece_waits: Vec<Vec<u64>>,
    agree_ticks: Vec<u64>,
    /// The tick count (`self.ticks`) at the latest `Mark`.
    mark_tick: u64,
    /// Per client: the most flying particles it drew at once since the latest `Mark` (`SeesParticles`).
    particles_seen: Vec<usize>,
    /// The most `ParticleFrame` bytes in one tick (M4 slices 3–4; for M7's budget).
    particle_bytes_max: usize,
    /// Pieces settled so far, and the slowest whole tick in which one settled (µs): the report's "settle tick max".
    settled_seen: u64,
    settle_tick_max_us: u64,
    /// The start corner (for `AimStart` and `from: Start`), read when the script starts.
    origin: (i64, i64),
    pub snapshots: Vec<Snapshot>,
    /// What the agent window should show (F6 support view, F5 panel).
    pub view: ViewState,
    /// This run's saves (M6, `saves.rs`): its own folder under `target/`, what it saved, the last save's report.
    saves: saves::Saves,
    /// Spike 1 M0: nothing made or lost, watched on every tick (`conservation_checks.rs`), and whether the end-of-script
    /// verdict has been written.
    watch: conservation_checks::Watch,
    watch_done: bool,
    /// Spike 1 M2: what the water did since the last `Mark` (`water_checks.rs`), and over the whole run (the PASS
    /// line's water part).
    water: water_checks::WaterWatch,
    water_run: water_checks::WaterWatch,
    /// Report key (G-0026 step 2): a `Replay` step in progress (`replay_steps.rs`).
    replaying: Option<replay_steps::ReplayRun>,
    /// Report key (G-0026 step 3): the detectors and the gameplay log, run on every tick of every script
    /// (`sa_client`'s `detectors.rs` and `flight_log.rs`, the same code the game uses); the suspicious events and the
    /// ticks inside solid ground at the latest `Mark` (`Suspicious` and `NeverInsideSolid` count from there); and the
    /// recorder's settings for `Record(true)`.
    detectors: sa_client::detectors::Detectors,
    flight: sa_client::flight_log::FlightLog,
    suspicious_at_mark: usize,
    inside_solid_since_mark: u64,
    /// Fix run 3 (E-0010): the deepest a piece reached into player 0's box since the latest `Mark` (`PieceDepthPeak`).
    piece_depth_since_mark: u8,
    recorder_settings: sa_client::recorder::RecorderSettings,
    /// Report key run 2: the last `FileReport`'s folder (`ReportWritten` checks it).
    last_report: Option<PathBuf>,
    /// Spike 1 M3 run 5b: every tick's split by part (`tick_costs.rs`; `--replay` and `--cost` print it).
    costs: tick_costs::CostLog,
}

impl Runner {
    pub fn new(script: Script) -> Runner {
        let clients = script.clients.clamp(1, net::MOST_CLIENTS) as usize;
        Runner {
            script,
            next: 0,
            ticks_left: 0,
            tap: None,
            watching: None,
            ctl: vec![Controls::default(); clients],
            driving: 0,
            guests: net::Guests::new(clients - 1),
            agree_from: None,
            until: None,
            waited: Vec::new(),
            mark: None,
            log: Vec::new(),
            failures: Vec::new(),
            checks_passed: 0,
            ticks: 0,
            tick_times: Vec::new(),
            host_tick_times: Vec::new(),
            sim_times: Vec::new(),
            max_active_chunks: 0,
            chunk_steps: 0,
            chunk_steps_since_mark: 0,
            support_times: Vec::new(),
            support_visits: 0,
            support_visits_since_mark: 0,
            full_sweeps: 0,
            full_sweeps_since_mark: 0,
            sweeps_seen: 0,
            in_piece_ticks_since_mark: 0,
            players_moved_seen: 0,
            crumble_times: Vec::new(),
            physics_times: Vec::new(),
            max_pieces: 0,
            piece_bytes: 0,
            net_bytes: vec![Vec::new(); clients],
            net_times: Vec::new(),
            chunk_waits: vec![Vec::new(); clients],
            piece_waits: vec![Vec::new(); clients],
            agree_ticks: Vec::new(),
            mark_tick: 0,
            particles_seen: vec![0; clients],
            particle_bytes_max: 0,
            settled_seen: 0,
            settle_tick_max_us: 0,
            origin: (0, 0),
            snapshots: Vec::new(),
            view: ViewState::default(),
            saves: saves::Saves::new(),
            watch: conservation_checks::Watch::default(),
            watch_done: false,
            water: water_checks::WaterWatch::default(),
            water_run: water_checks::WaterWatch::default(),
            replaying: None,
            detectors: Default::default(),
            flight: Default::default(),
            suspicious_at_mark: 0,
            inside_solid_since_mark: 0,
            piece_depth_since_mark: 0,
            recorder_settings: Default::default(),
            last_report: None,
            costs: Default::default(),
        }
    }

    pub fn script(&self) -> &Script {
        &self.script
    }

    /// Report key (step 3): the detectors' thresholds and the gameplay log's length (the agent window passes the
    /// Developer settings; headless runs use the defaults).
    pub fn set_watch_settings(
        &mut self,
        detectors: sa_client::detectors::DetectorSettings,
        flight: sa_client::flight_log::FlightLogSettings,
    ) {
        self.detectors.settings = detectors;
        self.flight.settings = flight;
    }

    /// Report key: how long a `Record(true)` recording may get (`dev.recorder_max_minutes` in the agent window).
    pub fn set_recorder_settings(&mut self, settings: sa_client::recorder::RecorderSettings) {
        self.recorder_settings = settings;
    }

    /// Report key (step 3): the gameplay log so far (`--record` writes it beside the recording).
    pub fn flight_log(&self) -> &sa_client::flight_log::FlightLog {
        &self.flight
    }

    /// Is a `Replay` step playing now (report key)? The agent window takes a picture every few seconds of it.
    pub fn replaying(&self) -> bool {
        self.replaying.is_some()
    }

    /// Move the script forward: do instant steps until one needs a tick (run it), a picture, or the end.
    pub fn advance(&mut self, s: &mut Session) -> Advance {
        if self.mark.is_none() {
            self.origin = s.origin_px();
            self.sweeps_seen = s.support_stats().full_sweeps;
            let late: Vec<u32> = (self.script.steps.iter())
                .filter_map(|st| match st {
                    Step::Join(n) => Some(*n),
                    _ => None,
                })
                .collect();
            // Two-client mode: host, and every guest the script doesn't `Join` later joins now.
            if let Err(e) = self.guests.start(s, &late) {
                self.fail(e);
            }
            self.mark = Some(mark_now(s, "start"));
            if let Some(path) = &self.script.start_save {
                let line = format!("started from save '{path}' at tick {}", s.tick_count());
                self.log.push(line); // report key (G-0026 step 2)
            }
        }
        loop {
            if self.replaying.is_some() {
                if let Some(a) = self.replay_tick(s) {
                    return a;
                }
                continue;
            }
            if self.ticks_left > 0 {
                self.tick(s);
                if self.agree_from.is_some() {
                    self.watch_agreement(s);
                }
                self.watch_until(s);
                return Advance::Ticked;
            }
            self.end_wait_until(s);
            if let Some(from) = self.agree_from.take() {
                let ticks = self.ticks - from;
                self.fail(format!(
                    "WaitUntilAgree: the clients still differ after {ticks} ticks: {}",
                    self.guests.differences(s).join("; ")
                ));
            }
            if let Some((lo, hi, tol)) = self.watching.take() {
                self.check_result(
                    hi - lo <= tol,
                    format!(
                        "WatchStill: height varied {:.2} px (allowed {tol})",
                        hi - lo
                    ),
                );
            }
            let Some(step) = self.script.steps.get(self.next).cloned() else {
                self.finish_watch(s);
                return Advance::Done;
            };
            self.next += 1;
            if let Some(shot) = self.do_step(step, s) {
                return Advance::Screenshot(shot);
            }
        }
    }

    /// Run the whole script without a window (screenshots are only noted).
    pub fn run_to_end(&mut self, s: &mut Session) {
        while self.advance(s) != Advance::Done {}
    }

    /// Start a `Replay` (`exact`) or `ReplayInputs` step (report key; fix run 1): the replay's session replaces the
    /// script's, with its own "nothing made or lost" ledger and fresh detectors.
    fn start_replay(&mut self, s: &mut Session, what: &str, exact: bool) {
        let step = if exact { "Replay" } else { "ReplayInputs" };
        match replay_steps::start(what, exact, s, self.saves.outbox()) {
            Ok(run) => {
                self.log.push(format!(
                    "replaying '{what}' ({step}): {} ticks from tick {}",
                    run.replay.recording().ticks,
                    s.tick_count()
                ));
                let window_mode = self.watch.window_mode;
                self.watch = conservation_checks::Watch::default(); // a new session: its own ledger from here
                self.watch.window_mode = window_mode;
                self.detectors.forget(); // a new session: the tick before the replay isn't its tick before
                self.replaying = Some(run);
            }
            Err(e) => self.fail(format!("{step}('{what}'): {e}")),
        }
    }

    /// One tick of a `Replay` step in progress (report key): `Some(Ticked)` after a tick; None once it has ended (its
    /// verdict recorded as a check) or failed, so the script carries on with its next step.
    fn replay_tick(&mut self, s: &mut Session) -> Option<Advance> {
        let run = self.replaying.as_mut()?;
        match run.replay.step(s) {
            Ok(true) => {
                if let Some(v) = run.replay.take_view() {
                    self.view.replay_view = Some(v); // fix run 10c: the agent window applies it
                }
                self.ticks += 1;
                self.costs.push(s.tick_cost(), &s.sim_stats()); // run 5b: where the replayed tick's time went
                self.watch.observe(s, self.ticks); // nothing made or lost, as on every scripted tick
                self.watch_player(s, None); // the detectors look at replayed ticks too
                if let Some(mark) = self.mark.as_mut() {
                    // Fix run 10a: the floating checks' peaks (`WaterAboveSeaPeak`, `DeckWaterPeak`, ...) see
                    // replayed ticks too, so a report's script can check them.
                    floating_checks::observe(&mut mark.floating, s, false);
                    body_checks::observe(&mut mark.bodies, s); // plan G-0045 slice 2
                }
                Some(Advance::Ticked)
            }
            Ok(false) => {
                let (ok, line) = run.verdict(s);
                self.replaying = None;
                self.check_result(ok, line);
                // Fix run 10c (E-0062): what the gameplay log saw while replaying (`--replay` prints the log), e.g. how
                // often support's sky band was rebuilt.
                let ev = self.flight.events();
                let rebuilt = (ev.iter())
                    .filter(|e| e.what.starts_with("support rebuilt"))
                    .count();
                self.log.push(format!(
                    "flight log after the replay: {} events, support rebuilt {rebuilt} times; most: {}",
                    ev.len(),
                    most_common_events(ev)
                ));
                None
            }
            Err(e) => {
                let what = run.what.clone();
                self.replaying = None;
                self.fail(format!("Replay('{what}'): {e}"));
                None
            }
        }
    }

    /// Running in an agent window (Spike 1 M0): the slow full pixel count of the "nothing made or lost" watch runs
    /// only at the end, so it doesn't spoil the speed log (`conservation_checks.rs`). Headless runs keep it every 120
    /// ticks.
    pub fn set_window_mode(&mut self, on: bool) {
        self.watch.window_mode = on;
    }

    /// Scenario menu (G-0029): the agent window loaded another scenario under the script (a `Menu("enter")` step).
    /// Like a `Replay`, that's a new world: the "nothing made or lost" ledger and the detectors start again from it,
    /// so the old world's totals aren't compared with the new one's.
    pub fn world_replaced(&mut self) {
        let window_mode = self.watch.window_mode;
        self.watch = conservation_checks::Watch::default();
        self.watch.window_mode = window_mode;
        self.detectors.forget();
        self.log.push(format!(
            "tick {}: the window loaded another scenario (scenario menu)",
            self.ticks
        ));
    }

    /// The end of the script (Spike 1 M0): one last full scan of the running counts, then a `Conservation` failure
    /// if any total broke on any tick or any running count was wrong. Every script gets this check (P-0016).
    fn finish_watch(&mut self, s: &Session) {
        if std::mem::replace(&mut self.watch_done, true) {
            return;
        }
        self.watch.full_scan(s, self.ticks);
        if let Some(problem) = self.watch.final_problem() {
            self.fail(problem);
        }
    }

    /// Carry out one step. Returns a screenshot label if the step asks for one.
    fn do_step(&mut self, step: Step, s: &mut Session) -> Option<String> {
        let c = self.driving;
        match step {
            Step::Wait(n) => self.ticks_left = n,
            Step::Hold(k) => {
                if !self.ctl[c].held.contains(&k) {
                    self.ctl[c].held.push(k);
                }
            }
            Step::Release(k) => self.ctl[c].held.retain(|h| *h != k),
            Step::Aim(dx, dy) => self.ctl[c].aim = Aim::FromPlayer(dx, dy),
            Step::AimWorld(x, y) => self.ctl[c].aim = Aim::World(x, y),
            Step::AimStart(dx, dy) => self.ctl[c].aim = Aim::FromStart(dx, dy),
            Step::Select(name) => match PLACEABLE.iter().find(|m| m.name() == name) {
                Some(m) => self.ctl[c].material = *m as u8,
                None => self.fail(format!("Select: '{name}' isn't a placeable block")),
            },
            Step::PlaceTool(tool) => self.ctl[c].place_tool = tool,
            Step::RemoveTool(tool) => self.ctl[c].remove_tool = tool,
            Step::Debug(cmd) => s.debug(cmd), // applies on the next tick, like the F5 panel
            Step::Mark(name) => {
                self.mark = Some(mark_now(s, &name));
                self.chunk_steps_since_mark = 0;
                self.support_visits_since_mark = 0;
                self.full_sweeps_since_mark = 0;
                self.in_piece_ticks_since_mark = 0;
                self.mark_tick = self.ticks;
                self.chunk_waits.iter_mut().for_each(Vec::clear);
                self.piece_waits.iter_mut().for_each(Vec::clear);
                self.particles_seen.iter_mut().for_each(|n| *n = 0);
                self.water = water_checks::WaterWatch::default(); // Spike 1 M2
                self.suspicious_at_mark = self.detectors.events.len(); // report key (step 3)
                self.inside_solid_since_mark = 0;
                self.piece_depth_since_mark = 0;
            }
            Step::Check(c) => self.check(&c, s),
            Step::WatchStill { ticks, tolerance } => {
                let y = s.me().y;
                self.watching = Some((y, y, tolerance));
                self.ticks_left = ticks;
            }
            Step::Report(label) => {
                let me = s.me();
                self.snapshots.push(Snapshot {
                    label,
                    tick: s.tick_count(),
                    x: me.x,
                    y: me.y,
                    on_ground: me.on_ground,
                });
            }
            Step::Screenshot(label) => {
                self.log
                    .push(format!("tick {}: screenshot '{label}'", s.tick_count()));
                return Some(label);
            }
            Step::SupportView(on) => self.view.support_view = on,
            Step::Colliders(on) => self.view.colliders = on,
            Step::Save(name) => match self.saves.save(s, &name) {
                Ok(line) => self.log.push(line),
                Err(e) => self.fail(format!("Save('{name}'): {e}")),
            },
            Step::Load(name) => match self.saves.load(s, &name) {
                Ok(line) => self.log.push(line),
                Err(e) => self.fail(format!("Load('{name}'): {e}")),
            },
            // Spike 1 M1 run 2 (C9): use an F5 preset from `presets/` (read only; scripts never write presets).
            Step::Preset(name) => match s.load_preset(&name) {
                Ok(warnings) => {
                    self.log.push(format!("preset '{name}' loaded"));
                    self.log.extend(warnings); // Spike 1 bridge (T3): numbers reset or held, if any
                }
                Err(e) => self.fail(format!("Preset('{name}'): {e}")),
            },
            Step::As(n) => match (n as usize) < self.ctl.len() {
                true => self.driving = n as usize,
                false => self.fail(format!(
                    "As({n}): this script has {} clients",
                    self.ctl.len()
                )),
            },
            Step::Join(n) => {
                if let Err(e) = self.guests.join(s, n) {
                    self.fail(e);
                }
            }
            Step::Leave(n) => {
                if let Err(e) = self.guests.leave(s, n) {
                    self.fail(e);
                }
            }
            Step::WaitUntilAgree(n) => {
                self.agree_from = Some(self.ticks);
                self.ticks_left = n;
                self.watch_agreement(s); // already agreeing: done at once
            }
            Step::WaitUntil(check, n) => self.start_wait_until(check, n, s),
            Step::LandParticles => {
                let n = s.land_all_particles();
                self.log
                    .push(format!("tick {}: landed {n} particles", s.tick_count()));
            }
            Step::ShipControls(how) => self.ctl[c].ship_controls = how, // M5
            // Report key (G-0026 step 2, `replay_steps.rs`).
            Step::Record(on) => {
                let settings = on.then_some(self.recorder_settings);
                if let Err(e) = s.set_recorder(settings) {
                    self.fail(format!("Record({on}): {e}"));
                }
            }
            Step::Replay(what) => self.start_replay(s, &what, true),
            Step::ReplayInputs(what) => self.start_replay(s, &what, false),
            Step::Zoom(n) => self.view.zoom_notches += n, // flight track (G-0027 B): the window turns the wheel
            // Report key run 2 (`report_steps.rs`).
            Step::ReportBox(words) => {
                self.log
                    .push(format!("tick {}: ReportBox({words:?})", s.tick_count()));
                self.view.report_box = Some(words);
            }
            Step::FileReport(words) => {
                self.view.report_box = None;
                let name = self.script.title.clone();
                let events = self.detectors.events.clone();
                match report_steps::file_report(&words, &name, s, &self.flight, &events) {
                    Ok(folder) => {
                        let shown = folder.file_name().map(|n| n.to_string_lossy().into_owned());
                        self.log.push(format!(
                            "tick {}: report written: {}",
                            s.tick_count(),
                            folder.display()
                        ));
                        self.view.report_saved = shown;
                        self.last_report = Some(folder);
                    }
                    Err(e) => self.fail(format!("FileReport: {e}")),
                }
            }
            Step::Menu(cmd) => self.view.menu.push(cmd), // scenario menu (G-0029): the window acts on it
            Step::Tap(k) if self.ctl.len() == 1 => {
                self.tap = Some(k);
                self.ticks_left = 1; // the tap's tick (see `tap_frames`)
            }
            Step::Tap(_) => self.fail("Tap: only in one-client scripts".into()),
        }
        None
    }

    /// During `WaitUntilAgree`: once every client equals the server, stop waiting and record how long it took.
    fn watch_agreement(&mut self, s: &Session) {
        let Some(from) = self.agree_from else {
            return;
        };
        if self.guests.differences(s).is_empty() {
            let ticks = self.ticks - from;
            self.agree_from = None;
            self.ticks_left = 0;
            self.agree_ticks.push(ticks);
            self.check_result(
                true,
                format!("WaitUntilAgree: every client equals the server after {ticks} ticks"),
            );
        }
    }

    /// Run one tick with each client's held buttons and aim, and time it. Two-client mode: the guests send their
    /// input, the host ticks and sends, the guests apply (`net.rs`).
    fn tick(&mut self, s: &mut Session) {
        let input = self.input_for(s.me());
        let moving = input.move_x != 0; // Spike 1 M3: a move key held for player 0 this tick (`FeetSlip`)
        let guest_inputs: Vec<PlayerInput> = (1..self.ctl.len())
            .map(|c| self.input_of(c, self.guests.me(c as u32)))
            .collect();
        let started = Instant::now();
        let host_time = match self.tap.take() {
            Some(k) => self.tap_frames(s, k, input),
            None => self.guests.tick(s, input, &guest_inputs),
        };
        self.tick_times.push(started.elapsed());
        self.host_tick_times.push(host_time);
        self.costs.push(s.tick_cost(), &s.sim_stats()); // run 5b: where this tick's time went
        let sim = s.sim_stats();
        self.sim_times.push(sim.step_us);
        self.max_active_chunks = self.max_active_chunks.max(sim.active_chunks);
        self.chunk_steps += sim.active_chunks as u64;
        self.chunk_steps_since_mark += sim.active_chunks as u64;
        self.count_support_work(s);
        let crumble = s.crumble_stats();
        self.crumble_times.push(crumble.step_us + crumble.break_us);
        self.physics_times.push(crumble.physics.step_us);
        self.max_pieces = self.max_pieces.max(crumble.pieces);
        self.piece_bytes += crumble.last_bytes as u64;
        self.count_net(s);
        self.watch.observe(s, self.ticks + 1); // Spike 1 M0: nothing made or lost, every tick
        let tick_us = self.tick_times.last().map(|d| d.as_micros() as u64);
        self.watch_player(s, tick_us); // report key: the detectors and the gameplay log, every tick
        self.water.observe(s); // Spike 1 M2: the water checks' numbers
        self.water_run.observe(s);
        let waves = self.guests.wave_views(s); // run 2: every window's waves
        self.water.observe_clients(&waves);
        self.water.observe_late(s, &waves); // gravity everywhere S2: RippleReach, WavesMatchLate
        let particles = s.particle_stats();
        self.particle_bytes_max = self.particle_bytes_max.max(particles.last_frame_bytes);
        if crumble.settled > self.settled_seen {
            let us = self.tick_times.last().map_or(0, |d| d.as_micros() as u64);
            self.settle_tick_max_us = self.settle_tick_max_us.max(us);
            self.settled_seen = crumble.settled;
        }
        // A player caught inside a piece is moved out by the server in the same tick, so also count those moves:
        // "never inside a piece" must mean never, not "moved out before anyone looked".
        let moved_out = crumble.players_moved > self.players_moved_seen;
        self.players_moved_seen = crumble.players_moved;
        if moved_out {
            self.log.push(format!(
                "tick {}: the player was inside a piece and was moved out",
                s.tick_count()
            ));
        }
        if moved_out || player_in_piece(s) {
            self.in_piece_ticks_since_mark += 1;
        }
        if let Some(mark) = self.mark.as_mut() {
            mark.top_y = mark.top_y.min(s.me().y);
            space_checks::observe(&mut mark.space, s); // run 2: the hottest the flown ship has been since the mark
            space_checks::observe_clients(&mut mark.space, s, &self.guests); // run 3: and as each client saw it
            floating_checks::observe(&mut mark.floating, s, moving); // Spike 1 M3: the feet on the deck this tick
            harbour_checks::observe(&mut mark.harbour, s, &self.guests); // run 6b: guests' view, floating counts
            body_checks::observe(&mut mark.bodies, s); // plan G-0045 slice 2: loose bodies' room water and depth
        }
        // Spike 1 M1 run 2: driftmail goes into this script's own outbox (cheap: set only when it changes).
        let outbox = self.saves.outbox();
        s.post_driftmail_to(Some(&outbox));
        self.ticks += 1;
        self.ticks_left -= 1;
        if let Some((lo, hi, _)) = self.watching.as_mut() {
            let y = s.me().y;
            *lo = lo.min(y);
            *hi = hi.max(y);
        }
    }

    /// Fix run 10b (E-0061): the `Tap(key)` tick as a fast screen sends it. Frame 1 (0.4 of a tick) has `key` down,
    /// frame 2 (the rest of the tick) has it up again; the second frame runs the tick through the session's own frame
    /// clock, so the press is latched exactly as in the game window. Returns the time taken. With the world's own
    /// thread (an agent window), the tick is waited for so the script sees it like any other tick.
    fn tap_frames(&mut self, s: &mut Session, key: Key, released: PlayerInput) -> Duration {
        self.ctl[0].held.push(key);
        let pressed = self.input_for(s.me());
        self.ctl[0].held.pop();
        let dt = sa_server::TICK_DT;
        let started = Instant::now();
        s.update(dt * 0.4, pressed);
        // WHY a hair over the rest of the tick: the two frames must add up to one whole tick on the session's clock;
        // the 1 µs left over would take ~16,000 taps to add up to an extra tick.
        let ran = s.update(dt * 0.6 + 1e-6, released);
        s.finish_ticks();
        if ran > 1 {
            self.fail(format!("Tap: {ran} ticks ran instead of 1"));
        }
        started.elapsed()
    }

    /// Report key (G-0026 step 3): after every tick (scripted or replayed), the detectors and the gameplay log look at
    /// player 0. A suspicious event goes into the script's log (and the PASS line's end); it fails a script only
    /// through the `Suspicious` and `NeverInsideSolid` checks.
    fn watch_player(&mut self, s: &mut Session, tick_us: Option<u64>) {
        let facts = sa_client::flight_log::facts(s);
        if facts.inside_solid && facts.riding.is_none() && facts.aboard.is_none() {
            self.inside_solid_since_mark += 1;
        }
        self.piece_depth_since_mark = self.piece_depth_since_mark.max(facts.piece_depth_px);
        self.flight.observe(s, &facts, tick_us);
        // Report key run 2: F5 changes, presets, saves and loads, in words (`session/log_notes.rs`).
        for (tick, what) in s.take_log_notes() {
            self.flight.note(tick, what);
        }
        for e in self.detectors.observe(&facts) {
            self.log
                .push(format!("tick {}: SUSPICIOUS {}", e.tick, e.text));
            self.flight.note(e.tick, format!("suspicious: {}", e.text));
        }
    }

    /// M7: the bytes each client was sent in the tick that just ran (every client's outbox lives on this session's
    /// server: client n is player n), the outboxes' time, and how long each client's waiting chunks have waited.
    fn count_net(&mut self, s: &Session) {
        self.net_times.push(s.net_us());
        for (client, most) in self.particles_seen.iter_mut().enumerate() {
            *most = (*most).max(self.guests.particles_drawn(s, client as u32));
        }
        let players = s.all_players();
        let size = s.world.size();
        for (client, list) in self.net_bytes.iter_mut().enumerate() {
            let id = client as u32;
            list.push(s.net_stats(id).map_or(0, |n| n.last_tick_bytes));
            let Some(me) = players.iter().find(|p| p.id == id) else {
                continue;
            };
            let at = sa_server::player_chunk(me, size);
            net::note_waits(
                &mut self.chunk_waits[client],
                at,
                s.net_chunk_waits(id),
                size,
            );
            net::note_waits(
                &mut self.piece_waits[client],
                at,
                s.net_piece_waits(id),
                size,
            );
        }
    }

    /// Add up the support check's work in the tick that just ran: its time, its block visits, and how many full
    /// sweeps it ran. WHY sweeps from the counter's change: the counter starts again from scratch when F5 "crumble"
    /// is switched off and on (the fresh count is itself one sweep).
    fn count_support_work(&mut self, s: &Session) {
        let st = s.support_stats();
        self.support_times.push(st.last_us);
        self.support_visits += st.last_visits;
        self.support_visits_since_mark += st.last_visits;
        let swept = if st.full_sweeps >= self.sweeps_seen {
            st.full_sweeps - self.sweeps_seen
        } else {
            st.full_sweeps
        };
        self.sweeps_seen = st.full_sweeps;
        self.full_sweeps += swept;
        self.full_sweeps_since_mark += swept;
    }

    /// The input a keyboard and mouse would send for what the script is holding and pointing at (the host's own
    /// player, client 0). (The agent window also uses it to draw the cursor where the script is pointing.)
    pub fn input_for(&self, me: PlayerState) -> PlayerInput {
        self.input_of(0, me)
    }

    /// The input client `c` sends, from what the script has it holding and pointing at.
    fn input_of(&self, c: usize, me: PlayerState) -> PlayerInput {
        let ctl = &self.ctl[c];
        let down = |k| ctl.held.contains(&k);
        let (aim_x, aim_y) = match ctl.aim {
            Aim::FromPlayer(dx, dy) => (
                me.x + PLAYER_W as f64 / 2.0 + dx,
                me.y + PLAYER_H as f64 / 2.0 + dy,
            ),
            Aim::World(x, y) => (x, y),
            Aim::FromStart(dx, dy) => (self.origin.0 as f64 + dx, self.origin.1 as f64 + dy),
        };
        // Background walls (G-0039): the place key's other jobs (setting `edit.right_click` in a window) are place
        // tools, held with their own script keys.
        let place_tool = if down(Key::MineBack) {
            PlaceTool::MineBack
        } else if down(Key::PlaceBack) {
            PlaceTool::PlaceBack
        } else {
            ctl.place_tool
        };
        PlayerInput {
            move_x: down(Key::Right) as i8 - down(Key::Left) as i8,
            jump: down(Key::Jump),
            aim_x,
            aim_y,
            dig: down(Key::Dig),
            place: down(Key::Place) || down(Key::MineBack) || down(Key::PlaceBack),
            place_material: ctl.material,
            place_tool,
            remove_tool: ctl.remove_tool,
            // M5: ships.
            interact: down(Key::Interact),
            thrust: down(Key::Thrust),
            tilt: down(Key::TiltRight) as i8 - down(Key::TiltLeft) as i8,
            ship_controls: ctl.ship_controls,
        }
    }

    /// Evaluate a check and record pass or fail.
    fn check(&mut self, c: &Check, s: &Session) {
        let (ok, what) = self.evaluate(c, s);
        self.check_result(ok, what);
    }

    /// Is check `c` true now, and the sentence saying what was found (for `Check` and `WaitUntil`).
    fn evaluate(&mut self, c: &Check, s: &Session) -> (bool, String) {
        let me = s.me();
        let mark = self
            .mark
            .clone()
            .expect("a mark is set before the first step");
        let width = s.world.size().width_px() as f64;
        let since = format!("since mark '{}'", mark.name);
        let (ok, what) = match c {
            Check::OnGround(want) => (
                me.on_ground == *want,
                format!("OnGround({want}): on_ground is {}", me.on_ground),
            ),
            Check::MovedX { min, max } => {
                let dx = shortest_dx(mark.x, me.x, width);
                (
                    (*min..=*max).contains(&dx),
                    format!("MovedX {min}..{max}: moved {dx:.1} px {since}"),
                )
            }
            Check::MovedY { min, max } => {
                let dy = me.y - mark.y;
                (
                    (*min..=*max).contains(&dy),
                    format!("MovedY {min}..{max}: moved {dy:.1} px {since}"),
                )
            }
            Check::Peak { min, max, from } => {
                let (up, what) = match from {
                    At::Player => (mark.y - mark.top_y, "above the mark"),
                    At::Start => (
                        self.origin.1 as f64 - (mark.top_y + PLAYER_H as f64),
                        "feet above the start corner",
                    ),
                };
                (
                    (*min..=*max).contains(&up),
                    format!("Peak {min}..{max}: highest {up:.1} px {what} {since}"),
                )
            }
            Check::WorldChanged => (
                s.world.fingerprint() != mark.world,
                format!("WorldChanged {since}"),
            ),
            Check::WorldUnchanged => (
                s.world.fingerprint() == mark.world,
                format!("WorldUnchanged {since}"),
            ),
            Check::ClientMatchesServer => (
                s.world.fingerprint() == s.server_fingerprint(),
                "ClientMatchesServer".to_string(),
            ),
            Check::SolidAround {
                dx,
                dy,
                radius,
                min,
                max,
            } => {
                let n = solid_around(s, me, *dx, *dy, *radius);
                (
                    (*min..=*max).contains(&n),
                    format!("SolidAround({dx}, {dy}, r {radius}) {min}..{max}: {n} solid pixels"),
                )
            }
            Check::CountAround {
                what,
                dx,
                dy,
                rx,
                ry,
                min,
                max,
                from,
            } => {
                let rect = self.rect(s, *from, (*dx, *dy), (*rx, *ry));
                let n = count_in(s, what, rect);
                (
                    (*min..=*max).contains(&n),
                    format!(
                        "CountAround({what:?} at {dx}, {dy} from {from:?}, ±{rx}×±{ry}) {min}..{max}: {n} pixels"
                    ),
                )
            }
            Check::Level {
                what,
                dx,
                dy,
                rx,
                ry,
                max_diff,
                from,
            } => {
                let rect = self.rect(s, *from, (*dx, *dy), (*rx, *ry));
                match surface_range(s, what, rect) {
                    Some((lo, hi, cols)) => (
                        hi - lo <= *max_diff,
                        format!(
                            "Level({what:?}) within {max_diff} px: tops from y {lo} to {hi} over {cols} columns"
                        ),
                    ),
                    None => (false, format!("Level({what:?}): none found")),
                }
            }
            Check::InsideSolid(want) => {
                let inside = s.world.any_solid(
                    me.x.floor() as i64,
                    me.y.floor() as i64,
                    me.x.floor() as i64 + PLAYER_W,
                    me.y.floor() as i64 + PLAYER_H,
                );
                (
                    inside == *want,
                    format!("InsideSolid({want}): inside is {inside}"),
                )
            }
            Check::ActiveChunks { min, max, within } => {
                let (ox, oy) = (self.origin.0.div_euclid(64), self.origin.1.div_euclid(64));
                let cols = s.world.size().chunks_x as i64;
                let n = s
                    .active_chunks()
                    .into_iter()
                    .filter(|&(cx, cy)| {
                        within.is_none_or(|(rx, ry)| {
                            let dx = (cx - ox).rem_euclid(cols);
                            dx.min(cols - dx) <= rx && (cy - oy).abs() <= ry
                        })
                    })
                    .count();
                let area = match within {
                    Some((rx, ry)) => format!(" within ±{rx}×±{ry} chunks of the start"),
                    None => String::new(),
                };
                (
                    (*min..=*max).contains(&n),
                    format!("ActiveChunks {min}..{max}: {n} chunks awake{area}"),
                )
            }
            Check::ChunkSteps { min, max } => {
                let n = self.chunk_steps_since_mark;
                (
                    (*min..=*max).contains(&n),
                    format!("ChunkSteps {min}..{max}: {n} chunk steps {since}"),
                )
            }
            Check::Unsupported {
                dx,
                dy,
                rx,
                ry,
                min,
                max,
                from,
            } => {
                let rect = self.rect(s, *from, (*dx, *dy), (*rx, *ry));
                let n = unsupported_in(s, rect);
                (
                    (*min..=*max).contains(&n),
                    format!(
                        "Unsupported(at {dx}, {dy} from {from:?}, ±{rx}×±{ry}) {min}..{max}: {n} unsupported blocks"
                    ),
                )
            }
            Check::SupportVisits { min, max } => {
                let n = self.support_visits_since_mark;
                (
                    (*min..=*max).contains(&n),
                    format!("SupportVisits {min}..{max}: {n} block visits {since}"),
                )
            }
            Check::FullSweeps { min, max } => {
                let n = self.full_sweeps_since_mark;
                (
                    (*min..=*max).contains(&n),
                    format!("FullSweeps {min}..{max}: {n} full sweeps {since}"),
                )
            }
            Check::ClientSupportMatches => client_support_matches(s),
            Check::Pieces { min, max } => {
                let n = s.server_pieces().len();
                (
                    (*min..=*max).contains(&n),
                    format!("Pieces {min}..{max}: {n} pieces"),
                )
            }
            Check::BrokenOff { min, max } => {
                let n = s.crumble_stats().broken_off - mark.broken_off;
                (
                    (*min..=*max).contains(&n),
                    format!("BrokenOff {min}..{max}: {n} pieces broke off {since}"),
                )
            }
            Check::PiecesIn {
                dx,
                dy,
                rx,
                ry,
                min,
                max,
                from,
            } => {
                let rect = self.rect(s, *from, (*dx, *dy), (*rx, *ry));
                let n = pieces_in(s, rect);
                (
                    (*min..=*max).contains(&n),
                    format!(
                        "PiecesIn(at {dx}, {dy} from {from:?}, ±{rx}×±{ry}) {min}..{max}: {n} pieces (rect x {}..{}, y {}..{})",
                        rect.0, rect.2, rect.1, rect.3
                    ),
                )
            }
            Check::PiecePixels { min, max } => {
                let n: usize = s.server_pieces().values().map(|p| p.bitmap.count()).sum();
                (
                    (*min..=*max).contains(&n),
                    format!("PiecePixels {min}..{max}: {n} pixels in pieces"),
                )
            }
            Check::PieceTilt { min, max } => {
                // Fold every angle to 0..45 degrees from the nearest quarter turn.
                let tilt = s
                    .server_pieces()
                    .values()
                    .map(|p| {
                        let d = p.pose.angle.to_degrees().rem_euclid(90.0);
                        d.min(90.0 - d)
                    })
                    .fold(0.0f64, f64::max);
                (
                    (*min..=*max).contains(&tilt),
                    format!(
                        "PieceTilt {min}..{max}: the most tilted piece is {tilt:.1} degrees off level"
                    ),
                )
            }
            Check::PiecesAwake { min, max } => {
                let n = s.crumble_stats().awake;
                (
                    (*min..=*max).contains(&n),
                    format!("PiecesAwake {min}..{max}: {n} pieces still moving"),
                )
            }
            Check::PixelsTotal { material, min, max } => match Material::from_name(material) {
                Some(m) => {
                    let n = s.material_totals()[m as usize];
                    (
                        (*min..=*max).contains(&n),
                        format!(
                            "PixelsTotal({material}) {min}..{max}: {n} pixels (world + pieces + particles)"
                        ),
                    )
                }
                None => (false, format!("PixelsTotal: no material '{material}'")),
            },
            Check::MaterialTotal => self.watch.material_total(), // Spike 1 M0 (`conservation_checks.rs`)
            Check::WaterTotal => self.watch.water_total(),
            Check::PixelsConserved => {
                // Air (material 0) isn't a pixel anyone made or lost: a piece breaking off turns world pixels into
                // air while its own bitmap holds them, so counting air failed any Mark taken before a break-off
                // (review V-0010, L2).
                let now = s.material_totals();
                let changed: Vec<String> = (1..64)
                    .filter(|&i| now[i] != mark.totals[i])
                    .map(|i| {
                        format!(
                            "{} {} → {}",
                            Material::from_u8(i as u8).name(),
                            mark.totals[i],
                            now[i]
                        )
                    })
                    .collect();
                (
                    changed.is_empty(),
                    if changed.is_empty() {
                        format!(
                            "PixelsConserved {since}: every material's total (world + pieces + particles) unchanged"
                        )
                    } else {
                        format!("PixelsConserved {since}: {}", changed.join(", "))
                    },
                )
            }
            Check::InPiece(want) => {
                let inside = player_in_piece(s);
                (
                    inside == *want,
                    format!("InPiece({want}): inside a piece is {inside}"),
                )
            }
            Check::NeverInPiece => (
                self.in_piece_ticks_since_mark == 0,
                format!(
                    "NeverInPiece: inside a piece on {} ticks {since}",
                    self.in_piece_ticks_since_mark
                ),
            ),
            Check::ClientPiecesMatch => client_pieces_match(s),
            Check::LostPieces { min, max } => {
                let n = s.crumble_stats().lost_pieces;
                (
                    (*min..=*max).contains(&n),
                    format!("LostPieces {min}..{max}: {n} pieces fell out of the world"),
                )
            }
            Check::SameAsSaved => self.saves.same_as_saved(s),
            Check::SaveChunks { min, max, near } => self.save_chunks(s, (*min, *max), *near),
            Check::SaveBytes { min, max } => match &self.saves.last {
                Some(r) => (
                    (*min..=*max).contains(&r.bytes),
                    format!("SaveBytes {min}..{max}: the last save is {} bytes", r.bytes),
                ),
                None => (false, "SaveBytes: nothing saved yet".into()),
            },
            Check::ClientsAgree => {
                let diffs = self.guests.differences(s);
                (
                    diffs.is_empty(),
                    format!(
                        "ClientsAgree: {}",
                        if diffs.is_empty() {
                            "every client equals the server".to_string()
                        } else {
                            diffs.join("; ")
                        }
                    ),
                )
            }
            Check::GuestsBehind { max_ticks } => {
                let behind = self.guests.behind(s, *max_ticks);
                (
                    behind.is_empty(),
                    format!(
                        "GuestsBehind {max_ticks}: {}",
                        if behind.is_empty() {
                            "every guest has the server's world, but for chunks on their way"
                                .to_string()
                        } else {
                            behind.join("; ")
                        }
                    ),
                )
            }
            Check::BytesPerSecond { client, max } => {
                let peak = net::peak_window(self.bytes_since_mark(*client));
                (
                    peak <= *max,
                    format!(
                        "BytesPerSecond(client {client}) ≤ {max}: peak {peak} B in 60 ticks {since}"
                    ),
                )
            }
            Check::BytesTotal { client, min, max } => {
                let total: u64 = self.bytes_since_mark(*client).iter().sum();
                (
                    (*min..=*max).contains(&total),
                    format!("BytesTotal(client {client}) {min}..{max}: {total} B {since}"),
                )
            }
            Check::Backlog {
                client,
                max_chunks,
                max_age,
            } => {
                let st = s.net_stats(*client).unwrap_or_default();
                (
                    st.waiting_chunks <= *max_chunks && st.oldest_wait <= *max_age,
                    format!(
                        "Backlog(client {client}) ≤ {max_chunks} chunks, ≤ {max_age} ticks: {} waiting, oldest {} ticks",
                        st.waiting_chunks, st.oldest_wait
                    ),
                )
            }
            Check::NearChunksFresh {
                client,
                radius,
                max_age,
            } => {
                let worst = net::worst_within(self.chunk_waits.get(*client as usize), *radius);
                // The longest wait at each distance 0..radius (chunks), to see where the budget ran short.
                let by_distance: Vec<u64> = (self.chunk_waits.get(*client as usize))
                    .map_or(Vec::new(), |w| {
                        w.iter().take(*radius as usize + 1).copied().collect()
                    });
                (
                    worst <= *max_age,
                    format!(
                        "NearChunksFresh(client {client}, {radius} chunks) ≤ {max_age} ticks: longest wait {worst} {since} (by distance: {by_distance:?})"
                    ),
                )
            }
            Check::NearPiecesFresh {
                client,
                radius,
                max_age,
            } => {
                let worst = net::worst_within(self.piece_waits.get(*client as usize), *radius);
                (
                    worst <= *max_age,
                    format!(
                        "NearPiecesFresh(client {client}, {radius} chunks) ≤ {max_age} ticks: longest wait {worst} {since}"
                    ),
                )
            }
            Check::Players { min, max } => {
                let n = s.all_players().len();
                (
                    (*min..=*max).contains(&n),
                    format!("Players {min}..{max}: {n} on the server"),
                )
            }
            Check::SeesPlayer { client, player } => {
                let seen = self.guests.sees(s, *client, *player);
                (
                    seen,
                    format!("SeesPlayer: client {client} knows where player {player} is: {seen}"),
                )
            }
            Check::SeesRiding {
                client,
                player,
                riding,
            } => {
                // M5: the riding state travels to every client in `PlayerState`.
                let seen = self
                    .guests
                    .seen_state(s, *client, *player)
                    .map(|p| p.riding);
                let ok = seen.is_some_and(|r| r.is_some() == *riding);
                let what = format!("SeesRiding({riding}): client {client} shows player {player}");
                (ok, format!("{what} riding {seen:?}"))
            }
            Check::SeesRoomWater {
                client,
                min,
                max,
                exact,
            } => {
                // Spike 1 M3 run 4 (D6): the room water client `client` draws in the first ship, and whether it's the
                // host's own pixels exactly.
                let ship = s.server_ships().first().map(|sh| sh.id);
                let host = ship.and_then(|id| s.room_water_pixels(id));
                let who = if *client == 0 {
                    Some(s)
                } else {
                    self.guests.get(*client)
                };
                let seen = ship.zip(who).and_then(|(id, g)| g.room_water_pixels(id));
                let n = seen
                    .as_ref()
                    .map_or(0, |(_, _, w)| w.iter().filter(|&&b| b).count() as u32);
                let same = seen == host;
                (
                    (*min..=*max).contains(&n) && (same || !*exact),
                    format!(
                        "SeesRoomWater(client {client}) {min}..{max}: draws {n} room water pixels, {} the host's",
                        if same { "exactly" } else { "not yet" }
                    ),
                )
            }
            Check::SeesParticles { client, min, max } => {
                let n = self
                    .particles_seen
                    .get(*client as usize)
                    .copied()
                    .unwrap_or(0);
                (
                    (*min..=*max).contains(&n),
                    format!(
                        "SeesParticles {min}..{max}: client {client} drew up to {n} flying particles at once"
                    ),
                )
            }
            // M4 slices 3–4: settling and particles (`particle_checks.rs`).
            c @ (Check::Particles { .. }
            | Check::ParticlesMade { .. }
            | Check::Splashed { .. }
            | Check::Chipped { .. }
            | Check::Settled { .. }
            | Check::Rubble { .. }
            | Check::SettleTilt { .. }) => particle_checks::check(c, s, &mark, &since),
            // Spike 1 M2: water (`water_checks.rs`).
            Check::SurfaceDiff {
                a,
                b,
                min,
                max,
                from,
            } => {
                let ra = self.rect(s, *from, (a.0, a.1), (a.2, a.3));
                let rb = self.rect(s, *from, (b.0, b.1), (b.2, b.3));
                water_checks::surface_diff(s, ra, rb, *min, *max)
            }
            c @ (Check::Levelled { .. }
            | Check::BodyRescans { .. }
            | Check::RescanPeak { .. }
            | Check::RescanWait { .. }
            | Check::Bodies { .. }
            | Check::FallSpeedPeak { .. }
            | Check::BodyBuilds { .. }
            | Check::Springs { .. }
            | Check::SpringsPeak { .. }
            | Check::WaveHeightPeak { .. }
            | Check::CurrentBlocks { .. }
            | Check::CurrentPeak { .. }
            | Check::SeesWaves { .. }
            | Check::WaveBytes { .. }
            | Check::WavesMatch { .. }
            | Check::RippleReach { .. }
            | Check::WavesMatchLate { .. }
            | Check::WaveGravity { .. }) => water_checks::check(c, s, &self.water, &since),
            // M7 step D.
            Check::PlayerBoxes { min, max } => {
                let n = s.physics_player_boxes();
                (
                    (*min..=*max).contains(&n),
                    format!("PlayerBoxes {min}..{max}: {n} player boxes in the physics world"),
                )
            }
            Check::TickBudget { max_ms } => {
                let from = (self.mark_tick as usize).min(self.host_tick_times.len());
                let times = &self.host_tick_times[from..];
                let worst = times.iter().max().map_or(0.0, |d| d.as_secs_f64() * 1000.0);
                let avg = match times.len() {
                    0 => 0.0,
                    n => times.iter().map(Duration::as_secs_f64).sum::<f64>() * 1000.0 / n as f64,
                };
                (
                    worst <= *max_ms,
                    format!(
                        "TickBudget ≤ {max_ms} ms: slowest tick {worst:.2} ms, average {avg:.2} ms over {} ticks",
                        times.len()
                    ),
                )
            }
            // M5: ships (`ship_checks.rs`).
            c @ (Check::RidingShip(_)
            | Check::CanBoard(_)
            | Check::PieceInside { .. }
            | Check::ShipMovedX { .. }
            | Check::ShipMovedY { .. }
            | Check::ShipTilt { .. }
            | Check::ShipSpin { .. }
            | Check::ShipFacesAim { .. }
            | Check::CrateMoved { .. }
            | Check::CratesPutBack { .. }
            | Check::CrateCcd(_)) => {
                let aim = self.input_for(me); // the host's own player's aim
                ship_checks::check(c, s, &mark, &since, (aim.aim_x, aim.aim_y))
            }
            // Spike 1 M1: space (`space_checks.rs`).
            c @ (Check::ShipHeight { .. }
            | Check::Laps { .. }
            | Check::LapTime { .. }
            | Check::OrbitDrift { .. }
            | Check::LostAbove { .. }
            | Check::SeamFallbacks { .. }
            | Check::Heat { .. }
            | Check::HeatPeak { .. }
            | Check::Exported { .. }
            | Check::ExitRefused { .. }
            | Check::TopSpeedTicks { .. }
            | Check::ShipSpeed { .. }
            | Check::OrbitLowest { .. }
            | Check::SeesHeat { .. }
            | Check::ShipFallSpeed { .. }) => space_checks::check(c, s, &mark, &since),
            // Spike 1 M3: walking aboard; run 3: floating (`floating_checks.rs`).
            c @ (Check::FeetSlip { .. }
            | Check::OnGroundShare { .. }
            | Check::FeetMoved { .. }
            | Check::Submerged { .. }
            | Check::Bob { .. }
            | Check::RoomWater { .. }
            | Check::RoomWaterPeak { .. }
            | Check::RoomWaterLagPeak { .. }
            | Check::Openings { .. }
            | Check::RoomSize { .. }
            | Check::ShipSunk(_)
            | Check::ShipDug { .. }
            | Check::AboardShare { .. }
            | Check::SubmergedPeak { .. }
            | Check::AllShipsRoomWaterPeak { .. }
            | Check::DeckWaterPeak { .. }
            | Check::WaterAboveSea { .. }
            | Check::WaterAboveSeaPeak { .. }
            | Check::WaterAboveSeaPeakAtLeast { .. }
            | Check::BobPeriod { .. }) => floating_checks::check(c, s, &mark, &since),
            // Plan G-0045 slice 2: rooms by shape for any body (`body_checks.rs`).
            c @ (Check::BodyRooms { .. }
            | Check::BodyRoomWater { .. }
            | Check::BodyRoomWaterPeak { .. }
            | Check::BodySubmergedPeak { .. }
            | Check::BodiesWithRooms { .. }
            | Check::RoomPrechecks { .. }
            | Check::RoomBuilds { .. }
            | Check::RoomsRefused { .. }
            | Check::BodyTilt { .. }
            | Check::BodySunk { .. }
            | Check::BodyIsPiece { .. }
            | Check::WetSettled { .. }
            | Check::RoomWaterIn { .. }) => body_checks::check(c, s, &mark, &since),
            // Spike 1 M3 run 6b: a guest watching the harbour boat; the soak's counts (`harbour_checks.rs`).
            c @ (Check::GuestFeetOnDeck { .. }
            | Check::SeesAboard { .. }
            | Check::SeesRoomWaterWithin { .. }
            | Check::FloatingBodies { .. }
            | Check::OpeningsChecked { .. }
            | Check::ShipRoomWaterPeak { .. }
            | Check::ShipWrecked { .. }
            | Check::ShipAwash { .. }) => harbour_checks::check(c, s, &mark, &since),
            // Background walls (G-0039): back-wall pixels in a rectangle (`back_checks.rs`).
            c @ Check::Background { .. } => back_checks::check(c, s, self.origin),
            // Background walls part B: mining crumbs dropped, flying in and collected (`crumb_checks.rs`).
            c @ (Check::Collected { .. }
            | Check::CrumbsDropped { .. }
            | Check::CrumbsFlying { .. }
            | Check::CrumbsRumbled { .. }) => {
                let who = match c {
                    Check::Collected { client, .. } if *client > 0 => self.guests.get(*client),
                    _ => Some(s),
                };
                crumb_checks::check(c, s, who)
            }
            // Spike 1 bridge: the sky as stored world (`sky_checks.rs`).
            c @ (Check::SkyChunks { .. }
            | Check::OrbitingPieces { .. }
            | Check::SupportBand { .. }) => sky_checks::check(c, s),
            // Report key (G-0026 step 3): the detectors, since the mark.
            Check::NeverInsideSolid => {
                let n = self.inside_solid_since_mark;
                (
                    n == 0,
                    format!(
                        "NeverInsideSolid: the box was inside solid ground on {n} ticks {since}"
                    ),
                )
            }
            Check::PieceDepthPeak { min, max } => {
                let n = self.piece_depth_since_mark;
                (
                    (*min..=*max).contains(&n),
                    format!(
                        "PieceDepthPeak {min}..{max}: a piece reached {n} px into the box at most {since}"
                    ),
                )
            }
            Check::FlightLogged(text) => {
                let events = self.flight.events();
                let hit = events.iter().find(|e| e.what.contains(text.as_str()));
                (
                    hit.is_some(),
                    match hit {
                        Some(e) => {
                            format!("FlightLogged({text:?}): at tick {}: {}", e.tick, e.what)
                        }
                        None => format!(
                            "FlightLogged({text:?}): not among {} flight log events (most: {})",
                            events.len(),
                            most_common_events(events)
                        ),
                    },
                )
            }
            Check::Suspicious { max } => {
                let events = &self.detectors.events[self.suspicious_at_mark..];
                let first = events.first().map_or(String::new(), |e| {
                    format!(" (first at tick {}: {})", e.tick, e.text)
                });
                (
                    events.len() <= *max,
                    format!(
                        "Suspicious max {max}: {} suspicious events {since}{first}",
                        events.len()
                    ),
                )
            }
            // Flight track (G-0027 B): the window's drawn zoom (`camera_checks.rs`).
            c @ Check::DrawnZoom { .. } => camera_checks::check(c, &self.view),
            // Report key run 2: the last FileReport's folder (`report_steps.rs`).
            Check::ReportWritten => {
                report_steps::check_written(self.last_report.as_deref(), &s.scenario_dir)
            }
            // Spike 1 M1 run 3 (E2, P2): the average bytes a second to one client since the mark.
            Check::BytesAverage { client, max } => {
                let avg = net::average_per_second(self.bytes_since_mark(*client));
                (
                    avg <= *max,
                    format!("BytesAverage(client {client}) ≤ {max}: {avg} B/s on average {since}"),
                )
            }
            // Spike 1 M1 run 2: driftmail files in this script's own outbox (`saves.rs`).
            Check::OutboxFiles { min, max } => {
                let n = self.saves.outbox_files();
                let ok = (*min..=*max).contains(&n);
                (ok, format!("OutboxFiles {min}..{max}: {n} driftmail files"))
            }
        };
        (ok, what)
    }

    /// The `SaveChunks` check: how many chunks the last save held, and (with `near`) that each overlaps the square of
    /// radius r px round (dx, dy) from the player's centre.
    fn save_chunks(
        &self,
        s: &Session,
        (min, max): (usize, usize),
        near: Option<(f64, f64, i64)>,
    ) -> (bool, String) {
        let Some(r) = &self.saves.last else {
            return (false, "SaveChunks: nothing saved yet".into());
        };
        let n = r.chunk_list.len();
        let mut ok = (min..=max).contains(&n);
        let mut what = format!("SaveChunks {min}..{max}: the last save holds {n} chunks");
        if let Some((dx, dy, rad)) = near {
            let (x0, y0, x1, y1) = self.rect(s, At::Player, (dx, dy), (rad, rad));
            let width = s.world.size().width_px();
            let chunk = sa_world::CHUNK_PX;
            let far: Vec<(i64, i64)> = r
                .chunk_list
                .iter()
                .copied()
                .filter(|&(cx, cy)| {
                    // Overlap in x round the planet: the chunk starts within the rectangle's reach, or the
                    // rectangle starts inside the chunk.
                    let from_rect = (cx * chunk - x0).rem_euclid(width);
                    let from_chunk = (x0 - cx * chunk).rem_euclid(width);
                    let x_overlap = from_rect <= x1 - x0 || from_chunk < chunk;
                    let y_overlap = cy * chunk <= y1 && (cy + 1) * chunk > y0;
                    !(x_overlap && y_overlap)
                })
                .collect();
            ok &= far.is_empty();
            what.push_str(&format!(
                ", {} of them away from ({dx}, {dy}) ±{rad} px {far:?}",
                far.len()
            ));
        }
        (ok, what)
    }

    /// Bytes per tick to `client` since the latest `Mark`.
    fn bytes_since_mark(&self, client: u32) -> &[u64] {
        let from = self.mark_tick as usize;
        (self.net_bytes.get(client as usize)).map_or(&[], |list| &list[from.min(list.len())..])
    }

    /// The rectangle (x0, y0, x1, y1), ends included, for a CountAround / Level check.
    fn rect(
        &self,
        s: &Session,
        from: At,
        (dx, dy): (f64, f64),
        (rx, ry): (i64, i64),
    ) -> (i64, i64, i64, i64) {
        let me = s.me();
        let (px, py) = match from {
            At::Player => (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64 / 2.0),
            At::Start => (self.origin.0 as f64, self.origin.1 as f64),
        };
        let (cx, cy) = ((px + dx).round() as i64, (py + dy).round() as i64);
        (cx - rx, cy - ry, cx + rx, cy + ry)
    }

    fn check_result(&mut self, ok: bool, what: String) {
        if ok {
            self.checks_passed += 1;
            self.log.push(format!("pass  {what}"));
        } else {
            self.fail(what);
        }
    }

    fn fail(&mut self, what: String) {
        self.log.push(format!("FAIL  {what}"));
        self.failures.push(what);
    }

    /// Delete this run's saves now (M6). Dropping the runner does it too, but the agent window ends with
    /// `process::exit`, which skips that.
    pub fn delete_saves(&mut self) {
        self.saves.delete_all();
    }

    /// Everything that happened, ready to save or print.
    pub fn report(&self, s: &Session) -> Report {
        let total: Duration = self.tick_times.iter().sum();
        let me = s.me();
        Report {
            title: self.script.title.clone(),
            scenario: self.script.scenario.clone(),
            passed: self.failures.is_empty(),
            checks_passed: self.checks_passed,
            failures: self.failures.clone(),
            ticks: self.ticks,
            avg_tick_us: total.as_micros() as f64 / self.ticks.max(1) as f64,
            max_tick_us: self
                .tick_times
                .iter()
                .max()
                .map_or(0, |d| d.as_micros() as u64),
            sim_avg_us: self.sim_times.iter().sum::<u64>() as f64
                / self.sim_times.len().max(1) as f64,
            sim_max_us: self.sim_times.iter().copied().max().unwrap_or(0),
            max_active_chunks: self.max_active_chunks,
            chunk_steps: self.chunk_steps,
            support_avg_us: self.support_times.iter().sum::<u64>() as f64
                / self.support_times.len().max(1) as f64,
            support_max_us: self.support_times.iter().copied().max().unwrap_or(0),
            support_visits: self.support_visits,
            full_sweeps: self.full_sweeps,
            broken_off: s.crumble_stats().broken_off,
            max_pieces: self.max_pieces,
            crumble_avg_us: self.crumble_times.iter().sum::<u64>() as f64
                / self.crumble_times.len().max(1) as f64,
            crumble_max_us: self.crumble_times.iter().copied().max().unwrap_or(0),
            physics_max_us: self.physics_times.iter().copied().max().unwrap_or(0),
            piece_bytes: self.piece_bytes,
            settled: s.crumble_stats().settled,
            max_settle_ticks: s.crumble_stats().max_settle_ticks,
            settle_tick_max_us: self.settle_tick_max_us,
            settle_max_us: s.crumble_stats().max_settle_us,
            peak_particles: s.particle_stats().peak,
            particle_bytes: s.particle_stats().total_frame_bytes,
            particle_bytes_max: self.particle_bytes_max,
            net: (self.net_bytes.iter().enumerate())
                .map(|(c, list)| net_bytes(c as u32, list))
                .collect(),
            outbox_avg_us: self.net_times.iter().sum::<u64>() as f64
                / self.net_times.len().max(1) as f64,
            outbox_max_us: self.net_times.iter().copied().max().unwrap_or(0),
            agree_ticks: self.agree_ticks.clone(),
            waited: self.waited.clone(),
            water: self.water_run.text(),
            fingerprint: format!("{:016x}", s.server_full_fingerprint()),
            final_x: me.x,
            final_y: me.y,
            final_on_ground: me.on_ground,
            snapshots: self.snapshots.clone(),
            saves: self.saves.lines.clone(),
            log: self.log.clone(),
            expect_fail: self.script.expect_fail.clone(), // Spike 1 M3
            suspicious: (self.detectors.events.iter())
                .map(|e| format!("tick {}: {}", e.tick, e.text))
                .collect(), // report key (step 3)
            cost: self.costs.text(),                      // run 5b
        }
    }
}

/// The player's position and the world's fingerprint, right now.
fn mark_now(s: &Session, name: &str) -> Mark {
    let me = s.me();
    Mark {
        name: name.to_string(),
        x: me.x,
        y: me.y,
        world: s.world.fingerprint(),
        top_y: me.y,
        totals: s.material_totals(),
        broken_off: s.crumble_stats().broken_off,
        particles: s.particle_stats(),
        crumble: s.crumble_stats(),
        ship: ship_checks::mark(s),
        space: space_checks::mark(s),
        floating: floating_checks::mark(s),
        harbour: harbour_checks::mark(),
        bodies: body_checks::mark(),
    }
}

/// Run 5a (`FlightLogged`'s failure text): the three commonest kinds of flight log event (their first three words)
/// with their counts, so a log flooded by one kind of event says which.
fn most_common_events(
    events: &std::collections::VecDeque<sa_client::flight_log::LogEvent>,
) -> String {
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for e in events {
        let kind: Vec<&str> = e.what.split_whitespace().take(3).collect();
        *counts.entry(kind.join(" ")).or_default() += 1;
    }
    let mut list: Vec<(String, usize)> = counts.into_iter().collect();
    list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let top: Vec<String> = list
        .iter()
        .take(3)
        .map(|(k, n)| format!("{n} × '{k}'"))
        .collect();
    top.join(", ")
}

/// Does the player's box overlap any piece's footprint (the server's pieces)? A rider never does (M5): their box is
/// out of the world, drawn in the seat (a tilted ship's hollow doesn't fit an upright box).
fn player_in_piece(s: &Session) -> bool {
    let me = s.me();
    if me.riding.is_some() {
        return false;
    }
    let (x0, y0) = (me.x.floor() as i64, me.y.floor() as i64);
    let width = s.world.size().width_px();
    s.server_pieces().values().any(|p| {
        p.footprint
            .iter()
            .any(|&(x, y)| (x - x0).rem_euclid(width) < PLAYER_W && y >= y0 && y < y0 + PLAYER_H)
    })
}

/// How many pieces cover at least one pixel of the rectangle (ends included; x wraps).
fn pieces_in(s: &Session, (x0, y0, x1, y1): (i64, i64, i64, i64)) -> usize {
    let width = s.world.size().width_px();
    s.server_pieces()
        .values()
        .filter(|p| {
            p.footprint
                .iter()
                .any(|&(x, y)| (x - x0).rem_euclid(width) <= x1 - x0 && y >= y0 && y <= y1)
        })
        .count()
}

/// The `ClientPiecesMatch` check: the client's pieces against the server's.
fn client_pieces_match(s: &Session) -> (bool, String) {
    let server = s.server_pieces();
    let same = server.len() == s.pieces.len()
        && server.values().all(|sp| {
            s.pieces.get(&sp.id).is_some_and(|cp| {
                cp.cells == sp.bitmap.cells
                    && (cp.pose.x, cp.pose.y, cp.pose.angle)
                        == (sp.pose.x, sp.pose.y, sp.pose.angle)
            })
        });
    (
        same,
        format!(
            "ClientPiecesMatch: {} pieces on the client, {} on the server",
            s.pieces.len(),
            server.len()
        ),
    )
}

/// Solid pixels in the square around (player centre + offset).
fn solid_around(s: &Session, me: PlayerState, dx: f64, dy: f64, r: i64) -> usize {
    let cx = (me.x + PLAYER_W as f64 / 2.0 + dx).round() as i64;
    let cy = (me.y + PLAYER_H as f64 / 2.0 + dy).round() as i64;
    let mut n = 0;
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            n += s.world.get(x, y).is_solid() as usize; // water isn't solid (you swim through it)
        }
    }
    n
}

/// Does a pixel byte match what a check is looking for?
fn matches(what: &Pixels, cell: u8) -> bool {
    match what {
        Pixels::Solid => Material::from_u8(cell).is_solid(),
        Pixels::Loose => is_loose(cell),
        Pixels::Material(name) => Material::from_u8(cell).name() == name,
        Pixels::Firm(name) => Material::from_u8(cell).name() == name && !is_loose(cell),
    }
}

/// How many pixels in the rectangle (ends included) match `what`.
fn count_in(s: &Session, what: &Pixels, (x0, y0, x1, y1): (i64, i64, i64, i64)) -> usize {
    (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .filter(|&(x, y)| matches(what, s.world.get_cell(x, y)))
        .count()
}

/// The top pixel of `what` in every column of the rectangle that has one: (highest y, lowest y, columns).
fn surface_range(
    s: &Session,
    what: &Pixels,
    (x0, y0, x1, y1): (i64, i64, i64, i64),
) -> Option<(i64, i64, usize)> {
    let tops: Vec<i64> = (x0..=x1)
        .filter_map(|x| (y0..=y1).find(|&y| matches(what, s.world.get_cell(x, y))))
        .collect();
    Some((*tops.iter().min()?, *tops.iter().max()?, tops.len()))
}

/// How many unsupported strong blocks (the server's answer) have an 8 × 8 cell overlapping the rectangle (pixels,
/// ends included; x wraps). 0 while F5 "crumble" is off.
fn unsupported_in(s: &Session, (x0, y0, x1, y1): (i64, i64, i64, i64)) -> usize {
    let Some(support) = s.server_support() else {
        return 0;
    };
    let (bx0, bx1) = (x0.div_euclid(BLOCK_PX), x1.div_euclid(BLOCK_PX));
    let (by0, by1) = (y0.div_euclid(BLOCK_PX), y1.div_euclid(BLOCK_PX));
    (by0..=by1)
        .flat_map(|by| (bx0..=bx1).map(move |bx| (bx, by)))
        .filter(|&(bx, by)| support.is_unsupported(bx, by))
        .count()
}

/// The `ClientSupportMatches` check: the F6 view's own full sweep, on the client's copy of the world, against the
/// server's answer (kind and grounded flag of every block).
fn client_support_matches(s: &Session) -> (bool, String) {
    let Some(server) = s.server_support() else {
        return (
            false,
            "ClientSupportMatches: crumble is off, so the server has no answer".to_string(),
        );
    };
    let mut view = SupportView::new();
    view.refresh(&s.world, &s.materials, &s.tuning().support, s.generation);
    let Some(client) = view.support() else {
        return (
            false,
            "ClientSupportMatches: the view didn't work".to_string(),
        );
    };
    let same = client.grounded() == server.grounded() && client.kinds() == server.kinds();
    (
        same,
        format!(
            "ClientSupportMatches: {} unsupported blocks on the client, {} on the server",
            client.unsupported_count(),
            server.unsupported_count()
        ),
    )
}

// ------------------------------------------------------------------------------------------------------------
// The report
// ------------------------------------------------------------------------------------------------------------

/// What a script run found. Saved as RON (readable by people and agents) in `target/agent/reports/`.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub title: String,
    pub scenario: String,
    pub passed: bool,
    pub checks_passed: u32,
    pub failures: Vec<String>,
    pub ticks: u64,
    /// Average and slowest server tick, microseconds (a 60 Hz tick has 16,667 µs).
    pub avg_tick_us: f64,
    pub max_tick_us: u64,
    /// The sand and water simulation's share of each tick: average and slowest (µs), and the most chunks it had
    /// awake at once.
    pub sim_avg_us: f64,
    pub sim_max_us: u64,
    pub max_active_chunks: usize,
    /// The simulation's whole work in this run, in chunk steps (see `Check::ChunkSteps`): the same on every PC.
    pub chunk_steps: u64,
    /// The support check's share of each tick (M4): average and slowest (µs); its block visits and full sweeps in
    /// this run (both exactly repeatable).
    pub support_avg_us: f64,
    pub support_max_us: u64,
    pub support_visits: u64,
    pub full_sweeps: u64,
    /// Falling pieces (M4 slice 2): pieces made in the run (including the ones generation left floating, which
    /// break off in the first ticks) and the most at once; the pieces' share of each tick (physics step, footprints,
    /// pushing aside, break-off: average and slowest µs) and the slowest physics step alone; the real encoded bytes of
    /// the piece messages over the run (M7; they were an estimate before).
    pub broken_off: u64,
    pub max_pieces: usize,
    pub crumble_avg_us: f64,
    pub crumble_max_us: u64,
    pub physics_max_us: u64,
    pub piece_bytes: u64,
    /// Settling and particles (M4 slices 3–4): pieces that settled back into pixels, the longest from breaking off
    /// to settling (ticks), the slowest whole tick in which a piece settled and the slowest settling alone (µs), the
    /// most particles flying at once, and the `ParticleFrame` bytes in the run and in the busiest tick (the real
    /// encoded size of the whole frame, as the local player gets it; a guest's share is in `net`).
    pub settled: u64,
    pub max_settle_ticks: u64,
    pub settle_tick_max_us: u64,
    pub settle_max_us: u64,
    pub peak_particles: usize,
    pub particle_bytes: u64,
    pub particle_bytes_max: usize,
    /// M7: the bytes each client was sent (client 0 = the session's own player, on the in-process link), and the
    /// outboxes' time per tick (average and slowest µs).
    pub net: Vec<NetBytes>,
    pub outbox_avg_us: f64,
    pub outbox_max_us: u64,
    /// How many ticks each `WaitUntilAgree` took (two-client scripts).
    pub agree_ticks: Vec<u64>,
    /// What each `WaitUntil` waited for and how many ticks it took (outside review P-05 rule 4).
    pub waited: Vec<String>,
    /// Spike 1 M2: what Spike 1's water did over the whole run (levelled pixels, rescans, its time), or "" if it
    /// did nothing (so Spike 0 runs print the same line as before).
    pub water: String,
    /// The server's fingerprint of the world AND the pieces at the end: two runs of a script must give the same one.
    pub fingerprint: String,
    pub final_x: f64,
    pub final_y: f64,
    pub final_on_ground: bool,
    pub snapshots: Vec<Snapshot>,
    /// Every `Save` and `Load` (M6): size, chunks, pieces and time. The PASS line shows them too.
    pub saves: Vec<String>,
    pub log: Vec<String>,
    /// Spike 1 M3: the script's `expect_fail` (a fail-first script written before its feature), if it has one.
    pub expect_fail: Option<ExpectFail>,
    /// Report key (G-0026 step 3): every suspicious event the detectors named in the run (tick and sentence). Shown at
    /// the end of the PASS line only when there are any, so an ordinary run's line is exactly as before.
    pub suspicious: Vec<String>,
    /// Spike 1 M3 run 5b: where the server's ticks spent their time, part by part (`tick_costs.rs`): a small table,
    /// not on the PASS line (timings vary run to run). `--replay` and `--cost` print it.
    pub cost: String,
}

impl Report {
    /// PASS, FAIL, or XFAIL for a fail-first script that failed exactly as its `expect_fail` allows (only on the
    /// checks it names). A fail-first script that PASSES is a FAIL: its marker must go (see [`ExpectFail`]).
    pub fn verdict(&self) -> &'static str {
        verdict_of(self.passed, &self.failures, self.expect_fail.as_ref())
    }

    /// Did the run come out as it should: passed, or failed only as its `expect_fail` allows? `--all` counts this,
    /// not `passed` (which stays the plain truth: every check passed).
    pub fn ok(&self) -> bool {
        matches!(self.verdict(), "PASS" | "XFAIL")
    }

    /// Fix run 13 (C): [`Report::ok`], or ok once the timing checks' failures ([`TIMING_CHECKS`]) are left out.
    /// `--all` still counts [`Report::ok`] (a script that is really too slow fails the gate), but when this is true
    /// for a failed script it adds a `TIMING only` line under it: the failure may be the PC's fault, so rerun the
    /// script alone before believing it.
    pub fn ok_apart_from_timing(&self) -> bool {
        self.ok() || ok_apart_from_timing_of(&self.failures, self.expect_fail.as_ref())
    }

    /// Fix run 13 (C): this run's failures from timing checks ([`TIMING_CHECKS`]), as the report holds them.
    pub fn timing_failures(&self) -> Vec<&str> {
        (self.failures.iter())
            .filter(|f| is_timing_failure(f))
            .map(String::as_str)
            .collect()
    }

    /// The end of the summary line for a fail-first script: why it may fail, or why its pass is a problem.
    fn expect_text(&self) -> String {
        match (&self.expect_fail, self.verdict()) {
            (None, _) => String::new(),
            (Some(x), "XFAIL") => format!(" | expected to fail until {}", x.until),
            (Some(x), _) if self.passed => format!(
                " | it PASSES but is marked expected to fail until {}: remove `expect_fail` from the script",
                x.until
            ),
            (Some(x), _) => format!(
                " | expected to fail until {}, but only on {:?}: another check failed",
                x.until, x.checks
            ),
        }
    }
}

/// Fix run 13 (C): the checks that measure the PC's real clock rather than the game. Their result depends on how busy
/// the PC is: `net-orbit`'s `TickBudget(max_ms: 8)` saw a 349 ms tick while two other builds compiled, then passed
/// twice alone with the same fingerprint. Today that is only `TickBudget` (`collapse-budget`, `net-orbit`). Every
/// other check counts things that repeat exactly on any PC (`ChunkSteps`, `FloatingBodies`, bytes, ticks, game-time
/// speeds and lap times), and `Suspicious` counts detector events, none of which reads the clock. `sa_harness --all`
/// (the gates' harness step) still gates timing checks, but runs every script holding one ALONE, before the
/// side-by-side part ([`is_timing_check`]), and marks a failure that is only these checks `TIMING only`.
/// **A new check that reads the clock goes here** (this list is the one place: both of those read it).
pub const TIMING_CHECKS: &[&str] = &["TickBudget"];

/// Fix run 13 (C): is this failure line (as [`Report::failures`] holds it: it starts with its check's name) from a
/// timing check ([`TIMING_CHECKS`])?
pub fn is_timing_failure(failure: &str) -> bool {
    TIMING_CHECKS.iter().any(|c| failure.starts_with(c))
}

/// Is this check one of [`TIMING_CHECKS`] (it reads the PC's clock)? `sa_harness --all` runs a script holding one
/// alone, so scripts running beside it can't slow its ticks and fail it for no reason. Matched by the
/// check's name as the script writes it (`TickBudget(max_ms: 8)` → `TickBudget`), the same name its failure line
/// starts with, so one list serves both.
pub fn is_timing_check(check: &Check) -> bool {
    let text = format!("{check:?}");
    let name = text.split(|c: char| !c.is_alphanumeric()).next();
    name.is_some_and(|n| TIMING_CHECKS.contains(&n))
}

/// Fix run 13 (C): would the run be ok (PASS, or XFAIL as its `expect_fail` allows) without its timing checks'
/// failures? The rule behind [`Report::ok_apart_from_timing`], on its own so it can be tested without a whole run.
fn ok_apart_from_timing_of(failures: &[String], expect: Option<&ExpectFail>) -> bool {
    let rest: Vec<String> = (failures.iter())
        .filter(|f| !is_timing_failure(f))
        .cloned()
        .collect();
    matches!(verdict_of(rest.is_empty(), &rest, expect), "PASS" | "XFAIL")
}

/// [`Report::verdict`]'s rule on its own (so it can be tested without a whole report): PASS / FAIL as before for an
/// ordinary script; for a fail-first one, XFAIL only if it failed and every failure is one of the checks it names.
fn verdict_of(passed: bool, failures: &[String], expect: Option<&ExpectFail>) -> &'static str {
    let Some(x) = expect else {
        return if passed { "PASS" } else { "FAIL" };
    };
    let allowed = |f: &String| x.checks.iter().any(|c| f.starts_with(c.as_str()));
    if !passed && failures.iter().all(allowed) {
        "XFAIL"
    } else {
        "FAIL"
    }
}

impl Report {
    /// One line: PASS/FAIL, checks, ticks, timing (whole tick, and the sand simulation's part of it), the
    /// simulation's work in chunk steps, the support check's time, block visits and full sweeps (the counts are
    /// exactly repeatable, unlike the timings), the pieces' numbers, the bytes each client was sent and the outboxes'
    /// time (M7), and the end fingerprint (world + pieces).
    pub fn summary(&self, name: &str) -> String {
        let saves = if self.saves.is_empty() {
            String::new()
        } else {
            format!(" | {}", self.saves.join(" | "))
        };
        // Report key (step 3): suspicious events, only when there are any (an ordinary line is exactly as before).
        let saves = match self.suspicious.first() {
            None => saves,
            Some(first) => format!(
                "{saves} | suspicious {} (first {first})",
                self.suspicious.len()
            ),
        };
        format!(
            "{} {name}: {} checks passed, {} failed, {} ticks, tick avg {:.0} µs / max {} µs, sim avg {:.0} µs / max {} µs, up to {} active chunks, {} chunk steps, support avg {:.0} µs / max {} µs, {} support visits, {} full sweeps, {} pieces broke off (max {} at once), pieces avg {:.0} µs / max {} µs, physics max {} µs, {} piece bytes, {} settled (slowest {} ticks after breaking off; settle tick max {} µs, settling max {} µs), particles peak {}, {} particle bytes (max {} a tick), bytes {}, outbox avg {:.0} µs / max {} µs{}{}{}, fingerprint {}{saves}{}",
            self.verdict(), // PASS / FAIL, or XFAIL for a fail-first script (Spike 1 M3)
            self.checks_passed,
            self.failures.len(),
            self.ticks,
            self.avg_tick_us,
            self.max_tick_us,
            self.sim_avg_us,
            self.sim_max_us,
            self.max_active_chunks,
            self.chunk_steps,
            self.support_avg_us,
            self.support_max_us,
            self.support_visits,
            self.full_sweeps,
            self.broken_off,
            self.max_pieces,
            self.crumble_avg_us,
            self.crumble_max_us,
            self.physics_max_us,
            self.piece_bytes,
            self.settled,
            self.max_settle_ticks,
            self.settle_tick_max_us,
            self.settle_max_us,
            self.peak_particles,
            self.particle_bytes,
            self.particle_bytes_max,
            bytes_text(&self.net),
            self.outbox_avg_us,
            self.outbox_max_us,
            agree_text(&self.agree_ticks),
            wait_until::waited_text(&self.waited), // outside review P-05 rule 4 (fix-saves)
            self.water,                            // Spike 1 M2 ("" on Spike 0's water)
            self.fingerprint,
            self.expect_text() // Spike 1 M3: "" unless the script is a fail-first one
        )
    }

    /// Write the report to `<dir>/<name>.ron` (`name` made plain by [`report_name`], so a script given as a path
    /// still saves straight into `dir`: E-0073). Returns the path.
    pub fn save(&self, dir: &Path, name: &str) -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{}.ron", report_name(name)));
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

/// Load, start and run one script headless. The convenience used by the command line and the tests.
pub fn run_headless(
    scripts: &Path,
    scenarios: &Path,
    name: &str,
) -> Result<(Report, Session), String> {
    run_headless_with(scripts, scenarios, name, &[])
}

/// [`run_headless`] with steps done before the script's own first step (the command line's `--water-model spike0`
/// puts `Debug(Water(Model(Spike0)))` here, so every script runs on Spike 0's water; Spike 1 M2, A4).
pub fn run_headless_with(
    scripts: &Path,
    scenarios: &Path,
    name: &str,
    first: &[Step],
) -> Result<(Report, Session), String> {
    let mut script = load(scripts, name)?;
    script.steps.splice(0..0, first.iter().cloned());
    let mut session = start_session(&script, scenarios)?;
    let mut runner = Runner::new(script);
    runner.run_to_end(&mut session);
    Ok((runner.report(&session), session))
}

/// Report key (G-0026 step 2): replay the recording at `path` (a `.rec` file, or a folder holding `recording.rec`)
/// headless, as a one-step script `Replay("<path>")`, so the report and its checks are the same as any script's.
/// The command line's `--replay <path>`.
pub fn run_replay(scenarios: &Path, path: &str) -> Result<(Report, Session), String> {
    let script = replay_script(path)?;
    let mut session = start_session(&script, scenarios)?;
    let mut runner = Runner::new(script);
    runner.run_to_end(&mut session);
    Ok((runner.report(&session), session))
}

/// The one-step script that replays the recording at `path` (and, in the agent window, takes a picture at the end):
/// used by [`run_replay`] and `mq_client --agent --replay <path>`.
pub fn replay_script(path: &str) -> Result<Script, String> {
    let quoted = ron::to_string(&path).map_err(|e| e.to_string())?;
    parse(&format!(
        "(title: \"replay of a recording\", scenario: \"default\", steps: [Replay({quoted}), Screenshot(\"end of the replay\")])"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> (PathBuf, PathBuf) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        (root.join("scripts"), root.join("scenarios"))
    }

    /// Spike 1 M3: a fail-first script counts as expected (XFAIL) only when it fails on the checks it names; any other
    /// failure, or passing, is a FAIL (so `expect_fail` can't hide a real problem or outlive its feature).
    #[test]
    fn a_fail_first_script_may_fail_only_on_the_checks_it_names() {
        let x = ExpectFail {
            until: "M3 slice B".into(),
            checks: vec!["FeetSlip".into(), "OnGroundShare".into()],
        };
        let f = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        assert_eq!(verdict_of(true, &[], None), "PASS");
        assert_eq!(verdict_of(false, &f(&["FeetSlip ≤ 1: 300"]), None), "FAIL");
        let slip = f(&["FeetSlip ≤ 1: 300", "OnGroundShare ≥ 95%: 12%"]);
        assert_eq!(verdict_of(false, &slip, Some(&x)), "XFAIL");
        let other = f(&["FeetSlip ≤ 1: 300", "Conservation: water 1536 → 1535"]);
        assert_eq!(
            verdict_of(false, &other, Some(&x)),
            "FAIL",
            "not a named check"
        );
        assert_eq!(
            verdict_of(true, &[], Some(&x)),
            "FAIL",
            "passes: the marker must go"
        );
    }

    /// Fix run 13 (C): only timing checks' failures make a failed run "timing only" (the `TIMING only` note
    /// `--all` prints under it); any other failure, a fail-first script failing on another check, or one that would
    /// pass, is a plain failure.
    #[test]
    fn only_timing_failures_count_as_timing_only() {
        let f = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let slow = "TickBudget ≤ 8 ms: slowest tick 349.00 ms, average 2.10 ms over 600 ticks";
        assert!(is_timing_failure(slow));
        assert!(!is_timing_failure(
            "Suspicious max 0: 1 suspicious events since the start"
        ));
        assert!(ok_apart_from_timing_of(&f(&[slow]), None));
        assert!(!ok_apart_from_timing_of(
            &f(&[slow, "Conservation: water 1536 → 1535"]),
            None
        ));
        let x = ExpectFail {
            until: "a later slice".into(),
            checks: vec!["ShipSunk".into()],
        };
        assert!(
            ok_apart_from_timing_of(&f(&["ShipSunk: not sunk", slow]), Some(&x)),
            "a fail-first script failing as it says, plus a slow tick"
        );
        assert!(
            !ok_apart_from_timing_of(&f(&[slow]), Some(&x)),
            "a fail-first script whose named check now passes: the marker must still go"
        );
    }

    /// Fix run 13 (C): end to end, a real run's `TickBudget` failure line is recognised as timing (0 ms can never be
    /// met), and a counted check failing beside it makes it a plain failure. Also: the script's `TickBudget` step is
    /// a timing check (so `--all` runs it alone) and another check isn't.
    #[test]
    fn a_real_tick_budget_failure_is_timing_only() {
        assert!(is_timing_check(&Check::TickBudget { max_ms: 8.0 }));
        assert!(!is_timing_check(&Check::PlayerBoxes { min: 1, max: 1 }));
        assert!(!is_timing_check(&Check::NeverInsideSolid));
        let (scripts, scenarios) = dirs();
        let mut script = load(&scripts, "dig-hole").unwrap();
        script
            .steps
            .push(Step::Check(Check::TickBudget { max_ms: 0.0 }));
        let run = |script: Script| {
            let mut s = start_session(&script, &scenarios).unwrap();
            let mut r = Runner::new(script);
            r.run_to_end(&mut s);
            r.report(&s)
        };
        let report = run(script.clone());
        assert!(!report.ok(), "{:?}", report.failures);
        assert!(report.ok_apart_from_timing(), "{:?}", report.failures);
        assert_eq!(report.timing_failures().len(), 1);
        script
            .steps
            .push(Step::Check(Check::PlayerBoxes { min: 99, max: 99 }));
        let report = run(script);
        assert!(!report.ok_apart_from_timing(), "{:?}", report.failures);
    }

    /// Every script in `scripts/` can be read, and the scenario it starts in exists. Milliseconds, so a typo in a
    /// script shows up in plain `cargo test`. Every script is checked even after one fails, and the message names
    /// them all.
    ///
    /// This test used to be `every_script_passes` and RAN every script, one after another: 738 of `cargo test`'s 817
    /// seconds on 22 Dec 2026 (237 scripts). The gates then ran the very same scripts a second time with
    /// `sa_harness -- --all`. Running them is now that step's job alone (`--all` runs them side by side and must
    /// print no FAIL): it is the fourth gate in `rust-gates.sh` and a step in `.github/workflows/checks.yml`.
    /// **`cargo test` passing no longer means the scripts pass.**
    #[test]
    fn every_script_loads() {
        let (scripts, scenarios) = dirs();
        let names = list(&scripts);
        assert!(
            !names.is_empty(),
            "no scripts found in {}",
            scripts.display()
        );
        let mut failed = Vec::new();
        for name in names {
            let script = match load(&scripts, &name) {
                Ok(script) => script,
                Err(e) => {
                    failed.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let scenario = scenarios.join(format!("{}.ron", script.scenario));
            if !scenario.is_file() {
                failed.push(format!(
                    "{name}: its scenario '{}' has no file {}",
                    script.scenario,
                    scenario.display()
                ));
            }
        }
        assert!(
            failed.is_empty(),
            "{} script(s) can't be read: {}\n(this test only reads scripts; `cargo run -p sa_harness -- --all` \
             plays them)",
            failed.len(),
            failed.join(" | ")
        );
    }

    /// The same script twice gives exactly the same world and position (the harness is repeatable).
    #[test]
    fn scripts_are_repeatable() {
        let (scripts, scenarios) = dirs();
        let (a, sa) = run_headless(&scripts, &scenarios, "dig-hole").unwrap();
        let (b, sb) = run_headless(&scripts, &scenarios, "dig-hole").unwrap();
        assert_eq!(sa.world.fingerprint(), sb.world.fingerprint());
        assert_eq!(a.fingerprint, b.fingerprint, "world AND pieces");
        assert_eq!((a.final_x, a.final_y), (b.final_x, b.final_y));
    }

    /// Two-client scripts repeat exactly too (M7): renet's in-memory pair has no clock and no sockets, so the same
    /// script sends exactly the same bytes to the guest every run.
    #[test]
    fn two_client_scripts_are_repeatable() {
        let (scripts, scenarios) = dirs();
        let (a, _) = run_headless(&scripts, &scenarios, "net-join").unwrap();
        let (b, _) = run_headless(&scripts, &scenarios, "net-join").unwrap();
        assert!(a.passed, "{}", a.log.join("\n"));
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.net, b.net, "the same bytes to every client");
        assert_eq!(a.net.len(), 2, "the host's own client and the guest");
        assert!(a.net[1].total > 0, "the guest was sent something");
    }

    /// A check that should fail does fail (so a passing run means something).
    #[test]
    fn a_false_check_is_reported() {
        let (_, scenarios) = dirs();
        let script = parse(
            r#"(scenario: "default", steps: [Wait(120), Check(OnGround(false)), Check(MovedX(min: 500, max: 600))])"#,
        )
        .unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        assert_eq!(r.failures.len(), 2, "{:?}", r.log);
    }

    /// Report key (step 3): the detectors run on every scripted tick, and `Suspicious` counts their events since the
    /// last `Mark`. `sky-try-it` has one moment (measured: tick 780, the shelf the player stands on breaks off and
    /// tips, and the server pushes the player out of it by 1 px three ticks running). Fix run 1 (E-0004): with the
    /// default `dev.push_out_px` (2) those nudges don't count (a false alarm, now 0 events); with it at 0 they do, so
    /// `Suspicious(max: 0)` fails there and passes once a `Mark` comes after it; `NeverInsideSolid` passes (the box
    /// never overlapped the world).
    #[test]
    fn the_suspicious_check_counts_detector_events_since_the_mark() {
        let (scripts, scenarios) = dirs();
        let mut script = load(&scripts, "sky-try-it").unwrap();
        // Background walls part B: the old mining (no crumbs). The nudges this test counts come from the player
        // standing in the hole sky-try-it digs; with mining crumbs on, the hole stays full of crumbs.
        script.steps.insert(
            0,
            Step::Debug(DebugCmd::Set {
                key: "mining.drops_crumbs".into(),
                value: sa_net::TuneValue::Bool(false),
            }),
        );
        script.steps.push(Step::Check(Check::Suspicious { max: 0 }));
        script.steps.push(Step::Check(Check::NeverInsideSolid));
        script.steps.push(Step::Mark("after".into()));
        script.steps.push(Step::Wait(10));
        script.steps.push(Step::Check(Check::Suspicious { max: 0 }));
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        let every_nudge = sa_client::detectors::DetectorSettings {
            push_out_px: 0.0,
            ..Default::default()
        };
        r.set_watch_settings(every_nudge, Default::default());
        r.run_to_end(&mut s);
        let report = r.report(&s);
        assert_eq!(report.failures.len(), 1, "{:?}", report.failures);
        assert!(
            report.failures[0].starts_with("Suspicious max 0: 1 suspicious"),
            "{:?}",
            report.failures
        );
        assert_eq!(report.suspicious.len(), 1);
        assert!(
            report
                .summary("sky-try-it")
                .contains("| suspicious 1 (first tick")
        );
    }

    /// A screenshot step pauses the script before the next tick, so the picture shows the right moment.
    #[test]
    fn screenshot_comes_before_the_next_tick() {
        let (_, scenarios) = dirs();
        let script =
            parse(r#"(scenario: "default", steps: [Wait(2), Screenshot("a"), Wait(1)])"#).unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        assert_eq!(r.advance(&mut s), Advance::Ticked);
        assert_eq!(r.advance(&mut s), Advance::Ticked);
        assert_eq!(r.advance(&mut s), Advance::Screenshot("a".into()));
        assert_eq!(s.tick_count(), 2);
        assert_eq!(r.advance(&mut s), Advance::Ticked);
        assert_eq!(r.advance(&mut s), Advance::Done);
    }

    /// WatchStill really notices movement (so stand-still.ron passing means the player truly kept still).
    #[test]
    fn watch_still_catches_a_moving_player() {
        let (_, scenarios) = dirs();
        let script = parse(
            r#"(scenario: "default", steps: [Wait(120), Hold(Jump), WatchStill(ticks: 30, tolerance: 0.01)])"#,
        )
        .unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        assert_eq!(r.failures.len(), 1, "{:?}", r.log);
    }

    /// V-0010 L2: a piece breaking off AFTER a `Mark` turns world pixels into air (its bitmap holds them), and
    /// `PixelsConserved` used to count air, so it failed although nothing was made or lost.
    #[test]
    fn pixels_conserved_passes_across_a_break_off_after_the_mark() {
        let (_, scenarios) = dirs();
        let script = parse(
            r#"(scenario: "fringe-shaft", steps: [Debug(BreakOffAtLoad(true)), Debug(CrumbFadeS(0.0)), Wait(1), Mark("before"), Wait(30), Check(BrokenOff(min: 1, max: 99)), Check(PixelsConserved)])"#,
        )
        .unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        assert!(r.failures.is_empty(), "{:?}", r.log);
    }

    /// The new M3 checks can fail too (so a passing sand script means something).
    #[test]
    fn count_level_and_stuck_checks_report_failures() {
        let (_, scenarios) = dirs();
        let script = parse(
            r#"(scenario: "default", steps: [Wait(60),
                Check(CountAround(what: Material("water"), dx: 0, dy: 0, rx: 30, ry: 30, min: 1, max: 9999)),
                Check(CountAround(what: Solid, dx: 0, dy: 40, rx: 4, ry: 4, min: 81, max: 81)),
                Check(Level(what: Material("water"), dx: 0, dy: 0, rx: 10, ry: 10, max_diff: 5)),
                Check(InsideSolid(true)),
                Check(ActiveChunks(min: 1, max: 9))])"#,
        )
        .unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        assert_eq!(r.failures.len(), 4, "{:?}", r.log);
        assert!(
            r.log
                .iter()
                .any(|l| l.starts_with("pass  CountAround(Solid")),
            "{:?}",
            r.log
        );
    }

    #[test]
    fn chunk_steps_count_the_work_since_the_mark_and_can_fail() {
        // A still world after the first second: the simulation does nothing, so "at least one chunk step" fails,
        // and a placed sand block falling is counted.
        let (_, scenarios) = dirs();
        let script = parse(
            r#"(scenario: "default", steps: [Wait(60), Mark("still"), Wait(30),
                Check(ChunkSteps(min: 1, max: 999999)),
                Check(ChunkSteps(min: 0, max: 0))])"#,
        )
        .unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        assert_eq!(r.failures.len(), 1, "{:?}", r.log);
        assert!(
            r.log
                .iter()
                .any(|l| l.starts_with("pass  ChunkSteps 0..0: 0 chunk steps"))
        );
    }

    /// The support checks (M4) can fail too, and after a dig the client's own answer (the F6 view's full sweep)
    /// equals the server's.
    #[test]
    fn support_checks_can_fail_and_the_client_answer_matches_after_a_dig() {
        let (_, scenarios) = dirs();
        let script = parse(
            r#"(scenario: "default", steps: [Wait(60), Mark("dig"),
                Aim(-4, 16), Hold(Dig), Wait(60), Aim(4, 16), Wait(60), Release(Dig), Wait(10),
                Check(ClientSupportMatches),
                Check(SupportVisits(min: 1, max: 999999)),
                Check(SupportVisits(min: 0, max: 0)),
                Check(FullSweeps(min: 0, max: 0)),
                Check(Unsupported(dx: 0, dy: 0, rx: 16, ry: 16, min: 1, max: 99)),
                Check(Unsupported(dx: 0, dy: 0, rx: 16, ry: 16, at: Player, min: 0, max: 0)),
                Debug(SupportFullSweep), Wait(1),
                Check(FullSweeps(min: 1, max: 1)),
                SupportView(true)])"#,
        )
        .unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        assert_eq!(r.failures.len(), 2, "{:?}", r.log);
        assert!(
            r.failures[0].starts_with("SupportVisits 0..0"),
            "{:?}",
            r.failures
        );
        assert!(r.failures[1].starts_with("Unsupported"), "{:?}", r.failures);
        assert!(
            r.log
                .iter()
                .any(|l| l.starts_with("pass  ClientSupportMatches"))
        );
        assert!(r.view.support_view);
    }

    /// Not a check: prints how many strong blocks nothing holds up when each scenario loads (M4 slice 2 must decide
    /// what happens to them before anything falls). Run with
    /// `cargo test --release -p sa_harness -- --ignored --nocapture unsupported_at_load`.
    #[test]
    #[ignore]
    fn unsupported_at_load_for_every_scenario() {
        let (_, scenarios) = dirs();
        let names = Session::start(scenarios.clone(), "default")
            .0
            .scenario_names;
        for name in names {
            let (s, problem) = Session::start(scenarios.clone(), &name);
            assert!(problem.is_none(), "{name}: {problem:?}");
            let support = s.server_support().expect("crumble is on by default");
            let near_start = {
                let (ox, oy) = s.origin_px();
                let (bx, by) = (ox / BLOCK_PX, oy / BLOCK_PX);
                support
                    .unsupported()
                    .iter()
                    .filter(|&&(x, y)| {
                        let dx = (x - bx).rem_euclid(support.size_blocks().0);
                        (dx <= 64 || dx >= support.size_blocks().0 - 64) && (y - by).abs() <= 40
                    })
                    .count()
            };
            println!(
                "unsupported at load: {name}: {} strong blocks ({} within 64 blocks of the start)",
                support.unsupported_count(),
                near_start
            );
        }
    }

    /// Not a check: measures the break-offs at load (M4 slice 2: strong blocks generation left floating break off in
    /// the first ticks): how many pieces, what the first ticks cost, and when everything is still again. The scenario
    /// is `SA_SCENARIO` (default: the plain planet). Run with
    /// `cargo test --release -p sa_harness -- --ignored --nocapture at_load_break_offs`.
    #[test]
    #[ignore]
    fn at_load_break_offs() {
        let (_, scenarios) = dirs();
        let scenario = std::env::var("SA_SCENARIO").unwrap_or_else(|_| "default".into());
        let started = Instant::now();
        let (mut s, problem) = Session::start(scenarios, &scenario);
        assert!(problem.is_none(), "{problem:?}");
        println!(
            "load (generate + support + physics terrain): {:.1} ms; physics terrain build {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0,
            s.crumble_stats().physics.build_ms
        );
        let mut worst = (0u64, 0u64);
        for t in 1..=1800 {
            let tick = Instant::now();
            s.step(PlayerInput::default());
            let us = tick.elapsed().as_micros() as u64;
            let c = s.crumble_stats();
            if us > worst.0 {
                worst = (us, t);
            }
            if t <= 12 || t % 60 == 0 {
                let (ox, oy) = s.origin_px();
                let near: Vec<(i64, i64)> = s
                    .active_chunks()
                    .into_iter()
                    .filter(|&(cx, cy)| (cx - ox / 64).abs() <= 8 && (cy - oy / 64).abs() <= 8)
                    .collect();
                println!("  near the start {:?}: {near:?}", (ox / 64, oy / 64));
                println!(
                    "tick {t}: {us} µs (pieces {} µs, physics {} µs, break-off {} µs), {} pieces, {} awake, {} waiting, {} chunks awake, {} px pushed",
                    c.step_us,
                    c.physics.step_us,
                    c.break_us,
                    c.pieces,
                    c.awake,
                    c.waiting,
                    s.active_chunks().len(),
                    c.pushed_px
                );
            }
        }
        println!("slowest tick: {} µs at tick {}", worst.0, worst.1);
        for p in s.server_pieces().values() {
            println!(
                "piece {}: {}×{} px, {} pixels, at ({:.1}, {:.1}) {:.3} rad, asleep {}",
                p.id,
                p.bitmap.w,
                p.bitmap.h,
                p.bitmap.count(),
                p.pose.x,
                p.pose.y,
                p.pose.angle,
                p.asleep
            );
        }
        println!("awake chunks: {:?}", s.active_chunks());
        for (cx, cy) in s.active_chunks() {
            let cells = s.world.chunk_cells(cx, cy);
            let count = |m: Material| cells.iter().filter(|&&c| Material::from_u8(c) == m).count();
            println!(
                "  chunk ({cx}, {cy}): sand {}, water {}, gravel {}, loose {}",
                count(Material::Sand),
                count(Material::Water),
                count(Material::Gravel),
                cells.iter().filter(|&&c| is_loose(c)).count()
            );
        }
    }

    /// Not a check: runs the script named in the `SA_SCRIPT` environment variable and prints every piece (where it
    /// came from and where it is, relative to the start corner). For working out why something broke off.
    #[test]
    #[ignore]
    fn show_pieces_after_a_script() {
        let (scripts, scenarios) = dirs();
        let name = std::env::var("SA_SCRIPT").unwrap_or_else(|_| "collapse-tower".into());
        let (report, s) = run_headless(&scripts, &scenarios, &name).unwrap();
        let (ox, oy) = s.origin_px();
        println!("{}", report.summary(&name));
        for p in s.server_pieces().values() {
            println!(
                "piece {}: {}×{} px, {} pixels, from ({}, {}) start-relative, now centre ({:.1}, {:.1}) start-relative, {:.3} rad, asleep {}",
                p.id,
                p.bitmap.w,
                p.bitmap.h,
                p.bitmap.count(),
                p.origin.0 - ox,
                p.origin.1 - oy,
                p.pose.x - ox as f64,
                p.pose.y - oy as f64,
                p.pose.angle,
                p.asleep
            );
        }
        println!(
            "awake chunks: {:?}, start chunk ({}, {})",
            s.active_chunks(),
            ox / 64,
            oy / 64
        );
    }

    #[test]
    fn a_missing_scenario_is_an_error_not_a_silent_default() {
        let (_, scenarios) = dirs();
        let script = parse(r#"(scenario: "no-such-place", steps: [])"#).unwrap();
        assert!(start_session(&script, &scenarios).is_err());
    }

    /// E-0073: a script given as a path is named by its file alone, so its report and shots land straight in their
    /// folders (`--script scripts/x.ron` used to ask for a `reports/scripts/` folder nobody made: os error 3).
    #[test]
    fn a_script_given_as_a_path_is_named_by_its_file() {
        assert_eq!(report_name("dig-hole"), "dig-hole");
        assert_eq!(report_name("scripts/dig-hole.ron"), "dig-hole");
        assert_eq!(
            report_name(r"C:\Users\example\probes\zz-probe.ron"),
            "zz-probe"
        );
        assert_eq!(report_name("replay-some-report"), "replay-some-report");
        assert_eq!(report_name("a:b?.ron"), "a-b-");
        assert_eq!(report_name("scripts/"), "script");
    }

    /// E-0073: saving the report of a script run by its path works (this failed with os error 3 before the fix,
    /// because the report's file name carried the script's folder).
    #[test]
    fn the_report_of_a_script_run_by_its_path_saves() {
        let (_, scenarios) = dirs();
        let script = parse(r#"(scenario: "arena", steps: [Wait(1)])"#).unwrap();
        let mut session = start_session(&script, &scenarios).unwrap();
        let mut runner = Runner::new(script);
        runner.run_to_end(&mut session);
        let report = runner.report(&session);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/agent/test-reports");
        let saved = report
            .save(&dir, "scripts/e0073-probe.ron.window")
            .expect("the report saves");
        assert_eq!(saved, dir.join("e0073-probe.ron.window.ron"));
        assert!(saved.is_file());
    }
}
