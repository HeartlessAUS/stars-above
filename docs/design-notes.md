# Stars Above: the design notes behind the code

Comments in the Stars Above code often cite a short id, such as `(review V-0010, H1)` or `(Hearty's choice, Q-0018)`.
Each id names a note in the project's design notebook: the plans, questions, decisions, reviews and ideas written
while the game was being made. That notebook lives in Hearty's private workspace (see "Behind closed doors" in the
[README](../README.md)), so the ids can't be opened from here. This page fills the gap: **a short, plain-English
summary of every note the public code cites**: what it decided or found, why, and which parts of the code it shaped.

You never *need* this page to change the code: a comment that cites a note also states the rule itself. Read it when
you want the reasoning, the measurements or the history behind a rule.

## How to read an id
| Letter | Kind of note | What it holds |
|---|---|---|
| G | plan | how a milestone is built: goals, design, order of work, then what was built and measured |
| V | review | an independent check of finished work: numbered findings, then the fixes |
| D | decision | a settled choice, the options that lost, and why |
| Q | question | a choice put to Hearty, the options (recommended first) and the answer |
| A | assumption | a default chosen without asking so work could carry on, later confirmed |
| I | idea | a proposal; the code cites the ones it builds, or leaves room for |
| P | proposal | a change put to Hearty for an OK: what, why, cost, risk and how to undo it |
| R | research | prior art: how other games and libraries solve the same problem |
| X | delivery | a build handed over for play-testing, and the feedback on it |
| T | troubleshooting | a problem on the development PC and how it was solved |
| L | session log | what one working session changed |

Comments sometimes point *inside* a note:
- **Review findings** are numbered by severity (`H1` high, `M3` medium, `L2` low) or plainly (`finding 5`).
- **Question options** use a letter for the part and a number for the option: `Q-0014 A1` is part A, option 1.
- **Plans** are built in slices or steps (`G-0015 slice 3`, `G-0017 step C`) and have named sections (`G-0014 W1`).

## The milestones the notes talk about
Spike 0 ("Wrap & Crumble") was built in milestones, M0 to M7. Most notes belong to one of them.

```mermaid
flowchart TD
  M0["M0 to M2: the wrapping planet, scenarios,<br/>walking, digging and placing"] --> M3["M3: sand, water and crumbs (G-0012)"]
  M3 --> M3b["M3b: sand that feels physical (G-0013)"]
  M3b --> WL["Water-lite (G-0014, D-0017)"]
  WL --> M4["M4: crumble and pixel particles (G-0015)"]
  M4 --> R["M4 scale review and fixes (V-0010)"]
  M4 --> M5["M5: tiny ship and crate (G-0019)"]
  M4 --> M6["M6: save and load (G-0018)"]
  M4 --> M7["M7: second player over the network (G-0017)"]
  R --> S0(["Spike 0 done"])
  M5 --> S0
  M6 --> S0
  M7 --> S0
```

After M4's first slices, the scale review, the last M4 slices, M5, M6 and M7 were built in parallel and merged.

**Spike 1 ("Up, Over and Under")** follows: flying to orbit, water that levels and waves, wind, and more physics
([P-0013](#p-0013)). Its first milestone, M0 Groundwork ([G-0020](#g-0020)), made the ground it builds on solid.

## Index
| Note | Kind | In one line |
|---|---|---|
| [G-0012](#g-0012) | plan | M3: one-byte pixels, `materials.ron`, sand and water over awake chunks only, crumbs |
| [G-0013](#g-0013) | plan | M3b: sand follows gravity; depth decides how you move through it; Pour and Vacuum tools |
| [G-0014](#g-0014) | plan | Water-lite: water rules in two files; your body pushes water; flow scales with √g |
| [G-0015](#g-0015) | plan | M4: the support rule, pieces breaking off, settling back into pixels, particles, splashes |
| [G-0017](#g-0017) | plan | M7: a second window joins over renet; one outbox per player inside a byte budget |
| [G-0018](#g-0018) | plan | M6: saves hold only changed chunks, are versioned, and give back the same world |
| [G-0019](#g-0019) | plan | M5: a small block-built ship you fly, and a crate that tumbles in its hold |
| [G-0020](#g-0020) | plan | Spike 1 M0: nothing made or lost, one gravity function, the sky, picture budget, simulation zone |
| [V-0006](#v-0006) | review | the F5 panel clicked in a real window: four fixes |
| [V-0007](#v-0007) | review | water-lite review: ten findings, mostly cost, all fixed |
| [V-0010](#v-0010) | review | M4 scale review: twenty findings about falling pieces, all fixed |
| [V-0012](#v-0012) | review | Spike 1 readiness: 22 places Spike 0's code would trip Spike 1 up |
| [P-0013](#p-0013) | proposal | the Spike 1 plan: space, water, wind and more physics |
| [P-0016](#p-0016) | proposal | six groundwork fixes folded into Spike 1's first milestone |
| [D-0008](#d-0008) | decision | single-player first, but always a client and a server |
| [D-0014](#d-0014) | decision | world shape: flat wrapping planets made of 8 × 8-pixel blocks |
| [D-0015](#d-0015) | decision | Rapier for physics, chosen by measurement, inside the engine-free server |
| [D-0016](#d-0016) | decision | macroquad is the front end; the Bevy front end was retired |
| [D-0017](#d-0017) | decision | water-lite now behind a clean boundary; full water later |
| [D-0020](#d-0020) | decision | piece and terrain colliders, the seam window, letting Rapier wake pieces |
| [Q-0014](#q-0014) | question | what falling sand and water do to the player |
| [Q-0015](#q-0015) | question | when a half-mined block still holds things up |
| [Q-0016](#q-0016) | question | crumbs and the support rule: three details |
| [Q-0018](#q-0018) | question | finishing Spike 0: scope, how saving works, how the ship is flown |
| [Q-0019](#q-0019) | question | crumb packing must not make pixels; generated sand over caves |
| [A-0015](#a-0015) | assumption | M4 defaults; sand and gravel hold up what rests on them |
| [A-0017](#a-0017) | assumption | settling: grid snapping, rubble that never fades, splash defaults |
| [I-0012](#i-0012) | idea | sandbox freedom: ships and bases from blocks, damage later |
| [I-0017](#i-0017) | idea | co-op and hosted servers (beyond one PC) |
| [I-0031](#i-0031) | idea | smuggling: dense blocks hide cargo from scanners |
| [I-0044](#i-0044) | idea | dev scenarios: start anywhere, with anything |
| [I-0046](#i-0046) | idea | block mining: dig the block under the cursor over time |
| [I-0053](#i-0053) | idea | the F6 support view |
| [I-0054](#i-0054) | idea | live reload of `materials.ron` |
| [I-0055](#i-0055) | idea | the build stamp and the "newer code is ready" hint |
| [I-0058](#i-0058) | idea | the test harness: scripts that play the real game |
| [I-0059](#i-0059) | idea | crumbs: stray pixels fall, then pack into a block or fade |
| [I-0062](#i-0062) | idea | full water, planned for Spike 1 |
| [I-0067](#i-0067) | idea | generated sand hanging over caves |
| [I-0074](#i-0074) | idea | a budget for chunk picture rebuilds per frame |
| [I-0075](#i-0075) | idea | the simulation zone: full speed near players, slower far away |
| [R-0008](#r-0008) | research | how other games handle support, break-off bodies and pixel particles |
| [X-0017](#x-0017) | delivery | water-lite play-test, and the exit-jump feedback |
| [T-0006](#t-0006) | troubleshooting | why the game reads `.git` itself instead of running git |
| [T-0008](#t-0008) | troubleshooting | why `run.cmd` calls cargo by its full path |
| [L-0014](#l-0014) | session log | the first play-test fixes: ground jitter, step-up, gravity panel |

---

## Plans

### G-0012
**M3 plan: sand, water and crumbs.**
How loose material first got into the world. A pixel stays **one byte**: bits 0–5 are the material id (room for 64
materials), bit 7 `LOOSE` marks a crumb of a normally solid material (it falls like sand) and bit 6 `FIXED` marks a
powder that stays put. Materials moved into `data/materials.ron` (behaviour, density, mining speed, colour, whether
crumbs fade, scan density), with built-in defaults so a broken file falls back with a warning instead of crashing.
The simulation runs inside the server tick but **only over awake chunks**: a chunk wakes when something in or next to
it changes and sleeps once nothing moves, so a still world costs nothing. It steps from the bottom row up, changing
direction every tick so piles aren't lopsided. Water first left 1-pixel terraces, so a rule was added that flows a
surface pixel towards a drop up to `water_search_px` (128) away; drops fall `fall_px` or one less at random so streams
don't draw as neat dashes. Every number is an F5 setting.

*Shaped:* `crates/sa_world/src/material.rs` (the flag bits), `crates/sa_sim` (the simulation),
`crates/sa_server/src/tuning.rs`.

### G-0013
**M3b plan: sand that feels physical.**
Hearty's first sand play-test asked for sand that responds to gravity and to the player's body.
- **Gravity:** sand falls `fall_px × g` a tick (the fraction rolled at random), so Moon sand drifts and heavy-planet
  sand slams.
- **Depth decides sideways movement:** sand up to your feet (3 px) is pushed aside at full speed and leaves
  footprints; deeper sand slows you; at `sand_wall_px` (12) you can't move sideways at all.
- **Up is always allowed** (sand never traps you, [Q-0014](#q-0014) A1) but rough: weaker jumps and uneven
  "struggle" bursts when you're buried. Landing in sand cushions you; your feet sink up to `feet_sink_px` (3, more on
  heavy planets).
- **Test bench:** the `test-bench` scenario (sand, water and mixed bays) and the F5 **Pour** and **Vacuum** tools.
  Vacuum only removes sand, gravel, water and crumbs, never rock, so it can't wreck the bench.

Found while building it: falling Moon sand slid off the drop below and spread like dust, so on low gravity a drop
waits behind a falling drop just below it; pouring dirt or stone makes crumbs, because a fixed stream would freeze in
mid-air.

*Shaped:* `crates/sa_server/src/sand.rs` and `player.rs`, `crates/sa_sim`, the `sand-*` scenarios and scripts, the
F5 "In sand" and "Tools" controls.

### G-0014
**Water-lite plan: the player pushes water, and flow follows gravity.**
The small water step chosen in [D-0017](#d-0017).
- **The boundary:** every rule for how a water pixel moves lives in `crates/sa_sim/src/motion/liquid.rs`, and
  everything about a body in water lives in `crates/sa_server/src/water.rs`. Nothing else decides how water moves or
  how deep a body is, so full water ([I-0062](#i-0062)) can replace the two files.
- **W1, the player pushes water** (Archimedes in pixels): each water pixel inside the player's box moves to the
  nearest free spot up, down or sideways through water, within `displace_lift_px` (64), and never ahead of the moving
  body (otherwise rising out of a pool carried a "hat" of water up with you). The box then counts as solid for water,
  so depth is measured from the water *around* the box, which is now dry inside. Every move is a swap, so not one
  pixel is made or lost.
- **W2, flow follows gravity:** sideways spread, the gap-jump range and its chance all scale with **√g**, as shallow
  water does. Plain g made a Moon pool take 35 s to level, which looked broken; with √g it takes about 12 s (Earth:
  1.3 s).
- Later sections add the **exit jump** from the play-test ([X-0017](#x-0017)) and its fix from review
  [V-0010](#v-0010) H6.

*Shaped:* `liquid.rs`, `water.rs`, `crates/sa_server/src/player.rs`, the `water-*` scenarios and scripts.

### G-0015
**M4 plan: crumble and pixel particles.**
The largest plan in Spike 0, built in thin slices, each ending with every test green. Every pixel is conserved
through break-off, flight and settling.

```mermaid
flowchart TD
  A["A dig or a change in the world"] --> B["Support search from the changed blocks"]
  B --> C{"A path to bedrock?"}
  C -- yes --> D["Nothing happens"]
  C -- no --> E["After the grace time, the island breaks off:<br/>its pixels move into a Rapier body"]
  E --> F["Falls, tumbles, lands; hard landings chip pixels off"]
  F --> G{"Slow for half a second?"}
  G -- no --> F
  G -- yes --> H["Snap to 90° and the block grid;<br/>three shears write it back into the grid"]
  H --> I["Blocks that are held stay ground;<br/>the rest becomes rubble that falls like sand"]
  F --> P["Chips, clashes and splashes fly as pixel particles,<br/>then land as pixels again"]
```

- **Support (slice 1).** For each 8 × 8 block, count rock pixels and heap pixels (powders and crumbs). A block is
  **strong** with at least `hold_px` (32) rock pixels, and it passes support to a neighbour only where at least
  `touch_px` (2) rock pixels face each other across the shared edge (Hearty's B1, [Q-0015](#q-0015) and
  [Q-0016](#q-0016)). Sand and gravel hold up what rests on them, from below only ([A-0015](#a-0015)). Blocks in the
  bottom row or holding bedrock are anchors. Each tick, a search starts beside every block that changed and follows
  held-by edges towards an anchor; it may stop only at an anchor or at a block confirmed *this* tick. A search that
  runs past `search_budget` (20,000 visits) gives way to a sweep of the whole planet: it never "assumes supported",
  the shortcut that left Teardown's houses floating ([R-0008](#r-0008)). A property test checks that the incremental
  answer always equals a fresh full sweep.
- **Break-off (slice 2).** A strong block that stays unsupported for `grace_ticks` (6) breaks off with its island, so
  sand shuffling under a slab can't drop it by accident. The island's pixels are *moved* into the piece's bitmap,
  never copied. Pieces are Rapier bodies with merged-rectangle colliders on linked per-chunk terrain
  ([D-0020](#d-0020)). Each tick a piece's footprint is stamped into the pixel simulation as an obstacle, as a
  player's box is, so sand and water flow round it. At most `max_pieces` (200) at once.
- **Settling (slice 3).** A piece that has been slow for `rest_ticks` (30 = 0.5 s) settles. Its angle snaps to the
  nearest 90° if it's within 15°, it slides up to 4 px onto the block grid if that spot is free
  ([A-0017](#a-0017)), and a **three-shear rotation** (Paeth's method) writes its bitmap back into the grid with
  every pixel in exactly one cell; plain rounding loses up to about 20% of the pixels. A pixel that lands on rock,
  another piece or a player becomes a particle (a "clash"). Blocks that end up weak or unsupported become **rubble**:
  loose pixels that fall like sand and never fade.
- **Particles (slices 3 and 4).** One server system where each particle **is** a pixel byte, with a position and a
  velocity, moved one cell at a time so it can't tunnel through a thin wall. Sources: settling clashes, **chips**
  knocked off hard landings, and splashes. Cap `max_particles` (5,000); over the cap the oldest land at once, and
  none are deleted.
- **Splashes (slice 4).** A piece or a player entering water faster than `splash_speed` (300 px/s) throws part of the
  water it pushes aside as particles (off / low / medium / ⚠ high).
- **Byte budget (slice 5)** was built together with M7 ([G-0017](#g-0017)). Later a **settle budget**
  (`settle_px_per_tick`, 256, lowest pieces first) stopped 300 islands settling at once from making 37 ms ticks.

*Shaped:* `crates/sa_sim/src/support.rs` and `crumbs.rs`, `crates/sa_server/src/crumble/` (break-off, settling,
chips, crushing), `physics.rs`, `piece.rs`, `particles.rs`, `particle_tuning.rs`, `shear.rs`, `splash.rs`,
`crates/sa_client/src/support_view.rs`, the F5 Crumble and Particles tabs, and most collapse scripts.

### G-0017
**M7 plan: a second player over renet.**
A second game window joins the first over `127.0.0.1`, and both see the same world, the same collapse and each other.
Measuring the existing code first changed the design: falling **pieces are cheap** (under 17 KB/s even with 13 at once),
and **moving sand is the expensive part** (a big collapse is 3–10 times the 100 KB/s target, even run-length packed).

```mermaid
flowchart TD
  A["The tick's news: changed chunks,<br/>pieces added, moved, removed"] --> B["Every player's outbox marks them waiting"]
  B --> C["Must-send first: players' positions, welcome, settings"]
  C --> D["Each waiting item gains priority:<br/>kind weight ÷ distance"]
  D --> E{"Budget left this tick?"}
  E -- yes --> F["Send the highest; a chunk goes whole<br/>or as an XOR change, whichever is smaller"]
  F --> E
  E -- no --> G["The rest keep their priority and climb:<br/>nothing waits for ever"]
```

- **One message path for everyone.** Every player, the local one included, gets messages from its own outbox
  (`crates/sa_server/src/clients.rs`). The local outbox has no budget, so single-player is unchanged and every old
  script exercises the new encoding.
- **A priority accumulator** (from Gaffer on Games, found in [R-0008](#r-0008)) fills a byte budget per guest: 90 KB/s
  by default, the 100 KB/s target less room for headers. Weights: new piece 8, piece pose 2, chunk 1. Ties go by key,
  so runs repeat exactly.
- **Chunks** go at most every `chunk_gap` (3) ticks, run-length packed or as an XOR change against the exact copy the
  guest has, whichever is smaller. lz4 was no smaller than this run-length encoding on real chunks, so messages use no
  compression library.
- **Two channels:** a reliable, ordered "world" channel (a delta only makes sense on the exact copy the guest has, and
  a piece's removal mustn't overtake the chunks it settled into) and an unreliable "fast" one for positions, where a
  lost one is replaced by the next. In a probe, queueing megabytes at once on renet's reliable channel disconnected
  the client, so nothing reaches renet except through the budget. The game counts its own 1-second byte window,
  because renet's averages hide peaks.
- **Joining:** the guest says which build it is, and a different build is refused. The host's `Welcome` carries the
  scenario and materials; the guest rebuilds the planet itself, checks the start fingerprint, then receives only what
  changed (or every chunk if the fingerprints differ).
- **Who decides:** the server. The host overwrites the player id in a guest's input, the guest's F5 panel is
  read-only, and each input message carries the last 3 ticks so a lost packet doesn't lose a click.
- **Only `sa_link` knows renet** (renet 2.0.1; unsecure netcode on 127.0.0.1 only; port 7777, then the next 9). The
  harness joins two sessions through renet's in-memory pair: no sockets and no clock, so two-player scripts send the
  same bytes every run.

Result: every collapse script stays under 95,000 B/s to the guest. One late fix: settling pieces jostled their resting
neighbours by under a pixel, and those "creeping" poses took up to 75% of the budget, so they now gain priority at
0.75 instead of 2.

*Shaped:* `crates/sa_net` (`codec.rs`, `rle.rs`, `budget.rs`, `link.rs`), the `crates/sa_link` crate,
`crates/sa_server/src/clients.rs` and `guests.rs`, `crates/sa_client/src/session/net_*.rs`,
`apps/mq_client/src/net_window.rs`, the F5 Network tab, `crates/sa_settings/src/net.rs`, the `net-*` scripts.

### G-0018
**M6 plan: save and load.**
Dig, build, knock something over, quit, start again: the same world, down to every pixel, every falling piece and
where you stood. Hearty chose the model in [Q-0018](#q-0018): autosave on quit, Save / Load / New world in F5, one
save per world in `saves/`, `run.cmd` continues the last save, 3 backups.
- **Small saves:** a save holds only the chunks that changed since generation, plus players, pieces, the simulation's
  state and the tuning. The rest is regenerated from the seed and from **the whole scenario, stored in the save**, so
  editing a scenario file later can't change an old save. An untouched world saves in about 2 KB.
- **The format** (`crates/sa_save`): a header (`SA-SAVE`, format version, checksum) and tagged sections, encoded with
  serde, postcard and lz4_flex. Unknown sections are skipped with a warning, and a save from a newer game is refused
  with a plain sentence, never a crash. A committed version-1 fixture must keep loading.
- **Safe writes:** the save goes to a temporary file, older copies rotate to `.sav.1` to `.sav.3`, then the temporary
  file is renamed into place, so a crash mid-save never loses the last good save.
- **Rebuilt, not saved:** the support state, the Rapier world and the client's pictures. Rapier's contact caches
  aren't saved, so after loading, many pieces tumbling together can end up slightly differently than they would have.
- Only the host can save or load.

*Shaped:* `crates/sa_save`, `crates/sa_server/src/save.rs` and the `snapshot.rs` files beside the player, physics,
crumble and simulation code, `crates/sa_client/src/session/saves.rs`, `apps/mq_client/src/world_saves.rs`,
`crates/sa_settings/src/saves.rs`, the `save-*` scripts.

### G-0019
**M5 plan: a tiny ship and a loose crate.**
Proves rigid bodies inside a moving rigid body, which Spike 1's flooding and buoyancy will need. The ship is a piece
built by the scenario from blocks (7 × 5 blocks: a seat hold, a crate hold, a thruster in the floor), in two new
materials, `hull` and `crate`, with the `keep_body` flag so it never settles into pixels or chips.
- **Flying:** **E** within 32 px of the seat gets you in. Controls are Hearty's choice ([Q-0018](#q-0018)): keys by
  default (W thrusts along the ship's own "up" at 1.3 times its weight, A/D tilt with spin damping) or a mouse mode
  where the ship turns to face the pointer (an over-damped spring). E gets you out on the seat side, else the far
  side, else you stay in.
- **The crate** uses continuous collision so thin hull walls can't let it through, plus a safety net that puts it back
  if it ever leaves the ship's outline.
- Ships save in their own section and get 4 times the priority in the network outbox; guests see which seats are
  taken.
- **Known feel issue:** landings are violent because the game's 1 g is 900 px/s² (tuned for how jumping feels), so a
  long free fall can tip the ship over.

*Shaped:* `crates/sa_server/src/ship.rs` and `ship/`, `physics/forces.rs`, `crates/sa_net/src/ship.rs`,
`crates/sa_save/src/ships.rs`, `crates/sa_settings/src/ships.rs`, `apps/mq_client/src/ship_view.rs`, the F5 Ship tab,
the `ship-*` scripts.

### G-0020
**Spike 1 M0 plan: groundwork.**
Before Spike 1 flies anything to orbit or makes water level through pipes, M0 made sure of four things.
- **Nothing is made or lost without the game knowing.** The world keeps a running count of every material (updated
  on every cell write, checked against a full recount). The tools that make or remove pixels on purpose (dig, place,
  pour, vacuum, crumbs fading) write to a **ledger**, so `totals now − ledger == totals at the start` must hold for
  every material on every tick, and every test script checks it. Moving a pixel goes through one helper,
  `World::move_cell`, which refuses to move it out of the world. Placing a block into water now **pushes the water
  aside** (or, with a setting, refuses); before, the water under the block silently vanished.
- **Gravity comes from one function**, `Tuning::gravity_px_at(y)`, and the physics step adds gravity to each body
  itself (Rapier's own gravity is set to zero). Gravity is constant for now, proven bit-for-bit identical to the old
  path; Spike 1's M1 makes it fade with height by changing that one function.
- **The sky above the world's top edge behaves like the world:** a particle up there can land (it drops down its
  column), a save keeps it, a piece up there never tries to settle into pixels, and ships collide with particles,
  sand and players above the edge too (a sky band in the pieces' collision mask).
- **Two speed fixes** from the Spike 0 speed check: a budget for chunk picture rebuilds ([I-0074](#i-0074)) and a real
  simulation zone ([I-0075](#i-0075)).

*Shaped:* `crates/sa_world/src/world.rs` (running counts, `move_cell`), `crates/sa_server/src/conservation.rs`,
`crates/sa_server/src/edit.rs`, `crates/sa_server/src/physics.rs` and `physics/forces.rs`, `crates/sa_sim/src/mask.rs`
(`with_sky`), `crates/sa_server/src/particles.rs`, `crates/sa_server/src/zone.rs`, `crates/sa_client/src/picture_queue.rs`,
`crates/sa_harness` (the `MaterialTotal` and `WaterTotal` checks).

---

## Reviews

### V-0006
**A real-window check of the F5 debug panel.**
Automated scripts can't click the panel, so every F5 tab was clicked through in a real window. Pause, Pour and the
switches worked; four things didn't, and all were fixed:
1. The "step one tick" button was invisible: it was placed on the same line as a checkbox that already filled the
   panel's width. It now has its own row.
2. Slider labels were cut off ("landing cushi…"). Every slider now goes through one helper with a fixed label column,
   and the panel grew from 470 to 540 px.
3. The F5 panel covered the end of the F3 overlay. F3's long line was split and its minimum width lowered.
4. "Newer code is ready" appeared after commits that changed only notes. The hint now needs a new commit **and** a
   code file (`.rs`, `.toml`, `.lock`) newer than the running program.

*Shaped:* `apps/mq_client/src/debug_panel.rs` and `main.rs`, `crates/sa_client/src/build_info.rs`.

### V-0007
**Water-lite code review.**
An independent review with temporary probe tests, before the water-lite play-test. Water was conserved exactly in
every probe. Ten findings, all fixed with tests:

| # | Problem | Fix |
|---|---|---|
| 1 (high) | One swimmer in a big pool went over the 2 ms water budget: water near a player kept its chunk "held", and every move woke chunks 128 px along the row | held chunks kept per player; a move wakes only round the box's old and new spots. New deterministic cost gate in the harness: `ChunkSteps` |
| 2 (high) | On low gravity every resting water pixel looked 64 px down every step | look down only when a sideways move is about to happen |
| 3 | Water pushed by one player could land inside another's box, so two players passed the same water back and forth for ever | every other player's box is a wall for pushed water |
| 4 | Held chunks were one shared set: cost grew with players × pools | kept per player (with 1) |
| 5 | A 1 px strip of water beside you counted as being fully under water (you could swim up a waterfall) | side water counts only if it's at least 2 px thick, or 1 px walled in and reaching your feet |
| 6 | A scenario with gravity 0 left water awake for ever | scenario gravity held to 0.05–5 (F5's range), plus a gravity floor in the simulation |
| 7 | The push scan kept searching when there was nowhere to go; the reach allowed 512 px though the slider stops at 256 | the scan stops once it can't do better; reach capped at 256; sideways scan capped at the world's width |
| 8 | Switching push-water off left your dry hole until someone moved | switching it off wakes the water round each player |
| 9 | Out-of-date comments | updated |
| 10 | Scripts didn't check you actually walked in; no "jumping in raises the level" script | stronger checks; new `dive-pool` scenario and `water-jump-in` script |

Known limit of water-lite, not a bug: a pool wider than 128 px (`water_search_px`) can settle with a 1 px step between
its far ends. Full water fixes it properly.

*Shaped:* `crates/sa_sim/src/motion/liquid.rs` and `motion.rs`, `crates/sa_server/src/water.rs`, the harness's
`ChunkSteps` check, the `big-pool` and `dive-pool` scenarios and scripts.

### V-0010
**M4 scale review: falling pieces under stress.**
An independent stress test of slices 1 and 2 of M4 ([G-0015](#g-0015)), with about 30 temporary probe tests aimed at
scale and edge cases. The good news: no crashes even at extreme settings, runs repeat exactly, and normal collapses
are cheap (the whole planet's worst tick was 6 ms of a 16.7 ms frame). Every finding below was fixed, each with a
test that failed first:

| # | Problem | Fix |
|---|---|---|
| H1 | With pieces spread round the planet, the seam window found no gap, and a piece across the seam fell out of the world | full margin only round moving bodies (1 px for sleeping ones), then any border no body crosses, then ghost terrain. Safety net: a piece more than 64 px below the world freezes at its last good pose and is counted (`lost_pieces`) |
| H2 | A new piece started inside a block the physics still thought solid (sand left in it counted), and fell through the terrain | the piece's source blocks are **carved** out of the physics terrain, and never switched back on under its footprint |
| H3 | A hanging fringe with fewer than `hold_px` pixels had no collider, so players got trapped inside pieces | every cell with pixels collides: a block box from `hold_px` up, a box round just its pixels below that |
| H4 | Players walked into resting pieces and shoved them with unlimited force | a piece ahead stops you unless you can step up; the sand and feet code treats piece pixels as firm |
| H5 | Moving a player out of a piece checked only the end spot, so you could pass through a 4 px wall | search outward a pixel at a time and stop at rock; if nowhere is reachable, the overlapping fringe is crushed into crumbs (`crumble/crush.rs`) |
| H6 | The water exit jump ([X-0017](#x-0017)) trapped you in water 12–16 px deep | any ground contact re-arms the exit jump |
| M1 | Packing crumbs into a block filled the cell's air and water, making pixels | [Q-0019](#q-0019): packing firms crumbs where they lie; the old rule is a ⚠ setting |
| M2 | A long piece's footprint cost grew with its length squared | the turned rectangle is walked row by row and its bounds are cached |
| M3 | A big piece sinking into water hid thousands of water pixels, retried every tick | only pixels newly covered this tick are moved, to the nearest free spots found by one search |
| M4 | With `max_pieces` reached, waiting islands were regrouped every tick | skipped while nothing can break off |
| M5 | Piece messages were far over the estimate (a 20 × 20 slab went raw: 25.6 KB) | M7 run-length packs them and counts the real encoded size |
| M6 | At 5 g pieces passed through each other; stacked pieces shared rows of pixels | physics substeps (`piece_substeps`, 4) and a top speed; settling gives a shared pixel to one piece |
| M7 | The player's physics box went stale while there were no pieces | updated every tick |
| M8 | `hold_px` 1 blew the tick budget; solid blocks could appear round a piece | labelled ⚠ in F5; a solid block never appears round a piece |
| L1 | A stalactite across a block border became crumbs instead of going with its piece | weak neighbouring blocks are grouped together |
| L2 | The harness's `PixelsConserved` check counted air | air is skipped |
| L3 | A piece's angle was blended the long way round at ±180° | the shortest difference is blended |
| L4 | Switching crumble on or off rebuilt the whole physics terrain | not rebuilt when nothing changed |
| L5 | Poured pixels could land inside a piece | piece pixels count as taken |
| L6 | Generated sand over caves poured for minutes after loading | [Q-0019](#q-0019): generated sand is held until disturbed ([I-0067](#i-0067)) |

Before → after: the cave sandfall on seed 1 after loading went from about 3.4 minutes to about 12 s; the whole-planet
average tick from 666 to 54 µs; a 256-block piece from 6.9 ms to 0.2 ms a tick; pieces lost out of the world from 5 to
0.

*Shaped:* most of `crates/sa_server` (`crumble/`, `physics.rs`, `piece.rs`, `player.rs`, `held.rs`, `sand.rs`,
`water.rs`, `scale_review_tests.rs`), `crates/sa_net` (`rle.rs`, `codec.rs`), the save format's pieces section, and
the scripts `seam-crowded`, `fringe-on-head`, `walk-into-piece` and `shallow-pool-exit`.

### V-0012
**Spike 1 readiness review.**
Before Spike 1 started, an independent read of Spike 0's code asked: where will flying to orbit, real water and wind
trip over what's already there? It found 22 places, with file and line for each. The biggest: the world's top edge
was only about 614 px above the ground, while Spike 1's plan starts fading gravity at 1,000 px and space at 1,600 px,
and above the top edge the game treated everything as "outside the world" (particles lost by a save, ships passing
through particles, players falling off decks). It also found a Spike 0 bug: placing a block into water deleted the
water. Six of the findings became M0 work ([P-0016](#p-0016), [G-0020](#g-0020)); the other sixteen are listed in the
plans for the later Spike 1 milestones (camera, getting out of the ship in space, save fields for orbits, wind
shelter, and more).

---

## Proposals

### P-0013
**The Spike 1 plan: "Up, Over and Under".**
Spike 1 deepens the simulation rather than widening it: fly the Spike 0 ship from the ground into a real orbit and back
with no loading screen (gravity that holds near the ground then fades, orbits that come from going sideways fast,
thinning air, re-entry glow), water that levels through U-bends and makes waves and currents, things that float and
ships that flood, wind computed from the planet's seed (so it costs no network bytes), and sails. It has eleven pass
criteria with numbers (60 fps, bytes per second per player, nothing made or lost over a ten-minute soak, orbits that
hold within 1%), a list of what it deliberately cuts (pumps, heat and fire, other planets), and a setting for nearly
every new behaviour. Four small experiments were run before it was accepted to check the riskiest parts (orbit
maths, water bodies, wind bytes, walking on a moving ship). Accepted with its defaults.

### P-0016
**Spike 1 M0: fold in the readiness fixes.**
Takes six findings from [V-0012](#v-0012) into Spike 1's first milestone so later milestones don't hit them half-way:
stop block placing deleting water, exact running totals for water and every material (a full-world scan every tick
would mean reading about 16.8 MB), one gravity function, particles and pieces that behave above the world's top edge,
a sky band for collisions, and a safe "move a pixel" helper. Built in [G-0020](#g-0020).

---

## Decisions

### D-0008
**Single-player first, built multiplayer-ready.**
Adding multiplayer to a game that wasn't built for it is notoriously painful, and with physics on every block every
falling pixel must match on every screen. So: **the game always runs a client and a server**, even alone, talking
through an in-memory link (Minecraft and Starbound work the same way). **The server is the only authority:** clients
send intentions ("dig here") and the server sends back what changed. The **player limit is a setting**, with high
values labelled "may lag or desync". Later, **simulation zones double as network zones**: players get updates for the
area around them. This is why `sa_server` knows nothing about windows, and why even single-player sends messages.

*Shaped:* the whole crate split (see [architecture.md](architecture.md)), and the most-players setting in
`crates/sa_net/src/lib.rs` and `crates/sa_server/src/tuning.rs`.

### D-0014
**World shape: flat wrapping planets made of 8 × 8-pixel blocks.**
Four core questions, settled together. Planet surfaces are **flat strips that wrap round** (as in Starbound), drawn
round only from orbit. **Blocks are 8 × 8 material pixels**: damage chips pixels away, loose pixels flow, and blocks
that lose support break off. Travel between planets will be on a flyable system map (later work). Carried items are
inventory; dropped or placed items are physical. Coordinates use whole chunk numbers that wrap round the planet's
width, so the seam is maths, not a wall. Placed blocks snap to the grid; digging doesn't.

*Shaped:* `crates/sa_world` (chunks, wrapping), `crates/sa_server/src/edit.rs`, and everything that handles the seam.

### D-0015
**Physics engine: Rapier, inside the engine-free server.**
The rule was to let physics decide. `bench/physbench` ran 13 game-shaped tests and stress tests on Rapier and Avian
with identical scenes and checks. Quality was a tie; Rapier was about 2 times faster on one thread and about 4 times
on four, and it scales with threads where Avian didn't. With 5,000 pieces of debris Rapier stayed inside the frame
budget (95th percentile 3.9 ms) and Avian didn't (14.5 ms). Rapier runs in the server crates, so the front-end choice
([D-0016](#d-0016)) no longer depended on physics. `bench/physbench` stays as a regression test (`bench.cmd`).

*Shaped:* `bench/physbench`, `crates/sa_server/src/physics.rs`.

### D-0016
**Front end: macroquad; the Bevy front end retired.**
With physics settled by [D-0015](#d-0015), the same demo ran in both Bevy and macroquad, and macroquad was chosen.
Keeping two front ends was costing roughly 40% extra front-end work and long build waits. Everything important is
engine-free, so a later switch would only replace the thin front end. Player-facing menus are planned in egui,
through a small drawing layer the project owns; the F5 debug panel uses macroquad's built-in UI, which is fine for
developer tools. Watch-list: keeping that UI glue current, writing our own shaders, and macroquad's slow release pace.

*Shaped:* `apps/mq_client`, `crates/sa_client` (everything a front end needs that isn't engine-specific), the
workspace `Cargo.toml`, `bench/physbench`.

### D-0017
**Water now: water-lite behind a clean boundary; full water after Spike 0.**
After the M3 play-test, water felt basic: the player didn't move it. Three options were costed: small fixes now
behind a swappable boundary (days); a bigger interim model to be replaced later (weeks, half of it thrown away);
or full water now (months, and its best parts, such as ship flooding and buoyancy, need ships, saves and network
numbers that didn't exist yet). Hearty chose the first: **water-lite** ([G-0014](#g-0014)), **splashes on M4's pixel
particles**, and **full water as Spike 1** ([I-0062](#i-0062)). Because full water will also change drawing, saving
and messages, the save format and network protocol carry version numbers.

*Shaped:* `crates/sa_sim/src/motion/liquid.rs` and `crates/sa_server/src/water.rs` (the boundary).

### D-0020
**M4 colliders, the seam window, and letting Rapier wake pieces.**
Four choices measured with a collider benchmark on real terrain (`bench/physbench/examples/collider_bench.rs`):
- **Pieces:** greedy-merged rectangles, the outline pulled in by 1 cm (0.16 px). About half the cost of one box per
  block in piles; Rapier's `Voxels` shape was 3.76 times slower in a 200-piece pile. Without the inset, grid-aligned
  pieces rested on the corners of a hole exactly their width. Triangle meshes are avoided on moving bodies (Rapier's
  own advice: things get stuck in them).
- **Terrain:** one `Voxels` shape per chunk, linked to its neighbours and edited in place: 1.7 µs per dig, exact, and
  no snagging at chunk borders (unlinked chunks made sliding pieces hop at every border).
- **The wrap seam:** Rapier's world doesn't wrap. Ghost copies of terrain past each end made pieces on opposite sides
  overlap, so a **seam window** keeps the physics seam in empty ground and moves it through a gap when something comes
  near. Ghost terrain is only the fallback.
- **Waking:** Rapier wakes a sleeping piece whose ground was removed within one step, so there's no wake code of our
  own.

Later, review [V-0010](#v-0010) added collision for every cell with pixels, carving source blocks out of the terrain,
substeps, and the seam window's fallbacks.

*Shaped:* `crates/sa_server/src/physics.rs` and `piece.rs`, the `seam-*` scenarios and scripts.

---

## Questions

### Q-0014
**What do falling sand and water do to the player?**
Answered with the recommended options, each an F5 switch:
- **A1: sand pushes you up and out**, to the nearest free space; it never traps you (safe while there's no death
  system). Switch `sand_buries_player` (off) makes you dig out instead.
- **B1: water slows you, and holding jump swims up.**
- **C1: a placed sand block falls** like loose sand.

*Shaped:* `crates/sa_server/src/player.rs` and `edit.rs`, the sand and swimming scripts.

### Q-0015
**When does a half-mined block still hold things up?**
Mining removes pixels over time, so many blocks are only partly there. Hearty's direction: support should *look*
pixel-true but may "cheat a little", worked out per block with a set amount. The default, a setting: **a block holds
while at least 32 of its 64 pixels remain**. Small nicks from mining next to a wall (at least 56 of 64 survive) never
break anything by accident. The details moved to [Q-0016](#q-0016).

*Shaped:* `crates/sa_sim/src/support.rs` (`hold_px`), the `half-block-holds` script.

### Q-0016
**Crumbs and the support rule: three details.**
- **A1:** a landed crumb settles into the world as a loose pixel, like sand, so piles form and can pack into a block.
- **B1:** a block holds with at least 32 pixels and passes support only to a neighbour it touches with at least 2
  pixels across their shared edge, so a block carved free along one side stops holding on that side, as it looks.
  Checking true pixel-by-pixel connectivity was rejected as about 64 times the work.
- **C1:** crumbs were built in M3, reusing the falling-sand code.

*Shaped:* `crates/sa_sim/src/crumbs.rs` and `support.rs`, the `cut-free-side` script, the F5 Crumble tab.

### Q-0018
**Finishing Spike 0: scope, saves and ship controls.**
1. **Scope:** all of it (the rest of M4, the M5 ship, M6 saves, the M7 second player, a speed check), built in
   parallel.
2. **Saving:** autosave on quit, Save / Load / New world in F5, one save per world in `saves/`, `run.cmd` continues
   your last save, 3 backups ([G-0018](#g-0018)).
3. **Ship controls:** both, picked in settings, keys by default (W thrust, A/D tilt), or the ship faces the mouse; E
   gets in and out ([G-0019](#g-0019)).

Smaller decisions recorded with it: pieces in flight when you save are saved as pieces (nothing made or lost); the
byte budget is built with M7; the ship and the crate never turn back into pixels.

*Shaped:* `crates/sa_settings/src/saves.rs` and `ships.rs`, `crates/sa_client/src/session/saves.rs`,
`crates/sa_server/src/ship.rs`, `crates/sa_net/src/ship.rs`.

### Q-0019
**M4 review calls: crumb packing, and sand over caves.**
Two findings from [V-0010](#v-0010) needed Hearty's call:
1. **Crumb packing made pixels** (finding M1): when 48 of a cell's 64 pixels were crumbs, packing filled the cell's
   gaps, air and water included. Answer: **firm them where they lie**: the crumbs become solid in place, gaps stay
   gaps, nothing is made or lost. The old rule stays as a setting labelled ⚠ "makes pixels".
2. **Generated sand over caves** (finding L6, [I-0067](#i-0067)) poured for about 3.5 minutes after loading. Answer:
   **fixed until disturbed**: the world generator writes sand as *held*, which holds like rock until something nearby
   is dug, placed, poured, vacuumed, breaks off or is covered by a piece. Caves keep their sand ceilings.

The same answer confirmed M7's defaults ([G-0017](#g-0017)): a second window from an F5 button, 90 KB/s per guest,
the guest appearing next to the host, a read-only F5 for guests, rebuild-then-catch-up joining, and sand updates at
most 20 times a second per chunk.

*Shaped:* `crates/sa_server/src/held.rs`, `crates/sa_world/src/generate.rs` and `material.rs` (the `HELD` flag
combination), `crates/sa_sim/src/crumbs.rs`, the settle and crush code, `crates/sa_server/src/tuning.rs`.

---

## Assumptions

### A-0015
**M4 defaults; sand and gravel hold up what rests on them.**
The M4 plan's defaults stood: broken pieces turn back into pixels once they stop; the support view is built in
slice 1 ([I-0053](#i-0053)); a weak block touching a piece that breaks off goes with it if their pixels connect,
otherwise its pixels fall as crumbs. (A fourth default, settling the generator's sand over caves, was later replaced
by [Q-0019](#q-0019)'s answer.) One rule was added: **sand and gravel hold up what rests on them, from below only.**
Counting only rock, anything on a beach would
break off, land on the same sand, still be unsupported, and stay a loose physics piece for ever. Sand carries weight,
as a pile does, but nothing can hang *from* it or lean on it sideways. A setting turns this off.

*Shaped:* `crates/sa_sim/src/support.rs` (heap blocks pass support downwards only), `crates/sa_server/src/physics.rs`
(a block is solid for physics when rock plus heap pixels reach `hold_px`), the `slab-on-sand` and `piece-on-sand`
scripts.

### A-0017
**Settling defaults: grid snapping, rubble, particles and splashes.**
1. A piece that comes to rest snaps to the nearest 90° if it's within 15°, then slides up to 4 px onto the block grid
   if that spot is free. A piece that settled between grid lines would split every block into part-blocks the support
   rule ignores, and they'd float for ever.
2. Settled pixels in a block that can't be held become **rubble**: loose pixels that fall like sand, pack into
   blocks, and **never fade**. Every landing ends in a stable state that can be dug.
3. Crumbs from mining keep falling in the pixel grid; flying crumbs are an option (off).
4. Players splash too, not just pieces.
5. The default splash is medium: half of the pushed-aside water flies.

*Shaped:* `crates/sa_server/src/crumble/settle.rs`, `particle_tuning.rs`, `splash.rs`, `crates/sa_net/src/particles.rs`.

---

## Ideas

### I-0012
**Sandbox freedom: build, fly and live how you like.**
One of the game's pillars: no forced path; build bases *and ships* from blocks (one building system, ships flying by
the thrusters you placed, with real mass). Building your own ship, fuel and **damage** are later work under this
idea, so code that would hurt a player (chips flying off a landing, a piece crushing a fringe) leaves damage out for
now and says so.

*Cited in:* `crates/sa_server/src/crumble/chips.rs` and `crush.rs`.

### I-0017
**Multiplayer: co-op and hosted servers.**
The features beyond M7's second window on one PC: playing over a LAN or the internet, connecting without port
forwarding, private servers with passwords, public servers, a server with no window. All of these are later work.
That's why M7 binds to `127.0.0.1` only and uses netcode's unsecure mode.

*Cited in:* `crates/sa_link/src/udp.rs`.

### I-0031
**Smuggling by building: dense blocks hide cargo from scanners.**
A future idea for the law and trade side of the game: scanner sweeps pass through a ship's hull, and dense blocks
block them, so hiding cargo becomes a building puzzle. Nothing is built yet, but each material already has a
`scan_density` value in `data/materials.ron` so the idea isn't designed out.

*Cited in:* `crates/sa_world/src/materials.rs`, `data/materials.ron`.

### I-0044
**Dev scenarios: start anywhere, with anything, in any conditions.**
So testing never means playing from the start: plain-text scenario files in `scenarios/` set the seed, gravity,
start position and prepared structures (a tower ready to collapse, a pool to wade in). Start one with
`--scenario <name>` or the number keys. The automated scripts and benchmarks use the same files, so a scenario
someone tries by hand is one the tests have run.

*Cited in:* [architecture.md](architecture.md), as an example id. Built as `crates/sa_scenarios` and `scenarios/`.

### I-0046
**Block mining: dig the block under the cursor over time.**
Instead of an instant round bite, holding dig mines the 8 × 8 cell under the cursor at `mining_speed` (80 pixels a
second, so a block takes about 0.8 s), nearest the air first by default (also: from the centre, or from the cursor).
Each mined pixel has a small chance of nicking one exposed pixel just outside the cell, for a natural ragged edge;
neighbours keep at least 56 of their 64 pixels. Near a block's edge or corner the neighbours join in (1, 2 or 4
blocks), sharing the speed. The old circle mode is kept for comparison. Its question 2, mining speed per material,
became the `mining_speed` field in `data/materials.ron`.

*Cited in:* `crates/sa_world/src/materials.rs`; the mining itself is in `crates/sa_server/src/edit.rs`.

### I-0053
**The support view (F6): see what holds up what.**
Press F6 and every block is tinted by the support rule: green held, **yellow** held only through half-mined blocks
(under the `warn_px` line of 48), red unsupported. It turns "why did my tower fall?" into something you can check by
eye. The client runs the same full sweep as the server on its own copy of the world, and a harness check confirms
both give the same answer.

*Cited in:* `crates/sa_client/src/support_view.rs`.

### I-0054
**Live reload of `materials.ron`.**
Tuning sand and water is about feel, so restarting for every change is slow. The game checks the file's date once a
second (no extra library); a change applies within a second. A broken file keeps the old values and shows a red line
until it's fixed. Only a change in behaviour or density wakes the area round the player, because waking an area can
set off sand the generator left hanging ([I-0067](#i-0067)). There's also a "reload" button in F5, and a setting to
switch the automatic reload off. Agent-mode runs never reload, so scripts give the same result every time.

*Cited in:* `crates/sa_client/src/session.rs`, `apps/mq_client/src/main.rs`, `world_view.rs` and `debug_panel.rs`,
`crates/sa_world/src/materials.rs`.

### I-0055
**The build stamp, with a "newer code is ready" hint.**
If the game is running when new code arrives, it can't be rebuilt, and nobody can tell which build a bug report was
about. So the F3 overlay's first line and `run.cmd` show `build <commit>, built <age>`, and once a minute the game
checks whether newer code has been committed and shows a yellow "Newer code is ready" line (it never restarts by
itself). The commit is stamped in by `apps/mq_client/build.rs`, which reads the `.git` folder directly
([T-0006](#t-0006)); review [V-0006](#v-0006) made the hint ignore commits that change no code.

*Cited in:* `apps/mq_client/build.rs` and `main.rs`, `crates/sa_client/src/build_info.rs` and `git_head.rs`.

### I-0058
**The test harness: scripts that play the real game.**
Automated tests and the person playing should never get in each other's way, so tests drive their own copy of the
game. **Layer 1** (`crates/sa_harness`): a script in `scripts/*.ron` is a scenario plus a timeline ("at tick 60 hold
Right for 30 ticks", "dig here", "check you're on the ground"); it runs the real server and session code with no
window, one tick at a time, so results repeat exactly, and `cargo test` runs every script. **Layer 2:** `mq_client
--agent --script <name>` plays a script in its own window, with its own settings file and build folder, saves
screenshots and closes itself. **Layer 3**, a scripted second player, arrived with M7's two-client mode. Every bug
found in play can become a script that fails until it's fixed.

*Cited in:* `crates/sa_harness/src/lib.rs`, `apps/mq_client/src/agent.rs`, `scripts/README.md`.

### I-0059
**Crumbs: stray pixels fall alone, then pack into a block or fade.**
Mining can leave little bits of dirt or stone floating in the air. After a dig, any island of up to `crumb_max_px`
(4) solid pixels that touches nothing becomes a crumb (the `LOOSE` flag) and falls in the pixel grid like sand
(diagonal contact can count as holding: a switch). Every 30 ticks, a block cell with at least `pack_px` (48) of 64
crumbs of one material **packs** into a solid block ([Q-0019](#q-0019) later made packing firm the crumbs where they
lie, rather than fill the gaps); other resting crumbs **fade** after `crumb_fade_s` (60 s on average). Sand is meant to
be loose and never fades.

*Cited in:* `crates/sa_sim/src/crumbs.rs` and `lib.rs`, `crates/sa_world/src/material.rs`, the `crumbs-*` scripts.

### I-0062
**Full water, planned for Spike 1.**
Water for the finished game: flooding and buoyancy (ships taking on water), pressure (U-bends, tanks, walls that
burst), waves, currents and splashes, and pumps and pipes. Today's water-lite sits behind a boundary
([D-0017](#d-0017)) so full water can replace `liquid.rs` and `water.rs`, and the two models can be compared side by
side behind a setting. M7 measured moving water at 6–15 KB/s to a guest: the numbers full water's network design starts
from.

*Cited in:* `crates/sa_sim/src/motion/liquid.rs`.

### I-0067
**Generated sand hanging over caves.**
Found while testing: the world generator left loose sand hanging over caves that the simulation had never looked at.
It sat still until something woke its chunk, then fell all at once (thousands of pixels; on seed 1, a cave sandfall
lasting minutes after loading). Three options: settle the sand during generation; hold it until disturbed; or keep
cave-ins as a designed feature. Hearty chose **fixed until disturbed** ([Q-0019](#q-0019)). Generated sand is written
`HELD` (the `FIXED` and `LOOSE` bits together, a combination nothing else used), so placed fixed sand keeps its
meaning. `held.rs` lets it go within `disturb_px` (8 px, one block) of a dig, place, pour, vacuum, break-off or piece
footprint; falling sand doesn't spread the loosening by default (`held_spreads`, off), so caves keep their sand
ceilings. The generator's version went from 1 to 2 with this change.

*Cited in:* `crates/sa_server/src/held.rs` and `tuning.rs`, `crates/sa_world/src/generate.rs` and `material.rs`.

### I-0074
**A budget for chunk picture rebuilds.**
The Spike 0 speed check found the heaviest frames (the first second of a huge sand fall) spent about 3.9 ms rebuilding
and uploading the picture of every chunk the sand had changed. Now at most a set number of chunk pictures are rebuilt
each frame (setting `graphics.chunk_pictures_per_frame`, default 32, measured): nearest the camera first, and any chunk
that has waited half a second goes to the front so none waits for ever. The world itself is always current; only far
pictures can lag a moment. In the measured window run, the worst frame of that first second fell from 11.3 ms to 8.4 ms.

*Shaped:* `crates/sa_client/src/picture_queue.rs`, `apps/mq_client/src/world_view.rs`, the F3 and `SPEED` lines.

### I-0075
**The simulation zone: full speed near players, slower far away.**
Two settings, "Simulation zone size" and "Physics detail", existed from the first milestone, but for all of Spike 0 no
code read them: the sand simulation ran on every awake chunk anywhere on the planet, and their help text said
**"Not active yet"**. Spike 1's M0 wired the zone: chunks within the zone radius of *any* player (guests and ship
riders count) step every tick; the rest step less often (setting `performance.far_chunks`: full speed, every 2nd
tick, every 4th = default, or asleep ⚠ until someone comes near). A far chunk that isn't due stays awake, so sand never
freezes half-way, and the zone depends only on the tick and where players are, so runs stay deterministic.
"Physics detail" is still not active.

*Shaped:* `crates/sa_sim` (`Zone`), `crates/sa_server/src/zone.rs`, `crates/sa_settings`.

*Cited in:* `crates/sa_settings/src/lib.rs`.

---

## Research

### R-0008
**Prior art for M4: support, break-off bodies and pixel particles.**
How shipped games and open-source projects solve M4's three hard parts, and what Stars Above took from them:
- **Support:** shipped games use plain connectivity (Teardown, Space Engineers) or a cheap support number that fades
  with distance (Valheim, 7 Days to Die); nobody runs real stress maths on a large world. A search **budget** that
  treats "too big to check" as supported is what left houses floating in Teardown's early versions, so Stars Above
  runs a full sweep behind its budget instead.
- **Bodies:** Noita and FallingSandSurvival turn regions into outlines and triangles; writing rotated body pixels
  back into the world left holes in FallingSandSurvival. Rapier advises against triangle meshes on moving bodies.
  Hence merged rectangles ([D-0020](#d-0020)), body pixels never written into the grid while moving, and Paeth's
  **three-shear rotation** for settling (rounding each pixel's rotated spot loses up to 19.8% of them near 28°).
- **Particles:** in Noita, debris that gets hit becomes ballistic particles that rejoin the grid when they land, which
  is the model for Stars Above's particles. For the network, Gaffer on Games' **priority accumulator** fills a fixed
  byte budget with the most important objects ([G-0017](#g-0017)).

Closed-source games were studied for ideas only; no code was copied.

*Cited in:* `crates/sa_sim/src/support.rs`.

---

## Deliveries

### X-0017
**Water-lite play-test: you push water, and it follows gravity.**
The water-lite build ([G-0014](#g-0014)) handed over for play-testing: walk into a pool and its level rises round
you, then falls back when you leave; water spreads slower on the Moon; a new `water-wade` scenario; F5 switches to
compare with the old water. The feedback: **jump height out of the water was inconsistent**, and holding or spamming
jump at the surface let you pogo. The fix:
- **Exit jump:** the tick your feet leave the water while you swim up with jump held, your upward speed is *set* (not
  added) to `water_exit_jump` × a normal jump (1.0 by default), so every exit reaches the same height whatever your
  speed or depth.
- **Dunk to re-arm:** after an exit jump, holding jump at the surface treads water (head out, no hop) until you've
  been fully under again. Review [V-0010](#v-0010) H6 later added: touching the ground also re-arms it.
- Settings `water_exit_jump` and `dunk_to_rearm` (off = the old behaviour, for comparing); script `water-exit-jump`.

*Cited in:* `crates/sa_server/src/player.rs` and `water.rs`, `crates/sa_sim/src/lib.rs`, the harness's `Peak` check,
the `swim-up` and `water-exit-jump` scripts.

---

## Troubleshooting

### T-0006
**Why the game reads `.git` itself instead of running git.**
On the development PC, git is only available inside a sandboxed app package, and Windows refuses ("Access is denied")
when other programs, including build scripts, try to start it. On a player's PC git may not exist at all. The files
git keeps are simple, so the build stamp ([I-0055](#i-0055)) reads `.git/HEAD`, the branch's ref file and
`packed-refs` directly, using only the standard library.

*Cited in:* `crates/sa_client/src/git_head.rs`.

### T-0008
**Why `run.cmd` calls cargo by its full path.**
On the development PC, Rust (the MSVC toolchain, with Microsoft's C++ Build Tools providing the linker) was installed
for one user with rustup, deliberately **without** adding cargo to `PATH`, so nothing outside the user's own folders
changed. `run.cmd` therefore calls cargo from the user's own Rust folder, and says so plainly if Rust isn't installed.
If you installed Rust normally, `cargo run --profile play -p mq_client` does the same thing.

*Cited in:* `run.cmd`.

---

## Session logs

### L-0014
**The first play-test fixes: ground jitter, step-up and the gravity panel.**
After the first walk-and-dig play-test:
- **Ground jitter:** standing still, the player's height cycled by a quarter of a pixel, because gravity sank the box
  into the ground and collision pushed it back out. Gravity is now skipped while you're on the ground. The
  `stand-still` script guards it, at normal and low gravity.
- **Step-up** went from 3 to 5 px.
- **Per-planet gravity:** a `gravity` scenario field and an F5 slider with Moon, Mars, Earth and heavy presets, sent to
  the server as debug messages so the server stays in charge. "1 g" is 900 px/s², tuned for how jumping feels, not
  real-world units.
- Block mining ([I-0046](#i-0046)) and softened, run-up-able terrain were built as switchable experiments.

*Cited in:* `scripts/stand-still.ron`.
