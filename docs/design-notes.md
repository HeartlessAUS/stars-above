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
| N | inbox drop | a raw note or bug report from Hearty, later turned into ideas or plans |
| E | issue | a bug report, from the player (the game's F9 key), an automatic glitch detector or an agent (an AI helper): what happened, the cause found, the fix and how to check it |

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
The defaults it started with are in [A-0018](#a-0018). M1 and M2 were built side by side, then a short bridge, then
M3. Two more tracks were built together afterwards, from Hearty's play-tests.

```mermaid
flowchart TD
  S0["M0 groundwork: nothing made or lost, one gravity function (G-0020)"] --> S1["M1: up and away, real orbits (G-0022)"]
  S0 --> S2["M2: water that levels and waves (G-0023)"]
  S1 --> B["Bridge: the sky as real world, one settings table (G-0025)"]
  S2 --> B
  B --> S3["M3: floating, flooding, walking aboard (G-0024)"]
  S3 --> F["Flight track: flight models, smooth zoom, landing helpers (G-0027)"]
  S3 --> K["Report key and gameplay log (G-0026)"]
```

Play-testing with the report key then turned up bugs. Each became an **issue** (an `E` note), whether Hearty reported
it with the F9 key, a glitch detector caught it, or an agent found it. Issues were fixed in numbered **fix runs**
([G-0031](#g-0031) to [G-0036](#g-0036)): every bug starts as a script that fails, then gets its fix, then a one-line
check Hearty can try. Two tools for choosing how the game looks and which scenario to load were built beside them
([G-0028](#g-0028), [G-0029](#g-0029)).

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
| [G-0022](#g-0022) | plan | Spike 1 M1: gravity that fades, real orbits, air and re-entry glow, the view from orbit |
| [G-0023](#g-0023) | plan | Spike 1 M2: a sea, water bodies that level, faster falling water, spring waves, a current map |
| [G-0024](#g-0024) | plan | Spike 1 M3: walking aboard a moving ship, buoyancy, rooms that flood |
| [G-0025](#g-0025) | plan | Spike 1 bridge: the sky as real world, one settings table, frozen enum order |
| [G-0026](#g-0026) | plan | the report key: a recorder, replays, a flight log and detectors for odd moments |
| [G-0027](#g-0027) | plan | Spike 1 flight track: three flight models, smooth zoom, landing helpers, taller air |
| [G-0028](#g-0028) | plan | the visual bench: switch snapping, rotation style and camera live to choose the game's look by eye |
| [G-0029](#g-0029) | plan | the scenario menu: F1 opens scenarios by category, with search, recent and favourites |
| [G-0031](#g-0031) | plan | fix run 1: boat bugs (seat-exit fling, sinking through the deck) and detector gaps |
| [G-0032](#g-0032) | plan | fix run 2: falling water pushes you down instead of letting you climb; water flows past a runner |
| [G-0033](#g-0033) | plan | fix run 3: a false alarm on a rocking deck, ship tilt in space, falling water aboard, fix-run numbers as settings |
| [G-0034](#g-0034) | plan | fix run 4: even frame pacing, ground over waves, no gaps between water and hull, ship seat drawn right |
| [G-0035](#g-0035) | plan | fix run 5: sturdier bug reports (safe crash hook, smaller reports, nothing private leaks) |
| [G-0036](#g-0036) | plan | fix run 6: boat and crate pictures mixed up after switching scenarios |
| [V-0006](#v-0006) | review | the F5 panel clicked in a real window: four fixes |
| [V-0007](#v-0007) | review | water-lite review: ten findings, mostly cost, all fixed |
| [V-0010](#v-0010) | review | M4 scale review: twenty findings about falling pieces, all fixed |
| [V-0012](#v-0012) | review | Spike 1 readiness: 22 places Spike 0's code would trip Spike 1 up |
| [P-0011](#p-0011) | proposal | safety guards: no push to the public copy without Hearty's OK |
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
| [Q-0022](#q-0022) | question | the sky: keep patching "above the top edge", or make it real world |
| [Q-0023](#q-0023) | question | a save that won't load is kept for ever, not replaced |
| [Q-0025](#q-0025) | question | how much the air slows a ship near the ground |
| [Q-0029](#q-0029) | question | what holds blocks up in the sky |
| [Q-0030](#q-0030) | question | wreckage left in orbit keeps orbiting |
| [A-0015](#a-0015) | assumption | M4 defaults; sand and gravel hold up what rests on them |
| [A-0017](#a-0017) | assumption | settling: grid snapping, rubble that never fades, splash defaults |
| [A-0018](#a-0018) | assumption | Spike 1: the plan's twelve open choices take their defaults |
| [I-0012](#i-0012) | idea | sandbox freedom: ships and bases from blocks, damage later |
| [I-0017](#i-0017) | idea | co-op and hosted servers (beyond one PC) |
| [I-0031](#i-0031) | idea | smuggling: dense blocks hide cargo from scanners |
| [I-0044](#i-0044) | idea | dev scenarios: start anywhere, with anything |
| [I-0046](#i-0046) | idea | block mining: dig the block under the cursor over time |
| [I-0049](#i-0049) | idea | tuning presets: save the F5 numbers to a file and load them again |
| [I-0050](#i-0050) | idea | the planet recipe: generation numbers per planet in a data file |
| [I-0052](#i-0052) | idea | the "report this" key: a play-test report straight from the game |
| [I-0053](#i-0053) | idea | the F6 support view |
| [I-0054](#i-0054) | idea | live reload of `materials.ron` |
| [I-0055](#i-0055) | idea | the build stamp and the "newer code is ready" hint |
| [I-0058](#i-0058) | idea | the test harness: scripts that play the real game |
| [I-0059](#i-0059) | idea | crumbs: stray pixels fall, then pack into a block or fade |
| [I-0062](#i-0062) | idea | full water, planned for Spike 1 |
| [I-0067](#i-0067) | idea | generated sand hanging over caves |
| [I-0074](#i-0074) | idea | a budget for chunk picture rebuilds per frame |
| [I-0075](#i-0075) | idea | the simulation zone: full speed near players, slower far away |
| [I-0078](#i-0078) | idea | re-entry heat: hulls glow, and later shed pixels |
| [I-0093](#i-0093) | idea | a stylised planet picture for the view from orbit |
| [R-0007](#r-0007) | research | how pixel games do water, and three costed options |
| [R-0008](#r-0008) | research | how other games handle support, break-off bodies and pixel particles |
| [R-0010](#r-0010) | research | Spike 1 prior art: orbits, water, wind and deeper physics |
| [X-0017](#x-0017) | delivery | water-lite play-test, and the exit-jump feedback |
| [X-0023](#x-0023) | delivery | Spike 1 M0 play-test: water-safe building, a real simulation zone, smoother sand falls |
| [T-0006](#t-0006) | troubleshooting | why the game reads `.git` itself instead of running git |
| [T-0008](#t-0008) | troubleshooting | why `run.cmd` calls cargo by its full path |
| [N-0031](#n-0031) | inbox drop | a ship on water can drop the player through its floor |
| [L-0014](#l-0014) | session log | the first play-test fixes: ground jitter, step-up, gravity panel |
| [E-0001](#e-0001) | issue | getting out of the floating boat's seat threw the player about 3,700 px |
| [E-0002](#e-0002) | issue | the player sank through the deck over the boat's bow hold |
| [E-0003](#e-0003) | issue | stepping from the cabin roof to the deck threw the player 65 px up |
| [E-0004](#e-0004) | issue | detectors missed the seat-exit fling and false-alarmed on 1 px push-outs |
| [E-0005](#e-0005) | issue | the first automatic report: a 2 px boarding lift counted as a jump |
| [E-0007](#e-0007) | issue | players could climb falling water |
| [E-0008](#e-0008) | issue | falling water didn't push down a player on a ship's deck |
| [E-0010](#e-0010) | issue | an automatic "inside a piece" report on a rocking deck: a false alarm |
| [E-0011](#e-0011) | issue | pixel-perfect look: sky-coloured gaps between water and the boat |
| [E-0012](#e-0012) | issue | low waves and splashes were drawn over ground pixels |
| [E-0013](#e-0013) | issue | a player standing on a ship in space tilted it too much |
| [E-0014](#e-0014) | issue | the sea: fps readings past 144 and stuttering frames |
| [E-0015](#e-0015) | issue | pixel-perfect look: the seat didn't sit on a tilted ship |
| [E-0018](#e-0018) | issue | aboard a ship the player's body didn't push water aside |
| [E-0019](#e-0019) | issue | the boat's edges drawn in a different texture |
| [E-0020](#e-0020) | issue | a small floating crate drawn as a shrunken boat |
| E-0042, E-0099 | issue | not real notes: example ids used in comments and tests |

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

### G-0022
**Spike 1 M1 plan: up and away.**
Fly the M5 ship from the pad into a real orbit and back, in the same world with no loading screen, and make it
readable. Heights are measured from the average ground: gravity holds to 1,000 px, then fades; the **edge of space** is
1,600 px (no air, drag or heat above it, and you can't get out of the ship); a piece past 20,000 px is exported and
removed. Every new system has an off switch, and with all of them off Spike 0's behaviour comes back.
- **Gravity** still comes from the one function M0 made ([G-0020](#g-0020)). Full strength to the hold height, then a
  fade with distance² (a straight-line fade and "never fades" are settings). Thrust is 1.3 times the ship's weight
  *on this planet's ground*, not a fixed 1 g.
- **Orbits come from the world being a ring.** The wrapping strip is a circle's circumference (radius about 1,304 px),
  so a piece moving sideways fast is held up by an extra upward "ring push". A lap takes about 14 s at 1,600 px up
  and 35 s at 4,000 px. A plain sideways force made orbits sink (162 px lost in two minutes in the experiment), so the
  sideways speed is kept consistent as height changes. Built result: **0.010% drift over ten laps** in the real
  physics engine (the limit was 1%).
- **Air and heat.** Air thins with height. Drag is tuned so the tiny ship falls no faster than 600 px/s near the
  ground ([Q-0025](#q-0025)). Re-entry heat is a number per ship on the server: a glow and a gauge, no damage
  ([I-0078](#i-0078)).
- **The view from orbit** is client-only (0 bytes): the camera follows you up and zooms out, the sky fades to space, a
  dashed line marks the edge of space, a path line shows where you will go, and a **placeholder planet** sits below
  until the stylised picture exists ([I-0093](#i-0093)).
- **Also:** an F5 Space tab and presets ([I-0049](#i-0049)); saving mid-orbit with no new save section (an orbit is
  just a place and a speed); a guest agrees at every waypoint (8.6 KB/s peak); "driftmail", where a piece crossing
  the 20,000 px line is written to a local file and counted as exported, so nothing is silently lost.
- **Found while building:** one ship in orbit made every piece take three physics sub-steps a tick (fixed: sub-steps
  now come only from pieces that can reach something), and a crate in the hold wasn't slowed by air with its ship,
  which twisted the ship (13.4° tilt before, 0.023° after).

Built in four runs and merged. The planet below you is still the placeholder.

*Shaped:* `crates/sa_server/src/space/` (`ring.rs`, `air.rs`, `heat.rs`, `flight.rs`, `tuning.rs`) and
`physics/ring.rs`, `crates/sa_net/src/space.rs`, `crates/sa_client/src/orbit_view.rs` and `presets.rs`,
`apps/mq_client/src/flight_hud.rs` and the F5 Space tab, `crates/sa_settings/src/space.rs`, the `orbit-holds`,
`launch-to-orbit`, `reentry-glow`, `save-mid-orbit` and `net-orbit` scripts.

### G-0023
**Spike 1 M2 plan: water that levels and waves.**
Water that behaves like one body, while a pixel stays **one byte** (no rewrite). All of it sits behind a water-model
switch (Spike 1, Spike 0, or side by side), so Spike 0's water is one click away and every older script gives the same
result with it.
- **A sea to test in.** Spike 0's planets had no water. The first planet-recipe number, `sea_level`
  ([I-0050](#i-0050)), turns sky-connected air below a line into water; sealed caves stay dry. Scenarios `sea` and
  `sea-wrap`. No save change: the scenario text is saved, so the sea regenerates on load and on every guest.
- **Bodies that level.** Connected water inside one chunk is a region; regions join across chunk edges (and the wrap
  seam) into a body. A body is level when its highest surface is within 2 px of its lowest open spot. Otherwise each
  tick a few pixels move from the top surface to that spot, faster for bigger gaps. A settled body costs nothing; only
  changed chunks are rescanned (at most 24 a tick). The region engine is generic: ship rooms ([G-0024](#g-0024)) are
  its second use.
- **Falling water speeds up.** A fall counter lives in a side table, not in the pixel's byte, so a 400 px drop lands
  57% sooner and the Moon's water is slower.
- **Spring waves.** One spring per surface column ([R-0010](#r-0010)), in fixed-point integers so the server and every
  window agree exactly. A kick becomes a tiny event (about 200 B/s in total) and every window draws the crest itself.
  Calm settles in 2.35 s, lively in 5.5 s; Hearty's feel test picks the default.
- **A current map** ([R-0007](#r-0007), Option B2): a small velocity per 8 × 8 block gives wakes behind swimmers and
  surges at walls, then damps away. Measured: it acts as drag, never as a push.
- **Cut for now:** the side-by-side view, the surge-at-wall script, and saving springs and currents (loads start with
  still water).

Built in two runs. Spike 0's water gave its exact old results with the switch on Spike 0.

*Shaped:* `crates/sa_sim/src/water/` (`bodies.rs`, `level.rs`, `falling.rs`, `springs.rs`, `currents.rs`) and
`regions.rs`, `crates/sa_world/src/sea.rs`, `crates/sa_server/src/water_tick.rs`, `water_waves.rs` and
`water_tuning.rs`, `crates/sa_net/src/water.rs`, `crates/sa_client/src/waves.rs`, `apps/mq_client/src/water_view.rs`,
the F5 Water tab, scenarios `sea`, `u-bend`, `tanks` and `waterfall`.

### G-0024
**Spike 1 M3 plan: floating, flooding, walking aboard.**
Boats that behave like boats, and a player who can stand on one. Every new rule sits behind `floating.model` (Spike 1
or Spike 0).
- **Walking aboard.** While you're on a ship you are simulated **in the ship's own frame**, against its unturned cells:
  the "add the floor's speed" trick jitters once a ship rolls. How much of the ship's push you feel is a setting (50%
  by default). A player also weighs 3.44 kg on the ship instead of pinning it to the ground. Result: on a ship sliding
  at 300 px/s and rolling ±20°, feet slip 0 px/s (before: 300).
- **Floating.** Every material's density counts. Water pushes up on a piece, read from the water *beside* it (the
  piece's own footprint pushes water away), at the centre of its underwater pixels, plus water drag. Planks float 70%
  under, stone sinks, a boat tipped 30° rights itself in 5 s, and a floating piece doesn't settle into blocks. A body
  now has a kind (debris, ship, crate or lost) instead of a single "keep as a body" flag.
- **Flooding.** A ship's **rooms** (the region engine's second rule) hold water as an amount per room, laid out flat
  under a lagged roll so a ship lists. Water comes in and goes out through holes and doors by the pressure outside; a
  sealed boat never takes water. Only whole pixels move, so nothing is made or lost. Hearty took the recommended
  answers: walls alone close a room, "sinking off" still floods and lists but never goes more than 90% under, and
  the tiny space ship stays heavy and sinks.
- **A boat template and a harbour** to try it in.

Slices A–C and the first part of D (rooms, room water that weighs and slops) are built and merged. The plan sets
flooding through holes, sinking, the harbour, the Floating tab, saves and the network for the rest.

*Shaped:* `crates/sa_server/src/floating/` (`buoyancy.rs`, `waterline.rs`, `rooms.rs`, `room_water.rs`),
`player/aboard.rs`, `physics/float.rs` and `mass.rs`, `crumble/kind.rs`, `crates/sa_sim/src/rooms.rs`,
`crates/sa_net/src/floating.rs`, `crates/sa_save/src/aboard.rs`, the `float-boat` and `float-lab` scenarios, the
`walk-on-moving-ship` and `ship-lifts-a-guest` scripts.

### G-0025
**Spike 1 bridge plan: the sky as real world, one settings table, enum order.**
Three pieces of groundwork between M1 and M2 and the rest of M3, so later work is cheaper and safer.
1. **Enum order frozen.** One test lists every enum that travels on the network or is named in a save. Inserting or
   reordering a variant fails and names it, so parallel work can only append (33 enums frozen).
2. **One settings table.** Every world setting (143 rows) is one row: key, F5 tab, label, help text, range, ⚠ text.
   F5, saves, presets, scripts and received settings all go through the row, so they enforce the same range, and
   adding a setting takes two edits. **No value changed** (1,828 old setting commands gave identical results). Loads
   became lenient: one unreadable number resets only itself.
3. **The sky is world** ([Q-0022](#q-0022)). Above the old top edge there are now ordinary chunks, stored only when
   something is in them, up to a ceiling of 102,400 px. The plan chose a **sparse sky beside the planet strip** over
   a taller grid: a dense sky would add about 65 MB of support data alone and slow the planet's hot path. Anything
   that loops over chunks sorts by coordinates, never by slot, so a save and load plays the same. M0's and M1's
   "above the top edge" patches were **deleted**. Above the edge of space blocks hold themselves
   ([Q-0029](#q-0029)), wreckage keeps orbiting ([Q-0030](#q-0030)), and sand falls at the gravity where it is.
   Saves gain an optional `!sky` section, written only when the sky holds something.

Built in three runs. An untouched sky changes nothing: every older script's fingerprint is identical and memory went
down. A stored sky chunk costs about 4 KB per world copy.

*Shaped:* `crates/sa_net/tests/enum_order.rs`, `crates/sa_server/src/tuning_table/`, `crates/sa_world/src/sky.rs`,
`crates/sa_save/src/sky.rs`, `crates/sa_net/src/sky.rs`, `crates/sa_server/src/sky.rs` and `sky/wreck.rs`,
`crates/sa_server/src/physics/sky.rs`, `crates/sa_sim/src/sky.rs` and `support/band.rs`, `apps/mq_client/src/sky_view.rs`,
the `sky-lab` scenario and the `sky-*` scripts.

### G-0026
**Report key and gameplay log plan.**
When something odd happens in real play, a developer should get everything needed to see it again. A report is made
two ways: Hearty presses **F9** and types a sentence, or the game notices something suspicious by itself.
- **A recorder** keeps every input, plus every event that reaches the server another way (a materials reload, a save,
  a preset), since the world loaded, with a check hash each tick. Replay always starts from the session's own start
  save or scenario, because a loaded world doesn't carry on bit-for-bit like an uninterrupted one (the physics
  engine's contact memory isn't saved). Change one input and the replay names the first tick that differs.
- **A flight log** is a rolling record: the player's state every tick (last 60 s), nearby pieces ten times a second,
  and events such as getting in or out of a ship, landings, impacts and saves.
- **Detectors** flag a player inside rock, inside a piece, fallen through a deck, jumped in position, or with an
  impossible hand-over. They live in engine-free code, so test scripts use the same code. Each suspicious event can
  save a report on its own (with a cooldown and a cap).
- **Developer settings.** The key is `auto`: on only when the developer's notes folder sits beside the build, so the
  public build writes nothing.
- The first bug it was meant to catch is [N-0031](#n-0031).

Run 1 is built and merged: the recorder, replay, log and detectors. 135 recorded scripts replay exactly and none
differ, at about 0.5 KB per second of play. Across all scripts the detectors found one real event (a player pushed out
of a breaking shelf). The F9 key, the report writer and automatic reports come in run 2.

*Shaped:* `crates/sa_client/src/recorder.rs`, `replay.rs`, `flight_log.rs` and `detectors.rs`,
`crates/sa_client/src/session/recording.rs`, `crates/sa_harness/src/replay_steps.rs`, `crates/sa_settings/src/dev.rs`,
`apps/mq_client/src/dev_settings.rs`, the `replay-roundtrip` script.

### G-0027
**Flight track plan: flight models, smooth zoom, landing helpers, taller atmosphere.**
Four fixes from Hearty's first fly-to-orbit play-test, built as one chain because they touch the same code.
- **Flight models** (`space.flight_model`). **m1a real orbit** is the default. **m1b hover** ⚠ gives ships no weight
  or ring push above the edge of space: stop anywhere and look down. **m1c level hold** caps the ring push at the
  ship's weight, so sideways speed keeps you level but never lifts you. Only ships change; debris and wreckage always
  follow m1a. A crate in a ship's hold follows its ship's model (otherwise it sank a parked m1b ship 3,013 px).
- **Smooth, connected zoom.** One eased zoom value (`camera.zoom_smoothing`, 0.15 s). The height rule sets how far the
  camera zooms out by itself, and the wheel adds an offset on top, so the two never fight and you can always zoom
  back in. Wheel steps add up. The furthest zoom-out on foot, in a ship and in space are settings.
- **Landing helpers**, a test setting, off by default: only a ridden ship, inside the air, within 150 px of the ground.
  They slow a fall (at most 0.3 × the ship's weight) and nudge the ship upright. No fuel in the spike.
- **A taller atmosphere.** Hearty found the climb "too quick", so the defaults grew ×2.5: hold height 2,500 px, top of
  the air 4,000 px, scale height 1,000 px. Scripts that depended on the old numbers pin them in a preset instead of
  loosening any limit.

Built and merged: 748 tests and 158 scripts pass. Left for later: heat feels weaker in taller air, ¼× zoom can't see
the planet from orbit, and m1b and m1c have no path line.

*Shaped:* `crates/sa_server/src/space/flight_model.rs` and `tuning.rs`, `physics/ring.rs` and `forces.rs`,
`crates/sa_server/src/ship/landing_assist.rs`, `crates/sa_client/src/camera/zoom.rs`, `presets/spike1-defaults.ron`,
the F5 Space tab, the `flight-m1b-parks`, `flight-m1c-holds`, `zoom-ride`, `landing-assist-on` and `taller-atmosphere`
scripts.

### G-0028
**Visual bench plan: try the game's look live.**
Hearty hadn't decided how the finished game should look: off the pixel grid like Starbound, smooth only on moving
things like Terraria, or fully pixel-aligned, and whether turning things should rotate smoothly or in a pixel style.
So the plan builds a bench to choose by eye. It is **drawing only**: the server, physics, saves and every test
fingerprint stay exactly as they were, because snapping happens when things are placed on screen.
- **The scenario:** `visual-bench`, a flat stone stage with lanes side by side: a walking player, tumbling pieces,
  a crumb heap that collapses, a pool with a splash, and a ship on a pad.
- **Settings in a new F5 Look tab:** `look.snap` (today's look, off the grid, entities smooth, or everything on whole
  world pixels), `look.rotation` (smooth, pixel-locked, or RotSprite ⚠ because it costs drawing time),
  `look.camera` (smooth or whole pixels) and `look.rotation_steps` (turn in steps ⚠ low values look choppy). The plan
  had three snap choices; four were built, because today's look already floors the player and rounds level pieces, so
  "off" couldn't also mean "today".
- **F7** cycles four presets: Starbound, Terraria, Pixel-perfect and Today. The preset's name shows for 2 s.
- **RotSprite** (scale up ×8 with an edge-aware rule, turn, scale down picking the commonest colour) was written
  from the algorithm's public description and credited in the file header. A ready-made crate for it was not used,
  because its licence (AGPL-3.0) doesn't suit this project. Turned pictures are cached within fixed limits.

Built result: all 158 older script fingerprints stayed identical. Frame time was about 0.69 ms for Today and 0.86 ms
for RotSprite. Not routed through the new look at the time: the ship's seat, flame and rider body, re-entry glow,
overlays and the planet placeholder (the seat was fixed later, [E-0015](#e-0015)).

*Shaped:* `crates/sa_client/src/look.rs` and `look/pixel_turn.rs`, `crates/sa_settings/src/look.rs`,
`apps/mq_client/src/look_view.rs` and `debug_panel/look_tab.rs`, `scenarios/visual-bench.ron`, the `visual-bench`
script.

### G-0029
**Scenario menu plan: a categorised menu instead of pages of number keys.**
By the time there were 58 scenarios, picking one meant number keys 1–9 with 0 for the next page (while F3 was on), and
Hearty called seven pages of uncategorised scenarios no longer workable. The plan:
- **One key opens a full-screen list** (F1 by default, a setting). The game pauses behind it when you play alone,
  never when hosting. It has a search box (name, title, description, category), the last five loaded, and a
  description under the highlighted row. Mouse and keyboard both work, and loading goes through the same path as the
  number keys, saving the world you leave first.
- **Number keys become favourites:** 1–9 load your nine favourites and 0 opens the menu; the old paging stays as a
  setting. A ☆ toggle edits the favourites.
- **Categories are data, not code:** each scenario file gets an optional `category:` and `tags:`; no category means
  *Other*, and a test fails if any shipped scenario has none. Start, Water, Sand and crumbs, Breaking and pieces,
  Ships and floating, Sky and orbit, Gravity, and World edges and stress.
- **Settings** (category Scenario menu): `keys.scenario_menu`, `menu.pause_game`, `menu.number_keys`,
  `menu.favourites`, `menu.recent`, `menu.recent_count` and `menu.show_tags`. Lists became a new kind of setting value.

Built and merged: the menu's rules have no drawing in them (13 unit tests), and the window draws it with plain
rectangles and text so agent screenshots show it. It is UI only, so no harness fingerprint or byte count changed.
Changes from the plan: one category is shown at a time rather than collapsible headings, and four scenarios moved
category. Still to do at the time: a hands-on mouse and keyboard check by a person. Left out on purpose: thumbnails,
editing scenarios in the menu, a title screen.

*Shaped:* `crates/sa_scenarios/src/lib.rs` (`catalogue`), `crates/sa_client/src/scenario_menu.rs`,
`apps/mq_client/src/scenario_menu_view.rs` and `scenario_menu_view/draw.rs`, `crates/sa_settings/src/menu.rs`, the
`scenario-menu` script, `crates/sa_client/tests/scenario_menu_load.rs`.

### G-0031
**Fix run 1: boat bugs and detector gaps.**
The first bug-fix run, from the issue list the report key made possible. Five issues, each started by writing a
script that fails (marked as an expected failure until its issue is fixed), then the fix, then the marker removed.
- **[E-0004](#e-0004) first**, so the detectors could *see* the seat-exit fling ([E-0001](#e-0001)) before it was fixed.
- Then [E-0001](#e-0001) (the fling), [E-0002](#e-0002) (sinking through the bow deck) and [E-0003](#e-0003)
  (the roof-to-deck jump, which turned out to share E-0002's cause), then [E-0005](#e-0005) (a first real automatic
  report).
- **Rules for the run:** detector limits are ⚠-labelled settings; every script whose suspicious-event count changes is
  listed with the reason; where a fix needs a design choice (where you land if there's no free spot), pick the safest
  default and say so.

Built and merged: 820 tests, 165 scripts; only `ship-exit-on-water`'s fingerprint changed, as the fix intended. New:
`ship/exit_aboard.rs`, a `ReplayInputs` step (a script made from a report can pass once the bug is fixed, though play
now differs), and a `generation` field in the flight log. Left: where you land when you get out was code, not a
setting (a later run added `floating.aboard.exit_mode`), and the exit check ignores gravity.

*Shaped:* `crates/sa_server/src/ship/exit_aboard.rs`, `crates/sa_server/src/water_waves.rs`,
`crates/sa_client/src/detectors.rs`, `crates/sa_harness/src/lib.rs`, the `ship-exit-on-water`, `sink-through-bow-deck`,
`roof-to-deck` and `bow-climb-handover` scripts.

### G-0032
**Fix run 2: the player and water.**
Two issues, each starting from a failing script:
- [E-0007](#e-0007): players could climb falling water. Hearty wanted that removed, and enough falling water to push
  you *down*, following gravity.
- Water held back by a running player (an idea from the [X-0023](#x-0023) play-test): water should flow *past* the
  player, not stack up in front. Setting `water.flows_past`, on by default.

The rules for the run: swimming up in still water must keep working (a script proves it), every water script still
checks that nothing is made or lost, new numbers are settings with help text and a ⚠ where they can pin a player, and
the player's water contact is logged so a report would show it (`falling_water`, `water_pushed`, and "under falling
water" events).

Built and merged: 826 tests, 168 scripts. 15 water and player fingerprints changed, every one explained by the two
settings and the falling-water rule. `water.fall_push` (default 15) was a guess for Hearty's feel to settle; the
thresholds it used (a 6 px body, 11 rows, 64 px) were constants until the next run made them settings.

*Shaped:* `crates/sa_server/src/water_fall.rs`, `water.rs`, `water_tuning.rs` and `player.rs`,
`crates/sa_server/src/tuning_table/water.rs`, the `climb-falling-water`, `falling-water-pushes-down` and
`water-flows-past` scripts.

### G-0033
**Fix run 3: ships, aboard water, detectors and settings.**
Five items, in order, each green before the next:
- **A, [E-0010](#e-0010):** an automatic "inside a piece" report on a rocking deck. A false alarm, so the detector
  was fixed.
- **B, [E-0013](#e-0013):** a player standing at one end of a ship in space turned it too much. Hearty's answer was
  "hardly at all: about 5% of today's tilt", so the new setting defaults to 0.05.
- **C, [E-0008](#e-0008):** falling water didn't push down a player on a deck. The aboard rules now see falling water.
  A 3 s jump hold under a pour still climbed about 50 px; that was [E-0018](#e-0018).
- **D:** the numbers earlier fix runs had built in became settings, defaults equal to today's values so no fingerprint
  changed: `floating.aboard.player_weight_space` ⚠, `floating.aboard.exit_mode` ⚠, `water.body_px` ⚠,
  `water.held_look_px`, `water.head_look_px`, `water.flows_past_px`, `water.fall_push_swim_top` ⚠, and the detector
  limits `dev.deck_memory_ticks`, `dev.deck_sink_px` ⚠, `dev.handover_jump_px` ⚠, `dev.aboard_lost_px` and
  `dev.report_append_s` ⚠. A correctness fix that would change recorded play went behind a switch
  (`water.fall_push_swim_top`, off), so report-made replays stay exact.
- **E:** four public falling-water scripts on the `arena` and `dive-pool` scenarios, and four unit tests in
  `water_fall.rs`, so the rules can be tried without any private recording.

Built and merged: 835 tests on the branch, 177 scripts (168 old fingerprints unchanged, 9 new scripts). Scripts made
from Hearty's recordings stay private by being left out of the public copy.

*Shaped:* `crates/sa_server/src/floating/aboard_tick.rs`, `floating/tuning.rs`, `player/aboard.rs`,
`crates/sa_client/src/detectors.rs` and `flight_log.rs`, `crates/sa_settings/src/dev.rs`,
`crates/sa_server/src/tuning_table/floating.rs`, the `deck-under-waterfall`, `ship-in-space-player-weight`,
`boat-lists-under-player` and `pool-beside-waterfall-swims` scripts.

### G-0034
**Fix run 4: look and frame pacing.**
Drawing and frame timing only, so the server's physics and water rules were left alone. Measure first, then fix:
- **A, [E-0014](#e-0014):** the sea scene's fps past 144 and stutter. The fps number was a mis-measured average; the
  stutter was real.
- **B, [E-0012](#e-0012):** ground and blocks are drawn over moving water, never under it (Hearty's rule).
- **C, [E-0011](#e-0011):** gaps between water and a tilted boat. The window now draws exactly the pixels the world
  counts as the boat, and ship rooms get a dark backdrop. `look.ship_gaps` is `filled` (new) or `see_through` (the
  old look).
- **D, [E-0015](#e-0015):** the seat and rider didn't sit on a tilted ship.

For A the plan asked for numbers before and after, and said plainly that Hearty's eye decides what feels smooth: game
clock step spread 4.66 → 0.59 ms, frame p99 17.3 → 14.3 ms, and F3 now reads about 144. Logging came with it: speed
log rows, a frames line in F3 and in F9 reports, and a gameplay-log note when frames turn uneven
(`dev.uneven_frames_ms`, 8). The build also gets an 8 MB main stack on Windows, after a replay overflowed the stack.

Built: 846 tests, 168 scripts, fingerprints identical (drawing and timing only). Left at the time: the sea's physics
tick is close to one 144 Hz refresh so some judder remains, guests' windows don't know ship rooms (they stay
see-through), and fast pieces get no underlay.

*Shaped:* `crates/sa_client/src/frame_pacing.rs`, `apps/mq_client/src/frame_pacing_view.rs`,
`crates/sa_settings/src/display.rs`, `crates/sa_client/src/look/ground_first.rs`, `underlay.rs` and `attached.rs`,
`apps/mq_client/src/water_view.rs`, `particle_view.rs`, `ship_view.rs` and `speed_log.rs`.

### G-0035
**Fix run 5: sturdier bug reports.**
Bug reports are a living feature, so this run made the report pipeline harder to break and kinder to the person
filing. Reporting only: no script fingerprint changed, and older report folders still replay.
- **A crash hook that can't crash.** A panic inside a panic hook always aborts, so the hook only collects the message
  and backtrace and a short-lived helper thread writes the folder. A guard stops reports about the report; at most
  `dev.crash_report_max` (3) are written; your home folder shows as `~`.
- **No half-written reports.** A failed write is reported, a half-made folder is removed (files one by one), and a
  failed screenshot costs only the screenshot. Failures count towards the automatic-report cap.
- **Nothing private leaks.** A redaction step replaces the network address, host and path settings, and lines holding
  absolute paths, with a "removed from the bug report" comment.
- **Smaller reports.** The screenshot is halved (`dev.report_shot_width`, 1280; 0 = full size) and the flight log is
  one row a line (`dev.report_log_layout`). A folder is about 1.5–1.9 MB, down from 2–5.8.
- **Report-made scripts stay private by themselves.** `--to-script` names its source by issue id or a path from the
  project folder, never an absolute path, and adds its own script to the publish exclude list.
- **A frame-stutter detector** (detector #9, `uneven_frames`), unit-tested but not yet seen live; and the replay
  stack-overflow root fix (the `Session`'s big parts are boxed, 35 KB → about 4.5 KB).
- One new direct dependency, `image` (MIT or Apache-2.0, already built by macroquad).

Built: 876 tests, 177 scripts.

*Shaped:* `apps/mq_client/src/report_crash.rs` and `report_shot.rs`, `crates/sa_client/src/report/redact.rs`,
`crates/sa_client/src/detectors/frames.rs`, `crates/sa_client/src/flight_log.rs`,
`crates/sa_harness/src/to_script.rs` and `publish_guard.rs`, `scripts/README.md`.

### G-0036
**Fix run 6: boat and crate pictures mixed up after switching scenarios.**
A short, drawing-only run for two reports, [E-0019](#e-0019) and [E-0020](#e-0020). The first guess was the new
underlay from fix run 4. The measured cause was older: the window cached each floating piece's picture by its piece
number and version, but **piece numbers start again at 1 in every world**, so after switching scenarios, piece 1 was
drawn with the last world's piece-1 picture, stretched or shrunk to fit. The fix is a stamp (world generation,
materials version, rooms setting); any change drops every cached piece picture. Two new tests cover a new world
reusing piece numbers. The bug dated from M4 and only showed up now because Hearty switches scenarios with F1 a lot.
Fingerprints stayed identical, and the pixel-perfect shot for [E-0011](#e-0011) was byte-identical, so no sky gaps
came back. Left: a dark sliver under the keel for about a second after a sudden tip, while the water refills.

*Shaped:* `crates/sa_client/src/look/picture_stamp.rs`, `apps/mq_client/src/world_view.rs`.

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

### P-0011
**Safety guards: nothing goes to the public copy without Hearty's OK.**
Agents (AI helpers) do much of the building here, and a written rule can be misread, while a check can't. Hearty
accepted two small guards, both free to run and both easy to undo:
- **A publish guard.** A git `pre-push` hook is installed in the public copy of the project. It refuses any push
  unless an approval file exists, and an agent writes that file only after Hearty has said to publish (it records the
  date and Hearty's words). The agent tooling also blocks `git push --no-verify` and making a repository public, so the
  hook can't be skipped. The hook runs for every agent and every folder, because git runs it, not the agent.
- **A game guard.** The agent tooling blocks commands that would kill Hearty's running game or other local tools,
  except for a process the agent started itself in the same command.

Both guards fail open (if the guard script itself crashes, the command runs) and every block says how to proceed. The
agent tooling's own hook can't see a `git push` after a `cd` made in an earlier command, which is why the git hook
exists as the second layer.

*Cited in:* the `pre-push` hook the publish tool writes into the public copy. It lives in the copy's git folder, so it
isn't part of the repository's files.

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

### Q-0022
**The sky: keep patching "above the top edge", or make it real world?**
The stored world's top edge is only about 614 px above the ground, but Spike 1 flies far above it. Spike 1's M0 had
patched every system that took "above the top edge" to mean "outside the world" (particles, pieces, a sky band for
collisions), and M1 was adding more. An outside review counted the patches as open-ended and suggested the other way:
make the sky ordinary world, with empty chunks costing almost nothing. Hearty's walkthrough has building and wreckage
in orbit, which only works properly that way.
1. **Make the sky real world** (about 1–2 runs, after M1 and M2, before M3 puts loose things up high).
2. Keep patching and revisit in Spike 2.

Hearty picked **1**. It was built as part of the bridge ([G-0025](#g-0025)).

*Shaped:* `crates/sa_world/src/sky.rs`, `crates/sa_save/src/sky.rs`, `crates/sa_net/src/sky.rs`.

### Q-0023
**When a saved world can't be loaded, what should happen?**
An outside review proved with tests that a world could be lost without the player doing anything wrong: if a save
failed to load, the game started a fresh world with the same name, and four quits later the real save had rotated out
of the backups. Separately, a failed rename while saving could leave no save file at all. The bug fix was built
anyway; the question was how it should behave.
1. **Keep it for ever under a clear name** (`<name>.unloadable-<date>.sav`), never rotate it away, and if saving fails
   on quit, ask for one more Esc before closing.
2. Keep it, but quit without the extra Esc.
3. Leave it as it was (not recommended).

Hearty picked **1**.

*Shaped:* `crates/sa_save/src/unloadable.rs`, `crates/sa_client/src/session/saves.rs`,
`apps/mq_client/src/world_saves.rs`, `crates/sa_client/tests/save_protection.rs`.

### Q-0025
**Air drag: how much should the air slow the ship near the ground?**
M1's air made the tiny ship fall no faster than 600 px/s near the ground, and three Spike 0 ship scripts then failed
(`ship-lift-off` tilted 27° against a 20° limit, `crate-in-hold` leaned 0.4° where it needs 2–20°, `ship-seam` moved
short). A quarter of the air passed them all, but the ship then fell at about 1,200 px/s.
1. **Keep full air, fix the topple, then re-measure the three scripts' distances** (tilt limits stay). You judge the
   feel in the slider session, where air drag is one slider.
2. A quarter of the air.
3. No air drag near the ground.

Hearty picked **1**. The topple turned out to be a bug: crates in the hold weren't slowed with their ship (13.4° tilt
before, 0.023° after). The scripts' key timings had been made for a world with no air, so they were re-timed with
every tilt, lean and distance range unchanged.

*Shaped:* `crates/sa_server/src/physics/ring.rs`, `crates/sa_server/src/space/ship_drag_tests.rs`, the `ship-lift-off`,
`crate-in-hold` and `ship-seam` scripts.

### Q-0029
**Blocks in the sky: what holds them up?**
Once the sky is real world ([Q-0022](#q-0022)), you can build up there.
1. **Above the edge of space blocks stay where you leave them** (in orbit, like asteroids). Below it, in the air over
   the planet, the normal crumble rule applies: an unsupported shelf falls.
2. Anywhere in the sky, blocks hold themselves.

Hearty picked **1**. It is the setting `sky.blocks_hold`, so either choice stays available.

*Shaped:* `crates/sa_sim/src/support/band.rs` (the support band below the edge of space),
`crates/sa_server/src/sky.rs` and `sky_tuning.rs`, the `sky-shelf-falls` and `sky-station-holds` scripts.

### Q-0030
**Wreckage left in orbit: orbit for ever, or park?**
When something breaks off in orbit, or you leave a crate up there, what happens to it?
1. **It keeps orbiting for ever** as a real piece. Each one costs a little physics time and counts toward the
   200-piece limit (the F3 overlay shows how many). Proper "on rails" orbits for far-off things belong to Spike 2.
2. After a minute in a clean orbit it parks: frozen, and it wakes when touched.

Hearty picked **1**.

*Shaped:* `crates/sa_server/src/sky/wreck.rs`, `crates/sa_harness/src/sky_checks.rs`, the `wreck-keeps-orbiting` script.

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

### A-0018
**Spike 1: the plan's defaults now in force.**
Hearty accepted the Spike 1 plan ([P-0013](#p-0013)) and the M0 fixes ([P-0016](#p-0016)) with no comment. A plain
accept on a plan whose open choices have defaults means **the defaults stand**; one comment can change any of them.
1. **One world with a taller sky**; orbits come from going sideways fast (not a separate orbit world).
2. **Real orbit maths on our planet size**: 10–35 s a lap, tuned by feel in M1's slider session.
3. **Re-entry heat is a glow and a gauge, no damage** ([I-0078](#i-0078)); hull damage is a ⚠ option.
4. **Keep pixel water** and add levelling bodies, spring waves, currents and ship rooms (no rewrite to amounts per
   cell).
5. **Water order:** levelling and waves first, then floating and flooding.
6. **Wind is computed from the seed:** 0 network bytes, with shelter behind hills and walls.
7. **Wind moves** particles, players in the air, ships and waves; sand only near players, capped at 16 a tick.
8. **Sails work on water first** (boats with keels).
9. **Feeling the ship move when aboard: half (50%).**
10. **Ships can sink, with an F5 switch** ⚠.
11. **Pixel-aligned visuals** run as a side track.
12. **The cuts** (pumps, bursting walls, heat damage, other planets) are accepted.

Agent decisions on top: far chunks step every 4th tick by default (not asleep, so sand and water never hang in mid-air
far away); placing a block into water pushes the water aside; Spike 1's feature ids start with `S1-`.

*Shaped:* `crates/sa_server/src/space/tuning.rs`, `crates/sa_server/src/floating/tuning.rs`,
`crates/sa_net/src/floating.rs`.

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

### I-0049
**Save the F5 tuning as presets.**
The F5 debug panel changes gravity, step-up, run, jump and mining live, but everything reset on restart, and only
editing `tuning.rs` could make a feel stick. A **preset** is a small readable file, `presets/<name>.ron`, holding every
tuning number. F5 gets **Save preset…** and **Load preset**, and a scenario can name a preset. It also makes play-test
feedback exact ("preset floaty feels best" instead of numbers in chat). Presets are read leniently, so one made by an
older build with a missing field falls back to the default instead of failing. Slotted into Spike 1's M1, where the
slider session (hold height, gravity fade, thrust) is where it pays off first: `spike1-defaults.ron` and
`thick-air.ron` are the first presets.

*Shaped:* `crates/sa_client/src/presets.rs`, `crates/sa_scenarios/src/lib.rs`, `presets/`, the `preset-load` script.

### I-0050
**Planet recipe: generation numbers per planet in a data file.**
Terrain softness, hill height, cave amount, sand amount and gravity were fixed numbers in the generator. A
`PlanetRecipe` would put them in a data file the scenario or seed picks, so planets can differ: sharp rocky worlds,
smooth sandy ones. The default recipe must give today's planet exactly, and once saves exist the recipe has to be
stored in the save, not just the seed, or an un-generated area would change its look. The full recipe belongs to Spike
2 ("procedural everything"), but its first number arrived early: Spike 1's M2 needed a **sea level**
([G-0023](#g-0023)). Prior art: Minecraft's data-driven world generation (closed source, format documented) and
Starbound's readable biome files (OpenStarbound has no licence, so none of its code is used).

*Cited in:* `crates/sa_world/src/sea.rs`, `crates/sa_scenarios/src/lib.rs`, `scenarios/sea.ron`.

### I-0052
**A "report this" key: a play-test report straight from the game.**
One key (F9) while playing would save a screenshot, the seed, scenario, position, current F5 tuning, the build, and the
last stretch of inputs, with a box for the player's own words. The server is a fixed 60 Hz tick fed only by inputs, so
replaying them can reproduce the moment in a test. Risks named up front: a replay only matches while the code hasn't
changed, and a report key that writes into the developer's own folders has to be a developer option, off in the public
build. Later Hearty pushed it further, towards a rolling gameplay log (position, what the player is doing, velocity,
ship and physics state) and automatic reports when something looks wrong, so bugs in ship physics, crumbs and block
physics could be checked in depth. Prior art: in-game bug reporters in closed-source games (the idea only) and Celeste's
input-replay tools (MIT) for the replay part. The plan is [G-0026](#g-0026), and run 1 of it is built.

*Cited in:* `crates/sa_client/src/flight_log.rs`, `crates/sa_settings/src/dev.rs`.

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

### I-0078
**Re-entry heat: hulls glow and shed pixels.**
Speed through air makes heat on the **leading face** of a body. Each material gets a heat limit; pixels glow as they
warm, and past the limit they **ablate**: they leave the hull as hot particles (the particle system already carries
any pixel byte). A heat shield is simply a material with a high limit. It gives orbit a cost and a skill: come in
shallow and slow, or burn. Spike 1 builds the first step: a heat number per ship on the server (rising with √air
density × speed³ above a threshold speed, and cooling by itself), drawn as a glow and a heat gauge, with **no
damage**. Hull damage and shedding pixels stay behind a ⚠ setting, to be decided after a play-test. Scorch marks
(the leading hull darkens, cosmetic only) were suggested as a safe middle step. Prior art to look at: Kerbal Space
Program, Spaceflight Simulator and Juno: New Origins.

*Shaped:* `crates/sa_server/src/space/heat.rs`, the `reentry-glow` script.

### I-0093
**A stylised planet picture for the view from orbit.**
Hearty's brief: from orbit you see a stylised level-of-detail picture of the planet below you, "think starbound orbit
with the planet below", zoomed in so only part of the planet is in view and curving away at the bottom of the screen.
The same kind of picture would serve system travel. It is **made from the planet itself** (its materials and terrain,
and what's been dug or built), not a fixed sprite, and that generator is later work. So Spike 1's M1 draws a
**placeholder**: a plain green disc with a rim and turning marks, below the edge of space, in its own file so the real
picture can replace it. Open questions: a smooth painted look or chunky pixels at a coarser scale, and whether a huge
crater should show from orbit.

*Cited in:* `apps/mq_client/src/planet_view.rs`, `crates/sa_client/src/orbit_view.rs`.

---

## Research

### R-0007
**Prior art for water: how pixel games do it, and three costed options.**
Written when Hearty worried that water was "a risk if done poorly": at the time the player didn't move water at all, and
a pool simply went flat. What other games do:
- **Noita** (closed source) keeps one material per pixel with no velocity in the grid. Its trick is that pixels pushed
  out by a jumping player or a falling body become short-lived **particles** with velocity, which rejoin the grid on
  landing. That is where the splashes come from.
- **Terraria** (closed) stores an amount per tile and loses or duplicates water; its server can fall into a
  force-settle-and-resend "panic mode" when too much water moves. A warning for the network design.
- **The Powder Toy** (GPL-3.0) has per-particle velocity and a coarse air map, and levels U-bends by an optional
  flood-fill "teleport". **Sandspiel** (MIT) gives water a cheap "direction" that spreads between neighbours.
  **jgallant's liquid simulator** (MIT) and **Oxygen Not Included** (closed) store amounts and get pressure from slight
  compression, at the price of speed limits and water that never quite sleeps.
- Others: Dwarf Fortress pressure, Tom Forsyth's cellular-automata article (damping is essential), virtual pipes,
  Floating Sandbox's flooding. Rust references: `bevy_falling_sand` (MIT/Apache-2.0) and `FallingSandEngine`
  (BSD-3-Clause).

Nobody ships full per-pixel velocity in a huge, persistent, multiplayer pixel world. The lively games keep the grid
simple and add motion on the side. Three options followed:
- **A:** tune the pixel rules (gravity-linked falling, the player pushing water, a bounded U-bend flood fill, wet sand).
- **B (recommended):** A, plus **splash particles** and a **current map**, one small velocity per 8 × 8 block (128 B
  per wet chunk), damped every tick.
- **C:** rewrite water as amounts and flux per cell (real pressure, pumps, flooding), 1–2 months and a lot of
  tuning risk.

Spike 0's water-lite ([G-0014](#g-0014)) took the first steps of A and B; Spike 1's M2 built the current map
([G-0023](#g-0023)). Moving water must stay exact (no Terraria-style duplication), still water must cost nothing, and
sends should be deltas, never a full resend.

*Licences:* code may be borrowed, with credit, from Sandspiel, jgallant, `bevy_falling_sand` and `FallingSandEngine`.
The Powder Toy is GPL-3.0, which is compatible with Stars Above's GPL-3.0-or-later in principle; check the exact terms
before copying anything. Noita, Terraria and Oxygen Not Included are behaviour only.

*Cited in:* `crates/sa_sim/src/water/currents.rs` and `falling.rs`.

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

### R-0010
**Prior art for Spike 1: space flight, full water, wind and deeper physics.**
The research behind [P-0013](#p-0013); it extends [R-0007](#r-0007) and [R-0008](#r-0008). Its short answers:
- **Space:** make the sky taller, not a new place. Gravity holds to a height, then fades; orbits come from the wrapping
  strip being a ring (its width is the circumference, radius about 1,304 px). Games compared: Terraria (space is the
  top of one world), Starbound (a separate ship world and a teleport), Kerbal Space Program (patched conics, a finite
  atmosphere, far craft "on rails") and Space Engineers (gravity constant in a band, then fading). A throwaway probe
  gave laps of 10–35 s and showed that adding the sideways push as a plain force drifts (the lowest point sank 160 px in
  two minutes), while keeping each body's sideways speed consistent with its height held a ten-minute orbit closed.
  Rust orbit crates were checked and **none is used**: `keplerian_sim` (GPL-3.0-or-later) and `falak`
  (GPL-3.0-only) are compatible but too much, `keplerian` is AGPL-3.0-only (avoid), and `ricemath-orbit` and `satkit`
  (MIT/Apache-2.0) are too young or too heavy.
- **Water:** keep pixels, add four things beside them: **bodies that level** (Factorio's lesson of treating a
  connected body as one thing with a level), **spring waves** on surfaces (Michael Hoffman's article), R-0007's
  **current map**, and **rooms and holes inside ships** (Barotrauma's model, ideas only, as its source is under a
  source-available licence). Rejected for now: an amount-per-cell rewrite (virtual pipes, as in Timberborn) and
  particle fluids such as Dimforge's Salva (Apache-2.0), because our seas hold far more pixels than particles can
  handle. Floating Sandbox (CC BY-NC-ND 4.0) is ideas only.
- **Wind:** computed from the seed and the clock, with shelter behind hills, so it costs no network bytes. A fluid grid
  (Jos Stam's stable fluids; the patent has expired) is the later upgrade. Wind-blown sand is capped, because
  sandstorm-class churn is already near the byte budget.
- **Deeper physics:** buoyancy (Archimedes from the water beside a body), ship rooms, walking in a ship's own frame
  (Godot's moving-platform choices) and Rapier joints for wheels are cheap. Explosions are a stretch goal. Heat and
  fire are not cheap, so heat stays a number on the ship.

Each system came with a "test first" step, and the sections it shaped are [G-0022](#g-0022), [G-0023](#g-0023) and
[G-0024](#g-0024). Closed-source games were studied for ideas only.

*Cited in:* `crates/sa_server/src/space.rs` and `space/ring.rs` (with its tests), `crates/sa_sim/src/water/springs.rs`.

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

### X-0023
**Spike 1 M0 play-test: water-safe building, a real simulation zone, smoother sand falls.**
The groundwork milestone ([G-0020](#g-0020)) handed over for play-testing. Most of it is invisible (the game now
proves every tick that no pixel is made or lost), so the try-it steps covered the three things you can see:
- **Placing a block in water pushes the water aside** (or refuses to place it, a setting). It never deletes water any
  more, and the water total is checked every tick in tests.
- **F3 shows the simulation zone** (how many chunks run at full speed, how many far ones wait) and how many chunk
  pictures were rebuilt this frame. In the `sandstorm` scenario the first second of the big sand fall should feel
  smoother: its worst frame went from 11.3 to 8.4 ms ([I-0074](#i-0074)).
- **The step button** (F5 → pause simulation, then one tick at a time) was an optional check.

The new settings, with their defaults: placing a block into water (push aside), far chunks (every 4th tick; ⚠ "asleep"
lets sand hang until you come back), simulation zone size (4 tiles, now real: [I-0075](#i-0075)), chunk pictures per
frame (32; ⚠ low values make far chunks lag a moment), and a made-or-lost warning (off).

Hearty's feedback, filed as ideas rather than built here: falling crumbs shouldn't hold a player up (you should fall
straight through them); water held back by a running player should "flow past" (built in fix run 2,
[G-0032](#g-0032)); and pieces, crumbs and ships should hit sand and water harder, by size and speed (big splashes,
slams that displace sand). The ship-on-water floor bug ([N-0031](#n-0031)) was filed too, first in line for the
report key's gameplay log ([G-0026](#g-0026)).

*Cited in:* `scripts/water-flows-past.ron`.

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

## Inbox drops

### N-0031
**Ship physics bug in water: the player can fall under the floor.**
A raw bug report from Hearty, written during real play: when a physics ship is floating on water and the player is on
it, either sitting on the seat (right after getting off) or standing on the ship directly, the player can glitch and
fall under the floor. It was triaged into a bug idea, to be looked at after the report key ([I-0052](#i-0052)) so the
report tooling could catch it. That is why the report-key plan ([G-0026](#g-0026)) has a detector for "fell through a
deck": the player was aboard a ship recently, and their feet are now inside its outline or below its keel. The plan's
first probe script puts a player in a floating boat, gets in and out while it bobs, and stands on the deck.

*Cited in:* `crates/sa_client/src/detectors.rs` and `recorder.rs`, `scripts/README.md`.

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

---

## Issues

Each issue below is a bug found in play-testing or by the game's own tools. The notes follow one pattern: what
happened, the cause that was found, the fix, and a one-line check. Most were fixed in the fix runs
([G-0031](#g-0031) to [G-0036](#g-0036)). Some scripts made from play recordings stay private; the recordings
themselves are never published.

### E-0001
**Getting out of the floating boat's seat threw the player about 3,700 px.**
Found by an agent's probe of the ship-on-water report ([N-0031](#n-0031)). On the `float-boat` scenario, a player who
walked into the cabin and sat down kept a place in the ship's own frame, while the seat wrote world pixels. On *E* out,
those world pixels were read as ship-frame numbers, and the player was thrown about 3,700 px across the planet at up to
−13,900 px/s. The fix (fix run 1): sitting down moves you onto the planet first, and getting out of a seat whose room
opens to the outside stands you up at the seat, still aboard (a closed cockpit still puts you beside the ship). The
`ship-exit-on-water` script now passes: moved 0.4 px, no detector events. Check: on `float-boat`, walk into the cabin,
press E to sit and E again, and you stand next to the seat on the boat.

*Shaped:* `crates/sa_server/src/ship/exit_aboard.rs` and `ship.rs`, `crates/sa_client/src/flight_log.rs`, the
`ship-exit-on-water` script.

### E-0002
**The player sank through the deck over the boat's bow hold.**
The closest match to Hearty's "fall under the floor" report ([N-0031](#n-0031)). Dropping about 32 px onto the deck over
the bow hold, the player was never taken aboard ("no free spot", for 20 ticks) while their feet sank through the plank
and below the keel into the water. The cause: water currents drifted every wet player, including ones standing aboard
whose position is in the ship's own frame, and the drift wrapped x by the planet's width, so the player's box left the
deck. The fix (fix run 1): only players on the planet drift; the water moves the ship and you go with it. A new
detector (#8, "lost aboard") flags a player who is "aboard" but far outside their ship's picture. Check: on
`float-boat`, drop or jump onto the deck at the bow end and stand there a few seconds.

*Shaped:* `crates/sa_server/src/water_waves.rs`, `crates/sa_client/src/detectors.rs`, the `sink-through-bow-deck`
script.

### E-0003
**Stepping from the cabin roof to the deck threw the player 65 px up.**
Found by a throwaway probe. Walking off the boat's cabin roof onto the deck, the "walked off a ship" handover threw the
player about 65 px up before they fell back aboard. It had the same cause as [E-0002](#e-0002) (water drift while
aboard), so the same fix cured it; the detectors now also check walking-on and walking-off handovers instead of
excusing them. Check: stand on the cabin roof and walk off its left edge: you drop onto the deck with no jump.

*Shaped:* `crates/sa_server/src/water_waves.rs`, `crates/sa_client/src/detectors.rs`, the `roof-to-deck` script.

### E-0004
**The detectors missed the seat-exit fling, and false-alarmed on 1 px push-outs.**
Two faults in the glitch detectors from the report-key work ([G-0026](#g-0026)). They *missed* the fling of
[E-0001](#e-0001): a ship exit counts as a handover, which the position-jump check excuses, and the next ticks are
aboard, which are excused too. And they *false-alarmed* in `sky-try-it`, where a tipping shelf pushes the player out by
exactly 1 px for three ticks running and each push-out counted towards "inside a piece". The fix (fix run 1): three new
detectors, each a ⚠-labelled setting under Developer: **too fast** (5,000 px/s while not riding), **getting out lands
too far** (64 px from the seat) and **lost aboard**; and push-outs of 2 px or less no longer count. `sky-try-it` went
from 1 event to 0, and no other script started raising events.

*Shaped:* `crates/sa_client/src/detectors.rs`, `crates/sa_settings/src/dev.rs`, `apps/mq_client/src/dev_settings.rs`,
the `ship-exit-on-water` and `sky-try-it` scripts.

### E-0005
**The first automatic report: a 2 px boarding lift counted as a jump.**
The first real report the game wrote by itself, from Hearty's play on `float-boat`: "a walking-aboard handover moved
the player 2.0 px (more than 2 px)". It was not a real jump. Climbing onto the bow lifts you exactly 2 px by design,
and float rounding made it count as "more than 2". The fix (fix run 1): the detector needs 0.01 px more before it
counts; the game itself is unchanged. The recording, replayed exactly as a script (`bow-climb-handover`), now raises
no event. Check: swim to the bow of `float-boat` and climb onto the deck: no "Auto-report saved" message.

*Shaped:* `crates/sa_client/src/detectors.rs`, `crates/sa_client/src/flight_log.rs`.

### E-0007
**Players could climb falling water.**
From Hearty's F9 report in the `sea` scenario: "currently, players can climb falling water, this is to be removed as
its not a mechanic we want", and enough falling water should push you *down*, following gravity. The cause: any water
beside you counted as a body of water, so a thin stream pouring past made you "swimming", and holding jump swam you up
it. The fix (fix run 2): water beside you counts only if it is held up and wide (a pool, not a stream), and falling
water on your head and sides carries you down. The strength is `water.fall_push` (default 15; 0 = off; ⚠ high values
can pin you under a waterfall). Swimming up in a still pool still works (`swim-up` passes). Check: dig a shaft under
the `sea`, so water pours down it, jump in and hold jump: you are pushed down into the pool, not up.

*Shaped:* `crates/sa_server/src/water_fall.rs`, `water.rs`, `water_tuning.rs`, `player.rs` and `lib.rs`, the
`climb-falling-water` and `falling-water-pushes-down` scripts.

### E-0008
**Falling water didn't push down a player on a ship's deck.**
Found by an automated read-only code review of the [E-0007](#e-0007) fix, not yet reproduced when written. The fix
applied only on the planet: a player *aboard* a ship read the world's water without its fall counters, so they could
still swim up a stream onto a deck. The fix (fix run 3): the water rules aboard now see the fall counters and the
pieces, and the falling-water push runs aboard too. `deck-under-waterfall`: a 27 px peak, down from 88.5. A longer jump
hold still climbed about 50 px, because a body aboard didn't push water aside yet ([E-0018](#e-0018)). Check: pour
water onto yourself on the boat's deck and hold jump: one hop at most.

*Shaped:* `crates/sa_server/src/player/aboard.rs`, `floating/aboard_tick.rs`, `lib.rs` and `report_view.rs`, the
`deck-under-waterfall` script.

### E-0010
**An automatic "inside a piece" report on a rocking deck: a false alarm.**
The game wrote this report itself, three times in one `float-boat` session: the player's box was "inside a piece" for 3
ticks while aboard. Replaying it showed no real sink. A loose stone that had broken off the hull rested against the
player on the rocking deck and overlapped only the outer 1 px ring of their box, which is normal contact. The fix (fix
run 3): aboard a ship, a piece counts as inside the player only when it is deeper than 2 px (`dev.push_out_px`); a real
sink of 3 px or more still reports, and on the planet any overlap still counts. The flight log now records how deep
each overlap is. Check: rock the boat with loose debris on its deck and stand against it: no auto-report.

*Shaped:* `crates/sa_client/src/detectors.rs` and `flight_log.rs`, `crates/sa_harness/src/lib.rs` (the `PieceDepthPeak`
check), the `debris-on-deck` script.

### E-0011
**Pixel-perfect look: sky-coloured gaps between water and the boat.**
Hearty's F9 report on `float-boat`: "visual issues in pixel perfect: gaps with water, objects on rotated ships". One
bug per issue, so the second half became [E-0015](#e-0015). The cause was drawing: the world pushes water out of every
pixel a boat covers and out of its rooms, but the picture never covered exactly those pixels, so sky showed through as
bands and slivers. The fix (fix run 4): under each slowly moving floating piece the window draws exactly the pixels the
world counts as that piece (the *underlay*), and a ship's rooms get a dark backdrop. The new look has dark holds and
cabin instead of see-through ones; `look.ship_gaps` = `see_through` brings the old look back. Left at the time: guests'
windows don't know ship rooms, and fast-moving pieces get no underlay. Check: on `float-boat` with the Pixel-perfect
preset (F7), tip the boat: holds stay dark, never sky.

*Shaped:* `crates/sa_client/src/look/underlay.rs`, `apps/mq_client/src/world_view.rs` and `look_view.rs`,
`crates/sa_client/src/session/ships.rs`, `crates/sa_settings/src/display.rs` (`look.ship_gaps`).

### E-0012
**Low waves and splashes were drawn over ground pixels.**
Hearty's F9 report at the shoreline: low splashing water and waves "can hide ground pixels as it waves past, blocks
should take priority". It was a drawing bug, not physics: no water cells were found inside ground. Waves, troughs and
splash drops were drawn without looking at the cell under them, and after ships. The fix (fix run 4): crests are drawn
only over air, troughs only over water, drops never over solid cells, and moving water is drawn before pieces, ships
and players. Check: splash at the shoreline and beside the boat: no blue on grey stone or over the hull's planks.

*Shaped:* `crates/sa_client/src/look/ground_first.rs`, `apps/mq_client/src/water_view.rs`, `particle_view.rs` and
`main.rs`.

### E-0013
**A player standing on a ship in space tilted it too much.**
Hearty's F9 report: "the ship should hardly rotate at all for weight difference, only in space". With the player
standing at one end, the boat in space tilted about 15°. Hearty's answer to the question was about 5% of that tilt.
The fix (fix run 3): above the top of the atmosphere, the player's weight turns the ship at 5% of before
(`floating.aboard.player_weight_space`, default 0.05; 0 = none, 1 = as before; ⚠). On water and on the ground nothing
changed, so a boat still lists under you. On Hearty's recording the tilt went from −14.2° to −0.7°. Check: fly the boat
into space and stand at one end: it hardly turns; land on water and it still lists.

*Shaped:* `crates/sa_server/src/floating/aboard_tick.rs` and `floating/tuning.rs`,
`crates/sa_server/src/tuning_table/floating.rs`, the `ship-in-space-player-weight` and `boat-lists-under-player`
scripts.

### E-0014
**The sea: fps readings past 144 and stuttering frames.**
Hearty's F9 report in `sea`, on a 144 Hz screen: the fps "skyrockets past 144" and frames go choppy, only while
physics runs. Two causes were found. The fps jump was mostly the F3 counter: an average of 1 ÷ each frame's time read
369 (up to 864) while the real rate stayed at 142–144 with V-sync on. The choppiness was real: frames that ran a
physics tick took about 8.7 ms and the others about 0.3 ms, and the game clock moved by those uneven steps. The fix
(fix run 4): an even game clock (`display.smooth_frames`), an honest F3 fps with a frames line, an optional frame cap
(`display.max_fps`, 0 = off), and chunk-picture rebuilds spread to the frames between ticks
(`display.spread_pictures`). Measured: the game clock's step spread fell from 4.66 to 0.59 ms. Only partly fixed: the
sea's physics tick is close to one 144 Hz refresh, so some judder remains, and Hearty's eye decides what feels
smooth. Fix run 5 added a detector for frames that stay uneven.

*Shaped:* `crates/sa_client/src/frame_pacing.rs`, `apps/mq_client/src/frame_pacing_view.rs`, `main.rs`,
`speed_log.rs` and `agent.rs`, `crates/sa_settings/src/display.rs`, `crates/sa_client/src/detectors/frames.rs`.

### E-0015
**Pixel-perfect look: the seat didn't sit on a tilted ship.**
The second half of Hearty's report in [E-0011](#e-0011), "objects on rotated ships". The seat was a cushion at hip
height that hung about 5 px above the deck in every look, and it was drawn smooth while the pixel looks draw the hull
on a pixel grid. The fix (fix run 4): the seat gets a post down to the deck, and in the pixel looks the seat and the
seated player are drawn on the hull's own grid, turning and snapping with it. Check: board the boat in each F7 look
and tilt it: the seat and the seated player stay on the deck.

*Shaped:* `crates/sa_client/src/look/attached.rs`, `apps/mq_client/src/ship_view.rs`.

### E-0018
**Aboard a ship the player's body didn't push water aside.**
Found by fix run 3 while fixing [E-0008](#e-0008). On land the player's body pushes water out of its space; aboard a
ship it didn't, so a steady pour onto a player on a deck still let a long jump hold climb about 50 px. The fix (built
with the flooding run of Spike 1's M3, [G-0024](#g-0024)): a player aboard now pushes the world's water out of their
space as on land (`floating.aboard.push_water`, on). Holding jump for 5 s under a pour: a peak of 25.3 px, against 40.1
without the push. Check: on the boat deck under a pour, hold jump for 5 s and you stay about one jump high.

*Shaped:* `crates/sa_server/src/floating/aboard_tick.rs` and `floating/tuning.rs`, `player/aboard.rs`,
`crates/sa_server/src/tuning_table/floating.rs`, the `deck-under-waterfall-long` script.

### E-0019
**The boat's edges drawn in a different texture.**
Hearty's F9 report in the pixel-perfect look: "ship texturing issue with pixel perfect". Strips along the boat's sides
and bottom showed a fine texture that didn't match the hull's block texture. The first guess was fix run 4's new
underlay ([E-0011](#e-0011)); the real cause was older. The window kept each floating piece's picture by piece number,
and **piece numbers start again at 1 in every world**. After Hearty played `float-lab` and then switched to
`float-boat`, the boat was drawn with `float-lab`'s crate picture stretched to the boat's size, and the "edge strips"
were the real boat showing through the crate's see-through corners. The fix (fix run 6): every cached piece picture is
dropped when a new world loads. The bug dated from M4 and only showed because scenarios get switched often. Check: play
`float-lab`, then load `float-boat` with F1: a normal boat with dark holds.

*Shaped:* `crates/sa_client/src/look/picture_stamp.rs`, `apps/mq_client/src/world_view.rs`.

### E-0020
**A small floating crate drawn as a shrunken boat.**
Hearty's F9 report in `float-lab`: a tipped 2 × 2 wooden frame drawn with a black whole-pixel staircase behind it.
Hearty noted that restarting fixed it, which pointed at switching scenarios without restarting. It was
[E-0019](#e-0019) the other way round: after `float-boat`, `float-lab`'s crate (piece 1) was drawn as the tipped boat
shrunk to 16 × 16, and the air pocket round the real crate showed as the black staircase. The same fix (fix run 6)
covers it. Check: play `float-boat`, then load `float-lab` with F1: the crate floats as a crate.

*Shaped:* `crates/sa_client/src/look/picture_stamp.rs`.

### E-0042 (example id)
Not a real note. Comments and tests use it as a sample issue number, for example for a report folder renamed
`E-0042-files/` (`crates/sa_client/src/replay.rs` and `report.rs`, `crates/sa_harness/src/to_script.rs`).

### E-0099 (example id)
Not a real note. A test in `crates/sa_harness/src/to_script.rs` uses it as a sample issue number for a report folder
outside the project.
