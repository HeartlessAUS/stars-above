# Test scripts (the agent test harness)

Small text files that **play the game** the way a person would: hold a button, point somewhere, wait, then check
what happened. Agents use them to test their own changes before handing anything to Hearty, and to turn a bug
Hearty reports into a script that fails until it's fixed. Built 2026-12-11 (idea I-0058).

They run the real game code (the same built-in server and session as `run.cmd`), one 60 Hz tick at a time, so a
script gives exactly the same result every time, on any PC.

## Run them
In this folder (cargo's full path is `%USERPROFILE%\.cargo\bin\cargo.exe`):

| What | Command | Window? |
|---|---|---|
| One script, no window | `cargo run -p sa_harness -- dig-hole` | no |
| Every script, no window | `cargo run -p sa_harness -- --all` (side by side, see "Running many scripts") | no |
| Real-time budgets (pass or fail) | `cargo run --profile play --target-dir target/agent -p sa_harness -- --perf` (see "Performance budgets") | no |
| Every script can be read | `cargo test -p sa_harness` (also part of `cargo test`; it only READS the scripts and checks each one's scenario exists, it doesn't play them) | no |
| One script in the agent window, with screenshots | `cargo run --profile play --target-dir target/agent -p mq_client -- --agent --script dig-hole` | yes: "Stars Above (agent)" |

Reports land in `target/agent/reports/`, screenshots in `target/agent/shots/<script>/`. The agent window has its
own settings (`target/agent/settings.ron`) and its own build folder, so it never touches Hearty's game, settings or
build. It closes by itself when the script ends.

### Running many scripts
`--all` (or several script names) runs the scripts **side by side**: `--jobs <n|auto>` says how many at once. `auto`
(the default) is half the PC's processor threads, at most 16; `--jobs 1` is the old one-after-another run. The
environment variable `SA_HARNESS_JOBS` sets it for every run (handy when several agents gate at once; the flag wins).
The output is the same as one after another, line for line and in name order, with the same fingerprints, plus two
closing lines: `RAN …` (how many, how long, how many ran alone first) and `SLOWEST: …` (the five dearest scripts).
`--gravity-sweep` runs side by side too (one script's row of gravities per piece of work). `--cost` and `--record`
always run one after another.

**`cargo test` no longer plays the scripts** (it only checks they can be read): only `--all` proves they pass, so a
gate run needs both. Rules that keep side-by-side runs honest:
- **A script must not write to a fixed path outside its own saves folder** (the harness gives every run its own,
  `saves.rs`). A shared file would let two scripts running at once change each other's results.
- **A check that measures real time** (reads the PC's clock, like `TickBudget`) **goes in `TIMING_CHECKS` in
  `crates/sa_harness/src/lib.rs`.** An ordinary run only measures it and prints a line
  (`TIMING net-orbit: TickBudget ≤ 8 ms: slowest tick 1.39 ms, …`, ending `OVER BUDGET` if it is): it never fails a
  script, because a busy PC can break it. `--perf` is where it passes or fails (next section). `measures_real_time` in
  `main.rs` reads the same list, and every script holding such a check runs alone, before the others start, so the
  printed numbers are its own.
- **A script that fails in `--all` is a real failure**: nothing the gate judges depends on how busy the PC is. Rerun it
  alone (`cargo run -p sa_harness -- <name>`) to read its log, not to see if it goes away.
  A script that crashes becomes one `ERROR <name>` line; the others still run and are reported.

### Performance budgets: `--perf`
`cargo run --profile play --target-dir target/agent -p sa_harness -- --perf` runs only the scripts with a real-time
check (today `collapse-budget` and `net-orbit`), one at a time, and there a broken budget is a FAIL (exit code 1). Add a
script's name to judge just that one; naming a script without a budget is an error, never a pass. The last line starts
`PERF`.
- **When:** before a milestone closes, after a change to the server's tick, or when a gate run prints `OVER BUDGET`.
- **How:** nothing else working on the PC (no builds, no game). The `play` build is the speed the game is played at;
  without `--profile play` it also works, on the slower dev build, and the `PERF` line says so.
- **Say a cost as a count of work wherever you can** (`ChunkSteps`, `SupportVisits`, `ActiveChunks`): those repeat
  exactly, so every ordinary run judges them. Both budget scripts hold such counts beside their `TickBudget`, at about
  double what was measured, so a tick that suddenly does far more work still fails the gate the same day. (A tick that
  gets slower doing the SAME work shows only in the `TIMING` line and in `--perf`.)

### Agent window options
Add these after `--agent --script <name>` (or `--agent --replay <folder>`):

| Option | What it does |
|---|---|
| `--zoom <n>` | Starts the camera at this zoom (e.g. `--zoom 3`) instead of the scenario's own, so screenshots show pixels close up. Agent window only. |
| `--realtime` | Runs ticks on the game's own clock (60 a second, through `display.smooth_frames`, mostly 0 or 1 tick a frame on a 144 Hz screen), as Hearty's game does. Without it the window runs exactly one tick a frame, which is right for screenshots but hides frame pacing. Use it to measure stutter. |
| `--speed-out <file.csv>` | Also writes one CSV row per frame (below). The console always gets one `SPEED <script>: …` line at the end: fps average and 1% low, frame ms, work ms, the server's tick split, and `pacing:` (frame-time spread and the ticks-a-frame shares). |
| `--replay <folder or .rec>` | Plays a recording (a bug report's folder too) instead of a script, a screenshot every 5 s of play. |

Set `display.vsync` to false in `target/agent/settings.ron` when you want frame ms to be the true cost (with V-sync on
a frame waits for the screen; `work_ms` still shows the cost).

**The world's own thread in the agent window** (setting `sim.own_thread`): used only with `--realtime`, because a
plain agent run steps one tick a frame and its checks read the world right after each tick. With `--realtime` and the
setting on, the ticks run on the simulation thread and the window draws one tick behind; a replay then compares every
applied tick's check hash with the recording, so "every tick matched" still proves the replay exact. To compare on
and off, give each run its own settings file (`--settings <file>` holding `"sim.own_thread": Bool(false)`). With the
thread on, `tick_us` is only the time to hand the tick over; the tick's own time is in `server_us`. When comparing
frame pacing, read `wall_ms` (when each frame started): `frame_ms` can alternate short and long even while frames
start evenly.

The speed CSV's columns, one row per frame (the first 10 frames are kept here but left out of the `SPEED` averages):

| Column | Meaning |
|---|---|
| `frame` | The frame's number from the start. |
| `frame_ms` | The whole frame (macroquad's frame time, the present included), ms. |
| `work_ms` | Our own work: the ticks plus building the drawing, before the GPU and the wait for the screen, ms. |
| `tick_us` | The script's ticks this frame (server tick plus the harness's bookkeeping), µs. |
| `sim_us`, `support_us`, `pieces_us`, `physics_us`, `particles_us`, `net_us` | The server's split of those ticks: sand and water simulation, the support check, falling pieces, Rapier physics, flying particles, the outboxes (µs; all 0 in a guest's window). |
| `pieces`, `particles` | Pieces and flying particles in the world now. |
| `pictures`, `pictures_waiting` | Chunk pictures rebuilt this frame, and still waiting after it (the picture budget). |
| `ticks` | Server ticks run this frame (with `--realtime`: 0, 1 or more). |
| `game_ms` | The game clock's step this frame, after `display.smooth_frames` (even steps = smooth movement), ms. |
| `wall_ms` | The time since the previous frame started, ms. |
| `server_us`, `water_us`, `waves_us`, `float_us` | M3 run 5b (E-0016): the server's own time for the frame's ticks, and three parts the columns above don't show: water bodies and the leveller, waves, floating (before and after the physics step), µs. Appended last, so older readers of the CSV still work. |

Headless, `sa_harness --replay <folder>` and `sa_harness <scripts…> --cost` print a `COST` table per run (M3 run 5b):
the server's tick p50 / p99 / max / average, then each part of the tick (players, floating before and after the
physics step, pieces, particles, sim, water, support, settle, break-off, waves, news) with its average, p99 and max µs,
biggest first, and the simulation's chunks stepped and rows of still water skipped a tick. Timings only: no
fingerprint depends on them. Use a `--profile play` build for real numbers.

## Writing a script
```ron
#![enable(implicit_some)]
(
    title: "Dig a hole under your feet",
    description: "What this checks, in a sentence.",
    scenario: "default",                 // which scenarios/<name>.ron to start in
    steps: [
        Wait(120),                       // 60 ticks = 1 second
        Check(OnGround(true)),
        Mark("before digging"),          // Moved…/World… checks compare against the latest mark
        Aim(-4, 16),                     // from the player's centre, in pixels; y points DOWN
        Hold(Dig), Wait(120), Release(Dig),
        Check(WorldChanged),
        Screenshot("hole"),              // agent window only
    ],
)
```

**Steps:** `Wait(ticks)` · `Hold(key)` / `Release(key)` with keys `Left`, `Right`, `Jump`, `Dig`, `Place`, and for
ships (M5) `Interact` (E: get in / out), `Thrust` (W), `TiltLeft` / `TiltRight` (A / D) ·
`ShipControls(Mouse)` / `ShipControls(Keys)` (how the driven client steers a ship, the `ships.controls` setting; with
mouse the ship turns its up towards the aim) ·
`Aim(dx, dy)` (follows the player) · `AimWorld(x, y)` · `AimStart(dx, dy)` (from the scenario's start corner, see
below) · `Select("stone")` (dirt, stone, sand, gravel, water) · `PlaceTool(Pour)` / `PlaceTool(Block)` and
`RemoveTool(Vacuum)` / `RemoveTool(Dig)` (what the place and dig buttons do, like the F5 "Tools" tab; M3b) ·
`Debug(...)` any F5 command, e.g.
`Debug(Gravity(0.38))`, `Debug(MiningMode(Circle))`, `Debug(CrumbFadeS(1.0))`, `Debug(PlacedSandFalls(false))`,
`Debug(SandWallPx(16))`, `Debug(PourRate(600.0))`, `Debug(WaterExitJump(1.0))`, `Debug(DunkToRearm(false))`, and the
M4 Crumble tab's: `Debug(Crumble(false))`,
`Debug(SupportHoldPx(33))`, `Debug(SupportTouchPx(1))`, `Debug(HeapHolds(false))`, `Debug(SupportWarnPx(40))`,
`Debug(SupportBudget(50))`, `Debug(SupportFullSweep)`, and slice 2's `Debug(BreakOff(false))` (unsupported blocks stay
put, the slice 1 world), `Debug(GraceTicks(6))`, `Debug(MaxPieces(200))`, `Debug(SeamMargin(128))`,
`Debug(BreakOffAtLoad(true))`, and slices 3–4's F5 Particles tab as `Debug(Particles(...))`: `Settle(false)` (resting
pieces stay pieces, the slice 2 world), `RestTicks(30)`, `RestSpeed(8.0)`, `RestSpin(0.2)`, `SnapAngleDeg(15.0)`,
`SnapToBlocks(true)`, `MaxParticles(5000)`, `ChipImpulse(...)`, `ChipMaxPx(0)` (no chips), `CrumbsFly(true)`,
`ClashSpeed(...)`, `ChipSpeedShare(...)`, `ParticleWaterDrag(...)`, `SplashAmount(Off)` (`Low`, `Medium`, `High`),
`SplashSpeed(150.0)`, `SplashThrowShare(...)`, `OnlyMiningCrumbsFade(false)` ·
`LandParticles` (every flying particle lands at once in its nearest free cell, as a save does first) ·
`Mark("name")` · `Check(...)` · `WatchStill(ticks: 300, tolerance: 0.01)` · `Report("label")` · `Screenshot("label")`
(characters Windows can't put in a file name, such as `:`, become `-` in the picture's name) · agent window only:
`SupportView(true)` (the F6 support view on, so a screenshot shows it; the F5 panel never shows in screenshots,
because macroquad draws it after the picture is taken) · `Colliders(true)` (F5 Crumble "show colliders": what the
physics engine sees, drawn over the world: piece rectangles cyan, terrain blocks green, the physics seam magenta) ·
`Save("name")` / `Load("name")` (M6: the game's own saving, into the script's own folder under
`target/agent/harness-saves/`, never `saves/`; deleted when the script ends. `Load` puts back what the matching
`Save` wrote, in place of the current world).

**Every script starts with break-off at load OFF** (M4 slice 2): rock the planet was made with floating (cave
ceilings and the like, 13 pieces' worth near seed 1's surface) stays put until something next to it changes, so old
scripts' "settled" and cost checks aren't upset by a cave collapsing far away. A script can switch it back on with
`Debug(BreakOffAtLoad(true))` as its first step.

**Checks:** `OnGround(true)` · `MovedX(min: 40, max: 140)` · `MovedY(min: 4, max: 200)` (positive = down) ·
`Peak(min: 83, max: 85, from: Start)` (the highest the player got since the last `Mark`: px above the mark, or with
`from: Start` the feet's height above the start corner; catches jumps a one-moment check would miss) ·
`WorldChanged` · `WorldUnchanged` · `ClientMatchesServer` · `ChunkSteps(min: 0, max: 900)` (below) ·
`SolidAround(dx: 16, dy: -8, radius: 0, min: 1, max: 1)` (water doesn't count as solid) · and, for sand and water (M3):
- `CountAround(what: Material("sand"), dx: 0, dy: -20, rx: 8, ry: 4, min: 1, max: 999)`: pixels of a kind in a
  rectangle centred (dx, dy) from the player's centre, reaching `rx` px left/right and `ry` px up/down. Add
  `from: Start` to measure from the start corner instead (fixed; doesn't move with the player). `what`: `Solid`,
  `Loose` (crumbs), `Material("water")` (crumbs of it included), `Firm("dirt")` (not counting crumbs).
- `Level(what: Material("water"), dx: 80, dy: -24, rx: 55, ry: 23, max_diff: 1, from: Start)`: the top pixel of
  `what` in each column of the rectangle; highest and lowest differ by at most `max_diff`.
- `InsideSolid(false)`: the player's box isn't inside sand or rock (not stuck).
- `ActiveChunks(min: 0, max: 0)`: how many chunks the sand simulation will look at next tick (0 = all settled; a
  still world costs nothing). Add `within: Some((8, 2))` to count only chunks at most 8 columns and 2 rows from the
  start corner's chunk (M4 slice 2: a cave collapse far below the test area isn't the test's business).
- `ChunkSteps(min: 0, max: 2200)`: the simulation's work since the last `Mark`, in chunk steps (every tick, the
  chunks it simulated, added up). Exactly the same on every run and every PC, unlike the µs timings, so a script
  can gate cost with it (V-0007).

and, for the support rule (M4, what holds blocks up; G-0015):
- `Unsupported(dx: 28, dy: -24, rx: 3, ry: 23, min: 5, max: 5, from: Start)`: strong blocks nothing holds up (red in
  the F6 view) whose 8 × 8 cell overlaps a rectangle like `CountAround`'s (`at:` works as well as `from:`).
- `SupportVisits(min: 1, max: 600)` and `FullSweeps(min: 0, max: 0)`: the support check's work since the last `Mark`,
  in blocks its searches looked at and in full sweeps (exactly repeatable cost gates, like `ChunkSteps`).
- `ClientSupportMatches`: the client's own full sweep (what F6 shows) equals the server's answer, block for block.

and, for falling pieces (M4 slice 2; a piece's pixels leave the grid while it moves, so these count them separately):
- `Pieces(min: 1, max: 1)` pieces now · `BrokenOff(min: 1, max: 1)` pieces broken off since the last `Mark` ·
  `PiecePixels(min: 384, max: 448)` pixels inside all pieces · `PiecesAwake(min: 0, max: 0)` pieces still moving ·
  `PieceTilt(min: 0, max: 5)` the most any piece is tilted, in degrees from level (a piece on its side is level).
- `PiecesIn(dx: 64, dy: -1, rx: 40, ry: 0, min: 1, max: 1, from: Start)`: pieces covering at least one pixel of a
  rectangle like `CountAround`'s (where a piece came to rest: on the sand, on the floor, on the player's head).
- `PixelsConserved`: every material's total, world AND pieces AND flying particles (slices 3–4), is exactly what it
  was at the last `Mark`. `PixelsTotal(material: "water", min: 1536, max: 1536)`: one material's total, world, pieces
  and particles.
- `MaterialTotal` (Spike 1 M0): on EVERY tick of the script so far, each material's total less what the tools made
  and removed (the server's ledger: dig, place, pour, vacuum, crumb fade) equalled its total at the start. The tools
  are allowed; anything else making or losing a pixel fails it. `WaterTotal`: the same for water only. **Every script
  checks this anyway:** a broken total, or the world's running material counts disagreeing with a full count (every
  120 ticks and at the end), adds a `Conservation` failure at the end of any script.

and, for Spike 1's water (M2, G-0023; `water_checks.rs`; "since the last `Mark`" unless it says "now"):
- `SurfaceDiff(a: (-40, 56, 7, 55), b: (40, 56, 7, 55), min: -2, max: 2, from: Start)`: the highest water in
  rectangle a minus the highest in rectangle b, px (positive = a's is higher); the rectangles are measured like
  `CountAround`'s. A U-bend's arms have levelled when it's within ±2.
- `Levelled(min: 1, max: 99999)` pixels the leveller moved · `BodyRescans(min, max)` water chunks rescanned (an exactly
  repeatable cost, like `ChunkSteps`) · `RescanPeak(max: 24)` the most in one tick · `RescanWait(max: 30)` the longest
  a changed water chunk waited, ticks · `Bodies(min, max)` bodies of water now · `FallSpeedPeak(min: 450, max: 600)`
  the fastest falling water went, px/s.
- The PASS line gains a water part when Spike 1's water did any work: pixels levelled, rescans (peak, longest wait),
  fall peak, rescans and levelling µs per tick, the worst tick and the full build of the bodies.
- `--water-model spike0` (e.g. `cargo run -p sa_harness -- --all --water-model spike0`) runs every script with
  Spike 0's water (water-lite): it adds `Debug(Water(Model(Spike0)))` before the first step. With it, all 85 of the
  scripts from before M2 print exactly their old fingerprints. `--floating-model spike0` does the same for Spike 1
  M3's floating rules (`Debug(Floating(Model(Spike0)))`).
- `Debug(Water(...))` changes the F5 Water tab: `Model(Spike0)`, `Levelling(Off | Slow | Medium | Fast)`,
  `RescansPerTick(24)`, `LevelTolerancePx(2)`, `FallingSpeedsUp(false)`, `FallTopSpeed(600)`, `FallAccel(900)`,
  `LevelMaxPerBody(64)`, `LevelMaxPerTick(256)`, `LevelKeepAwayPx(8)`.
- `InPiece(false)`: the player's box doesn't overlap a piece now. `NeverInPiece`: it hasn't on any tick since the
  last `Mark` (a tick where the server had to move the player out of a piece counts as inside).
- `ClientPiecesMatch`: the client's pieces are exactly the server's (ids, pixels, poses).

and, for settling and pixel particles (M4 slices 3–4; counts "since the last `Mark`" unless it says "now"):
- `Particles(min: 0, max: 0)` particles flying now (0 = every one has landed) · `ParticlesMade(min: 3, max: 12)` of
  every kind (settle clashes, chips, splashes, flying crumbs) · `Splashed(min: 20, max: 1000)` splash drops (pieces
  and players) · `Chipped(min: 3, max: 12)` pixels knocked off by hard landings.
- `Settled(min: 1, max: 1)` pieces that settled back into pixels · `Rubble(min: 180, max: 260)` settled pixels whose
  block couldn't be held, so they became loose rubble · `SettleTilt(min: 20, max: 40)` the angle the last piece
  settled at, in degrees off level (like `PieceTilt`).

and, for saves (M6, G-0018):
- `SameAsSaved`: after a `Load`, the world is exactly as at the matching `Save`: every pixel, every piece (pixels and
  exact pose), every player's position and speed, every material's total, the tick, and our copy of the world.
- `SaveChunks(min: 1, max: 4, near: Some((0, 0, 64)))`: the last `Save` held this many chunks (only chunks changed
  since the world was generated are saved). With `near`, every saved chunk must also overlap the square of radius
  r px round (dx, dy) from the player's centre ("one hole saves only the chunks it touched").
- `SaveBytes(min: 1, max: 10240)`: the last `Save`'s file size in bytes (10240 = under 10 KB). A script's saves all
  carry the same made-up time (fix run 20, `saves.rs` `SCRIPT_SAVE_TIME`), so the size is the same on every run.
  The PASS line ends with each save and load: bytes, chunks, pieces and milliseconds.

and, for ships (M5, G-0019; they look at the scenario's FIRST ship and first crate; "since the last `Mark`" unless it
says "now"; `Debug(Ship(...))` changes the F5 Ship tab: `Thrust(1.4)`, `Tilt(6.0)`, `SpinDamping(3.0)`,
`AimStrength(20.0)`, `BoardReach(32.0)`, `CrateCcd(false)`, `NetWeight(4.0)`):
- `RidingShip(true)` the player is riding · `CanBoard(true)` a seat is within reach (E would get you in).
- `PieceInside(inner: Crate, outer: Ship)`: the crate's middle is inside the ship's picture, on an empty pixel (in the
  hold, not outside the hull and not stuck in it).
- `ShipMovedX(min: 200, max: 420)` px right (the short way round the planet) · `ShipMovedY(min: -9999, max: -150)` px
  DOWN + (so this = rose at least 150 px) · `ShipTilt(min: -10, max: 10)` degrees now, clockwise + (tilting right is
  positive) · `ShipSpin(max: 1)` degrees per second now · `ShipFacesAim(max_deg: 5)` the ship's up points at most this
  far from the driven client's aim.
- `CrateMoved(min: 3)` px the crate moved inside the ship (in the ship's own frame) · `CrateCcd(true)` its continuous
  collision is on · `CratesPutBack(min: 0, max: 0)` times the crate safety net had to put a crate thrown out of its
  ship back in the hold (should never fire).
- Two clients: `SeesRiding(client: 1, player: 0, riding: true)` client 1 shows player 0 riding (`PlayerState.riding`).

and, for walking aboard (Spike 1 M3, G-0024; player 0's feet in the scenario's FIRST ship's own frame: u along the
deck, right +; "since the last `Mark`"):
- `FeetSlip(max_px_s: 1.0)` in every still second (no keys held) the feet slid at most this fast along the deck ·
  `OnGroundShare(min_pct: 95.0)` on the ground at least this share of the ticks · `FeetMoved(min: 15.0, max: 19.0)`
  the feet moved this far along the deck (walking 12 ticks covers 15–19 px on still ground).
- The test bench (no pilot needed): `Debug(Floating(TestPath(SlideRoll(lift_px: 80.0, speed: 300.0, roll_deg: 20.0,
  period_s: 2.0))))` drives the first ship along spike 004's path (also `Hover(lift_px)`, `Tilt(lift_px, roll_deg)`,
  `Off`); `Debug(Floating(PutOnDeck(ship: 0, u: 0.0)))` puts player 0 on its roof, u px from the middle.
- `Debug(Floating(Model(Spike0)))` (or `--floating-model spike0` for every script) switches every M3 rule off; with it
  every script from before M3 must print exactly its old fingerprint (the M3 scripts `walk-on-moving-ship` and
  `ship-lifts-a-guest` then FAIL, as they did before M3: that's their fail-first proof).
- Walking aboard (slice B) settings go through `Set`: `Debug(Set(key: "floating.aboard.feel", value: Float(100.0)))`
  (also `floating.aboard.frame`, `.feel_smoothing_s`, `.jump_off`, `.player_weight`, `.air_reach_px`,
  `.leave_margin_px`; F5 Water tab, "More"). With `--first '<that step>'` every script runs at that value.

and, for floating (Spike 1 M3 run 3, slices C–D; `floating_checks.rs`; `body` = `Ship` (the scenario's first ship) or
`Piece(n)` (the scenario's loose `pieces:` entry n, 0 = the first)):
- `Submerged(body: Piece(0), min_pct: 60, max_pct: 80)` the share of it under the waterline beside it now (the
  server's own number; a ship counts its hull AND its rooms) · `Bob(body: Piece(0), min_px: 1, max_px: 40)` how far
  it rose and fell since the last `Mark` · `RoomWater(room: 2, min: 200, max: 200)` the water in room 2 of the first
  ship now (rooms are numbered by their top-left pixel: the tiny ship's cockpit is 1, its hold 2; the test boat's
  cabin 1, bow hold 2, stern hold 3).
- Actions: `Debug(Floating(Tip(ship: 0, deg: 30.0)))` turns ship 0 to 30° (clockwise +), still;
  `Debug(Floating(FillRoom(ship: 0, room: 2, px: 200)))` puts 200 water pixels into room 2 (a tool: written in the
  ledger like a pour, so `WaterTotal` stays exact).
- Settings through `Set`: `floating.density_model` (`Choice("PerMaterial")` / `Choice("Average")`),
  `floating.buoyancy`, `floating.water_drag`, `floating.settle_afloat`, `floating.room_water_weight`,
  `floating.slosh_lag_s`.
- Scripts: `float-crate`, `sink-stone`, `float-waves`, `buoyancy-off`, `float-settle-afloat` (float-lab: planks float
  70% under and never settle, stone sinks and settles, a jump nearby makes the planks bob, the two switches);
  `boat-rights-itself` (float-boat: the test boat floats level, tipped 30° it's upright within 5 s);
  `no-world-blocks-in-rooms` (ship-pad: no block can be placed in the parked ship's hold; FAILS with
  `--floating-model spike0`, its fail-first proof); `room-water-lists`, `water-weight-off` (float-boat: 1,000 water
  pixels in the bow hold list it 12–25° toward the bow; with the weight off, under 1°); `room-water-rolls`
  (aboard-pad: 200 pixels in the rolling tiny ship's hold stay exactly 200, water total exact every tick).

and, for flooding (Spike 1 M3 run 4, D4–D6, `floating/flooding.rs`, `floating/room_news.rs`):
- `RoomWaterPeak(room: 3, min: 0, max: 0)` the most water in room 3 of the first ship on any tick since the last `Mark`
  (room 0 = all its rooms added up) · `RoomWaterLagPeak(max_deg: 60)` the furthest the room water's lagged roll was
  from the ship's own, the short way round (optional `min_deg`, gravity S1) · `BobPeriod(body: Ship, min_s: 1.0,
  max_s: 1.5)` one bob of the body since the last `Mark`, seconds (gravity S1) · `SeesRoomWater(client: 1, min: 1100, max: 2600, exact: true)` the room
  water pixels client 1 draws in the first ship now, and (`exact`) that they are the host's own pixels (a guest's
  news is up to 4 ticks old: ask for `exact` once the water is still).
- Actions: `Debug(Floating(OpenHole(ship: 0, bx: 0, by: 7)))` cuts block (0, 7) of ship 0's picture out of its hull
  (blocks counted as its layout's letters; a tool: the planks go in the ledger), so its rooms open there.
- Settings through `Set`: `floating.leak_speed`, `floating.leak_k`, `floating.leak_cap`, `floating.settle_on_ships`,
  `floating.aboard.push_water`.
- Scripts: `hole-floods` (float-boat: a hole 16 px under the water floods the bow hold in about 20 s and lists the
  boat toward the bow; the stern hold dry on every tick), `hole-floods-weight-off` (the same, weight off: level),
  `drains-out` (aboard-pad: a holed hold on dry land drains to the hole's level onto the floor),
  `room-water-rolls-over` (wrap-up finding 1: rolled past upside down, the water follows the short way round),
  `deck-under-waterfall-long` (E-0018: a 5 s jump hold under a pour on the deck stays one jump high),
  `net-flood-guest` (D6: a guest draws exactly the host's room water), `debris-on-deck` (finding 2: a stone on the
  ship's roof stays a piece), `driftmail-room-water` (finding 5: a posted ship takes its room water),
  `save-load-room-water` (finding 5: XFAIL until F2 saves room water).

and, for the sky as stored world (Spike 1 bridge, G-0025; `sky_checks.rs`):
- `SkyChunks(min: 4, max: 4)` sky chunks (above y = 0) stored now in the host's server's world. An untouched sky
  stores none; a chunk is stored once something is written into it, and stays until a load.
- `OrbitingPieces(min: 1, max: 1)` (bridge run 3, L3) pieces orbiting now: above the edge of space and moving sideways
  faster than half the circular speed at their height (Q-0030's wreckage keeps orbiting). The host's count.
- `SupportBand(min_rows: 8, max_rows: 1600)` (bridge run 3, L2) block rows above y = 0 that support (what holds blocks
  up) covers now: 0 = no band (no sky chunk stored below the edge of space, or `sky.blocks_hold` = anywhere ⚠).

**Fail-first scripts (`expect_fail`, Spike 1 M3).** A script written before the feature it checks can carry
`expect_fail: (until: "M3 slice B (…)", checks: ["FeetSlip", "OnGroundShare"])` next to `scenario:`. Its line then says
**XFAIL** and doesn't count as a failure, as long as only the named checks fail; any OTHER failure is a FAIL, and so is
the script passing (the feature has landed: delete the `expect_fail` line). WHY a marker rather than leaving the
script out of `--all`: it still runs every time, so its numbers stay in view, and it can't be forgotten once the
feature works. `walk-on-moving-ship` was the first (XFAIL in slice A; its marker went when slice B made it pass).

**Two clients (M7, G-0017).** Add `clients: 2` next to `scenario:` and the script's session **hosts**: client 1 joins
it through renet's in-memory pair (no sockets, no clock, so the same bytes every run). One tick is always: the guest
sends its input, the host reads it, ticks and sends each guest its outbox (inside the byte budget), the guest applies
what arrived. Client n is player n (the host is 0). Scripts without `clients` run exactly as before.
- Steps: `As(1)` the following `Hold`/`Release`/`Aim…`/`Select`/`…Tool` steps drive client 1 (`As(0)`: the host
  again) · `Join(1)` client 1 joins now (without a `Join` step it joins at the start) · `Leave(1)` it closes its window
  · `WaitUntilAgree(120)` run ticks until every client's world and pieces equal the server's; fails after 120 ticks;
  the log and the PASS line say how long it took (`agreed after 4 ticks`). Note: with F5 "most often a chunk is
  resent" at 3 ticks, a world that never stops changing (a long sandfall) never agrees at one instant: let it settle
  first (`collapse-lab`'s room trickles sand for 10–20 s, so its scripts wait 20 s).
- Checks: `ClientsAgree` · `BytesPerSecond(client: 1, max: 95000)` the most payload bytes to that client in any 60
  ticks in a row since the last `Mark` · `BytesTotal(client: 1, min: 1, max: 200000)` · `Backlog(client: 1,
  max_chunks: 0, max_age: 0)` chunks waiting now and the oldest wait in ticks · `NearChunksFresh(client: 1, radius:
  12, max_age: 15)` no chunk within 12 chunks of that player waited more than 15 ticks since the last `Mark` ·
  `NearPiecesFresh(client: 1, radius: 12, max_age: 30)` the same for new pieces and their poses · `Players(min: 2,
  max: 2)` players on the server · `SeesPlayer(client: 1, player: 0)` client 1 knows where player 0 is ·
  `SeesParticles(client: 1, min: 10, max: 100000)` the most flying particles client 1 drew at once since the last
  `Mark` (from the particle frames its outbox sent it: the host every tick, a guest inside F5 "burst share" of its
  budget, the particles nearest it first; merge of M4 slices 3–4 with M7) ·
  `PlayerBoxes(min: 1, max: 1)` player boxes in the physics world (a player who left leaves none) ·
  `TickBudget(max_ms: 16.7)` every host tick since the last `Mark` took at most that long (its server and outboxes;
  a time, so it depends on the PC: measured and printed in an ordinary run, judged by `--perf`). A failed
  `NearChunksFresh` lists the longest wait at each distance.
- `BytesPerSecond` and friends work for client 0 too (the host's own player, on the in-process link with no budget: what
  the same messages would cost on the wire).
- **Two windows over real UDP (M7 step C):** the agent window can host (`--host <port>`) and a second agent window can
  join it (`--join 127.0.0.1:<port> --settings target/agent/settings-guest.ron`); `net-window-host` and
  `net-window-guest` are the two halves of that check (their headers have the commands). Without a window they just
  play alone.

**The start corner** is the top-left of the scenario's start block on the ground row: scenario `structures` are
measured from it too (see any `scenarios/*.ron` header), so `AimStart(28, -44)` points into the structure block
`x: 3, y: -6`. The report's PASS line also shows the sand simulation's time per tick (`sim avg / max µs`), the
most chunks it had awake, and its whole work in chunk steps; then the support check's time per tick
(`support avg / max µs`), its block visits and its full sweeps (M4); then the pieces (M4 slice 2): how many broke off
and the most at once, their time per tick (`pieces avg / max µs`: physics step, footprints and break-off), the physics
step alone, the real encoded bytes of the piece messages (M7; an estimate before); then settling and particles (M4
slices 3–4): pieces settled, the slowest from breaking off to settled (ticks), the slowest tick in which a piece
settled and the settling alone (µs), the most particles flying at once, the `ParticleFrame` bytes in the run and in
the busiest tick; then (M7) `bytes P0 … P1 …`: what each client was sent in total, in its busiest second and on
average, the outboxes' time per tick, how long any `WaitUntilAgree` took, and the world fingerprint (world + pieces:
the same script run twice must print the same fingerprint).

A failed check is written down and the script carries on, so one run shows everything that's wrong.

## The scripts
| Script | Checks |
|---|---|
| `dig-hole` | digging under both feet makes a hole and the player drops into it; client = server |
| `walk-right` | one second of running covers 40–140 px and leaves the world alone |
| `stand-still` | no jitter while standing, at Earth and Moon gravity (the M2 bug) |
| `place-block` | placing stone beside you fills that spot; client = server |
| `sand-falls` | digging out the shelf under a tub of sand pours it onto the floor; nothing lost; it settles and sleeps. *M4 slice 2: `Debug(BreakOff(false))`: the tub floats in the sky (scenario older than M4), so digging its shelf would now drop the whole tub as a piece; this script is about sand pouring* |
| `sand-rests-on-player` | falling sand rests on your head (never inside you); the pile beside you slows you (M3b), holding jump struggles up while you walk out; what was on your head falls |
| `sand-shaft-climb` | buried under sand in a narrow shaft, holding jump struggles up through it and hops out on top (sand never traps you, Q-0014 A1) |
| `sand-buries-you` | with the F5 switch "sand buries you" on, the same jumps get nowhere |
| `placed-sand-falls` | a placed sand block falls; with "placed sand falls" off, the next one stays (Q-0014 C1) |
| `water-levels` | water poured into a basin covers its floor, levels to within 1 px, loses nothing, none spills over the walls, sleeps |
| `swim-up` | sink to the bottom of a pool, hold jump to swim up, sink back; with swimming off a jump is just a jump. *Updated for the exit jump (X-0017): after 40 ticks you're now in the exit jump's arc (−82 px), so the first `MovedY` allows up to −90 (was −60)* |
| `crumbs-fall` | mining a block leaves a 2×2 nub touching nothing: it falls as loose crumbs (I-0059). *M4 slice 2: starts with `Debug(BreakOff(false))`: its ledge floats (scenario older than M4) and would now fall as a piece; this script is about crumbs* |
| `crumbs-fade` | with a 1 s fade time, those crumbs are gone 10 s later; the floor is untouched. *M4 slice 2: `Debug(BreakOff(false))`, same reason as crumbs-fall* |
| `crumbs-pack` | 192 loose crumbs land in a heap; block cells with ≥ 48 of them pack into solid dirt |
| `crumbs-fly` | feature M3-crumbs: with F5 Particles "crumbs fly" on, mining the crumbs-ledge nub throws 4–40 flying particles (21 on 17 Dec); they all land as loose pixels with nothing made or lost (`PixelsConserved`), lie on the floor, and still fade (fade set to 1 s after landing). Fails with the switch off (0 made). `Debug(BreakOff(false))` like crumbs-fall |
| `sandstorm` | benchmark: 49,152 px of sand drop and pile up; reports sim time per tick; nothing lost; settles |
| `sand-wall-stops-you` | M3b: 20 px of sand leaning on your side (≥ the 12 px wall depth) stops you dead sideways; a jump gets you on top |
| `sand-shallow-slows-you` | M3b: 8 px of sand leaning on you slows you to under half speed; on top of it you walk at full speed |
| `sand-feet-sink` | M3b: standing on deep sand your feet sink 3 px with footprint heaps either side; walking on still works; nothing lost |
| `sand-landing-cushion` | M3b: walking off a 120 px pillar onto sand sinks you ~9 px (more than standing); you can get out |
| `sand-struggle-up` | M3b: buried under a heap, holding jump struggles up a few px at a time (not a jump), out on top within 6 s |
| `moon-sand-falls-slower` | M3b: on the Moon a placed sand block drifts down (~7 px in 12 ticks); on Earth it falls ~42 px; Moon sand still settles and sleeps |
| `pour-and-vacuum` | M3b test bench tools: pour sand (240 px/s), vacuum it up, pour and vacuum water; the vacuum never takes stone |
| `bench-sand-into-water` | M3b test bench: sand poured into the water bay sinks to the bottom, water ends on top and level; nothing lost; settles. *M4 slice 2: "settled" now counts only chunks near the bench (`within: Some((8, 2))`): the sand it wakes falls into the cave below, disturbs rock the planet was made with floating, and 3 pieces break off there and start a long sandfall, which isn't what this script tests* |
| `water-wade` | water-lite: walking into the wading pool pushes its surface up (the water you push aside) and leaves your box dry; it settles with you in it; walking out, it falls back level; nothing lost |
| `water-push-off` | water-lite: with F5 "push water" off, the same walk (checked: you really walked in) leaves the surface where it was and the water inside your box (the old water) |
| `moon-water-levels-slower` | water-lite: on the Moon the water-levels lump is still moving after 3 s (Earth: asleep by then; Spike 0 measured 8 s against 1.3 s); it still ends level, with none spilled, and sleeps |
| `water-jump-in` | V-0007: running and jumping into the dive pool's deep end raises its surface (rows above the old level get water); walking out up the steps, it falls back level; all 2,016 px kept; sleeps |
| `water-exit-jump` | Hearty's play-test of water-lite (X-0017): swimming up from the bottom with jump held, the moment your feet leave the water you get a normal jump (feet peak 83 px above the pool floor, 56 px deep); holding jump 4 s more only treads water (no second launch); let go and sink fully under (the dunk), hold jump from that shallower depth: the second exit jump peaks at exactly the same height; nothing lost |
| `big-pool-swim` | V-0007 benchmark/gate: in a 3-chunk-wide, 128 px deep pool, walking the bottom costs ≤ 100 chunk steps (was 876) and swimming along the surface ≤ 2,200 (was 3,217), ≤ 9 chunks awake mid-swim (was 12–13); nothing lost; level to 2 px; sleeps |
| `moon-big-pool-swim` | V-0007 gate: the same swim on the Moon: bottom walk ≤ 100 chunk steps (was 876), surface swim ≤ 1,800 (was 2,434); sim time about a sixth of before (finding 2); nothing lost; sleeps |
| `half-block-holds` | M4 (B1): in the support lab a pillar on a 32-pixel base is held, one on 31 is unsupported; with F5 "hold" at 33 both are, back at 32 the first is held again (one full sweep per change); client = server; nothing falls yet |
| `cut-free-side` | M4 (B1): a ledge carved free along its wall except 2 touching pixels is held, with 1 it's unsupported; F5 "touch" at 1 holds it too |
| `dig-out-the-base` | M4: the player mines a 6-block pillar's bottom block: the 5 above turn unsupported, found by searching alone (≤ 600 block visits, no full sweep); client = server. *M4 slice 2: `Debug(BreakOff(false))`: it tests finding them (they stay red); `collapse-tower` is the same dig with falling* |
| `slab-on-sand` | M4 (A-0015): a stone slab resting on a sand bed is held; vacuum all the sand away and it's unsupported (no full sweep); client = server. *M4 slice 2: `Debug(BreakOff(false))`, same reason; `piece-on-sand` tests a piece landing on sand* |
| `collapse-tower` | M4 slices 2–3: mine the one-block neck under a 2 × 8 block tower: after the 0.1 s grace it breaks off as ONE piece (its 1,032 stone pixels leave the grid), falls and rests on the floor; slice 3: half a second later it settles back into pixels on the block grid, held as ground; ends with 0 pieces and 0 particles, asleep, nothing breaks off again; every material's total (world + pieces + particles) conserved; the player never inside it; client = server, pieces match |
| `overhang-breaks` | M4 slice 2: an overhang touching its cliff by 1 pixel rests on a stone prop; mine the prop's bottom block: overhang and prop break off together as one piece and fall; the cliff keeps its pixels; conserved; never inside |
| `piece-on-sand` | M4 slice 2: a shelf drops 24 px onto a sand bed and rests ON it (none of the 1,536 sand pixels dug into or lost); conserved; never inside |
| `piece-into-water` | M4 slice 2: a shelf drops into a water bay, sinks to the bottom, and the water it displaces rises round it: all 1,536 water pixels kept; conserved; never inside; at rest |
| `standing-under` | M4 slice 2: a shelf drops onto the player's head: it stops there, about level, and the player is never inside it (not one tick); walking out, the shelf drops to the floor behind them; conserved |
| `seam-collapse` | M4 slice 2 (seam window, D-0020): a tower across the planet's wrap seam (block columns 1023 and 0) falls as ONE piece and rests flat on the floor on both sides of the seam; conserved; client = server |
| `settle-tilted` | M4 slice 3: in the tilt lab a slab drops onto a ledge and rests about 30° off level; half a second later it settles through three shears at that angle (too far from level to snap); about half its pixels are in weak blocks and become rubble; conserved (world + pieces + particles); 0 pieces, 0 particles, nothing red, asleep |
| `settle-unheld` | M4 slice 3: in the chandelier room a slab drops onto the player's head; when it settles nothing holds its blocks up, so all of it becomes rubble that slides off; `Pieces` stays 0 for 10 s (no break-off loop) and none of the rubble fades even with 1 s crumb fading; conserved; asleep |
| `debris-particles` | M4 slice 3: in the fall lab a slab falls 10 blocks onto stone: the hard landing chips 3–12 pixels off; they fly, land and become loose stone again; conserved at every check; 0 particles left |
| `splash` | M4 slice 4: in the fall lab a slab falls 11 blocks into the water bay and throws water out as particles (splash amount medium); every drop lands back; the water total (world + particles) never changes; level and asleep |
| `player-splash` | M4 slice 4 (A-0017: players splash): walking off the high-dive tower into the pool splashes; with splash amount off an exit jump that falls back in throws nothing; back on medium the same jump splashes; water total unchanged; level and asleep |
| `save-load-dig` | M6: dig a hole, place two stone blocks, pour sand; save while it falls (only the chunks round the dig are saved); jump out and dig elsewhere; load: exactly the saved world and tick, the player where they stood, client = server; the sand keeps falling and settles, nothing lost |
| `save-load-pieces` | M6: in the drop lab, save while the slab falls fast and again while it tips over the peg; load either: exactly the saved slab (pixels, pose, speed), every material's total as saved; it lands on the floor again, conserved, never inside |
| `save-load-water` | M6: save the water pool while it sloshes; once it has settled, load: the sloshing moment exactly, still moving; it ends level, all 1,536 px kept, none spilled, asleep |
| `save-small` | M6: the default planet untouched saves 0 chunks and under 10 KB; one dug hole adds only its 1–2 chunks (under 20 KB); loading it gives the same world |
| `net-join` | M7 (2 clients): client 1 joins the default planet and appears next to P0; both walk opposite ways; both agree with the server; each sees the other; ≤ 95,000 B/s to the guest |
| `net-idle` | M7 (2 clients): standing still after the catch-up, the guest gets ≤ 6,000 B/s (positions only) and nothing waits |
| `net-collapse` | M7 (2 clients): collapse-tower with a guest watching (it appears at the scenario start: 3 blocks right is the tower); ≤ 95,000 B/s and near chunks ≤ 15 ticks old while digging and while falling; agrees within 2 s; pieces match; conserved |
| `net-late-join` | M7: the tower falls first, then client 1 joins: Welcome rebuilds the planet, then only the changed chunks and the resting piece come; agrees (4 ticks, 6.4 KB); nothing left waiting |
| `net-many-pieces` | M7 + scale review M5: the `many-islands` room's 300 floating islands let go at once (200 break off, the rest wait for a slot), pile up, chip and settle back into pixels (settling and chips on): ≤ 95,000 B/s to the guest (was 381 KB/s of piece messages alone), near chunks ≤ 15 ticks, near pieces ≤ 30 ticks; ≥ 250 settled in 10 s, none left once agreed. Passes with settling since the settle budget (F5 Particles "settle px a tick", 256, lowest pieces first) and creeping poses' lower priority (near chunks 20 → 13 ticks; numbers in the script's header) |
| `net-splash` | M4 slices 3–4 + M7 (2 clients): the splash set-up with a guest watching: the host draws every drop, the guest sees the splash too (particle frames on its fast channel inside the burst share); ≤ 95,000 B/s to the guest; once everything has landed and settled the guest draws none, agrees with the server, water total unchanged |
| `save-load-particles` | M4 slices 3–4 + M6: save while splash drops fly: saving lands every drop first (none left, every total unchanged, our copy updated at once); after the slab has settled, load: exactly the saved moment, nothing in the air; it settles again, nothing made or lost |
| `net-guest-digs` | M7 step D: on the arena's stone floor the guest digs a hole under itself and places a dirt block beside it; the host's world shows both (its input travels with the last 3 ticks in every message); client = server; the host never moved |
| `net-seam` | M7 step D: `net-collapse` on `seam-tower`: the tower falls across the wrap seam; ≤ 95,000 B/s, near chunks ≤ 15 ticks while digging and falling; agrees within 2 s; pieces match; conserved |
| `net-support-lab` | M7 step D: `support-lab` with break-off at load ON and a guest from the start (the biggest collapse we have: 16 pieces, the caves' sand round the planet); ≤ 95,000 B/s throughout; agrees within 2 s of settling |
| `net-slosh` | M7 step D: `slosh-tank`: the host vacuums the held-sand gate from the top down, the water surges across the 4-chunk tank (≥ 1,000 of its 4,608 px reach the far side) and settles; ≤ 95,000 B/s, near chunks ≤ 15 ticks; agrees within 2 s |
| `net-sandstorm` | M7 step D: `sandstorm` with a guest: ≤ 95,000 B/s; how late near chunks get is reported with a loose 30-tick ceiling (a sandstorm is 3–5× over budget, so pass rule 4, which is for collapses, isn't applied: measured 14 ticks within 4 chunks, 17 at 5–6); catch-up time after settling reported |
| `net-leave` | M7 step D: the guest leaves: its player and its physics box go; it joins again as P1, is caught up and agrees |
| `collapse-budget` | M4's planned script (built with M7): `support-lab` with break-off at load and a guest: every host tick in the first 10 s ≤ 16.7 ms (measured: slowest 5.9 ms, average 0.7 ms); ≤ 95,000 B/s |
| `net-window-host`, `net-window-guest` | M7 step C: the two halves of the real two-window check over UDP (agent windows; see above). Alone they just wait and take pictures |
| `ship-lift-off` | M5-1 (Hearty's pass condition): walk to the ship, E gets you in, 2 s of W lifts it 500 px with two taps of A to keep it level (the crate's weight tips a thrusting ship right), brake and let go above the pad: it lands upright and rests as a ship (2 pieces, none settled or chipped), crate in the hold, conserved; E puts you beside it, on the ground, not in rock or the hull |
| `ship-tilt` | M5-1 keys: D tilts the ship right (15–60°), A left; let go and the spin dies down; it lands, crate inside, nothing chipped |
| `ship-mouse` | M5-1 mouse controls: the ship turns its up to face the pointer at 45° right, 45° left and straight up, within 5° and without swinging past, while W still climbs; crate inside, the safety net never fires |
| `crate-in-hold` | M5-2: a hop, hard tilts both ways and a rough tilted landing slide the crate ≥ 3 px about inside the hold; it ends inside, continuous collision on, the safety net never fires; 2 pieces, conserved, client = server |
| `ship-exit` | M5-1: E while riding puts you back where you got in (the seat's side); with that spot filled with stone you're put out on the far side instead; never in rock or the hull, on the ground after |
| `ship-seam` | M5-1: three mouse-steered hops carry the ship 281 px right, across the planet's wrap seam, and it lands upright on the far side with its crate; nothing lost; you get out standing on the far side |
| `save-load-ship` | M5 + M6: save while flying with the thruster firing; land; load: exactly the saved moment (SameAsSaved), still riding, still flying; it lands upright again, crate inside with continuous collision back on, conserved; E gets you out |
| `net-ship` | M5 + M7 (2 clients): a guest watches the host get in, fly and land: it sees the host riding, agrees with the server mid-flight (0 ticks' wait) and after landing, near pieces never wait; ≤ 95,000 B/s to the guest (peak 8,580) |
| `net-guest-flies` | M5 + M7 merge (2 clients): the GUEST walks to the ship, E gets it in (its keys travel in `Inputs`, the last 3 ticks each), W lifts the host's ship ≥ 60 px (measured 127), it lands and gets out; host and guest both see it riding, then not; agrees mid-flight and after landing; ≤ 95,000 B/s (peak 9,245) |
| `walk-on-moving-ship` | Spike 1 M3 A1 (fail-first; passes since slice B): on the `aboard-pad` scenario the test bench lifts the tiny ship 80 px and drives spike 004's path (hover 1 s, slide right at 300 px/s, then slide and roll ±20°) with you on its roof; P8 wants slip < 1 px/s, on the ground ≥ 95%, 12 ticks of walking (from standing) = 15–19 px each way. Before slice B (as spike 004's "today" row): slide 300.03 px/s and 87.1% (off the roof 7 ticks into the slide); roll 350.30 px/s. Slice B, feel 0 / 50 / 100%: slip 0.00 px/s in every phase, 100% on the ground, walks +17.22/−17.22, +17.22/−16.82, +17.23/−16.31 px. Conserved, never inside rock |
| `walk-on-moving-ship-feel0` / `-feel100` | Spike 1 M3 slice B: the same path and checks with `floating.aboard.feel` at 0% (nothing felt) and 100% (⚠ exact: a roll pulls you along the deck). Both: slip 0.00 px/s, 100% on the ground; walks +17.22/−17.22 and +17.23/−16.31 px. FAIL with `--floating-model spike0` |
| `ship-lifts-a-guest` | Spike 1 M3 B2 (outside review PH-02; 2 clients): you stand on the tiny ship's roof while the guest gets in and thrusts up for a second; the ship must rise ≥ 50 px with you on it (measured 81.5), slip 0.00 px/s, on the ground 100%, never inside it. `--floating-model spike0`: FAIL, the ship rises 0.4 px (your box pinned it) |
| `visual-bench` | Visual bench (G-0028): the `visual-bench` stage's lanes in motion for the look pictures (one agent-window run per look, see the end of this file): 4 pieces, something tilted 10–60°, a splash, nothing made or lost |
| `scenario-menu` | Scenario menu (G-0029): agent-window pictures of the F1 menu: open, filtered by "sand", the Water category, and `sea` after Enter loaded it (see the end of this file). Headless it just stands on the default planet |

**Slices 3–4 and the slice 2 scripts.** `overhang-breaks`, `piece-on-sand`, `piece-into-water`, `standing-under`,
`seam-collapse`, `seam-crowded`, `fringe-on-head` and `walk-into-piece` test pieces as pieces, so they start with
`Debug(Particles(Settle(false)))` and `Debug(Particles(ChipMaxPx(0)))` (and `piece-into-water` with
`SplashAmount(Off)`): the slice 2 world, where a landed piece stays a piece. M6's `save-load-pieces` does the same
since the merge (it follows the slab on the floor after each load).

**Scenarios made for M5:** `ship-pad` (a flat stone floor 200 blocks wide with the sky cleared, and the tiny ship 6
blocks right of the start with a loose crate in its hold), `ship-seam` (the same pad 24 blocks short of the planet's
wrap seam, the floor running across it).

**Scenario made for Spike 1 M3:** `aboard-pad` (spike 004's walk-aboard pad: `ship-pad`'s floor with the sky cleared
400 blocks to the right, so the test bench can slide the tiny ship 2,400 px, and one-block stone steps up to a ledge
level with the ship's roof, for slice B's walk-off-the-ledge-onto-the-roof script).

**Scenarios made for M4 slices 3–4:** `tilt-lab` (a slab that comes to rest about 30° off level on a ledge's corner),
`chandelier` (a slab hanging over the player's start), `fall-lab` (a pillar with a slab hanging off each side: one
over stone, one over a water bay; built as `drop-lab`, renamed when merging because M6's `drop-lab` came first),
`high-dive` (a tower beside a pool, to jump in from high).

**Scenario made for M6:** `drop-lab` (a stone slab hanging high over a floor with a peg under its left end; sand
beside it falls at once and wakes it, so it breaks off and falls, tips on the peg and lands: a piece in mid-air to
save).

**Scenario made for M7:** `many-islands` (300 stone islands, 2 × 2 blocks each, floating in a 30 × 10 grid in a big
cleared room right of the start). Step D: `slosh-tank` (a stone tank 4 chunks wide, water 6 blocks deep at its left
end held back by a gate of held sand; vacuum the gate and the water surges across).

**Scenarios made for M4 slice 2:** `collapse-lab` (a tower on a one-block neck, an overhang on a prop),
`shelf-over-sand`, `shelf-over-water`, `shelf-overhead` (a stone shelf hanging off a short wall over a sand bed, a
water bay, and the player's start), `seam-tower` (a tower standing across the wrap seam).

**Scenario made for M4 slice 1:** `support-lab` (one of everything the support rule must get right, built across the
wrap seam: pillars on 32- and 31-pixel bases, ledges held by 2 and 1 touching pixels, an arch, a slab on a sand bed,
a lump hanging under sand, a pillar to dig out; 11 red blocks at load).

**Scenarios made for the water-lite review fixes (V-0007):** `big-pool` (a tank 3 chunks wide holding 128 px of
water, the player on the bottom), `dive-pool` (a pool with a straight side to jump in from and 4 px steps to walk
out on; deep end 32 px).

**Scenario made for water-lite:** `water-wade` (a shallow pool with 4 px steps you can walk into and back out of).

**Spike 1 M0 scripts** (plan G-0020): `place-in-pool` (stone placed under water pushes the water aside: 1,536 px
before and after, every tick; failed before M0, 1,536 → 1,472) · `place-in-pool-refused` (with
`PlaceIntoLiquid(Refused)` nothing goes into the water; a block still goes into air) · `tools-ledger` (dig, place,
pour, vacuum and crumb fade all in the ledger; `MaterialTotal` every tick) · `zone-return` (zone 1 tile, Moon: run 25
chunks away from a collapsing sand tower; the work while away is gated, 849 chunk steps against 3,415 with the zone
off; back, the pile is settled and asleep) · `zone-return-full-speed` (the same with far chunks at full speed, for the
comparison) · `zone-guest` (far chunks asleep, the host away, a guest by the tower: the guest's zone keeps it going).
Scenario `zone-track`: a 272-block flat floor and a hanging sand tower.

**Spike 1 M2 scripts, run 1** (plan G-0023; Spike 1's water: bodies that level, falling that speeds up, a sea):
`water-sleeps` (big-pool: swim, stop; 6 s later nothing awake, no body rescanned, nothing levelled) · `u-bend-levels`
(dig the plug: both arms within 2 px in 10 s; FAILS with Spike 0's water, 22 px apart) · `u-bend-spike0` (the same
with Spike 0's water: still ≥ 20 px apart, nothing levelled) · `u-bend-seam` (a U-bend across the wrap seam) ·
`tanks-level` (three tanks joined by a pipe level; the sealed tank beside them never changes) · `level-cost-cap`
(slosh-tank's dam break: ≤ 24 rescans a tick, no chunk waits more than 30 ticks; level each side of the leftover
sand) · `bench-sea-levelling` (sea-wrap: dig into the dry chamber; the planet-wide body fills it; rescans gated) ·
`sea-starts-asleep` (the generated sea sleeps and holds exactly the generator's 351,880 px) · `save-load-sea` (dig a
beach hole, save while the sea pours in, load: same as saved) · `net-sea-join` (a guest joins the sea for within 5% of
a dry join's bytes) · `waterfall-speeds-up` (a stream down a 400 px shaft reaches 450–600 px/s) · `u-bend-rates`
(B0's look experiment: slow, medium and fast levelling with screenshots; run it in the agent window).
Scenarios: `u-bend`, `u-bend-seam`, `tanks`, `waterfall`, `sea` (a beach on the normal planet with a sea 40 px up),
`sea-wrap` (the planet drowned 330 px up, with a dry chamber under the start; benches only). Changed:
`moon-water-levels-slower`'s "still moving" check moved from 8 s to 3 s (Spike 1's water settles sooner; every level,
spill and asleep check unchanged).

**Spike 1 M2 scripts, run 2** (waves, the current map, the soak; 107 scripts in all after run 2): `waves-calm` (P6: jump into the dive pool; the
ripple runs out, every spring at rest within 3 s, the window's springs equal the server's every tick) ·
`waves-lively` (still moving at 3 s, calm by 8 s) · `waves-off` (no spring, no wave bytes) · `net-waves` (a guest
draws the host's ripple for about 200 B/s; both at rest once calm) · `wake-behind-swimmer` (swim along big-pool's
surface: a wake behind you, gone within 2 s of stopping) · `no-self-push` (after stopping you never drift further than with
currents off + 2 px; measured off 11.7, gently 4.7, strongly 11.3) · `slosh-push` (a MEASUREMENT: slosh-tank's rush carries a standing
player under 1 px with push "gently"; pixel flow writes currents that flip block by block) · `water-soak` (two
minutes in the sea: dig a channel the sea pours into, swim, climb out, jump in; nothing made or lost, calm at the
end). `net-sea-host` / `net-sea-guest` (the two-window check on the sea, agent windows over UDP like `net-window-*`:
each jumps into the sea and takes pictures of the ripple; the guest's ripple is drawn from the kicks the host sends.
Alone they just play and pass). `water-sleeps` now also checks no springs and an empty current map at the end. `save-load-sea` checks the
bodies are built at load, not in the first tick (`BodyBuilds`).
New checks: `Springs`, `SpringsPeak`, `WaveHeightPeak`, `CurrentBlocks`, `CurrentPeak`, `SeesWaves`, `WaveBytes`,
`WavesMatch` (`sa_harness/src/water_checks.rs`).

**Scenarios made for M3b:** `test-bench` (Hearty's bench: a stone room with sand, water and sand-under-water bays),
`sand-depths` (sand leaning on both sides of you: 20 px left, 8 px right), `sand-bed` (40 px of loose sand),
`sand-landing` (the same bed and a 120 px pillar to step off), `sand-burial` (a lump of sand drops on you).

**Spike 1 M1 scripts** (plan G-0022, run 1 = slices A and B): `orbit-holds` (P5: `SetOrbit(2000, 3756)` puts the
tiny ship on its orbit; ten laps later every lap's lowest and highest points are within 1% of the first lap's
(`OrbitDrift`, measured 0.008%) and a lap takes 23.4–25.8 s (`LapTime`, 24.585 s); then with `OrbitMaths(false)` the
same start falls back, `Laps(max: 0)`) · `lost-above` (with the lost-above line at its lowest, 4,000 px, an empty ship
on an orbit rising to 5,000 px is frozen where it crosses and counted once: `LostAbove(1..1)`; a ridden ship meets a
ceiling instead, unit test `a_ridden_ship_stops_at_the_lost_above_line`) · `orbit-sandfall` (outside review P-01:
the only player rides a ship in orbit 2,000 px up while a sand column falls 920 px below; every quarter second no sand
is beside the column in mid-air. Failed before the zone reached the whole column: up to 513 px shed sideways).
New checks (`space_checks.rs`): `ShipHeight`, `Laps`, `LapTime`, `OrbitDrift`, `LostAbove`, `SeamFallbacks`; they look
at the flown ship (the one ridden, else the first); put the `Mark` after a `SetOrbit`. Scenarios: `orbit-lab`
(ship-pad's floor, the tiny ship with no crate), `orbit-sandfall` (a tall cleared cavern, a hanging sand column, the
ship).

**Spike 1 M1 run 2 scripts** (slice C, driftmail): `lost-above` now sets `LostToSpace(KeepFrozen)` (run 1's rule, the
off switch) · `lost-above-driftmail` (the default: the empty ship crossing the 4,000 px line is written as one RON file
into the script's own outbox, `target/agent/harness-saves/…/outbox/`, deleted after the run, and leaves the world:
`Exported(1..1)`, `OutboxFiles(1..1)`, `Pieces(0..0)`, every tick `MaterialTotal`) · `reentry-glow` (the reference dip
`SetOrbit(900, 2600)`: `HeatPeak(0.6..0.8)` (measured 0.700), cooled under 5% after landing, nothing made or lost;
with `ReentryHeat(Off)` `HeatPeak(0..0)`) · `air-terminal` (dropped still from 1,400 px, 140 px above the pad: 895 px/s
with air, 975 px/s with `AirDrag(0.0)`) · `sky-exit` (E at 900 px up puts you out; you land on the pad within 5 s) ·
`sky-exit-refused` (at 2,400 px, above the edge of space, E is refused: `ExitRefused(1..1)`) · `preset-load` (the
`thick-air` preset slows the drop; `spike1-defaults` puts it back). New checks: `Heat`, `HeatPeak` (hottest since the
`Mark`, checked every tick), `Exported`, `OutboxFiles`, `ExitRefused`, `TopSpeedTicks`, `ShipSpeed`, `OrbitLowest`
(the coasting path's lowest point). New step: `Preset("name")` (reads `presets/<name>.ron`; scripts never write
presets). New flag: `--first '<Step>'` runs a step before every script's own (e.g.
`--first 'Debug(Space(SubstepsFrom(FastestAnywhere)))'`), to prove which setting changed a fingerprint.

**Spike 1 M1 run 3 scripts** (C10, slice D/E): `launch-to-orbit` (scenario `launch-pad`: walk to the ship, get in,
4 s straight up, coast 1 s turning level, burn level until the path's lowest point is 1,650 px up: engine off 6.08 s
after lift-off, orbit 1,674 × 2,761 px, never at the 960 px/s top speed; 25 s later it has lapped once with the same
lowest point and the crate still in the hold. Key timings from a throwaway grid search of 48 launches, written up in
the script's header). Scenario: `launch-pad` (ship-pad's floor and the tiny ship with its crate, for the try-it).
`reentry-ride` (D4/D5: ride the reference dip `SetOrbit(900, 2600)` from the pad: the gauge, the glow and the path
line in 4 screenshots; `HeatPeak` 0.6–0.8, measured 0.717) · `save-mid-orbit` (E1: save in orbit, load:
`SameAsSaved`, same lowest point, a lap later still in orbit; heat isn't saved, see the header) · `net-orbit` (E2,
2 clients: the host flies to orbit, a lap, a backwards burn and a hard landing while the guest watches; agreement at
4 waypoints, `SeesHeat`, ≤ 90,000 B/s peak, ≤ 15,000 B/s average (measured 8,606 / 8,190), `TickBudget` 8 ms) ·
`net-guest-orbit` (E2: the guest hops straight up past the edge of space and back; agreement at 3 waypoints,
measured 8,610 / 8,300 B/s). New checks: `SeesHeat(client, min, max)` (hottest the flown ship looked to that
window since the mark) and `BytesAverage(client, max)` (average payload B/s to that window since the mark).

**Spike 1 M1 run 4** (full air, Hearty's Q-0025 option 1): three Spike 0 ship scripts had key timings made for a world
without air, and their braking burns met the pad on a corner. Their INPUTS were re-timed with a throwaway grid probe;
every tilt, lean and distance range is unchanged (a WHY comment beside each change gives the measurements and how wide
the passing band is): `ship-lift-off` coasts 57 ticks before the braking burn (was 72) · `crate-in-hold` burns from the
start of the hard left (24 ticks, was 16), then a 3-tick tap right and 10 ticks more (were 6 and 30), so the lean is
made in the air · `ship-seam` leans right 36 ticks and brakes 20 per hop (were 30 and 30). New check:
`ShipFallSpeed(min, max)` (the up-and-down part of the flown ship's speed only, px/s, falling +), so a script can brake
by it: `net-guest-orbit` now brakes from 700 px up and touches down at about 160 px/s (`ShipFallSpeed(0..250)`,
`ShipTilt(-10..10)`) instead of landing at 840 px/s on its side. `net-orbit` keeps its hard landing (it still moves
sideways fast near the ground; its header says what was tried).

**Spike 1 bridge scripts** (run 2, slice K: the sky is stored world, G-0025). Scenario `sky-lab` (seed 1, you start
on a stone platform 24 × 2 blocks, 1,798 px above the ground, the tiny ship parked at its right end; run 3's L4 added a
2 × 2 rock that drops onto the deck at the start and a stone shelf on one pillar 600 px under the platform's left end,
1,200 px above the ground: 15 sky chunks stored at the start). `save-load-sky` (K3: dig and place on the platform,
`Save`, play on 5 s, `Load`: `SameAsSaved` covers the sky, `SkyChunks(15..15)`; the save holds the new `!sky` section)
· `net-sky` (K4, 2
clients: the host digs and places on the platform, the guest's copy agrees; no message changed; ≤ 90,000 B/s) ·
`sky-landing` (K6: the ship rests on the platform, lifts off, drops back and comes to rest on it upright; E is refused
up there, M1's edge-of-space rule) · `sky-look` (K7: screenshots from the deck, from the ship above the platform and
from orbit, for the agent window). New check: `SkyChunks(min, max)` (above). An untouched sky changes nothing: every
older script's fingerprint and byte counts are as before.

**Spike 1 bridge scripts, run 3** (slice L: things moving in the sky, G-0025; all on `sky-lab`). Sand and water:
`sky-sand-pile` (L1: 2.5 s of Pour on the deck piles up and sleeps within 20 s) · `sky-sand-drift` (L1: sand poured
past the left edge drifts down onto the shelf; nothing hangs in mid-air) · `sky-sleeps` (L1: a still sky steps 0
chunks over 10 s) · `save-load-sky-sand` (L1, P10: sand saved mid-fall carries on after the load). What holds sky
blocks up (`sky.blocks_hold`, Q-0029): `sky-shelf-falls` (L2: dig the shelf's pillar, the shelf breaks off; the support
band reaches up to the edge of space) · `sky-shelf-holds-anywhere` (L2: the same with "anywhere" ⚠: nothing breaks
off, no band) · `sky-station-holds` (L2: a gap dug through the platform above the edge: its cut-off end holds itself).
Wreckage (Q-0030): `wreck-settles-on-station` (L3: the rock lands and settles into the deck within 5 s) ·
`wreck-keeps-orbiting` (L3: `OrbitWreck` puts the rock on the 2,000 × 3,756 px orbit; 3 laps later it still orbits) ·
`wreck-hits-station` (L3: an orbiting rock smashes into a wall on the deck; totals exact). `sky-try-it` (L4: the
try-it's steps with screenshots) · `sky-soak` (L6: 2 minutes of all of it; gated on counts, never times). New checks:
`OrbitingPieces(min, max)`, `SupportBand(min_rows, max_rows)`; new script action `Debug(Space(OrbitWreck(low,
high)))`; new scenario field `rocks` (loose pieces made at the start).

**Report key, run 1** (plan G-0026 steps 0–3: the recorder, replay, the gameplay log and the detectors). The game can
record everything that reaches its server from the moment a world loads (`sa_client`'s `recorder.rs`) and play it
again tick for tick (`replay.rs`), comparing a check hash (players, piece poses, every material's total) after EVERY
tick, so a replay names the first tick that differs. Two loads of the same save play on identically (step 0's
`crates/sa_harness/tests/replay_probe.rs`), and the dev and play builds give the same results.
- Steps: `Record(true)` switches the recorder on (first step: a recording starts right after a load; `Record(false)`
  off) · `Replay("self")` replays this script's own recording so far in a fresh session, which then replaces the
  script's session (later checks look at the replayed world); `Replay("<path>")` replays a `.rec` file or a folder
  holding `recording.rec` (from the project folder). The step passes only if every tick's hash and the end
  fingerprint equal the recording's.
- Script field: `start_save: "<path>.sav"` starts from a save file instead of a fresh scenario (copied into the
  harness's own folder first, so the original is never moved).
- Checks: `NeverInsideSolid` (the box wasn't inside solid world pixels on any tick since the last `Mark`; on the
  planet, not riding) · `Suspicious(max: 0)` (at most this many suspicious events since the last `Mark`).
- **The detectors run on every tick of every script** (`sa_client`'s `detectors.rs`): inside solid or a piece for 3
  ticks, crushed, fell through a deck (N-0031), a position jump beyond the speed (12 px), a handover jump over 2 px, a
  position that isn't a number. An event goes into the log and onto the end of the PASS line (`| suspicious N (first
  …)`); it fails a script only through `Suspicious`. With none, the PASS line is exactly as before.
- Command line: `--record` (every script with the recorder on; recordings in `target/agent/recordings/<script>/`) ·
  `--record --verify-replay` (and replay each at once: a `REPLAYS:` line at the end) · `--replay <folder or .rec>`
  (replay one; exit code 1 if any tick differs). Agent window: `mq_client --agent --replay <folder>` plays it with a
  picture every 5 s of play (`target/agent/shots/replay-<name>/`). Two-client recordings can't replay yet (their guests'
  part isn't recorded; plan G-0026 open question 5).
- Scripts: `replay-roundtrip` (record `ship-lift-off`'s flight with a save and a particle landing between ticks, then
  `Replay("self")`: all 881 ticks equal, end fingerprint the same as `ship-lift-off`'s) · `start-from-save` (starts
  from the committed v1 drop-lab fixture, the slab falling; it lands, nothing made or lost).

**Report key, run 2** (plan G-0026 steps 4–6: F9 and bug reports, the issues contract). The game writes a bug report
folder when Hearty presses F9 and types a sentence, when a detector fires (auto-report), or when it crashes:
`notes/issues/incoming/<YYYY-MM-DD-HHMMSS>-<f9|auto|crash>/` with `report.md` (frontmatter keys fixed by the contract),
`start.sav` or `start.txt`, `inputs.rec`, `flight-log.ron`, `end.sav`, `shot.png`, `settings.ron`, `tuning.ron`
(`sa_client`'s `report.rs`). Scripts do the same without a keyboard, into `target/agent/reports/incoming/` (never
`notes/`):
- Steps: `FileReport("words")` (a report exactly as F9 + Enter would write it) · `ReportBox("words")` (agent window
  only: show the "What happened?" box with these words, for a `Screenshot`).
- Check: `ReportWritten` (the last `FileReport`'s folder has the contract's 13 frontmatter keys, every linked file is
  there, and its `inputs.rec` replays tick for tick to the same end fingerprint).
- Command line: `--replay <report folder>` accepts a report folder (also renamed to `E-0042-files/`: the recording is
  found by its name, `inputs.rec`) · `--replay <report folder> --to-script <name> [--expect-fail "<until>"]` copies
  the recording into `scripts/fixtures/<name>/` and writes `scripts/<name>.ron` (Replay, then `Suspicious(max: 0)` and
  `NeverInsideSolid`), then runs it once.
- Scripts: `report-f9` (ship-pad: walk, the box, the report, "Report saved"; `ReportWritten` replays 130 of 130 ticks
  exactly) · `ship-exit-on-water` (the N-0031 probe on float-boat, XFAIL until the N-0031 fix: E out of the floating
  boat's seat throws the player about 3,700 px; its header has the numbers).

**Fix run 1** (plan G-0031, the first bug-fix run from the Issues area; each issue got a failing script first):
- Detectors (`sa_client` `detectors.rs`): #6 too fast (over `dev.speed_limit_px_s`, 5,000 px/s, not riding), #7 exit
  jump (getting out lands more than `dev.exit_jump_px`, 64, beyond the ship's half-size from the seat), #8 lost
  aboard (the ship-frame feet more than 64 px outside the ship's picture); #2 counts a push out of a piece only past
  `dev.push_out_px` (2 px); #4 now checks walking-aboard handover ticks; #5 allows the designed 2 px boarding lift
  (+0.01 px); the test bench's `PutOnDeck` is excused like a handover. The gameplay log notes where getting out put
  you ("got out: now aboard ship 1 at (u, v)" or "on the planet at (x, y)").
- New step `ReplayInputs("<path>")`: like `Replay`, but only the recording's inputs must play to the end; a tick that
  differs is reported, not failed. A report's script keeps `Replay` while the bug is there (proof it reproduces) and
  switches to `ReplayInputs` once the fix changes what happens.
- Scripts: `ship-exit-on-water` (E-0001, marker gone: getting out of the boat's cabin seat stands you up by the seat,
  aboard) · `sink-through-bow-deck` (E-0002, from the probe's report: `ReplayInputs`, no event, standing at the end)
  · `roof-to-deck` (E-0003: walk off the cabin roof onto the bow deck, no 56 px jump, stays aboard) ·
  `bow-climb-handover` (E-0005, Hearty's auto-report replayed exactly: the 2 px boarding lift is no longer an event).

**Flight track run 1 scripts** (plan G-0027; each pins its own space numbers, so a change to the defaults can't move
what it tests): `flight-m1b-parks` (launch-pad, `space.flight_model` = `Hover`: the ship put still 3,000 px up stays
within 3 px for 30 s with its crate in the hold, then a 0.1 s nudge keeps it drifting up at 115 px/s; FAILS with m1a,
the ship falls 2,981 px to the pad) · `flight-m1c-holds` (orbit-lab, `LevelHold`: at circular speed it holds 3,000 px;
at 1.5× circular it stays at 3,000.0 px for 10 s instead of climbing to 10,162 px as with m1a; at 0.7× it falls) ·
`landing-assist-on` (launch-pad: the same tipped drop from 400 px with `space.landing_assist` on and off; just before
touchdown 538.4 px/s and 20.7° with it on, 583.1 px/s and 21.8° off, today's numbers; FAILS with it off) ·
`zoom-ride` (agent window: on foot 3×, climb, orbit at 3,000 px where the camera settles at ¼×, one notch in glides
from ¼× to ½×, ten more zoom all the way in to 8× in space, two out land on 4× at once; four screenshots). The flight
model and landing helpers are set with `Debug(Set(key: "space.flight_model", value: Choice("Hover")))` (also
`RealOrbit`, `LevelHold`) and `Debug(Set(key: "space.landing_assist", value: Bool(true)))` (plus
`space.landing_assist_height_px`, `_lift`, `_level`). New step: `Zoom(n)` (agent window only: turn the wheel n
notches, + = in). New check: `DrawnZoom(min, max)` (agent window only: the zoom the window drew last frame;
headless it is noted as skipped and passes; `camera_checks.rs`).

**Taller atmosphere (flight track run 1, G-0027 part C).** Today's defaults are Spike 1's atmosphere × 2.5: hold height
2,500, edge of space 4,000, scale height 1,000 (was 1,000 / 1,600 / 400). Scripts measured in Spike 1's atmosphere
keep it: the `sky-lab`, `orbit-lab` and `orbit-sandfall` scenarios start with `preset: "spike1-defaults"` (their
worlds were built round those heights), and the launch-pad flights `launch-to-orbit`, `net-orbit`, `net-guest-orbit`,
`reentry-ride` and `save-mid-orbit` start with `Preset("spike1-defaults")`. `presets/spike1-defaults.ron` now names
the three Spike 1 numbers; `presets/defaults.ron` is a clean start with today's defaults. `taller-atmosphere`
(launch-pad, today's defaults) is the launch that flies the new air: 1,161.6 px after 4 s straight up (Spike 1:
1,443), the top of the climb 4,585 px, the engine off 11.1 s after lift-off (Spike 1: 6.1 s), an orbit whose lowest
point stays at 4,068 px for a lap; FAILS with Spike 1's atmosphere. `preset-load` and `landing-assist-on` were
re-measured in the new air (their comments say so).

**Visual bench (G-0028, I-0140; drawing only).** Scenario `visual-bench`: a flat stone stage with lanes side by side (a
pool a crate drops into, a slab that tips over a ledge, the tiny ship beside the start, a crate that tumbles off a
peg, a heap of crumbs). Script `visual-bench`: settling off (tilted pieces stay pieces), the ship on the test path
`Tilt(lift_px: 16, roll_deg: 25)`, pictures wide at 3× and close at 6×, then a hop so the player is caught between
pixels; checks 4 pieces, something tilted 10–60°, a splash, nothing made or lost. Its pictures are the point: the
window's look comes from the `look.*` settings (F5 → Look, F7 presets), so run it once per look with a settings file:
`target/agent/play/stars-above-mq.exe --agent --script visual-bench --settings target/agent/settings-look-<name>.ron`
(a file holding e.g. `{ "display.vsync": Bool(false), "debug.show_overlay": Bool(false), "look.snap": Choice("all"),
"look.rotation": Choice("rotsprite"), "look.camera": Choice("whole_pixels") }`), copying `target/agent/shots/visual-bench/`
aside between runs. The look never reaches the server, so every other script's fingerprint is unchanged.

**Scenario menu (G-0029, I-0112; window only).** Every scenario file now has a `category:` line (one of the menu's
groups: Start, Water, Sand and crumbs, Breaking and pieces, Ships and floating, Sky and orbit, Gravity, World edges and
stress) and short `tags:` (`["spike-1", "M2"]`); a test (`sa_scenarios`) fails if a scenario has no category or one
not on that list. They're read only by the menu (`sa_scenarios::catalogue`), never into the scenario a save keeps or a
guest is sent, so every fingerprint and byte count is unchanged. Agent-window step: `Menu("open")`, `Menu("close")`,
`Menu("type sand")`, `Menu("clear")`, `Menu("up")` / `"down"` / `"left"` / `"right"`, `Menu("group Water")`,
`Menu("favourite")`, `Menu("enter")` (loads the selected scenario as the number keys do; the script's checks then start
again on the new world). The window acts on a `Menu` step at the start of its next frame, so `Wait(2)` before a
`Screenshot`. Headless runs ignore it. Script: `scenario-menu`.

**Fix run 2: the player and water (G-0032; E-0007, I-0135).** Two settings on the F5 Water tab (Set-only rows, like the
floating ones): `water.fall_push` (default 15, 0 = off, ⚠ high values pin you under a waterfall) and
`water.flows_past` (default on). `Debug(Set(key: "water.fall_push", value: Float(0.0)))`,
`Debug(Set(key: "water.flows_past", value: Bool(false)))` (the old water-lite push exactly).
- `climb-falling-water` (E-0007, made with `--replay <report> --to-script climb-falling-water --expect-fail E-0007`,
  then rewritten: the generated exact-replay checks passed, and an exact replay can't pass once a fix changes what
  happens): starts from `scripts/fixtures/climb-falling-water/climb-start.sav`, saved from Hearty's recording at tick
  7,600 (mid-air in the water pouring down the shaft they dug). Holding jump 4 s: `Peak` ≤ 4 px and down ≥ 30 px
  (before the fix: up 159.8 px; after: Peak 0.0, down 43.1); water and material totals exact.
- `falling-water-pushes-down` (E-0007): the same moment, 12 ticks holding jump: 22.5 px down with `water.fall_push` 0,
  45.0 px with the default (`Save`/`Load` between the two).
- `water-flows-past` (I-0135, `shallow-pool`): walk right 0.75 s: no water on the head (was 21 px) and none against your
  front above the surface (was 2); the pool settles level within 2 px. Fail-first proof:
  `--first 'Debug(Set(key: "water.flows_past", value: Bool(false)))'`.
- The gameplay log (`flight_log.rs`) gains `falling_water` (falling water touching the box) and `water_pushed` (water
  pixels the body pushed aside or splashed out) per tick, and the events "under falling water (it carries you down)" /
  "out from under falling water".

**Fix run 3: ships, aboard water, detectors and settings (G-0033; E-0010, E-0013, E-0008, I-0144, I-0146).**
- New check: `PieceDepthPeak(min: 1, max: 2)`: the deepest (px) any piece's pixels reached into player 0's box on any
  tick since the last `Mark` (1 = only its outer ring: resting contact; aboard, the ship itself isn't counted).
- Detector #2 aboard a ship counts a piece as inside the box only past `dev.push_out_px` (2) deep: a loose stone
  resting against you on a rocking deck overlaps the upright box by 1 px (E-0010's false alarm). On the planet any
  overlap still counts. The gameplay log has `piece_depth_px` per tick.
- `inside-piece-on-deck` (E-0010, private: Hearty's recording, exact `Replay`; the fix is in the detector only):
  no suspicious event, `PieceDepthPeak` 1..2.
- In space a player's weight hardly turns their ship (E-0013): `floating.aboard.player_weight_space` (default 0.05,
  Hearty: "about 5% of today's tilt"; 0 = none, 1 = as on water) scales the weight a player aboard presses on a ship
  whose middle is above the edge of space. `ship-in-space-player-weight` (float-boat put 6,000 px up, Hover, stand at
  the left end 5 s: at most 2°; measured -1.5°, before -36.6°) · `boat-lists-under-player` (on water the same stand
  still lists the boat -1.5°; the space share changes nothing there) · `player-tilts-ship-in-space` (private,
  Hearty's recording with `ReplayInputs`: -0.7° at the end, before -14.2°). Log: `weight_on_ship_kg` per tick.
- Falling water aboard a ship (E-0008): the aboard water rule now has the fall counters and the pieces (water resting
  on a deck is held up by the hull) and the falling-water push. `deck-under-waterfall` (float-boat deck, water poured
  onto your head, hold jump 1 s: one jump, Peak 27.0 px; before 88.5). The log's wet rows are counted aboard too.
- Settings (I-0144, defaults = the numbers that were built in): `water.body_px` ⚠ (6), `water.held_look_px` (64),
  `water.head_look_px` (8), `water.flows_past_px` (10), `floating.aboard.exit_mode` ⚠ (auto: aboard if the seat's
  room opens outside, else beside; always aboard; always beside) through `Debug(Set(...))`; the Developer settings
  `dev.deck_memory_ticks`, `dev.deck_sink_px`, `dev.handover_jump_px`, `dev.aboard_lost_px`, `dev.report_append_s`.
  Falling water carrying a swimmer down only to the water's own top speed (`max_fall` × `water_drag`) is the switch
  `water.fall_push_swim_top` ⚠, off by default (on, 18 recorded scripts replay differently).
- Public falling-water scripts (I-0146, no private saves): `waterfall-no-climb`, `waterfall-ground-stand`,
  `pool-beside-waterfall-swims`, `waterfall-moon`. They make the waterfall with the pour tool held at a fixed spot
  (`AimStart`), so they need no special scenario.

**Fix run 5: sturdier bug reports (G-0035).** Reporting only: no script's fingerprint changed.
- `--replay <report> --to-script <name>` now names its source report in the script's header by the issue id and a
  path from the project folder (`// Source report: issue E-0042 (notes/issues/E-0042-files)`), never the path as
  typed, and adds `scripts/<name>.ron` to `publish.json`'s `exclude` list itself (its fixtures are covered by
  `scripts/fixtures/**`), so a recording of real play can't reach the public copy by someone forgetting. The line it
  prints says what `publish.json` got.
- Reports are smaller: `shot.png` is kept at most `dev.report_shot_width` wide (1280; 0 = full size), averaged in
  whole-number blocks so one-pixel details stay visible, without a see-through channel (a 1440p sea screenshot:
  3.7 MB → 0.38 MB); `flight-log.ron` is one row a line (`dev.report_log_layout` = rows; about half the size, still
  RON). Replay reads old and new report folders alike (it only reads `inputs.rec`).
- A report that fails half-way is removed again (no folder without `report.md`); a failed auto-report counts toward
  `dev.auto_report_max` and waits out the cooldown; the failure goes into the gameplay log.
- The copied `settings.ron` leaves out the join address (`net.address`) and any setting or line that points at a
  place on the PC (`sa_client` `report/redact.rs`).
- Crash reports: at most `dev.crash_report_max` (3) a run; written on a helper thread, so a fault while writing can't
  abort the game; the home folder is shown as `~` in the panic text and backtrace.
- Detector #9 (window only, `detectors/frames.rs`): frame times spread past `dev.uneven_frames_ms` (8 ms) for
  `dev.uneven_frames_report_s` (10) seconds in a row → an auto-report (trigger `uneven_frames`, area `client`). The
  harness has no frames, so no script sees it.

**Spike 1 M3 run 5b: saves, speed and the piece budget** (track 5b; plan G-0024 "Run 5 spec"). Every older script
prints its old fingerprint (the speed work changes no pixel).
- Speed (E-0016): the pixel step skips rows of water that can only stay put (`sa_sim` `motion/still_rows.rs`), finds
  the surface's gap under a water pixel from cached "is it water?" bits instead of walking up to 128 pixels
  (`motion/gap_cache.rs`), checks a player's box rows first, and the bodies' rescan stops before a scan it would throw
  away. `Sim.shortcuts` switches them off for the tests that prove nothing changes (`still_rows_change_nothing`).
  `--cost` and `--replay` print where each tick's time went (above); the flight log's world rows and slow-tick events,
  and the F9 report's "Where and when" ("server ticks (last 10 s): p50 … / p99 … / worst …; the worst: sim …"), say
  it too.
- Saves (F2): `save-load-room-water` passes now (room water, the room map with doorways and dug holes, the slosh lag
  and flooding's part-pixels go in the critical `!floating` section, written only when an older build would lose
  something; frozen fixture `sections/floating-v1.bin`). `save-load-flooding`: the float-boat mid-flood with you on
  the cabin roof comes back exactly (`SameAsSaved`), and the hold carries on filling as without the load (within 2%:
  Rapier's contact memory isn't saved, since M6).
- Piece budget (finding 3, Q-0032 option 1): `max_permanent_pieces` (100, ⚠ 0 = the old way): up to that many pieces
  afloat or orbiting don't count toward `max_pieces`. F3 shows "Pieces: n / 200 | permanent (floating, orbiting) n /
  100". `piece-budget-floating` (the limit cut to 1, the planks afloat: a dug shelf still falls) and
  `piece-budget-floating-off` (budget 0: the shelf waits for ever, the old way).
- Support band (finding 4): the band reaches no higher than the air row above the highest stored sky chunk, so the
  edge of space slider far above the sky's blocks rebuilds nothing; ⚠ label on the slider. `sky-edge-slider`
  (sky-lab at 8,000 px: 160 band rows instead of 928, no full sweep while dragging above the blocks).
- Joining (E-0023): `net-join-during-drop` with the new check `GuestsBehind(max_ticks)`: a guest's copy may differ
  from the server only in chunks already on their way to it, none older than `max_ticks` (near a bobbing boat the
  water changes every tick for ever, so `ClientsAgree` can't hold on any one tick).

### Spike 1 M3 run 5a: ships you can dig and sink (`floating_checks.rs`)
Checks (the scenario's FIRST ship unless it says otherwise):
- `Openings(min: 1, max: 9999)` its rooms' opening pixels now · `ShipSunk(true)` sunk now (its highest pixel under
  the waterline beside it; with `WaitUntil` it times a sinking) · `ShipDug(min: 64, max: 64)` pixels players dug out
  of ships since the last `Mark` · `AboardShare(min_pct: 100, max_pct: 100)` the share of ticks player 0 was aboard
  · `SubmergedPeak(min_pct: 0, max_pct: 90)` the most of it under water on any tick since the mark ·
  `AllShipsRoomWaterPeak(max: 0)` the most water in every room of EVERY ship added up, any tick since the mark ·
  `FlightLogged("sunk")` the flight log holds an event containing the text.
- Settings through `Set`: `floating.ships_diggable`, `floating.dig_every_ticks`, `floating.ships_can_sink` ⚠,
  `floating.unsinkable_max_pct`, `floating.room_water_min_g`, `floating.aboard.snap_to_deck`.
- Layouts: a ship's `layout` can name a built-in one: `["BOAT"]` (the harbour boat), `["BOAT_SEALED"]`,
  `["TINY_SHIP"]`. A layout needs no seat (S) or thruster (T): without them nobody can board or drive it.
- Scenario `harbour`: the sea's beach, a stone quay, the harbour boat moored at its end and a sealed boat further out.
- Scripts: `dig-ship-hull` (aboard-pad: aim at the tiny ship's wall and dig: one 64 px block comes out, the world
  isn't touched), `harbour-drops` (planks float, stone sinks, the boat floats level and dry), `walk-the-deck` (stand
  5 s on the deck while a guest jumps off the bow), `walk-into-cabin` (through the cabin and back, dry then half
  full), `sinks` (dig the bow below the waterline: lists ≥ 5°, sunk 20–60 s after the dig), `sinking-off-floats`
  (the same with sinking off: never more than 90% under), `sealed-stays-dry` (60 s of splashing: no water in any
  room), `harbour-try-it` (Hearty's try-it in one go, riding the boat down; agent-window screenshots).
  `ship-exit-on-water` runs with flooding on again (E-0022 fixed: `floating.aboard.snap_to_deck`).

### Spike 1 M3 run 6a (polish and checks)
- `floating.own_splash_px` (0 default, 0–64) and `floating.own_splash_speed` (30 px/s): falling water that lands
  this close to a floating body moving slower than that makes no wave kick (E-0026: a resting boat's own splash rocked
  it for ever, so the harbour never fell asleep; `crates/sa_server/src/floating/own_splash.rs`). Off by default: at 16
  the float-boat falls asleep 1.4° off level and seven older scripts change.
- Scripts: `harbour-drops` now sets `own_splash_px` 16 and checks `PiecesAwake 0..0` and `Springs 0..0` at 15 s;
  `harbour-never-sleeps-own-splash-off` (the default, 0: at 40 s a boat is still awake and springs are moving);
  `boat-tip-air-pockets` (float-boat tipped 30°, pictures while it swings back: no dark sliver, E-0021; drawing
  only, so headless it checks the totals; window setting `look.air_pocket_px`, 8).
- Measurement (not a pass mark): `cargo test -p sa_harness --test harbour_sleep -- --ignored --nocapture` prints, a
  second at a time, what is still awake in the harbour and how many springs move, and which links switch the loop off.

### Fix run 10b (right click, stutter rule, E-0013 rebuilt)
- New step `Tap(key)` (one-client scripts only): the key goes down and up inside ONE tick, as a quick mouse click does
  in the window at 144 Hz (2-3 frames a tick). Plain `Hold`/`Release` give every tick its own frame, so they could
  never show E-0061 (a quick right click arrived at the tick as "place the selected block").
- Scripts: `right-click-tap-sky` (E-0061: quick right clicks in open sky with water selected place nothing; the place
  key still places), `player-tilts-ship-in-space` (E-0013 re-created as a script: the boat held 5,800 px up, you stand
  at its left end 12 s: at most 6°, the old full weight turned it 91°; no longer a replay, no longer XFAIL).

### Fix run 10a (water above the sea, the spinning block, wall-less rooms)
- Check `WaterAboveSeaPeakAtLeast(min: 50)`: the most water standing above the sea round a floating body OR a player
  on any tick since the last `Mark` was at least this (guard scripts that prove a switch still switches;
  `WaterAboveSeaPeak(max)` is the usual pass mark). Both now also see the ticks of a `ReplayInputs` step, and the
  reading counts thin pillars (at most 8 px wide, 6 px tall, standing on the sea, not falling water) as well as
  water beside a body's sides; the sea's surface is read from the sky down, so a hull over the water no longer reads
  as "the sea".
- Settings through `Set`: `water.push_max_rise_px` ⚠ (3; -1 off: water a player pushes aside under the sea lands no
  higher than the open sea's surface + this, spread along the surface beside them, instead of on top of the column
  above them; only when open water reaches past the push on at least one side, so pools behave as before),
  `floating.slope_buoyancy_px` ⚠ (48; 0 off: on sloping water the push turns a body at most this wide as if square to
  the surface, so a small block comes to rest instead of spinning for ever), `floating.wall_less_rooms_go` ⚠ (on: a
  ship's room with no hull beside or above it and no water in it stops being a room after a dig).
- Detectors (dev settings): #12 water above the sea (`dev.water_tower_px` 24 for `dev.water_tower_ticks` 30 ticks in a
  row), #13 a floating piece spinning (`dev.float_spin_turns`, 1 whole turn one way over the last ~10 s).
- Scripts: `pillar-push-ride-down` (ride the harbour boat down and stand on it sunk: water stays within 32 px / 16 px
  of the sea, no event), `pillar-push-guard` (the same with `water.push_max_rise_px` -1: pillars of 50 px+ again),
  `wall-less-cabin-no-room` (cut the boat's whole cabin roof out: the cabin's room goes, the holds stay), and the
  report-made (private) `pillar-over-sunk-ship`, `pillar-by-sinking-ship`, `floating-block-rests` (no `expect_fail`
  now) and `water-settles-by-crumbs` (from a report's end save: the water by a gravel heap is still; XFAIL on the
  moored boat's loop: its bob pushes one water pixel out and the leveller sends it back, for ever).
### Gravity everywhere, slice S0 (every script at other gravities)
- `--gravity <g>` runs every script (or the named ones) at that gravity: sugar for `--first 'Debug(Gravity(<g>))'`,
  added after any other `--first` step, so a script's own gravity step still wins. Each line ends
  `| at 0.16 g (Moon)` (after the fingerprint, so `bench/agent/fingerprints.sh` still reads it).
- `--gravity-sweep 0.16,0.38,1,2.5,4 [<scripts…> | --all]` runs each script at each gravity and prints one table
  (script × g → PASS / FAIL n / XFAIL, a pass count per gravity, then each failing run's first failed check), also
  written to `target/agent/gravity-sweep.md`. **A report, not a gate:** most scripts were written with Earth's
  timings, so they fail elsewhere for honest reasons. Exit code 1 only if a script couldn't run at all.
  Side by side since 22 Dec (`--jobs`, see "Running many scripts"); its `SWEEP` lines stay in name order.
- All gravity reads go through `sa_server` `gravity_here.rs` (the one source and its law table). Slice S0 changes no
  outcome: every fingerprint is identical at 1 g and in the gravity scripts. The flight log's world rows say the
  gravity at the player (`g`), a change is an event ("gravity changed: 1 g (Earth) → 0.16 g (Moon)"), and every
  F9/auto report's summary and "Where and when" say it.

### Gravity everywhere, slice S1 (floating follows gravity)
- **Real (default) or arcade ⚠** (`floating.gravity_model`, F5 → Floating and beside the gravity presets in F5 →
  Movement). Real: weight and the water's push both grow with g, so a boat floats at the same level everywhere
  (62 % under at 0.16, 1 and 2.5 g) and only the timing changes. ⚠ Arcade: the water pushes as at 1 g, so Heavy sinks
  the test boat and the Moon lifts it to ~10 % under.
- **What follows gravity now** (each behind a switch, on by default; off = before S1): the water drag on floating
  bodies × √g (`floating.drag_follows_gravity`, real model only) and the room water's slosh lag × 1/√g
  (`floating.slosh_follows_gravity`). Both are law-table rows in `gravity_here.rs` (`Follows::Setting`); at 1 g they
  are exactly × 1, so every Earth fingerprint is unchanged. A change of gravity or of the model wakes sleeping
  floating bodies (`floating/gravity_change.rs`), or a resting boat would sleep through it.
- **New check** `BobPeriod(body: Ship, min_s: 2.5, max_s: 4.0)`: one bob of the body since the last `Mark`, seconds
  (twice the mean time between its turning points; a turn counts once y has come back 0.25 px). No bob at all fails.
  `RoomWaterLagPeak` takes an optional `min_deg` too.
- **Detector #15, floats at the wrong depth** (`dev.float_depth_pts`, 25 points): a floating body awake and still for
  `floating.depth_watch_still_s` (2 s), touched by nothing, whose share under water (averaged over the still spell)
  is that far from what its weight says. The flight log notes the start and the end of each spell and any change of
  the gravity model.
- Scripts: `gravity-boat-moon` (XFAIL on `BobPeriod`: the Moon bob is only ~1.7× Earth's, not 2.5×),
  `gravity-boat-earth`, `gravity-boat-heavy`, `gravity-arcade-heavy-sinks`, `gravity-arcade-moon-rides-high`,
  `gravity-arcade-switch-sinks`, `gravity-boat-change-mid-float`, `gravity-slosh-moon`, `gravity-slosh-earth`.

### Fix run 10c (ship pictures off the frame, sky band headroom, zoom in replays)
- Scripts: `replay-keeps-zoom` (made for the agent window: float-boat, recorder on, zoom in and out, then the
  recording replayed: the window ends at the recorded zoom, not the wheel's; headless it is a plain exact replay).
  `sky-edge-slider` now expects the capped sky band 4 chunk rows taller (192 rows: `sky.band_headroom_rows`, default
  4) and checks the old 160 rows again with the headroom at 0.
- `--replay` (and every `Replay` step) now ends its log with what the gameplay log saw during the replay, e.g.
  `flight log after the replay: 200 events, support rebuilt 3 times; most: …`.
- Recordings made by a game window hold view events (zoom, free camera; `sa_client` `view_events.rs`); an agent
  window's `--replay` applies them. Older recordings have none and replay exactly as before.
### Spike 1 M3 run 6b: the harbour over the network, the soak, saving the holed boat (`harbour_checks.rs`)
New checks (since the last `Mark`; player 0 is the host's player, the scenario's FIRST ship unless it says otherwise):
- `GuestFeetOnDeck(client: 1, max_px: 1.0)` on every tick player 0 had stood aboard for 10+ ticks, guest 1's window
  drew them aboard with their feet within that many px of the deck of ITS OWN drawn copy of the ship (B4) ·
  `SeesAboard(client: 1, min_pct: 100)` the share of those ticks guest 1's copy of player 0 says aboard ·
  `SeesRoomWaterWithin(client: 1, max_ticks: 4)` on every tick, guest 1's room water per room equals the host's from
  at most that many ticks before (D6: room water news at most every 4 ticks; fails if there was no room water at all).
- Soak counts (repeat exactly run to run; the microseconds are printed, never gated): `FloatingBodies(min: 2, max: 8)`
  the most bodies the floating pass looked at in one tick (its line also says "floating work avg … µs") ·
  `OpeningsChecked(min: 1, max: 1440000)` room openings flooding looked at, added up · `ShipRoomWaterPeak(ship: 1,
  max: 0)` the most water in the rooms of ship number `ship` (0 = the first; the harbour's sealed boat is 1).
- `ShipWrecked(min_flooded_pct: 50, still_ticks: 120)` the first ship has gone down and stays down NOW: a hull pixel
  within 2 px above solid ground, its rooms at least that full of water, and it moved under 1 px and 1° over the last
  `still_ticks` ticks (its line says the gap to the ground). Beside `ShipSunk`, whose meaning is kept: a holed boat
  resting bow-down on the harbour floor with a dry sealed hold keeping its stern out of the water has gone down too.
- Scripts: `net-harbour` (2 clients: the guest joins on the quay, the host stands on the bow deck, then digs the bow
  1.5 s; the guest draws the host on its own deck within 1 px, sees the hold's water at most 4 ticks late, gets ≤ 90 KB
  in any second and ≤ 30 KB/s on average from the dig to sunk, and is only a few ticks behind afterwards; measured 22
  Dec after fix run 10a: feet 0.00 px, room water ≤ 3 ticks late, peak 20.2 KB/s, average 13.8 KB/s, sunk 13.5 s
  after the dig) ·
  `net-harbour-host` / `net-harbour-guest` (the same story in two agent windows over UDP; commands in the host's
  header; the guest's window joins ~20 s after the host's starts) · `harbour-soak` (2 minutes, 2 players: drops,
  bobbing, the guest splashing by the sealed boat, the host digging the boat and jumping on the quay while it sinks;
  water and every material exact every tick, the sealed boat dry; measured 22 Dec in an optimised build (`cargo run
  --profile play -p sa_harness -- harbour-soak --cost`): before fix run 10a server tick avg 1.57 ms, p99 6.3 ms, worst
  18.2 ms, floating work avg 0.52 ms a tick; after it avg 2.8-3.1 ms, p99 8.0-8.8 ms, worst 9.9-19.0 ms, floating
  work avg 1.7-1.8 ms (over P1's 2 ms / 8 ms / 0.2 ms: reported, not gated); 4 bodies in water; ~80 openings looked
  at a tick) · `save-load-harbour` (the holed boat 4 s
  into its flood with you on the bow deck: saved, played on, loaded: exactly as saved, you still aboard, and it sinks).
- WHY these scripts dig for 1.5 s: a ~1 s dig (the `sinks` script's) is a knife edge in a two-player harbour: dug for
  59 or 61 ticks the boat ends nose-down at ~46°, 99.7% under, held up by the air in its stern hold, and never counts
  as sunk (after fix run 10a that's where `sinks` ends too, 56-61 px above the harbour floor, so `ShipWrecked` doesn't
  fire either).
- Gameplay log (`dev.ship_hang_s` 10, `dev.ship_hang_pct` 95, settings.ron only): a ship at least that far under water
  for that long without counting as sunk gets one note ("… but not sunk (hanging nose-down, or resting on the
  bottom?)"), so a report shows a boat that should have gone down.

### Crumbs rumble (idea I-0162; `crumb_checks.rs`) and a report-name fix (E-0073)
- `CrumbsRumbled(min: 1, max: 99999)` crumb moves the crumbs rumble made since the start (one per crumb per shake; its
  line also says the shakes and the px moved) · `CrumbsRumbled(strays: true, min: 0, max: 0)` mining points the rumble
  was handed for players who weren't mining (always 0; detector #14 watches the same number in the game).
- Settings through `Set`: `crumbs.rumble` (on; only with `mining.drops_crumbs` on: the old mining has no rumble, so
  scripts that switch mining crumbs off keep their old fingerprints), `crumbs.rumble_px` (2), `crumbs.rumble_radius_px` (48),
  `crumbs.rumble_every_ticks` (4); F5 Crumbs tab, under the collecting rows. `crumbs.collect_radius_px` is now 24
  (was 48; the old range: `Debug(Set(key: "crumbs.collect_radius_px", value: Float(48.0)))`).
- Scenario `crumbs-cut`: a dirt bank 6 blocks high, 4 blocks right of you, on the arena's stone floor.
- Scripts: `crumbs-rumble-opens-cut` (tunnel 2 blocks into the bank at chest height for 5 s: 3 s after letting go 91 of
  the 105 px inside the tunnel are air, every chunk asleep 1 tick after letting go, materials exact; with
  `--first 'Debug(Set(key: "crumbs.rumble", value: Bool(false)))'` only 19 are air: its fail-first proof) ·
  `crumbs-pit-beside-you` (a 2-block pit in the floor right beside you: collected, so open 2 s later; with
  `--first 'Debug(Set(key: "crumbs.collect_radius_px", value: Float(12.0)))'` it stays full: why the default is 24).
- Measured on `crumbs-cut` (tunnel: crumbs left of the 105 px inside it 3 s later; pit: the same, dug afterwards):

  | collect radius | rumble | tunnel crumbs | crumbs left lying near the bank | pit crumbs |
  |---|---|---|---|---|
  | 12 | on / off | 22 / 86 | 138 / 138 | 105 / 105 |
  | 24 | on / off | 14 / 86 | 74 / 138 | 12 / 3 |
  | 32 | on / off | 6 / 66 | 10 / 74 | 15 / 38 |
  | 48 | on / off | 2 / 9 | 10 / 10 | 17 / 19 |

- E-0073: an agent window started with a script PATH (`--script scripts/x.ron`) now saves its report and shots under
  the script's plain name (`x`); it used to end "couldn't save the report: os error 3" (the name carried a folder).
### Fix run 11 (G-0050): lost aboard a sunk boat, the pillar beside a tilted deck, spin alarms, awash = sunk
- New harness flag `--replay <report folder> --save-at <tick>`: replays the recording to that tick and saves the world
  into `target/agent/replay-saves/<tick>/` (run it on the code BEFORE a fix, so the save holds the broken moment). WHY:
  E-0072's recording is 42,819 ticks; a fail-first script starting from a save near the bug runs in seconds.
- New check `ShipAwash(min_under_pct: 99, min_flooded_pct: 50, still_ticks: 120)`: the first ship hangs awash now: that
  far under water (its own floating reading), its rooms that full, and still (under 1 px and 1° over the last
  `still_ticks` ticks since the last `Mark`). Hearty's call (22 Dec, "a is fine"): a holed boat held up bow-down by the
  air in its sealed hold has gone down. `ShipSunk` keeps its meaning; the physics doesn't change.
- `sinks` has no `expect_fail` now: it waits for `ShipAwash` (passes at tick 2,377, 99.7% under, `ShipSunk` false) and
  checks the gameplay log says "ship 1 sunk (hanging awash)". The ~1 s dig's knife edge (measured: dug 58 or 61 ticks,
  `ShipSunk` true; 59 or 60, false at 99.6-99.7% under) now gives one outcome: `ShipAwash` passes all four.
  `harbour-soak` (M3 run 6b's) still waits for `ShipSunk` with its 1.5 s dig.
- Gameplay log (Developer settings): `dev.ship_awash_pct` 99 and `dev.ship_awash_flooded_pct` 50 (⚠ low values log a
  low-floating boat as sunk): such a ship is logged "sunk (hanging awash)". `dev.ship_log_hold_ticks` 30 (⚠ long holds
  hide a quick sink-and-rise): "sunk" / "back up" and "ships' decks dry again" are written only once the new state has
  held that long (E-0072's log flipped them every 2-5 ticks). Two new aboard counts in the log: "stepped off a ship onto
  the nearest free spot" and "lost aboard: put back on the planet".
- `lost-aboard-sunk-ship` (E-0072, PRIVATE: from a `--save-at 42656` save of Hearty's recording): aboard the sunk boat
  lying at 57° on the harbour slope, just landed with the box in the slope; 3 s standing. Before the fix (the three
  settings below off): carried 363.6 px right and 124.5 px down through the hill, not standing, detector #8 "lost
  aboard … 65 px outside its picture". Now: lifted out the world's way up and onto the boat's side, standing, aboard.
  Settings (Floating tab, aboard): `floating.aboard.unstick_world_up` (on), `floating.aboard.leave_search_px` (16: a
  blocked hand-back steps to the nearest free spot), `floating.aboard.lost_px` (32, ⚠ 0: kept aboard for ever).
- `pillar-beside-tilted-deck` (+ `-guard`; E-0072's session, detector #12 at tick 41,471, PRIVATE: from a `--save-at
  41200` save): standing still at the end of the sealed boat as it sinks at 17°. Before: a 1-2 px pillar grew beside
  the player to 57 px above the sea (the guard, with the old box, checks ≥ 50 px and detector #12). Cause: a player
  aboard pushed water out of a box round their MIDDLE while the world sees them standing on their FEET, 3 px apart on
  a tilted deck. Now `floating.aboard.push_world_box` (on): peak 16 px (what stood there at the save), no event.
- `floating-piece-tumble` (E-0070 + E-0071, PRIVATE, `ReplayInputs`): Hearty swimming against and jumping on the small
  planks block rolled it a whole turn in 2 s; detector #13 called it a windmill. `floating.spin_watch_hands_off_s` (2 s):
  the watch counts only turning nobody has touched lately (watching only: both recordings replay tick for tick with
  fix run 11's aboard settings off, end fingerprints as recorded, no event; 0 brings both events back).
- Test bench: `PutOnDeck` on a capsized ship stands you on its keel (whichever side faces up in the world;
  `floating.aboard.deck_world_up`, on). Before: under the hull, "lost aboard 66 px".
- Speed (fix run 10a's regression): the pillar read in the "water above the sea" number now reads each column up from
  the sea instead of down through 160 px of air (unit test: the same answer in every column of a messy world).
  `harbour-soak --cost`: floating work avg 1.77 → 0.78 ms, server tick avg 2.93 → 1.93 ms, p99 7.9 → 6.8 ms.
### One kind of body, slice 1 (plan G-0045: capability questions, same answers)
- `--body-model today` (or `by-shape`, the default) puts `Debug(Set(key: "bodies.model", value: Choice("Today")))`
  before every script's first step: rooms, walking aboard and digging on the old "made as a ship" rules. Slice 1 is a
  pure refactor (`sa_server` `crumble/caps.rs` answers every capability question exactly as before), so every script
  prints main's exact fingerprint with no flag, with `--body-model today` and with `--floating-model spike0`. Later
  slices must keep `--body-model today` identical to that baseline.
- Saves grow by 123 bytes and each `ServerMsg::Tuning` by 10 (the appended `Tuning.bodies`); a `#[serde(skip)]`
  probe build gave back every old PASS line exactly, so that field is the whole difference (apart from ±1-2 guest
  bytes in `net-harbour`, `net-sky`, `net-splash`, which vary run to run on the same build: the host's timing numbers
  in `ServerMsg::Stats`). No new scripts.

### Gravity everywhere, slice S2: the water surface follows gravity (`water_checks.rs`)
Waves, splashes, wave kicks, lone drips and detector #12 now follow the planet's gravity (`sa_server`
`gravity_here.rs`, the law table's S2 rows), each behind a setting that is on by default and changes NOTHING at 1 g
(every 1-g fingerprint is identical). Settings: `water.waves_follow_gravity` (⚠ off: Earth's waves everywhere),
`water.splashes_follow_gravity`, `dev.detectors_follow_gravity` (⚠ off: Moon splashes can raise #12).
- Laws: springs' pull-back and spread × g (a ripple runs at √g); splash speed, wave-kick speed, lone-drip cap and the
  floating bodies' own-splash speed × √g; the splash depth window × √g on heavy worlds only (never below 6 px); a
  PLAYER's splash speed stops at Earth's 300 px/s, because the player's top falling speed (500 px/s) doesn't follow
  gravity. Detector #12's 30-tick window × 1/√g of the gravity at the player (75 ticks on the Moon).
- The `Waves` message carries the gravity its springs stepped at (`g`, 1/2,048 g, 2 bytes; PROTOCOL_VERSION 22): every
  window steps at the message's gravity, never at its own copy of the settings.
- New checks: `RippleReach(min_px, max_px)` (how far a ripple 1 px or taller got from where the first ripple since the
  mark started, server springs), `WavesMatchLate(client)` (the window's springs = the server's at the tick it had
  stepped to; exact for the host's window, a guest's drift a little because its world near the player lags),
  `WaveGravity(client)` (the window stepped at the server's gravity on every compared tick).
- Scripts (12 new; the slab and dive counts are counted from the start of the dig / the walk-off, so they don't depend
  on when the body lands): `gravity-splash-moon` (177 drops; 0 before S2), `-mars` (226; 0), `-heavy` (423; 303: a
  guard), `-crush` (334; 192). `gravity-player-splash-moon`, `-mars` (0 before S2), `-heavy`, `-crush` (guards: the
  player's splash speed stops at Earth's). `gravity-waves-moon` (`RippleReach` ≤ 12 px one second after the kick: 9;
  19 with the setting off), `gravity-waves-heavy` (≥ 26: 31; 18 off). `net-gravity-waves` (2 clients, the host picks
  the Moon mid-ripple: `WaveGravity` for both windows, `WavesMatchLate` for the host's; fail-first with the windows
  stepping at 1 g: 90 of 90 ticks at the wrong gravity). `gravity-moon-no-false-alarm` (float-boat at 0.16 g: the
  drop's splash stands 24+ px above the sea for more than 30 ticks; before S2 #12 fired at tick 59, now 0 events).
- `splash` at 2.5 and 4 g counts 0 because the slab lands before its dig ends (its count starts after the dig): the
  audit's "0 drops at 2.5 g" was that, not the depth window; `gravity-splash-heavy` counts from the dig.
- `moon-big-pool-swim`: on the Moon a swimmer bobbing out and falling back now splashes, and 17 drops land on top of
  the tank's walls; its end count reaches ±140 px (was ±100) and `WaterTotal` proves nothing is lost.

### Fix run 13: the sea-top read is faster, and timing checks don't fail the debug test
- Speed (same behaviour, less time): the "sea's surface from the sky" read (`floating/beside_ceiling.rs`
  `column_top_open`, used round every floating body and every player, ~200 rows of air per column) now finds each
  column's chunk once per 64 rows (`floating/column_read.rs`, plus `PixelMask::chunk_bits`) instead of once per pixel.
  Unit tests: the column read equals `World::get_cell` + `PixelMask::contains` for every pixel of a messy world (sky,
  ceiling, below the bottom, both ends of the strip), and the new sea-top read gives the old one's answer in every
  column from 12 starting rows. Every `--all` fingerprint is identical (255 scripts). `harbour-soak --cost` (play
  build, 4 alternating rounds, medians): floating work avg 0.66 → 0.45 ms, players 118 → 53 µs, server tick avg
  1.61 → 1.35 ms, p50 1.12 → 0.77 ms. Floating is still about twice P1's 0.2 ms: the waterline beside each piece
  (~0.19 ms) and flooding (~0.17 ms) are what's left.
- Timing checks: `TickBudget` is the only check that reads the PC's clock (`TIMING_CHECKS` in `lib.rs`; every other
  check counts things that repeat exactly). The debug `every_script_passes` test prints a script that fails ONLY on
  timing checks as `TIMING (not gated in this debug test; …)` and goes on; any other failure still fails it, and its
  panic message now names every failed script on its first line (all scripts run first). The release harness
  (`sa_harness --all`, the gates' harness step) still fails a script on `TickBudget`.
- Later the same day (scripts side by side): the debug test no longer plays the scripts at all (it became
  `every_script_loads`, see "Running many scripts"), so the `TIMING (not gated …)` line is gone. `--all` now runs
  `TickBudget` scripts alone first, and prints `TIMING only: …` under a script that failed only on timing checks
  (still a FAIL: rerun it alone). *Fix run 20: not any more. `--all` prints `TIMING …` and never fails on it; `--perf`
  judges it (see "Performance budgets").*

### One kind of body, slice 2: rooms by shape (plan G-0045; `body_checks.rs`)
- Any closed body (not only things made as ships) gets rooms by its shape when it is made (`sa_server`
  `floating/body_rooms.rs`): a pre-check (size, a pocket of at least `bodies.room_min_px`), a queue
  (`bodies.room_builds_per_tick`), and the matter-inside rule (sand or rock inside: not a room; water inside: room
  water). Every pre-existing script prints main's exact fingerprint both with no flag and with `--body-model today`
  (264 lines, `bench/agent/fingerprints.sh`).
- New checks (`body` = `Ship` or `Piece(n)`, the scenario's loose piece n; the `Peak` ones sample Piece(0..3) every
  tick): `BodyRooms`, `BodyRoomWater`, `BodyRoomWaterPeak`, `BodySubmergedPeak`, `BodyTilt`, `BodySunk`,
  `BodyIsPiece`; the room finder's counts `BodiesWithRooms`, `RoomPrechecks`, `RoomBuilds(min, max, per_tick_max)`,
  `RoomsRefused`, `RoomWaterIn`, and `WetSettled` (bodies that settled with their room water).
- Scenario pieces can be drawn: `LoosePiece.layout` (ship letters, or `"RAFT"`, `"RAFT_KEEL"`, `"HALF_BOAT_L"`,
  `"HALF_BOAT_R"`; no seat or thruster). The test tools `OpenHole`, `Tip` and `FillRoom` take `ship: 100` for the
  scenario's first loose piece, 101 for the second… (no new message).
- Scenarios `raft-lab` (the harbour quay, a two-room planks raft and a one-room stone-keel raft in a stone pool),
  `boat-halves` (float-lab's basin, the harbour boat's hull in two loose halves), `flooded-chunk` (a hollow rock
  with water sealed inside, on a neck).
- Scripts (each FAILS with `--body-model today`, except the guard): `raft-sealed-stays-dry` (60 s dry, ~47% under),
  `raft-floods` (a side hole: the left room floods within 1 s, lists ≥ 5° toward it, stays afloat), `raft-keel-sinks`
  (floods, under within 20 s, settles on the pool floor WITH its water: the plan's `raft-settles-with-water`),
  `raft-keel-unsinkable` (ships can't sink: ≤ 90% under for 60 s), `raft-sunk-stays-body` (⚠ `bodies.wet_settle`:
  stay a body), `boat-halves-keep-rooms` (a hole floods only one half), `flooded-cave-breaks-off` (256 px of world
  water become room water the tick the chunk breaks off), `rubble-no-rooms` (guard: a solid tower is pre-checked,
  never built).
### One kind of body, slice 3: walk aboard any big body (plan G-0045; `aboard_checks.rs`)
- Any body at least `bodies.min_size_blocks` each way (2 x 2 blocks), not frozen, gets a frame you walk aboard in,
  moving or not (`crumble/caps.rs` `is_big_body`): a raft, a boat half, a chunk tipping off a ledge. Chosen by SIZE,
  not movement, so the frame doesn't flicker as a body rocks to rest. Ships keep theirs at any size.
- When such a body settles into blocks, its players are handed back to the planet in that same tick, where they stand
  (`floating/aboard_bodies.rs`; flight log "the body you were aboard settled into blocks"). A body (not a ship) turned
  past `bodies.aboard_max_tilt_deg` (⚠, default 90) throws you off, through fix run 11's recovery (flight log
  "thrown off a tumbling body"). Boarding a body that isn't a ship is logged ("of those, aboard a body…"). Detectors
  #3 and #8 watch every walk-aboard body, so they cover rafts and chunks too. Saves load back aboard a body.
- New checks: `BodyFeetSlip(max_px_s)` (the feet along THE BODY UNDER THEM, aboard or not, in still seconds: so the
  same check fails on the old game), `BodyHandBack(min, max, max_jump_px)`, `BoardedBodies(min, max)`.
- `PutOnDeck(ship: 100, …)` reaches the scenario's loose piece 0 (as `OpenHole`/`Tip` do).
- `--body-model today` now reaches report replays too: `Replay`/`ReplayInputs` swap in the recording's own session,
  so the harness sets the script's `bodies.model` again on the replay's server (before slice 3 every replay quietly
  ran by shape, whatever the flag).
- Scenario `ledge-lab` (a 6 x 2 block slab held by one block on a plateau's edge, a gentle ramp below; you start on
  it). Scripts (each FAILS with `--body-model today`, except the guard): `climb-falling-chunk` (dig the neck, ride the
  slab as it tips: aboard ≥ 90%, slip ≤ 1 px/s), `aboard-chunk-settles` (handed back the tick it settles, jump ≤ 0.5
  px), `walk-raft-in-waves` (jump from the quay onto the hollow raft, Tip 10°: aboard, slip ≤ 1 px/s, ≥ 95% on the
  ground, then walk about), `crate-not-aboard` (guard: a body below the smallest size is stood on, never boarded).
### Gravity everywhere, slice S3: Dumby at a gravity, one F5 group, the `gravity-today` preset
- **The game window takes `--gravity <g>`** (`apps/mq_client/src/gravity_flag.rs`): it sets the planet's gravity on
  EVERY new world (the first load, Dumby's resets, an F1 scenario, a loaded save), as the F5 Moon button would, so a
  Dumby night stays at its gravity. Held to 0.05-5 g. Dumby's focus files may say `gravity: 0.16`
  (`bench/dumby/focus/harbour-moon.md`, `harbour-heavy.md` at 2.5); `dumby.py --gravity` overrides; the text view's
  first line, the run's label ("bot at 0.16 g") and the night table's `gravity` row say it.
- **F5 → Movement → "Gravity follows"** (`debug_panel/gravity_follows.rs`): every setting that makes a system follow
  gravity in one place (the boats' model, float drag, slosh, waves, splashes, water flow, sky sand, thrust, and your
  `dev.detectors_follow_gravity`), plus "all on (default)" / "all off (as before)" buttons for the four laws gravity
  everywhere added. The rows keep their keys and their places on their own tabs. A test checks every
  `Follows::Setting` row of the law table is in the group.
- **`presets/gravity-today.ron`**: the defaults with those four laws off (the game before 22 Dec), for side-by-side
  comparing. Like every preset it also sets gravity back to 1 g: load it first, then press Moon.
- Script (1 new): `gravity-today-preset` (fall-lab, 2 s of play, the preset, then the Moon: the slab throws 0 drops, as
  before S2; the same script with the `defaults` preset throws 324). Found on the way (not fixed here): loading ANY
  preset before fall-lab's first tick breaks 13 slabs off its walls; after 2 s of play nothing breaks.
### Fix run 14: held water, a preset at tick 0, the Moon boat's sleep
- **`WaterAboveSeaPeak(max, held_ticks)`** now counts only water that stood above the sea `held_ticks` ticks in a row
  (default 30: detector #12's window at 1 g), so a splash falling through for a tick or two isn't read as a tower. Its
  line says both readings ("at most 8 px … for 30 ticks in a row (for one tick: 25 px)"). `held_ticks: 1` is the old
  instant reading, with the old words: every script that used the check before keeps it (`floating-block-rests`,
  `pillar-beside-tilted-deck`, `pillar-by-sinking-ship`, `pillar-push-ride-down`), so none was loosened.
  `pillar-over-sunk-ship` is back to 23 (slice 3 had raised it to 25 for a two-tick splash), held: 8 px measured.
  `WaterAboveSeaPeakAtLeast(min, held_ticks)` takes the same field (default 1, as before); the two pillar guards add
  `held_ticks: 30` lines (56 and 45 px held), proving the held reading still catches a real pillar.
- **A `Preset("…")` before the first tick keeps the script's "break off at load" choice** (`preset_start.rs`, issue
  E-0077): a preset is a whole tuning, its `break_off_at_load` on, and loaded before the first tick it undid the
  harness's start-of-script switch just as the world took its first look (fall-lab broke 13 slabs; the very world
  `Debug(BreakOffAtLoad(true))` gives). New script `preset-at-tick-0` (fall-lab, the `defaults` preset first:
  `BrokenOff 0..0`; failed with 13 before). `gravity-today-preset` no longer waits 2 s first. The five flight scripts
  that load `spike1-defaults` first (`launch-to-orbit`, `net-orbit`, `net-guest-orbit`, `reentry-ride`,
  `save-mid-orbit`) now start like every other script (fingerprints changed, all checks pass).
- **New check `BobTurns(body: Ship, min: 3, max: 99)`**: how many times the body turned round since the last `Mark`
  (counted as `BobPeriod` counts turns). `gravity-boat-moon` uses it: the Moon boat now bobs 3 times (it turned once
  and fell asleep before: Rapier's sleep speed now follows √g, issue E-0076). Still XFAIL on `BobPeriod` (1.88 s).
### One kind of body, slice 4: dig any body (plan G-0045; `dig_checks.rs`)
- With `bodies.dig: every body` (default) a player can dig any body that isn't Lost: a ship, a raft, a crate, a chunk
  falling off a cliff or floating in the sea (`crumble/caps.rs`; bodies are tried in piece-id order, the first under
  the aim is dug, in its own block grid, `floating/dig.rs`). `--body-model today`: only ships, as before.
- **What a dug pixel becomes** (⚠ `bodies.dig_crumbs`, F5 → Floating → Rafts, chunks and other bodies, "dug body
  pixels become"; slice 5 moved it from More): a loose crumb where it
  was cut, as the ground's (falls, packs, is collected; the crumbs near the dig rumble), only while
  `mining.drops_crumbs` is on; a crumb whose cell is taken goes to the nearest free cell up to 2 px away, else it is
  gone (counted). "gone (as before)" = the pixel leaves through the ledger. `OpenHole` (a test tool) never drops crumbs.
  A crumb never lands in a room (rooms only hold water): digging a hull from inside drops them outside or nowhere.
- **A body dug down to nothing** is removed cleanly in the same tick (`floating/body_dig.rs`): its room water is poured
  into the world where it lay (`WaterTotal` exact; a drop with no free cell leaves as exported, counted), its rooms
  and water records go, guests forget its rooms, anyone aboard is handed back to the planet at once.
- **A body cut right through** stays ONE body (splitting is Spike 4's, open question 4); the cut is counted
  (`ShipDigStats::split_cuts`, `parts_max`; parts = pixels touching at an edge or corner).
- Flight log: "dug into a body that isn't a ship", "a body was dug down to nothing…", "a dig cut a body into separate
  parts…", "… found no free cell for a crumb (gone)".
- New checks: `BodyPixels(body, min, max)`, `BodyDugPx(min, max)`, `BodiesDugAway(min, max)`, `BodyParts(body, min,
  max)`, `DigSplits(min, max)`, `BodyDigCrumbs(min, max)` (counts since the start).
- Scripts: `dig-debris-body` (float-lab: a block's worth dug out of the floating planks chunk drops as crumbs, the
  crumbs rumble, it stays afloat; 64-72 px because the chunk turns as its block goes, the exact 64 is the unit test
  `a_player_digs_exactly_one_block_out_of_a_debris_slab`), `dig-body-away` (the chunk dug down to nothing: removed,
  all 256 px dug out; mining crumbs off, see its header), both FAIL with `--body-model today`; `dig-body-parts`
  (guard/report: raft-lab's raft cut right through: 2 parts, one body).
- Older scripts pinned to the behaviour they were written for (fingerprints unchanged with and without
  `--body-model today`): `collapse-tower`, `seam-collapse` (`bodies.dig: ShipsOnly`: the dig still held after the neck
  goes would nibble the falling tower), `dig-ship-hull`, `sinking-tower-off` (`bodies.dig_crumbs: Gone`).
### One kind of body, slice 5: settings, saves, the network, the soak, the report (plan G-0045)
- **F5 → Floating → "Rafts, chunks and other bodies"**: every `bodies.*` row now has its own group on the Floating tab
  (slices 1-4 left them under More): the rules (`bodies.model`, "rules: by shape or today"), which bodies get rooms, are
  walked aboard and can be dug, wet resting and dug pixels, then the sizes and budgets. A test
  (`every_bodies_row_is_in_the_floating_tabs_bodies_group`) keeps every new `bodies.*` row in the group.
- **Saves:** fixed a slice 2 gap: after ANY load a dry raft (rooms by shape) came back with no rooms, because the room
  pixels of a floating body lie over world water that the rooms' mask hides, and the load's matter-inside rule refused
  every pocket "with water inside". At load such a pocket is a room again and its hidden water stays where it was
  (`floating/body_rooms.rs`; unit test `a_dry_raft_over_hidden_water_keeps_its_rooms_after_a_load`).
- **Harness:** `RoomWaterAsSaved` (after a `Load`: every body with rooms holds exactly the water it held at the `Save`,
  room by room). A `Load` now hands the scenario's loose-piece list back (a save doesn't hold it), so `Piece(n)` names
  the same body after a load (`Server::set_loose_pieces`; the game itself still forgets the list at a load). The guest
  checks `GuestFeetOnDeck`, `SeesAboard`'s sample and `SeesRoomWaterWithin` watch the scenario's first loose piece when
  it has no ship (`harbour_checks.rs` `watched_body`; every script with a ship watches exactly what it did before).
- **The tick's split has a `rooms` part** (the room finder, `TickPart::Rooms`, appended): `--cost`, the flight log's
  slow-tick line and F9 name it. It ran inside `float_before` before, so `float_before` is now a little smaller.
- **F9/auto reports:** "Where and when" has a bodies line: the rules in force, bodies with rooms (ships / by shape),
  room water in bodies that aren't ships, what you stand aboard ("body 7 (not a ship)"), the room finder's counts and
  what digging bodies did (`session/bodies_view.rs`).
- Scripts (5 new): `save-load-raft-flooding` (the holed raft with you aboard, saved 2 s into the flood and loaded:
  `SameAsSaved`, `RoomWaterAsSaved`, still aboard, it carries on flooding), `net-raft` (2 clients: the guest draws the
  host on its own copy of the raft's deck, 0.00 px, sees them aboard 100%, room water at most 3 ticks old, 10.8 KB/s
  peak), `bodies-soak` (two minutes in raft-lab: aboard, a dig into the deck, both rafts holed, the keel raft sinks and
  settles wet; counts gated), and the two-window pair `net-raft-host` / `net-raft-guest` (commands in the host's
  header). The first three FAIL with `--body-model today`.
### Fix run 15: crumbs on a deck, water round a player, the rumble's reach, a stutter false alarm (plan G-0054)
- **`crumbs-on-deck-lift`** (E-0084, report replay, PRIVATE): crumbs are world grains, so a bobbing ship carried the
  aboard box into crumbs resting on the head and the unstick lifted the player up through them (and, under the cabin
  roof, into the roof and then up through it). Now crumbs above the feet are pushed out of the body
  (`floating.aboard.push_crumbs`, `.crumbs_lift_px` 4, `.crumb_push_px` 32) and the lift stops at the hull
  (`floating.aboard.unstick_not_into_hull`). New check `CrumbsPushedAboard(min, max, stuck)`; detector #16 "lifted
  aboard" (`dev.aboard_lift_px` 8). Fail-first: the four switches off kept the exact replay and #16 fired 8 times.
  Every harbour script that starts aboard changes from tick 312 on (a crumb on the head used to throw the player onto
  the cabin roof there).
- **`crumbs-rumble-reach`** (E-0082, report replay, PRIVATE): `crumbs.rumble_radius_px` 48 → 16 (two blocks round the
  mining point; 48 reached 6 blocks). New `CrumbsRumbled(far: true)` (the furthest a moved crumb was from the mining
  point; 48 → 16) and detector #17 "crumbs rumble too far". `crumbs-rumble-opens-cut` still opens 91 of 105 px.
- **`water-past-aboard-player`** (E-0090, report replay, PRIVATE): a player's box is solid to water, so water stood
  against a player like a wall. `sim.water_past_players` (on): water stopped by a box flows through it to the free
  pixel past it on its row when it would flow there anyway. Detector #18 "holding back water" (`dev.water_held_rows`
  8, 30 ticks; resting water one side, open space outside every floating body's bounds the other; none under falling
  water; the flight log's `water_held_rows`). Fail-first: switch off, #18 fired 3 times (18, 14, 17 rows).
- `save-load-particles` pins `crumbs.rumble_radius_px` 48 (its "drops flying 12 ticks after the break" is timed to
  the dig; with 16 the slab hit the water later: 8 drops flying, not 10+). Fingerprint unchanged.
- Window-only (no script): E-0085/E-0086's air gap round a swimmer is the figure drawn blended a tick behind the box
  the body has already pushed dry (`look.swim_gap` paints that air as the water round it; `look/swim_gap.rs` tests);
  E-0083's stutter false alarm was the refresh guess learning 6.7 ms from a hitch second (only steady seconds teach
  it now, `dev.refresh_guess_steady_pct` 3; `detectors/frames.rs` test, 0 = the old false alarm).
- **`water-climbs-gravel`** (E-0091 + E-0087, report replay, PRIVATE): a grain falling onto water swapped with it,
  so the water went on top of the grain and the next grain lifted it again: water rode up a gravel cone poured into
  a pool. `sim.powder_moves_water_aside` (on): a grain coming from the air pushes the water pixel beside it or
  diagonally below (two swaps, exact); under water it still swaps. `SimStats::water_aside` counts them. Check
  `CountAround(Material("water"), …)` over the cone: 30 px with the switch off (fail-first), 0 on. Unit test
  `a_drop_under_poured_blocks_of_sand_is_pushed_aside_not_up` (rise 7 → 3). A grain at a swimmer's dry box still
  swaps (the "air" there is the body holding water back). That change moved E-0037's `crumbs-under-water` replay: the
  sunk boat carried the player sideways into a 20 px sand column and the unstick climbed it 3 px a tick (#16 fired,
  9-11 px); `floating.aboard.push_sand` (on) now pushes sand and gravel out of an aboard body like crumbs.
- **Scripts moved by fix run 15's defaults** (main agent's decisions): `floating-block-rests` reads `PiecesAwake`
  after `Wait(6600)` (the 16 px rumble leaves crumbs in the dug hole, so the boat floods until about tick 11,400:
  same check, read once the flooding is over) and adds `RoomWaterPeak(room: 0, min: 3000)` (it filled: 3,026).
  `raft-deck-water-isnt-a-tower` is now `ReplayInputs` (water flows past the player, so the world differs from
  tick 425 and the spill reaches 12 px) and keeps only the detector #12 guard; its `WaterAboveSeaPeakAtLeast(24)`
  proof moved to the new **`raft-pour-beside-isnt-a-tower`** (raft-lab, built: a pour falling just past the raft's
  edge reaches 57 px for 30+ ticks on the reach read while detector #12 stays quiet; fail-first: feeding #12 the
  reach read fires it at tick 410, "water standing 59 px above the sea").
- **`pillar-over-sunk-ship`** (E-0065's inputs) with the sim zone on aboard players' world position: at tick 535
  a swimmer under the sunk ship came aboard with a crumb heap on their head. Under water there was no air to push
  it into (10-46 crumbs `stuck`), so the unstick lifted them 3 px a tick through it (detector #16: 9.5 px).
  `floating.aboard.push_crumbs_into_water` (on): a pushed crumb may swap with water (the box's water push empties
  it; exact). Off: the script fails as before; unit test `under_water_crumbs_swap_with_the_water`.

**Fix run 16** (plan G-0055, 23 Dec; then Hearty's raft-lab reports E-0088 and E-0089):
- **A, harbour seabed swim-up:** `harbour-seabed-swim-up` (harbour: off the boat's far end into the deep water,
  sink to the seabed 152 px under the start, hold jump: 60 ticks lift the player 119 px, keep holding and they're out
  of the water; let go and they sink back). It passes on the code as it was: swimming up works. Dumby's "stuck on the
  seabed" reports were 30–60-tick holds let go short of the surface, and swims up under the moored boat's hull; its
  view now says so (`dumby/view.rs`, `bench/dumby/menu.py`).
- **B, E-0079 the save keeps the loose-piece list:** a new optional save section `loose` (version 1, written last and
  only when the scenario dropped loose pieces, so other saves are byte-identical; an older build skips it and loses
  only the names). The harness's `Load` no longer hands the list back (`set_loose_pieces` is gone) and `SameAsSaved`
  compares it. Fail-first: without the section, `save-load-raft-flooding` failed 3 checks (`SameAsSaved`: "the
  scenario's loose pieces [] (saved [1, 2])", and both `BodyRoomWater` checks).
- **C, E-0080 the 33–37 ms wet-settle tick:** the time was not the settle but its leftover pixels becoming flying
  particles: each one searched outward for its nearest free cell through solid rock (`Particles::add`). The search now
  walks a ready-made nearest-first order and remembers how far the last answer was (`particle_search.rs`, behind
  `sim.shortcuts`; a proptest proves the same cell in the same order, and every particle start is the same with the
  shortcut on and off). The tick's split has a `settle_drops` part (`TickPart::SettleDrops`, appended).
  `bodies-soak --cost`: worst tick 32.0 ms → 7.8 ms, settle part 30.9 ms → 1.6 ms.
- **D, E-0088 a dug raft "exploded into stable sand":** crate crumbs dug out of the raft float on the sea under it;
  one under one column made "does it rest on solid ground?" say yes in deep water, so the raft settled into blocks
  there and they fell apart into grains (not the water Hearty poured). Loose powder now holds a body up only if it
  rests on rock, the ground or another piece within `floating.powder_ground_px` (32; ⚠ 0 = the old rule).
  `raft-floating-crumbs-hold-nothing-up` (Hearty's recording, `ReplayInputs`; first differs at tick 7,197): settled
  14 → 13 and rubble 3,558 → 2,160 px (the 13 are raft-lab's own start), MaterialTotal exact.
  `dig-debris-body-stays-afloat` (float-lab, the same dig as `dig-debris-body`, then 15 s): the chunk is still a body
  (with the setting at 0 it settles: 2 settled, `BodyIsPiece` FAILS). That's also why `dig-debris-body`'s fingerprint
  moved (3b1a0006752a666f → bffeb33513e4d646; with the setting at 0 it is 3b1a… again).
- **E, E-0089 water spilling off a raft's deck read as a tower:** the read beside a floating body now also says
  whether the water STANDS on the sea (wet from its top down to the sea's row), and detector #12 reads only standing
  water (`FloatingStats::water_standing_above_sea_px`); the harness's `WaterAboveSea…` checks and the flight log keep
  the old reach read. `raft-deck-water-isnt-a-tower` (Hearty's recording, exact replay: watching only): detector #12
  fired at tick 897 before, not now, while the reach read still sees the spill at 29 px. The `pillar-*` scripts and
  `gravity-moon-no-false-alarm` pass unchanged.
### Ship test scenarios, run 1 (idea I-0161: ships against water, grains and bodies; `ship_test_checks.rs`)
Scenarios and fail-first scripts for Hearty's ship tests. No game behaviour changed: every older fingerprint is
identical. A script whose rule is missing or broken today is `expect_fail` with the gap in its header.
- New checks (`body` = `Ship` or `Piece(n)`; mass = the body's pixel densities added up, 64 px at density 1 = 1 kg):
  `BodySpeedX(body, min, max)` sideways speed now (px/s, right +) · `BodyMovedX(body, min, max)` since the last `Mark` ·
  `MomentumKeptX(min_pct, max_pct)` every piece's sideways momentum now as a percent of the same at the `Mark` ·
  `MomentumShareX(body, min_pct, max_pct)` one body's share of the `Mark`'s momentum · `WorldInBody(body, what, min,
  max)` world pixels of `what` under the body's hull pixels now (sand or water inside a hull) · `BodyInShip(body,
  inside)` the body's middle is in a hollow of the first ship (a chunk in the hold).
- How a script throws a ship: the F5 Space tab's `Debug(Space(PlaceShip(height, vx, vy)))` (height above the average
  ground; the ship keeps its x; on ship-pad's floor a parked tiny ship's middle is at -13.8). The ram scripts switch
  air drag off (`Debug(Space(AirDrag(0.0)))`): at 400-500 px/s the air alone takes 15% of the speed in a sixth of a
  second. On the ring planet a body falling while it moves sideways gains sideways speed (measured: 500 → 551 px/s
  over a ~95 px fall with air drag off; most likely the orbit maths keeping its angular momentum, not checked in the
  code), so momentum checks allow 85-115%.
- Scenarios: `ship-drops` (the tiny ship parked over a trench, a 224 px tower beside it to pour from: rows 1 and 4),
  `ship-flood-fly` (ship-pad with an empty hold under a tall sky: row 2), `ship-hold-bodies` (the same with the crate
  and a stone chunk in the hold: row 2's bodies), `ship-ram-water` (a long sunk pool, a water column that falls at the
  start: row 3a), `ship-ram-grains` (a short tower to pour a heap or a stream from: rows 3b and 4), `ship-ram-debris`
  (a small planks block and a big stone block dropping at the start: row 3c).
- Scripts (PASS = Hearty's rule holds today; XFAIL = the gap named): `ship-drop-water-flat-deck` (PASS: runs off) ·
  `ship-drop-water-deck-hole`, `ship-drop-water-through` (XFAIL, M3: world water landing on a room's opening only leaks
  in at the underwater leak speed: 6 px of 250) · `ship-drop-sand-deck-hole`, `ship-drop-crumbs-deck-hole`,
  `ship-drop-sand-through` (XFAIL, room cargo G-0056) · `flooded-ship-sealed-flies` (PASS: 300 of 300 px kept through a
  tumble) · `flooded-ship-open-top-flies`, `-open-bottom-flies`, `-open-both-flies` (XFAIL, M3: room water leaves at
  the leak speed: 259 px left upside down, 157 px left 1.5 s after lift-off) · `hold-bodies-sealed-flies` (PASS) ·
  `hold-bodies-open-bottom-flies` (XFAIL, M3: the crate safety net puts a crate falling out of a holed floor back) ·
  `hold-water-and-bodies` (XFAIL, M3: room water overlaps the bodies in its room and floats none) ·
  `cargo-ship-open-top-flies`, `cargo-ship-open-both-flies` (XFAIL, room cargo G-0056; the first also pinned to the
  pad by the crumbs on its roof, rule 3b) · `ram-falling-water` (XFAIL, M3: a falling column takes 62% of the ship's
  speed) · `ram-still-water` (PASS) · `ram-sand-heap`, `ram-crumbs-heap` (since S1 two scripts, `ram-loose-crumbs` and
  `ram-packed-crumbs-heap`), `ram-sand-stream-through-holes` (XFAIL, rule
  3b: grains, falling ones too, are a wall to a body) · `ram-debris-small-falling`, `ram-debris-big-falling` (PASS) ·
  `ram-debris-resting` (XFAIL, rule 3c: a resting small block has settled into ground and stops the ship dead; passes
  since run 2's slice S2, below).
- Harness quirk found on the way: an `OpenHole` before the script's first tick is written in the ledger before the
  starting totals are taken, so `MaterialTotal` counts it twice (other ledger tools likely the same, not measured): put
  a `Wait` first.
- Dumby: `bench/dumby/focus/ships-vs-loose.md` (the ship-hold-bodies pad; its header names the other layouts).

## Fix run 17: rooms meet the world (G-0057, E-0093..E-0097)

Seven of run 1's XFAIL ship scripts now PASS (`expect_fail` removed; each script's comment gives the numbers and the
setting that gives the XFAIL back):
- `ship-drop-water-deck-hole`, `ship-drop-water-through` (E-0093) and `flooded-ship-open-bottom-flies`,
  `-open-both-flies` (E-0094): water POURS through an opening that faces up (in) or down with air under it (out) at
  `floating.pour_rate` px a tick per opening pixel (`floating/pour.rs`); ⚠ 0 = the leak alone, as before.
- `hold-bodies-open-bottom-flies` (E-0095): the crate safety net puts a crate back only if it left through HULL;
  through an opening it is let go (`floating.crate_net_hull_only`).
- `hold-water-and-bodies` (E-0096): room water fills only the room pixels no loose body covers and floats the bodies
  in it (`floating.room_water_fits_bodies`, `floating.room_water_floats_bodies`; `floating/room_space.rs`).
- `ram-falling-water` (E-0097): falling water beside a body holds nothing up and drags nothing
  (`floating.falling_water_lifts` off).
- New: `flooded-ship-open-top-tipped-spills`: an upside-down open-topped room under full gravity empties within 1 s.
  `flooded-ship-open-top-flies` stays XFAIL: its ship is in free fall when upside down, so its water rightly stays in
  (see the script's comment for the numbers and a proposal).

Fix run 17, round 2 (the main agent's decisions):
- `flooded-ship-open-top-flies` PASSES: it keeps its thrust on while turning over (not in free fall); ⚠ its comment
  says why that only spills because room water ignores the ship's acceleration. New guard
  `flooded-ship-open-top-falls-keeps`: in free fall the water stays in (≥ 270 of 300 px, upside down).
- `raft-floating-crumbs-hold-nothing-up` is re-aimed at the raft (still a body, ≥ 1,000 px, afloat; `SettledBig` ≤ 6,
  raft-lab's own start). Its old exact `Settled`/`Rubble` lines moved unchanged to the guard
  `raft-floating-crumbs-hold-nothing-up-old-water`, which replays with fix run 17's two water rules switched back.
- Harness: a `Debug(Set(..))` made before a `Replay`/`ReplayInputs` step now reaches the replay's own server (as
  `bodies.model` did), so a guard can replay a report with a rule switched off; `--first` setting sweeps reach replays
  too. New check `SettledBig { min, max }`: pieces of 1,000 px or more that settled since the mark.
- Flight log: "a crate fell out of its ship through an opening (let go)" and "falling water beside a body read as dry
  (columns)" are counted (`FlightLogged` checks in `hold-bodies-open-bottom-flies` and `ram-falling-water`).

### Fix run 18: loose blocks against you on a tilted deck, a holed boat far from everyone (E-0098, E-0100)
- `aboard-tilted-deck-loose-pieces` (E-0098, PRIVATE: starts from the auto-report's end save, in `publish.json`'s
  exclude): aboard a ship tilted ~14° with small loose dirt blocks piled against your side. Detector #2 said you were
  inside a piece; you never were. Aboard, your box is turned with the deck, and the detector measured an upright box
  whose corners stick ~2.7 px out of it at 14°. It now measures the turned box (`dev.aboard_box_turned`, on; off = the
  old upright box, proven by the `sa_harness` test `the_old_upright_box_reads_a_pile_on_a_tilted_deck_as_inside_you`:
  2 events and depth 3 off, none and depth 1 on). `PieceDepthPeak` reads the same measure.
- `far-dug-boat-floods` (E-0100): zone 1 tile; dig the harbour boat below the waterline, walk ~860 px away. A body
  moving water to or from the world, outside every player's zone, now becomes a zone centre for
  `zone.flooding_near_ticks` (60; ⚠ 0 = off, as before) so its sea refills the hole every tick (F5 Groundwork). This
  run: 882 px in the bow hold at 20 s and gone down (awash) after 852 ticks; before: 570 px and not gone down in
  2,400 (near you: 912 px, 801 ticks). New check `FloodKeptNear { min, max }`: ticks since the start the zone kept a
  far flooding body at full speed. Flight log: "far flooding: the sea round N flooding body(ies) far from every player
  steps every tick" and "… no flooding body far away any more (kept at full speed for N s)".
- `sinking-tower-off` puts `zone.flooding_near_ticks` 0 back (its towers need the far boat stepping every 4th tick;
  with the new default it raises none even with the ceiling off). Its fingerprint is as before.
- Harness: the detectors now read the runner's detector settings (`flight_log::facts_for`), so `set_watch_settings`
  reaches `PieceDepthPeak` and the facts as well as the thresholds.

## Room cargo, slice 1: crumbs fall into the cabin and lie on its floor (plan G-0056, E-0081; `cargo_checks.rs`)

Loose grains (mining crumbs, sand, gravel) whose world cell is straight above a room's opening to the outside move into
the room as room cargo (`sa_sim` `cargo.rs`, `sa_server` `floating/room_cargo.rs`): they pile by the ground's sand rules
in the ship's frame, and room water lies only on the free pixels round them. `--cargo-model today` (setting
`cargo.model`) runs every script with grains bouncing off openings, as before: every older script prints main's exact
fingerprint with it.
- New checks: `BodyCargo(body, room?, min, max)` grains in a body's rooms now (`room` left out = every room) ·
  `CargoTotal(min, max)` · `CargoMisplaced(max)` most grains on a non-room pixel on any tick since the mark (always 0) ·
  `CargoSteps(max, per_tick_max)` grid steps since the mark · `CargoEntryReads(max)` opening pixels read in one tick ·
  `RoomWaterFits` every body's room water laid out on free pixels, none on a grain, every tick · `CargoWaiting(max_ticks)`
  the longest a grain waited on an open opening (detector #19's number) · `DigCrumbsLost(max)` dug pixels whose crumb
  found no free cell (since the start).
- New debug step: `Debug(Floating(FillCargo(ship: 0, room: 2, grain: Sand, px: 200)))` (grains `Sand`, `Gravel`,
  `DirtCrumbs`, `StoneCrumbs`) puts grains in the room's deepest free pixels; room water that no longer fits is taken
  out through the ledger, counted. Refused with `cargo.model: today`.
- New scripts (each fails with `--cargo-model today` except the guard): `crumbs-into-cabin` (E-0081's report,
  `ReplayInputs`; excluded from `publish.json`), `dig-cabin-roof-crumbs-fall-in`, `dig-inside-room-keeps-crumbs`,
  `cargo-and-room-water-share`, guard `no-cargo-no-change`.
- `cargo-ship-open-top-flies` (I-0161) PASSES now (`expect_fail` removed: the crumbs fall into the hold, so none pin
  the roof). `ship-drop-sand-deck-hole` and `ship-drop-crumbs-deck-hole` stay XFAIL: they pour 504 px into a 384 px
  hold, which fills; the 120 px left on the hole is the overflow. `ship-drop-sand-through` needs slice 3 (grains out of
  a lower opening).
- Saves (the save part of slice 2, brought forward): the critical `!cargo` section holds every body's grains, written
  only when some body holds one (`sa_save` `cargo.rs`, frozen fixture; `floating/cargo_snapshot.rs`). Older saves
  load with no cargo. `save-load-harbour` passes `SameAsSaved` with cargo on.
- Aboard (walk-on-tipped-keel, detector #16): inside a cabin a crumb pressed against the player's body had no AIR
  within reach (hull and rooms all round), so it stayed and the unstick lifted the player 8.1 px. Fix run 15's crumb
  push now, with cargo on and only when no air is on its path, puts such a crumb into a free room pixel of the ship
  as cargo (`floating/aboard_cargo.rs`; counted `CargoStats::pushed_in`, F9 line and flight log).

### Room cargo slices 2 and 3 (plan G-0056): weight, standing on it, taking it, pouring out
Slice 2: every grain in a ship's rooms weighs it down like room water (`floating/room_cargo/weight.rs`: its material's
density, joined to the room water's load at their weighted middle); aboard you stand on cargo (it is ground in
`ShipTerrain`, lifted out of a pile only by the gentle unstick) and your box is solid to grains (sand rests on your
head); you collect cargo crumbs like ground crumbs, digging at a pile scoops it, and the Vacuum takes it, all through
the ground's existing haul and ledger paths (`room_cargo/take.rs`). Slice 3 (`room_cargo/pour.rs`, `release.rs`): a
grain whose straight fall lands on an opening (a hole under it) leaves into the world there (into air, or swapping
places with water below the waterline, the water joining the room: exact); doorways hold a pile like a sill while
upright and let it slide out once the ship is tipped past `cargo.tip_deg` or capsized; a heap resting diagonally above
a side opening slumps in; grains cross between rooms that touch; a body dug away, settled or gone, or a room that
dissolves, puts its cargo back into the world where it lay (driftmail exports it). Settings `cargo.weight`,
`cargo.stand`, `cargo.collect`, `cargo.pours_out`. Scenario `cargo-lab` (float-lab's basin, a boat with a tall cabin
and a hole in its roof).
- New checks: `CargoKg(body, min, max)` a body's cargo weight now · `CargoPoured(min, max)` grains out through
  openings since the mark · `CargoReleased(min, max, max_lost)` grains bodies or rooms that went put back · `CargoTaken
  (min, max)` collected + dug + vacuumed since the mark · `LiftPeak(max_px)` player 0's biggest one-tick rise aboard ·
  `OnCargo(bool)` a grain of cargo under player 0's feet now.
- New scripts (each fails with `--cargo-model today` or its setting off): `cargo-weighs-boat-down` (576 px of dirt:
  6.4 px deeper in the water), guard `cargo-weight-off`, `cargo-sinks-boat` (2,000 px of sand), `stand-on-cargo`,
  `collect-cargo`, `dig-cargo`, `vacuum-cargo`, `capsized-boat-pours-out` (500 px, 150°: 93% out in 5 s),
  `tilt-keeps-cargo` (20°: 0 out), `sand-slumps-into-cabin`.
- `ship-drop-sand-through` and `cargo-ship-open-both-flies` (I-0161) PASS now (`expect_fail` removed: grains fall in
  through the roof hole and out of the floor hole). With `--cargo-model today` they fail again, as the other cargo
  scripts do.

### Room cargo slice 4 (plan G-0056): every window sees the cargo
The host tells guests each body's cargo grid (`ServerMsg::RoomCargo`, appended; the grid as (byte, count) runs row by
row, `sa_net` `cargo_news.rs`) on the room water's rhythm (every 4th tick), in the same batch just before the room
water news, only for bodies whose grains changed, only while guests are here; a joining guest gets every body's
cargo whole (`sa_server` `floating/cargo_news.rs`). A guest stores it (`session/room_view.rs` `GuestCargo`), draws it
like the host (its `body_cargo` and the picture's redraw key read it) and lays its room water round it from the
water news's covered runs: the same pixels as the host (unit test
`a_guests_cargo_and_the_water_round_it_are_the_hosts_pixel_for_pixel`). F9's cargo line on a guest says what it was
told; the flight log notes cargo news once a second and any message ignored as broken (detector #20).
- New checks (`net_cargo_checks.rs`): `SeesCargo(client, max_ticks)` the guest's grains = the host's from at most
  `max_ticks` before, every tick since the mark · `SeesRoomWaterPixels(client, max_ticks)` the same for the room water
  PICTURE (pixel for pixel, not only counts) · `CargoNewsBytes(max)` the most cargo news bytes one body cost one guest
  in any 60 ticks · `CargoAsleep(body)` its cargo isn't being worked out now (or it holds none).
- New scripts: `net-cargo` (2 clients: 400 px of sand into the cabin, then capsized; the guest's grains and water
  pixels ≤ 4 ticks late, cargo news ≤ 20 KB/s a body, link ≤ 90 KB/s; fails with the cargo news call taken out),
  `net-cargo-late-join` (the guest joins after the sand has settled), `net-dug-room-water-pixels` (net-harbour's dig,
  checked pixel for pixel), `cargo-soak` (2 clients, 2.6 min: dig into the bow hold, both pour sand, the boat sinks and
  rolls over, then two minutes at rest; water and materials exact every tick, 0 misplaced, cargo steps counted, at
  rest ≤ 300 steps in two minutes),
  and the two-window pair `net-cargo-host` / `net-cargo-guest` (commands in the host's header; ports 7820+).
- Found and fixed on the way (each has its script):
  - a resting wreck's cargo was worked out EVERY tick when some grains lay against an opening the world refused
    (each look again every 30 ticks woke it for 30 ticks): now a look is one step (`CargoGrid::look_again`;
    `cargo-soak`'s at-rest gate; harbour-soak's chunk steps 126,469 → 65,497). Moves 8 default fingerprints
    (capsized-boat-pours-out, cargo-ship-open-both-flies, crate-no-water-tower, far-dug-boat-floods,
    floating-block-rests, harbour-soak, net-harbour-host, sinking-no-tower), all still passing their checks;
    `--cargo-model today` is main's exactly. Cost A/B (harbour-soak, release, alternating, 23 Dec): with cargo on,
    tick avg 2.913 → 1.627 ms (sim 1.149 → 0.558 ms; 6 rounds each); with no cargo (`--cargo-model today`)
    1.200 → 1.182 ms (sim 0.327 → 0.327 ms; 8 rounds each): slice 4 costs nothing measurable without guests.
  - while a dig grew a room, its new map reached guests before its water: up to 3 ticks of water laid over the wrong
    map; now a ship whose map goes out gets its water news on the same tick (`net-dug-room-water-pixels`).
  - a guest joining a running game got every room map BEFORE the ships' pieces and dropped them on the first room
    water news ("no piece for it"): its rooms stayed see-through, dry and empty for ever. Now a guest forgets a ship's
    rooms only when its piece goes, and all of them on a new Welcome (`net-cargo-late-join`).
### Fix run 19: walking on a ship lying on its side or upside down isn't falling through its keel (E-0101, E-0102)
Both auto-reports said "fell through a deck: the feet are below its keel" while Hearty stood ON the tiny ship (56 × 40
px). Probed on a copy of the reports' own build (954d092, exact replays): the ship lay on its side (-90°, E-0101) or
nearly upside down (-153°, E-0102), and detector #3 measured "below the keel" along the SHIP's down, which there is
sideways or up in the world. Now, for a player who isn't aboard, the keel test (`detectors::keel_gap`) and "standing
on it" look along the world's down (`dev.keel_world_down`, on; ⚠ off = the old measure). Upright ships give exactly
the old test (unit test `keel_gap_upright_is_the_old_test_and_turns_with_the_tilt`); a real drop through a tipped
ship still fires (`a_real_fall_through_a_tipped_ship_still_fires`). With the fix in the reports' own build both exact
replays stay tick-for-tick equal and raise no event (before: 1 each).
- `tipped-ship-keel-walk` (E-0101) and `upturned-ship-keel-walk` (E-0102), PRIVATE (start from the reports' end
  saves, in `publish.json`'s exclude): step back onto the ship and walk across its keel line again. Before the fix:
  1 event each ("below its keel"); after: none. The `sa_harness` test
  `the_old_keel_test_reads_walking_on_a_tipped_ship_as_falling_through_it` proves the off-switch (1 event each off).
- `tipped-ship-keel-replay` (E-0101) and `upturned-ship-keel-replay` (E-0102), PRIVATE: the reports' recordings as
  `ReplayInputs`, quiet guards. Main's physics moved after the reports' build (room cargo slices 2+3), so the exact
  replays differ from server tick 681 / 394 and no longer reach the keel; the walk scripts are the fail-first proof.
## I-0161 run 2 S1: grains give way (plan G-0058)

A body faster than the plough speed (`bodies.plough_speed`, 300 px/s × √g) dents loose sand, gravel and crumbs and
flings them as `Plough` particles, paying for every grain out of its own momentum, paid the next tick and noted as
expected so it never chips the hull. Each grain is a perfectly inelastic meet with the body as it is at that moment,
so a light chip can never pay more than it has. A flung grain is carried along at carry × the body's speed and slides
off sideways, so the body never catches the same grain again. A body that was fast keeps ploughing below the plough
speed (down to `plough_keep_share`) only for `plough_keep_ticks` (20) ticks after it was last fast, or later while the
grains are still slowing it (`plough_keep_slowing`), and only while it hasn't turned more than `plough_keep_turn_deg`
(45°) since the last tick. So a ram goes through a heap, but a body sinking steadily or bouncing rests on the sand.
Main's review found that without this, debris that fell onto a harbour replay's seabed at load burrowed in for 47
ticks: one boat ended 110 px deeper. Grains never hold a body down: soft blocks on top of an
awake body are off for physics (the pin rule). Packed crumbs stay firm (open question 3). A heavy particle (sand,
gravel, crumbs, stone chips) that stops in water lands right there, and its water moves up to the surface
(`particles.heavy_sink_in_water`); light chips (planks) keep the old rule. Code: `sa_server` `physics/plough.rs` (soft
blocks, the ploughed set, look-ahead, pin band, debts), `crumble/plough.rs` (the meet rule, the fling, the ledger) and
`particles.rs` (`Ground::land_in_water`).
- **`--loose-rules today`** puts every run 2 rule back (`bodies.grains: today`, `particles.heavy_sink_in_water: off`,
  `bodies.fast_step_apart: off`, `floating.aboard.lift_headroom: off`; later slices add theirs): every old script then
  prints main's fingerprint exactly (checked line for line against the untouched baseline). Not in a script that starts
  with `Preset(..)` (five orbit scripts): the preset puts the settings back to their defaults after the flag has set
  them, so set the switch again after the preset there.
- **Far things never touch near things** (`bodies.fast_step_apart`, on; `sa_server` `physics/apart.rs`): Rapier steps
  its whole world at once, and the number of substeps came from the fastest piece that could hit something anywhere on
  the planet. Debris falling under the sea floor made the harbour boat take 3 substeps instead of 2 at tick 43
  (0.0004 px of height), and by the end four harbour and raft recordings passed or failed by it. Now pieces that can
  touch each other this tick are a group, and a group that needs substeps takes them in a small world of its own.
  Proof: `crates/sa_harness/tests/far_debris.rs` (the harbour with blocks falling 3,000 px away is bit for bit the
  harbour alone; with the switch off it differs from tick 55). What is left is Rapier's own: it solves contacts in the
  order of its body numbers, so a stack that appears after far pieces came and went can differ in its last bits.
- **A grain underfoot lifts by its own height** (`floating.aboard.lift_headroom`, on; `floating/aboard_crumbs.rs`):
  aboard, with a heap on your head, one grain landing at your feet lifted you 3 px, up into the heap
  (`crumbs-under-water`: four times, 9.1 px in detector #16). The same height is now cleared over your head first.
  `floating-block-rests` moved with it: at the end of its recording the boat is now still sinking, so its 10 s look at
  the sea starts 10 s later, once the boat has landed (same 4 px limit; with E-0058's bug back it still fails, 18 px).
- Fixed on the way: a panic ("attempt to add with overflow", `floating/flooding.rs`) when a ship pumped water out
  beside a body of water that was all roofed over (`upturned-ship-keel-replay`); detector #22 no longer calls a ship
  pinned when it lies upside down and its engine pushes it into the ground.
- Proofs: `ram-sand-heap` and `ram-sand-stream-through-holes` PASS. The stream script was re-aimed: the old check read
  the stone tower, and with the old rules the ship crossed the stream untouched. It now reads just after the stream,
  and the masses give about 95%. `pillar-by-sinking-ship` reads 21-22 px against its 23 line. Crumbs are two scripts
  (they replace the expected failure `ram-crumbs-heap`, which mixed both): **`ram-loose-crumbs`** (the heap hasn't
  packed yet: the ship ploughs on through it; today's rules: stopped dead) and **`ram-packed-crumbs-heap`** (the same
  heap packed into firm dirt stops the ship: a guard for Hearty's choice that packed crumbs stay firm).
  (`cargo-ship-open-top-flies` passes on room cargo alone; S1's pin rule alone also lifted it, -190.7 px.)
- New: `sand-pile-on-roof-lifts` (271 px of sand on a sealed roof; it climbs ≥ 60 px), `block-drop-dents-sand`
  (scenario `ship-ram-sand-bed`: a stone block at ~520 px/s ploughs through 24 px of sand to the rock),
  guards `block-rests-on-sand`, `slow-ship-lands-on-heap` (slow bodies rest ON sand), and the cost soak
  `plough-soak` (three passes through a heap; counts only).
- Checks: `MomentumLedger(max_err)` (every tick since the mark: taken from bodies = flung + world, and last tick's debt
  paid or dropped), `PloughBlocks(max, per_tick_max)`, `GrainsMet(min, max)`, `BodyBottomY(body, min, max)` (a body's
  lowest pixel row below the start corner), and `ParticlesMade` gained `kind: Plough` (or Clash, Chip, Splash, Crumb).
- Bug reporting: flight-log event "body B ploughed N px of sand/crumbs (flung F) at V px/s, lost dV px/s"; the F3 and
  F5 Particles line "plough: met N, flung F, ploughed blocks K, ledger error E"; detectors #21 "stopped by grains" and
  #22 "pinned under grains" (#19 and #20 are room cargo's), their lines all `dev.*` settings (`dev.grains_stop_*`,
  `dev.pinned_*`).


### I-0161 run 2 S2: knock it loose
- **A fast body knocks small settled debris loose again** (`sa_server` `crumble/knock.rs`). A loose piece that comes to
  rest turns into ground; one that settled whole, with no cargo or room water in it, is now remembered (up to
  `bodies.knock_max_blocks` 16 blocks, `bodies.knock_memory` 256 pieces). A body faster than `bodies.knock_speed` (120
  px/s, x the square root of g) about to touch it breaks it off, and the two share the hit by their weight. Never the
  landscape, and nothing built: one that was dug, built on or packed over is forgotten. Coming down on it steeper than
  45 degrees leaves it as ground (`bodies.knock_from_above` switches that on). The memory isn't saved.
- **Bodies meeting fast bounce off each other** (`physics/bounce.rs`): `bodies.bounce` 0.5, only above
  `bodies.bounce_speed` (120 px/s), so nothing at rest rattles; the ground never bounces. Before there was no bounce at
  all: two blocks meeting head-on went on together (0 is that world, bit for bit).
- `--loose-rules today` puts both back too (`bodies.knock_loose` off, `bodies.bounce` 0): every script then gives the
  fingerprint it gave before, but one that loads a preset after the flag (`reentry-ride`).
- Untouched, the seven settings cost a joining guest 3 bytes (`bodies_tuning/on_the_wire.rs`, as the wind's do).
- Proofs: `ram-debris-resting` PASSES (400 px/s: 316 right after the hit; the same throw with no block there 330, so the
  block costs 4% and the floor the rest). New: `debris-resting-big-stops-ship` (93 kg, size limit raised: it comes loose
  and the ship goes from 800 to 45 px/s), `debris-resting-slow-nudge-stays`, `debris-memory-dug-forgets`,
  `bounce-calm-harbour` (20 s of moored boats and resting pieces: not one bounce).
- Checks: `KnockedLoose(min, max)` settled pieces knocked loose since the mark, `FastMeetings(max)` how often two bodies
  met fast enough to bounce since the mark (counted every physics substep).
- Bug reporting: flight-log event "body B knocked loose a settled crate block (64 px, 0.7 kg) at V px/s"; the F3 and F5
  Particles line "knock: N loosened, M remembered, ..."; detectors #33 "stopped by settled debris"
  (`dev.settled_stop_keep_pct`) and #34 "bodies keep rattling" (`dev.rattle_ticks`).
## I-0161 run 2 S3: water slows by the mass met (plan G-0058)

A body faster than the meet speed (`floating.meet_speed`, 120 px/s × √g) pays for every water pixel it newly covers, by
that pixel's mass, out of its own momentum: S1's meeting and ledger (`crumble/plough.rs`), with its own set of bodies
(`wading`), so it works with `bodies.grains: today` too. So a stone block ploughs on through water that stops a planks
block of the same size. The plain water drag stops growing at the meet speed, and what it did take counts towards the
bill: water is paid for once, by the bigger of the two (`meet.rs` `left_to_pay`). Below the meet speed nothing changes,
to the last bit. Loaded bodies hit the water as if empty (their cargo's weight doesn't push yet).
- **Where the water goes** (`particles.splash_way: free side`): hit in the air, it leaves at the edge of the face that hit
  it at the body's own speed, then the air holds it back (`particles.spray_air_drag`), so it streams back past the hull.
  In a pool it leaves at the waterline beside the hull, up and outwards: a crown. It never jumps through a floor or into
  another body. Players keep the splash they had. ⚠ `back fan` = the old splash, `floating.water_meet: today` = the old
  drag; `--loose-rules today` sets both.
- New: `ram-water-dense-block-ploughs` (scenario `water-drop-blocks`: the stone 23 times as fast as the planks ten ticks
  in; old rule 2 times), `ram-falling-water-splash-way` (the spray ends up behind the ship, no faster than it),
  `ship-drops-into-sea-crown` (586 drops, all up; the dive goes on under water, no bounce, no dead stop).
- Pinned to the rule they were recorded or measured with, each with its reason in the script: `crate-not-aboard`,
  `crumbs-into-cabin`, `dig-body-away`, `floating-block-rests`, `ship-exit-on-water` (`water_meet: today`) and
  `gravity-splash-crush` (`splash_way: back fan`), `gravity-today-preset` (both). `save-load-particles` saves 3 ticks sooner, at the splash's height.
- Checks (`meet_checks.rs`): `WaterMet(min, max)`, `BodySpeedY(body, min, max)`, `FasterThan(body, than, min, max)`,
  `SplashMeanX/Y(from: Air | Pool, min, max)`, `SprayBehind(body, min_pct, max_pct)`.
- Bug reporting: flight-log event "body B hit water at V px/s: N px met, M thrown, lost dV px/s to it (T ticks)"; the F3
  and F5 Particles line "water met"; detectors #30 "bounced off water" (`dev.water_bounce_*`) and #31 "momentum lost".


### Fix run 20: a holed boat is afloat, repeatable saves, budgets out of the gate
- **A ship no longer takes its own rooms for ground.** A hole through the floor joins the hold, so in those columns the
  lowest hull pixel is the deck, with a pixel of the boat's own hold under it: the game said "resting" all the way down
  (rafts were fixed when they got rooms; ships were left). Now every body's own rooms count as part of it
  (`sa_server` `floating/buoyancy.rs`), so the wrong-depth watch, the F5 afloat count and the piece limit see a holed
  boat as afloat. Ships never settle into blocks, so nothing moves differently: every older fingerprint is identical.
- New checks (`harbour_checks.rs`, the first ship): `ShipAfloat(bool)` the game's own word now ·
  `ShipRestsOnNothing(max_ticks: 0)` the ticks since the mark on which the game said it rests while nothing solid
  (ground or another piece) lay within 2 px under the hull.
- New script `holed-boat-afloat-until-seabed` (harbour: a hole through the keel under each hold; afloat on every tick
  until the seabed, where it rests, still, about 25 s later). Before the fix: 1,222 of 1,499 ticks "resting" on nothing.
- Script saves are the same file every run: the time in a save is packed with the rest, and now and then a different
  time packs a byte longer (`saves.rs` tests: 6,161 bytes, and 6,162 at 6 of 3,000 times). The game itself still
  writes the real time.
- `TickBudget` is judged only by `--perf` (`perf.rs`; test `tests/perf_flag.rs` runs the real program with a budget
  nobody can meet: `--all` passes and prints it, `--perf` fails).
## Spike 1 M4, slice 1: the wind field (slice 2 below pushes things; `wind_checks.rs`, `calm_start.rs`, `wind_flag.rs`)
The wind is a formula of the planet's seed, the tick and the settings (`sa_sim` `wind.rs`), so a guest's window works
it out without a message. Roofs, hills and walls shelter, sky builds included, but only what is within
`wind.roof_reach` (256 px) above you.
- **Every script starts calm**, whatever its scenario, save or preset says. (The game gives a new `default` world and
  older saves the seed's own weather.) A script that wants wind asks:
  `Debug(Set(key: "weather.force", value: Choice("Storm")))`. It eases in, longer the bigger the change is (from calm
  two minutes; `weather.change_s` 0 = at once).
- `--wind off` runs scripts with no wind at all. Every script that doesn't ask for wind prints the same fingerprint with
  and without it; the two below fail with it.
- New steps: `Debug(Wind(AddSource(x0, y0, x1, y1, vx, vy)))` a box of blowing air (world pixels; not stopped by roofs)
  · `Debug(Wind(ClearSources))`.
- New checks: `WindAt(min, max, dx, dy)` how fast the air moves (px/s) that far from the middle of the player ·
  `Weather(Storm)` it has fully blown in.
- New scripts: `wind-field` (calm, a storm easing in, none under the ground, a local wind there, calm again; nothing
  moves), `wind-under-sky-platform` (guard: a platform in the sky shelters what is just under it, not the ground).
- Untouched wind settings cost a joining guest 3 bytes (`sa_server` `wind/on_the_wire.rs`). WHY: sent whole they were
  over 140, which made the guest's world complete a tick or more later in five scripts and moved their fingerprints.
- What it costs: `cargo test --release -p sa_server --lib what_the_wind_costs -- --ignored --nocapture`.
- Wind and weather take the time from `world_time()` only (`Server` and `Session`; today it is the tick), so a sleeping
  planet's weather can carry on later. `wind/moon.rs` tests the wind on a moon 2,048 px round, its seam included.

### Fix run 21: sand and water share rooms exactly, no cargo lost, wrecks let the sea rest
- **Sand falling from room to room swaps with the lower room's water** (`room_cargo/pour.rs`): before, a grain crossing
  into a full room took a pixel and the water stayed too, drawn nowhere, weighing nothing, and gone uncounted when the
  body was dug away. New script `cargo-falls-into-flooded-hold`.
- **A body that settles takes its cargo along** as it slides onto the block grid, and a grain with no air near it swaps
  with water or goes to the nearest free cell instead of being lost (`room_cargo/release.rs`). `MaterialTotal` can't see
  such a loss (it's on the ledger): use `CargoReleased(max_lost: 0)`. New scripts `wet-settle-with-cargo` (before: 21 of
  500 grains lost) and `dug-away-releases-cargo` (before: 5 of 1,024).
- **A full wreck no longer counts as flooding** (`flooding.rs`): `far-dug-boat-floods` now waits 10 s past the sinking and
  checks the zone let it go. What it cost: `cargo test -p sa_server --lib wreck_cost -- --ignored --nocapture`.
- Detectors #24 (cargo lost) and #25 (a room holds more water than fits beside its grains); the flight log notes every
  release ("cargo released: …") and room water that stops fitting ("room water over-full: …").

## Spike 1 M4, slice 4: grass and the weather's looks (each window's own picture; `grass_checks.rs`)
Grass shoots, rain, streaks and the dark storm sky are drawn by each window from the planet's seed and its own copy of
the world. Nothing of them is in the world, a save or a message, so no script's fingerprint can depend on them. In a
script with one of these checks, the harness keeps the same grass a game window would, for every client (1280 × 720 at
the scenario's zoom, on their player); other scripts don't pay for it.
- New checks: `GrassLean(client, min_deg, max_deg, share, near_px)` at least `share`% of the shoots in view lean that much
  (with the wind while one blows; `near_px`: only those by the player) · `GrassRolls()` since the `Mark`, the pattern of
  which grass leans most slid downwind (each stretch against its own average, so a wall's shelter doesn't count) ·
  `GrassSteps(min, max)` points moved on the last tick · `GrassResets(max: 0)` shoots that broke (detector #26) ·
  `WindAgrees(client: 1)` a guest's own wind is the server's for the same tick, bit for bit, shelter included.
- New scenario `storm-hill` (category Weather): long grass, a wall and a shed, in a storm. New scripts: `grass-sways`,
  `grass-gust-rolls`, `grass-knocked`, `grass-calm`, `net-grass`. The first three take pictures in an agent window.
- What it costs: `cargo test --release -p sa_client --lib what_the_looks_cost -- --ignored --nocapture`; in a window, the
  speed CSV's `wind_looks_us`, `grass_draw_us` and `weather_draw_us`.

## Spike 1 M4, slice 4b: drizzle, heavy storms, and changes as long as they are big (`wind_checks.rs`)
Six weathers now: `Calm`, `Breezy`, `Windy`, `Drizzle` (its wind is rolled each time, 10 to 150 px/s), `Storm` (160 px/s,
was 200) and `HeavyStorm` (200 px/s, what a storm had, and a downpour).
- **How long a change takes** goes by how far apart the two weathers are right then, in wind or in rain:
  `weather.change_s` (45 s) is one step, 60 px/s or two storms' worth of rain; never under 20 s or over a slot. Storm to
  calm 2 minutes, heavy storm to calm 2½. ⚠ A script that waits for a storm from calm needs `Wait(7200)`, or
  `weather.change_s` 0.
- **Automatic weather never goes straight between calm and a heavy storm**, also after one was held by hand and let go.
- ⚠ Setting `weather.change_s` to 0, a weather, and `weather.change_s` back in one tick looks like a jump to detector
  #23: put a `Wait(2)` before setting it back.
- A script that needs the wind a storm had before this slice says `HeavyStorm`. (None of the older ones does.)
- New checks: `RainFalls(min, max)` how hard it rains (a storm = 1) · `WeatherTakes(min, max)` how long (s) the change going
  on now takes in all (0 = none is).
- New scripts: `weather-changes`, `weather-never-swings` (detector #35: automatic weather swung from one end to the other),
  `net-weather-changes` (a guest has the same weather in the middle of every change).
### Ship tests S4: water and sand in a ship feel its thrust (`room_down_checks.rs`)
- **Down inside a ship is the pull it feels**: gravity less the ship's own speeding up (`sa_server`
  `floating/room_down.rs`). Thrust presses water and sand to the floor, upside down too; a hard brake throws them
  forward. `floating.room_water_feels_thrust` (1; 0 = gravity and the hull's roll only, as before),
  `floating.room_water_feel_min_g` (0.2 g × gravity: a bobbing boat's small pushes don't count).
- **Water over an opening's edge runs out** whichever way the opening faces, once it stands a whole pixel over it
  (`floating.spill_covered`, on). A level hold filled to the brim moves nothing. With the share 0 and this off, every
  older script prints the fingerprint it had before.
- New step: `Debug(Space(ShipAccel(gx, gy, ticks)))` pushes the first ship evenly, in multiples of the gravity where it is
  (y down +), and turns nothing: `ShipAccel(0.0, -1.0, 60)` hovers, `ShipAccel(-3.0, -1.0, 20)` brakes at 3 g.
  ⚠ The game holds a ship near 1,000 px/s; past that the push does nothing more and the pull inside changes.
- New checks: `RoomLean(min_deg, max_deg)` how far the first ship's contents lie from flat on its floor ·
  `RoomLeanPeak(min_deg, max_deg)` · `RoomSwings(max)` how often the pull swung to and fro within 5 s ·
  `RoomWaterSpilled(min, max)` · `RoomWaterMoved(max)` in and out added up · `RoomWaterNewsSent(max)`.
- New scripts: `flooded-ship-thrust-presses-water`, `cargo-ship-thrust-presses-sand` (upside down under thrust, nothing
  leaves) · `flooded-ship-open-top-brakes-spills` (and `-moon`, `-heavy`), `cargo-ship-open-top-brakes-throws`,
  `cargo-ship-climb-brakes-throws`, `hold-bodies-open-top-brakes-throws` (hard brakes) · guards:
  `cargo-ship-open-top-falls-keeps`, `room-water-brim-full-stays`, `room-water-bob-unchanged`,
  `heavy-hold-does-not-shake`, `heavy-ship-hovers-steady`.
- Re-aimed: `flooded-ship-open-top-flies` (thrust now keeps the water in: ≥ 280 of 300 px),
  `flooded-ship-open-top-falls-keeps` (no air, ≥ 295 px), `drains-out` (the hold reaches the hole's level).
- Detector #27 (`dev.room_swings`): the pull inside a ship swings 10 times in 5 s. The flight log notes hard leans ("room
  pull: …") and spills ("room water spilled over an opening's edge: …").

## Spike 1 M4, slice 2: what the wind pushes (`wind_checks.rs`; `sa_server` `wind/bodies.rs`, `players.rs`, `drops.rs`)
The wind pushes loose pieces, rafts, boats and ships, players in the air, and flying pixels. In calm it does nothing at
all, not even look: every script that doesn't ask for wind keeps the fingerprint it had before, with `--wind off` too.
- New checks: `WindLooks(min, max)` the most looks at the wind in any one tick so far (what pushing costs: about 0.2 µs
  each) · `WindWoke(min, max)` sleeping bodies the wind woke so far · `FlyingSpeedX(min, max)` the flying pixels' average
  sideways speed now (px/s, right +; fails with none flying). `BodyMovedX` and `MovedX` measure the rest.
- Scenarios: `wind-yard` (a flat floor, two walls, three blocks that drop at the start) and `storm-camp` (storm-hill's
  country with a raft on a pond and planks falling).
- New scripts, bodies: `wind-drops-planks`, `wind-drops-stone`, `wind-moon-planks`, `wind-heavy-planks`,
  `wind-raft-drifts`, `wind-boat-drifts` (water in its hold) · `wind-boat-at-quay` (pressed against the quay for 90 s: no
  rattling, no sloshing, rarely woken) · `wind-pushes-nothing` (the settings that turn it off).
- New scripts, players and pixels: `wind-jump-open`, `wind-jump-heavy-storm`, `wind-jump-sheltered`, `wind-standing`,
  `wind-player-models` (drift and force; steer is the default) · `fan-box-pushes` (a script's own rising air, in calm
  weather) · `wind-particles-drift` (a splash) · `wind-storm-camp` (all of it for 90 s, with agent-window pictures).
- A script that wants a storm at once: `weather.change_s` 0, `weather.storm` its speed (px/s), then `weather.force` Storm.
- `Load` and replays (`calm_start.rs`): a script that loads a save made with the seed's weather gets calm again, and a
  recording that starts from a save older than this slice replays with nothing pushed, as it was recorded.
- ⚠ A full ship is blown like an empty one: room water and cargo are weight, not yet mass.
- Detector #36: the wind still pushes on a body that already outruns it. The flight log keeps what was pushed each tick
  and notes "wind: woke … sleeping bodies".
- What it costs: `cargo test --release -p sa_server --lib what_the_push_costs -- --ignored --nocapture`.

## Spike 1 M4, slice 4c: rain on ships and pieces, a drizzle of drips, skipping a change (`grass_checks.rs`)
- **Rain ends on boats, ships and loose pieces** where the window draws them, splashes there and rides along; it falls into
  an open hold and never into a closed room, or under water. It is still only a picture: it wets and weighs nothing.
- **A drizzle is a few drips** at random places and times, some seconds more, some nearly none (`sa_client`
  `weather_looks/drizzle.rs`). From a storm up, rain in open sky is bit for bit what it was.
- New step: `Debug(Wind(SkipChange))` the change of weather going on is over at once, for everybody (the button right
  under F5 > Wind's weather picker). With nothing changing it does nothing. Handier than `weather.change_s` 0: that
  setting stays as it is, and no `Wait(2)` is needed for detector #23.
- New checks, of what a client's window shows (like grass: a script with none of them doesn't pay for it):
  `RainInside(client, max: 0)` drops drawn in or under a body so far (detector #37 fires too) ·
  `RainOnBodies(client, min, max)` drops landed on bodies in view since the `Mark` · `RainDrops(client, min, max)` drops
  in view, on average since the `Mark`.
- New scripts: `rain-harbour-boat` (level, tipped, an open hold), `rain-flying-ship`, `rain-drizzle` (all three with
  agent-window pictures), `net-weather-skip` (by hand, on auto, and by a guest; nothing is flung).
- ⚠ The harness looks once a tick. That rain also follows a ship on the frames between two ticks is a unit test:
  `rain_lands_on_a_flying_ship_on_every_frame`.
- The flight log says "weather: change skipped, …", and its line about the window's looks counts splashes on bodies.
- What it costs: `cargo test --release -p sa_client --lib what_rain_on_bodies_costs -- --ignored --nocapture`.

## Spike 1 M4, slice 2b: wind on foot, and a raft stays a raft (`sa_server` `wind/players.rs`, `floating/body_settle.rs`)
- **An ordinary storm does nothing to a player**, on foot or in the air: nothing up to a steady 170 px/s
  (`wind.player_from`), all of it from 200 on (`wind.player_full`), a straight line between. Steady means without gusts.
  Local winds (`AddSource`) always count. ⚠ A script that wants the wind to move a player says `HeavyStorm`.
- **In a heavy storm** a jump is carried as before; a walk into it is about 25% slower (`wind.walk_against`), with it 5%
  faster (`wind.walk_with`); standing still nobody moves. The same on the ground, down a slope, on a loose piece and on a
  deck (unit tests in `wind/players/tests.rs`); none under a roof or in a cabin, the ship's own walls included.
- **A body with a closed room stays a body** (`bodies.rooms_stay_body`): a raft or half a boat ashore no longer turns into
  blocks. Holed in every room, or its closed rooms full of water, it settles as before; so does a flat raft with no room.
- New scenario `raft-ashore` (a beach in a heavy storm). New scripts: `wind-walk-heavy-storm` (walks and running jumps
  both ways), `raft-ashore-stays-raft` (five minutes, with agent-window pictures), `raft-ashore-old-way` (switched off),
  `wind-foot-storm-camp` (pictures of walks and jumps at the camp).
- Re-aimed, because an ordinary storm no longer moves a player: `wind-jump-open` (now: a storm leaves you alone),
  `wind-jump-sheltered` and `wind-player-models` (now in a heavy storm).
- Detectors #38 (the wind slides a player who stands still) and #39 (a body with a closed room settled all the same). The
  flight log says how many bodies a closed room keeps.
- What it costs: `cargo test --release -p sa_server --lib what_wind_on_foot_costs -- --ignored --nocapture`.
## Fix run 22: weightless in orbit, a false deck alarm, and three looks
- **A ship's curved path is not a push.** What water, cargo and players aboard feel is the ship's change of speed less the
  part that only bends its path round the planet: `Frame::felt_push` (`sa_server` `place.rs`), one number for all three;
  the bend comes from `Physics::path_bend_dv` (`physics/ring.rs`). A bend under 1 px/s² is left out, so slow boats are
  bit for bit as before. In a steady orbit everything aboard floats.
- New check: `RoomsWeightless(min, max)` ships whose water and sand nothing pulls on now. New script:
  `flooded-ship-steady-orbit-floats` (floats, a push presses the load down, floats again).
- `flooded-ship-open-top-brakes-spills-moon` runs with orbit maths on again. `gravity-slosh-moon` sways at 200 px/s, not
  300: that was 70% of its moon's orbit speed, where a hold rightly weighs half as much and its water hangs.
- **Detector #3** ("fell through a deck") wants the feet to have passed through real hull pixels before "below the keel"
  counts (`dev.keel_real_hull`, on; off = the corner of a tilted ship's picture counts as hull, as before).
  `tipped-boat-side-drop` (PRIVATE, a report's recording) is its quiet guard; the proof is a unit test.
- **No gap ahead of a ploughing hull** (`look.sand_gap`, on; `sa_client` `session/swept.rs`): a body is drawn up to a tick
  behind the ground it has cleared, so the grains it cleared are drawn until it is drawn over them. New check:
  `PloughGap(max, min_rows)` px of air drawn between the first ship, going sideways, and grains it touched the tick before.
- **A wide ship's splash is filled out** (`look.ship_spray`, 1; F5 > Wind; `weather_looks/spray.rs`) with drops only this
  window draws. A body up to 24 px wide gets none, nor does a wet floor. New check: `SplashPeak(client, min, min_wide,
  max_extra)` the most drops of water in the air at once since the `Mark`, and how wide they spread.
- **Wind streaks end at boats, ships and loose pieces** and never start in one, on every frame (unit tests
  `no_wind_streak_…`).
