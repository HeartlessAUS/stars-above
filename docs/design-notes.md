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
  S3 --> W["M4: wind and weather (first slices merged)"]
```

**M3 is built.** Beside its first pieces (floating, flooding, walking aboard) the play-tests added one kind of body
([G-0045](#g-0045)), room cargo ([G-0056](#g-0056)), the ship tests ([I-0161](#i-0161), with their rules in
[G-0058](#g-0058)) and gravity everywhere ([G-0049](#g-0049)). All of it is merged; a few checks by hand (click-throughs of
the F5 groups) were still to do when the notes were last updated. **M4 (wind and weather) is partly merged.** A wind field
that every window works out for itself from the planet's seed and the tick; six weathers (calm, breezy, windy, drizzle,
storm, heavy storm) that take longer to change the bigger the change is; what the wind pushes (loose pieces, rafts, boats
and ships, players in the air, flying pixels); grass, rain and storm skies drawn by each window; and rain that lands on
ships. The rest of M4 is not built yet.

Play-testing with the report key then turned up bugs. Each became an **issue** (an `E` note), whether Hearty reported
it with the F9 key, a glitch detector caught it, or an agent found it. Issues were fixed in numbered **fix runs**
([G-0031](#g-0031) to [G-0036](#g-0036)): every bug starts as a script that fails, then gets its fix, then a one-line
check Hearty can try. Two tools for choosing how the game looks and which scenario to load were built beside them
([G-0028](#g-0028), [G-0029](#g-0029)). Fix runs 7 to 10 carried on the same way (boarding a ship through a hole,
water pillars, stutter, right click: [G-0043](#g-0043)), and fix runs 11 to 19 after them (lost aboard a sunk boat, crumbs
on decks, rafts and saves, rooms meeting the world: [G-0050](#g-0050), [G-0054](#g-0054), [G-0055](#g-0055),
[G-0057](#g-0057)). Two bigger pieces of work came out of the same play-testing: the simulation
thread, so a slow world tick can't delay a frame ([G-0037](#g-0037)), and background walls, a second layer behind the
world ([G-0039](#g-0039)).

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
| [G-0037](#g-0037) | plan | the simulation thread: the world ticks on its own thread so a slow tick never delays a frame |
| [G-0039](#g-0039) | plan | background walls: a per-pixel layer behind the world, mined with right click, mining crumbs |
| [G-0043](#g-0043) | plan | fix run 10b: right click in the sky, the uneven-frames rule, agent windows behind, a rebuilt space test |
| [G-0045](#g-0045) | plan | one kind of body: rooms, walking aboard and digging decided by what a body is, not a ship label (all five slices built) |
| [G-0049](#g-0049) | plan | gravity everywhere: waves, splashes, ship drag and detectors follow the live gravity; one `gravity_here` function (built) |
| [G-0050](#g-0050) | plan | fix run 11: lost aboard a sunk boat, a water tower by a tilted deck, spin alarms, awash counts as sunk (merged) |
| [G-0054](#g-0054) | plan | fix run 15: crumbs on a deck, air round a swimmer, the rumble's reach, water round players |
| [G-0055](#g-0055) | plan | fix run 16: swimming up from the seabed, saves keep loose pieces, a slow settle tick, rafts that fell apart |
| [G-0056](#g-0056) | plan | room cargo: sand and crumbs fall into a ship's rooms, weigh it down, pour out when tipped, show in every window |
| [G-0057](#g-0057) | plan | fix run 17: rooms meet the world (hatches, drains, crates, bodies in room water, falling water) |
| [G-0058](#g-0058) | plan | ship tests run 2: bodies plough through grains, knock debris loose, meet water by its mass, feel thrust |
| [V-0006](#v-0006) | review | the F5 panel clicked in a real window: four fixes |
| [V-0007](#v-0007) | review | water-lite review: ten findings, mostly cost, all fixed |
| [V-0010](#v-0010) | review | M4 scale review: twenty findings about falling pieces, all fixed |
| [V-0012](#v-0012) | review | Spike 1 readiness: 22 places Spike 0's code would trip Spike 1 up |
| [V-0022](#v-0022) | review | plan check: the ship-test and wind plans against today's code |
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
| [Q-0027](#q-0027) | question | what "ships can sink: off" means: a holed ship floods but never goes over 90% under |
| [Q-0028](#q-0028) | question | the tiny Spike 0 ship is too heavy to float: keep it honest, it sinks |
| [Q-0029](#q-0029) | question | what holds blocks up in the sky |
| [Q-0030](#q-0030) | question | wreckage left in orbit keeps orbiting |
| [Q-0032](#q-0032) | question | a separate budget so floating and orbiting pieces can't block collapses |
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
| [I-0070](#i-0070) | idea | agent windows open behind your work |
| [I-0074](#i-0074) | idea | a budget for chunk picture rebuilds per frame |
| [I-0075](#i-0075) | idea | the simulation zone: full speed near players, slower far away |
| [I-0078](#i-0078) | idea | re-entry heat: hulls glow, and later shed pixels |
| [I-0088](#i-0088) | idea | on-rails orbits: things in orbit cost nothing until you come near (not built yet) |
| [I-0093](#i-0093) | idea | a stylised planet picture for the view from orbit |
| [I-0104](#i-0104) | idea | driftmail: pieces lost to space are written to an `outbox/` folder, not just frozen |
| [I-0112](#i-0112) | idea | the scenario menu: categories, search, recent and favourites |
| [I-0116](#i-0116) | idea | driftwood waterlogs: floating debris slowly sinks (not built yet) |
| [I-0121](#i-0121) | idea | three ways to fly in space: real orbit, hover, level hold |
| [I-0135](#i-0135) | idea | water flows past a walking player instead of being held back |
| [I-0137](#i-0137) | idea | a taller atmosphere: the heights × 2.5 |
| [I-0138](#i-0138) | idea | weak landing helpers near the ground, off by default |
| [I-0139](#i-0139) | idea | zoom that glides, with the wheel as an offset on the height rule |
| [I-0140](#i-0140) | idea | the visual test bench: pixel styles and rotation side by side (F5 Look tab) |
| [I-0144](#i-0144) | idea | fix-run feel numbers turned into settings |
| [I-0146](#i-0146) | idea | public falling-water scripts that need no private save |
| [I-0150](#i-0150) | idea | player-made wind (fans, turbines, tunnels): not built, shapes the wind design |
| [I-0153](#i-0153) | idea | threads: the world ticks on its own thread; async isn't needed |
| [I-0154](#i-0154) | idea | one kind of body: what a piece can do comes from its shape, not a ship label (built) |
| [I-0155](#i-0155) | idea | mining crumbs: every mined pixel drops one; a block's worth near you is collected |
| [I-0157](#i-0157) | idea | a starter ship and ship foundations before star systems (not built) |
| [I-0161](#i-0161) | idea | ship tests: ships against falling water, flooded flight, grains and debris (built) |
| [I-0162](#i-0162) | idea | crumbs rumble sideways while you mine so a cut visibly opens |
| [I-0167](#i-0167) | idea | the Dumby test bot's "water top uneven" rule follows gravity |
| [R-0007](#r-0007) | research | how pixel games do water, and three costed options |
| [R-0008](#r-0008) | research | how other games handle support, break-off bodies and pixel particles |
| [R-0010](#r-0010) | research | Spike 1 prior art: orbits, water, wind and deeper physics |
| [X-0017](#x-0017) | delivery | water-lite play-test, and the exit-jump feedback |
| [X-0023](#x-0023) | delivery | Spike 1 M0 play-test: water-safe building, a real simulation zone, smoother sand falls |
| [T-0006](#t-0006) | troubleshooting | why the game reads `.git` itself instead of running git |
| [T-0008](#t-0008) | troubleshooting | why `run.cmd` calls cargo by its full path |
| [T-0014](#t-0014) | troubleshooting | why some test scripts replay a report's inputs, and other traps in the test harness |
| [N-0031](#n-0031) | inbox drop | a ship on water can drop the player through its floor |
| [N-0036](#n-0036) | inbox drop | "bug reporting is a living feature": new features log themselves and get a detector |
| [N-0052](#n-0052) | inbox drop | a bunch of new test scenarios for ships (it became I-0161) |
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
| [E-0016](#e-0016) | issue | the sea's physics tick took 5–11 ms: too slow for smooth 144 Hz |
| [E-0018](#e-0018) | issue | aboard a ship the player's body didn't push water aside |
| [E-0019](#e-0019) | issue | the boat's edges drawn in a different texture |
| [E-0020](#e-0020) | issue | a small floating crate drawn as a shrunken boat |
| [E-0021](#e-0021) | issue | a dark sliver under a boat for about a second after a sudden move |
| [E-0022](#e-0022) | issue | getting out of the seat with water in the cabin put the player inside a piece |
| [E-0023](#e-0023) | issue | a guest joining while the boat dropped never matched the host (a check problem, not a join bug) |
| [E-0025](#e-0025) | issue | driftmail on/off logged every frame flooded the gameplay log |
| [E-0026](#e-0026) | issue | the harbour never fell fully asleep |
| [E-0028](#e-0028) | issue | an automatic "fell through the deck" report that was a false alarm |
| [E-0029](#e-0029) | issue | a ship landed in sand drew a black shape beside its cabin |
| [E-0030](#e-0030) | issue | getting out of a ship in sand put the player 237 px away |
| [E-0032](#e-0032) | issue | you couldn't enter a ship through a hole from below |
| [E-0033](#e-0033) | issue | debris flung into space vanished with no word (driftmail) |
| [E-0034](#e-0034) | issue | water climbed floating pieces; a deck never stayed clear |
| [E-0035](#e-0035) | issue | water beside a heap of rubble kept fidgeting (the heap part fixed; a moored boat's loop remains) |
| [E-0037](#e-0037) | issue | standing on crumbs under water popped the player up |
| [E-0038](#e-0038) | issue | the stutter detector read a clock that alternates on steady frames |
| [E-0039](#e-0039) | issue | float-boat: 7 ms of window work on tick frames (the underlay picture remade) |
| [E-0040](#e-0040) | issue | the yellow status line drawn with most letters missing |
| [E-0041](#e-0041) | issue | water pushed aside by a resting hull went up through it onto the deck |
| [E-0043](#e-0043) | issue | the F5 tick boxes were only light or dark |
| [E-0044](#e-0044) | issue | thin seam lines in the sky when zoomed out |
| [E-0045](#e-0045) | issue | shallow water inside a ship: no jump back |
| [E-0046](#e-0046) | issue | walking-aboard handovers of 2.3–2.5 px counted as jumps |
| [E-0047](#e-0047) | issue | a tall spout of water beside a tipping boat |
| [E-0048](#e-0048) | issue | uneven frames in the harbour: a false alarm and slow ship-picture turning |
| [E-0049](#e-0049) | issue | water was blocked by a standing player instead of flowing round |
| [E-0050](#e-0050) | issue | splashes threw single drips very high |
| [E-0051](#e-0051) | issue | a sunk ship and a swimmer raised water pillars above the sea |
| [E-0052](#e-0052) | issue | a 2.5 px handover report (a duplicate of E-0046) |
| [E-0053](#e-0053) | issue | a block of water drawn under a boat flown out of the sea |
| [E-0054](#e-0054) | issue | the build stamp was stale: reports named the wrong commit |
| [E-0055](#e-0055) | issue | uneven frames in float-boat (handled with E-0048) |
| [E-0056](#e-0056) | issue | the harbour boat's dark backdrop stuck up above the hull |
| [E-0057](#e-0057) | issue | a floating crate rose on a growing tower of water |
| [E-0058](#e-0058) | issue | a floating block spun for ever |
| [E-0059](#e-0059) | issue | a cabin with its walls dug away still drew its dark room |
| [E-0060](#e-0060) | issue | uneven frames in the harbour while a ship floods (a duplicate of E-0048) |
| [E-0061](#e-0061) | issue | a quick right click placed water in the sky |
| [E-0062](#e-0062) | issue | flying into space: slow support ticks and window work |
| [E-0063](#e-0063) | issue | uneven frames in the harbour while digging (a duplicate of E-0048) |
| [E-0064](#e-0064) | issue | uneven frames with a sunk ship (a duplicate of E-0048) |
| [E-0065](#e-0065) | issue | more water pillars from a sinking ship and player movement (a duplicate of E-0051) |
| [E-0067](#e-0067) | issue | ships ignored the gravity setting: bob, drag and slosh now follow it |
| [E-0068](#e-0068) | issue | "gravity heavily underused": a second report (a duplicate of E-0067) |
| [E-0069](#e-0069) | issue | an F9 report "reports may be broken": the game ran from an agent's copy of the project |
| [E-0070](#e-0070) | issue | a "floating piece keeps turning" alarm that was a fair tumble |
| [E-0071](#e-0071) | issue | the same spin alarm again (a duplicate of E-0070) |
| [E-0072](#e-0072) | issue | fell through the floor: still treated as aboard a sunk boat far away |
| [E-0073](#e-0073) | issue | agent scripts ended with "os error 3" when saving their report |
| [E-0076](#e-0076) | issue | on the Moon a boat bobbed once and stopped (its bob is still short) |
| [E-0077](#e-0077) | issue | loading a preset before the first tick broke 13 slabs off a test world |
| [E-0079](#e-0079) | issue | a save forgot which pieces the scenario had dropped (rafts became "debris") |
| [E-0080](#e-0080) | issue | one tick took 33–37 ms when a raft settled with water in its rooms |
| [E-0081](#e-0081) | issue | crumbs couldn't enter a ship's rooms (it led to room cargo) |
| [E-0082](#e-0082) | issue | the crumb rumble moved crumbs far from the mining point |
| [E-0083](#e-0083) | issue | an automatic "uneven frames" report on smooth frames: a false alarm |
| [E-0084](#e-0084) | issue | crumbs on a ship's deck pushed the player upwards |
| [E-0085](#e-0085) | issue | falling into water left a small air pocket at the swimmer's feet |
| [E-0086](#e-0086) | issue | the same air pocket on the left and right (a duplicate of E-0085) |
| [E-0087](#e-0087) | issue | water jumped up beside falling crumbs (a duplicate of E-0091) |
| [E-0088](#e-0088) | issue | a dug raft "exploded into stable sand" while water was poured on it |
| [E-0089](#e-0089) | issue | an automatic "water 29 px above the sea" report on a raft: a false alarm |
| [E-0090](#e-0090) | issue | a player on a ship could hold water back like a wall |
| [E-0091](#e-0091) | issue | water climbed a gravel cone as grains fell into a pool |
| [E-0092](#e-0092) | issue | water "26 px above the sea" on the Moon: the simulation zone was centred in the wrong frame |
| [E-0093](#e-0093) | issue | water couldn't pour into or through a ship's open hatch |
| [E-0094](#e-0094) | issue | room water drained at the leak speed, whichever way the hole faced |
| [E-0095](#e-0095) | issue | the crate safety net kept a crate inside a holed ship |
| [E-0096](#e-0096) | issue | room water ignored the loose bodies in its room |
| [E-0097](#e-0097) | issue | falling water took far too much speed from a ship crossing it |
| [E-0098](#e-0098) | issue | an automatic "box inside a piece" report on a tilted deck: a false alarm |
| [E-0099](#e-0099) | issue | the water leveller never levelled a sea far from every player (also a sample id in a test) |
| [E-0100](#e-0100) | issue | a dug harbour boat didn't sink while the player was far away |
| [E-0101](#e-0101) | issue | a "fell through a deck" report while standing on a ship lying on its side: a false alarm |
| [E-0102](#e-0102) | issue | the same false alarm with the ship nearly upside down (a duplicate of E-0101) |
| E-0042 | issue | not a real note: an example id used in comments and tests |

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

### G-0037
**The simulation thread: the world ticks beside the drawing.**
A 144 Hz screen gives the window 6.9 ms a frame, but a busy world tick (the sea levelling, ships flooding) took 5–11
ms ([E-0016](#e-0016)). With the tick and the drawing on one thread, the frame that ran the tick was late, and you
saw judder. Making the tick cheaper helped but could not remove that, so this plan moves the tick to its own thread.

How the code already stood: single-player is multiplayer with one player. The session runs a real `Server` and talks to
it only through messages, and the window keeps its own copy of the world. But about ten session files also read the
server directly, and a thread cannot reach into a server while it ticks. Those reads were the real work.
- **One thread owns the server** and ticks at 60 Hz. Inputs arrive tagged with their tick, as a guest's do, so the
  order is fixed and the results never depend on timing.
- **Every direct read goes one of three ways:** a small per-tick `ServerView` the thread publishes (about 50 reads),
  a blocking "ask" for big or test-only reads (a full-world fingerprint), or bringing the server back to the window
  thread for saves, loads, hosting and replay events. F5 changes ride the next tick's messages and never block.
- **The harness and headless replays never use the thread**, so every script fingerprint is unchanged and F9 replays
  stay exact. Seven unit tests compare threaded and plain ticks hash by hash; with the thread on, a replay of
  [E-0014](#e-0014) matched all 5,174 ticks.
- The window draws **one tick behind** the newest tick it asked for, so the blend between ticks stays smooth. The
  price: what you see is about 17 ms later than your keys.

Measured at 144 Hz in a real window (medians of three alternating rounds; Hearty's eye decides what feels smooth):

| Replay | Thread | Frame-start p99 | Late frames (over 7.5 ms) | Window work p99 |
|---|---|---|---|---|
| a heavy sea-levelling script (tick p99 15–22 ms) | off | 15.7 ms | 15.6% | 15.6 ms |
| | **on** | **7.6 ms** | **1.2%** | 2.6 ms |
| the [E-0014](#e-0014) sea (tick p99 about 4 ms after the speed work) | off / on | 7.7 / 7.8 ms | 1.4 / 1.6% | 4.4 / 2.6 ms |
| a float-boat play-through | off / on | 7.65 / 7.79 ms | about 1.8% both | about 7 ms both (see [E-0039](#e-0039)) |

The same run found two false trails: [E-0038](#e-0038) (the stutter detector read the wrong clock) and
[E-0039](#e-0039) (about 7 ms of drawing work on tick frames, in the window, not the tick).

Settings: `sim.own_thread` (on; ⚠ off brings back judder when ticks are slow), `sim.max_queued_ticks` (4, ⚠) and
`dev.sim_behind_ticks` (2). F3 and F9 show a "Sim thread: on | tick … | N behind" line, the flight log notes when the
world thread fell behind, and a crash on the thread writes the usual crash report and stops the window instead of
hanging (a unit test covers it). No `unsafe` code and no new crates (standard `mpsc` channels).

Left at the time: hosting still ran on the plain path; with the thread on, F5 Crumble's "unsupported" count showed
nothing; agent-mode scripts run with `--realtime` don't show the gain (their checks read the server every tick); and
old recordings no longer replay exactly, because behaviour had changed since they were made.

*Shaped:* `crates/sa_client/src/session/sim_thread.rs`, `sim_play.rs`, `net_play.rs`, `saves.rs`, `ships.rs`,
`space.rs` and `recording.rs`, `crates/sa_client/src/replay.rs`, `crates/sa_settings/src/sim.rs`,
`apps/mq_client/src/sim_view.rs`, `agent.rs` and `main.rs`.

### G-0039
**Background walls: a second layer behind the world.**
Hearty asked for background blocks so that water, air in space, wind and other things stay in or out of areas, and so
that foreground support could later be built from the background. Right click becomes "mine the back wall" (a
setting brings back the old "place a block"), with the same reach, and only once the foreground block in front is
gone. The answers that shaped it:
- A back wall that loses everything holding it up **stays put for now**; later, cut-off background will become a
  falling foreground piece.
- **Only background you build** holds up blocks in front. A cave's natural back wall does not, so digging still
  collapses caves.
- **Per pixel**, like the foreground: mined pixel by pixel, one crumb per pixel, the same look.
- **Ships:** a submerged cabin with a hole in its back wall floods through it. Elsewhere water ignores background for
  now.

```mermaid
flowchart TD
  FG["Foreground pixels (today's world)"] --- BG["Background byte per pixel behind them (new layer, with a BUILT flag)"]
  BG --> LOOK["drawn darker behind everything"]
  BG --> MINE["right click mines it, only where the front pixel is gone"]
  BG --> SUP["BUILT background holds up the block in front (a support anchor)"]
  BG --> ROOM["ship rooms: a back-wall hole under water lets the sea in"]
```

**Part A, the layer.** A back wall behind every pixel, worked out from the seed (a dirt band, stone, bedrock; caves
keep theirs; the sky has none), so **only changed back walls are stored, saved and sent**. It has its own
conservation ledger (nothing made or lost). It is drawn darker (`look.background_shade`, 0.45) with a faint mortar
line on built pieces. `edit.right_click` chooses `mine_background` (default), `place_block` (the old way) or
`place_background` (builds a BUILT back wall, for testing before a hotbar exists). In saves it is an optional but
critical `!background` section (a build without it refuses such a save); guests get `ChunkBack` and `ShipBack`
messages (a protocol bump). **Support:** a block with at least `background.hold_px` (32, half a block) built
back-wall pixels behind it counts as anchored; natural ones never do, back walls never fall, and a breaking piece
leaves its back wall behind. **Ships:** every room pixel has a back wall, drawn as the dark room backdrop and mined
in the ship's own grid. No existing script fingerprint changed.

**Part B, mining crumbs.** Every pixel mined from the front or the back wall drops a crumb of its material
(`mining.drops_crumbs`, on); back-wall crumbs land in front. Crumbs that land together pack after
`crumbs.pack_after_s` (10 s) and never fade while collecting is on. When a block's worth (`crumbs.collect_px`, 64)
is within `crumbs.collect_radius_px` of you, they are pulled in over `crumbs.collect_s` (0.3 s) and disappear into a
per-player **collected tally** by material (shown in F3, logged, saved, and sent to guests). A later spike turns the
tally into a weakly packed block in the inventory; the hook is `collect.rs` `bank_block()`. After a play-test the
collect radius became about your mining reach (48 px) so crumbs fly to you as you mine, and loose crumbs are drawn
lighter and speckled. A back-wall hole floods at `floating.back_hole_rate` (0.125 of a hull opening), measured to
match a hull hole of the same size. Part B moved 41 digging script fingerprints (all crumbs); scripts about the old
digging set `mining.drops_crumbs` off.

Left at the time: digging a ship's hull or back wall drops no crumbs (ship coordinates), and a cause for
[E-0029](#e-0029) was found here but fixed in a later run.

*Shaped:* `crates/sa_world/src/background.rs` and `generate.rs`, `crates/sa_server/src/background.rs`,
`background/ships.rs`, `collect.rs`, `edit.rs`, `conservation.rs` and `floating/flooding.rs`,
`crates/sa_sim/src/crumbs.rs` and `support.rs`, `crates/sa_save/src/background.rs` and `crumbs.rs`,
`crates/sa_net/src/crumbs.rs`, `crates/sa_settings/src/background.rs`, `crates/sa_client/src/session/back_view.rs`
and `crumbs_view.rs`, `crates/sa_harness/src/back_checks.rs` and `crumb_checks.rs`, `scenarios/back-lab.ron`, the
`bg-mine-needs-front-clear`, `bg-built-holds-overhang`, `bg-natural-cave-still-collapses`, `bg-save-load`,
`bg-boat-back-hole-floods`, `net-bg-guest-sees`, `mine-drops-crumbs`, `crumbs-collected` and
`crumbs-pack-when-left` scripts.

### G-0043
**Fix run 10b: right click, uneven frames, agent windows, and a rebuilt space test.**
The second track of the tenth fix run (22 Dec), built beside fix run 10a (water and ships) and merged. Its items, in order:
- **Right click put water in the sky** ([E-0061](#e-0061)): at 144 Hz a quick press can go down and up inside one tick.
  A press released before its tick now keeps the tool it was pressed with. New detector #11 and the `right-click-tap-sky`
  script.
- **The uneven-frames detector and the real frame spikes** ([E-0048](#e-0048), [E-0055](#e-0055), and the duplicates
  [E-0060](#e-0060), [E-0063](#e-0063), [E-0064](#e-0064)). The detector now counts *missed refreshes* instead of the
  spread of frame starts, so a steady 144 fps with V-sync no longer reports (`dev.uneven_frames_rule`,
  `dev.uneven_frames_missed`). The real cost was turning a bobbing boat's picture, 4 to 27 ms a turn: `look/turn_fast.rs`
  gives the same pixels with rows spread over threads (`graphics.turn_threads`, 4). It is **partly** done: on one report
  frame-start p99 fell from 14.2 to 8.7 ms, but turns of 4 to 14 ms remain under load.
- **Flying high** ([E-0062](#e-0062)): measured, not changed. Rebuilding the support grid for each new sky row is left to
  a later work scheduler.
- **Agent test windows open behind your work** ([I-0070](#i-0070)): `dev.agent_window_behind` (on).
- **A test that recreates [E-0013](#e-0013)** (a rider tilting a ship in space). The old replay stopped reaching space
  once fix run 8 changed the boat, so it no longer measured anything. `player-tilts-ship-in-space` is rebuilt as a script
  that sets up the report's moment (the test boat about 5,800 px up, the rider at the deck's left end for 12 s). With the
  old full weight the boat turns −91°; with the fix, −4.5°. [E-0028](#e-0028)'s situation couldn't be recreated and is
  left.
Only two scripts changed their fingerprint: the rebuilt one and the new right-click one.

*Shaped:* the `player-tilts-ship-in-space` script (not in this repository).

### G-0045
**One kind of body: what a body can do comes from what it is, not from a ship label.**
Everything that falls, floats or flies is already one physics body made of pixels. What differed was a label: only things
made as ships could have rooms that hold air and flood, be walked aboard in their own frame (so you don't slip as they
move), or be dug into. The plan moves each of those to "what the body is": whether it encloses space, and whether it is
big enough. A hollow raft of debris would then flood, a big tumbling chunk could be climbed and dug, and the halves of
a broken boat would keep their rooms. Flying (seat, thrusters, air drag, heat) stays "made as a ship" until the starter
ship step ([I-0157](#i-0157)). The order is a pure refactor first, then one capability at a time, each behind a setting.

**Built: all five slices are merged (22 and 23 Dec).** Slice 1 was a refactor that changes nothing in play.
`crumble/caps.rs` became the one place that answers "rooms? walk aboard? dig?", and the many places that used to ask "is
it in the ships list?" ask it instead. `--body-model today` in the test harness proves the old answers are kept: every
older script gives the same result with it. The rest, one capability at a time, each behind a `bodies.*` setting:
- **Slice 2, rooms by shape.** Any closed body gets rooms from its shape (at least 2 × 2 blocks, and a pocket of at least
  `bodies.room_min_px`). A hollow raft floods and lists; a stone-keel raft sinks and settles with its water. A rule says
  sand, rock or another body inside a pocket means it is not a room. Test worlds: `raft-lab`, `boat-halves`,
  `flooded-chunk`.
- **Slice 3, walking aboard any big body.** It depends on size, not on a label. A body that settles hands its riders
  back to the planet that tick, and a tumbling non-ship body throws you off past `bodies.aboard_max_tilt_deg` (90).
  Test world: `ledge-lab`.
- **Slice 4, digging any body.** A ship, raft, crate or chunk. Dug pixels become crumbs as on the ground
  (`bodies.dig_crumbs`). A body dug to nothing is removed that tick and its room water poured back into the world. A cut
  right through leaves one body: splitting it is left to ship breaking in a later spike.
- **Slice 5.** Every `bodies.*` row in one F5 group, "Rafts, chunks and other bodies"; a save fix (after any load a dry
  raft had lost its rooms); the network (a guest sees the raft and its water); a two-minute soak; a bodies line in bug
  reports. The soak found two follow-up bugs, now fixed ([E-0079](#e-0079), [E-0080](#e-0080)).
One check by hand was still open when the note was last updated: Hearty's click through the F5 group.

*Shaped:* `crates/sa_server/src/crumble/caps.rs`, `bodies_tuning.rs` and `tuning_table/bodies.rs`,
`crates/sa_server/src/floating/body_rooms.rs`, `body_dig.rs`, `body_settle.rs` and `aboard_bodies.rs`,
`crates/sa_client/src/session/ships.rs`, `bodies_view.rs`, `flight_log.rs` and `sim_play.rs`,
`crates/sa_harness/src/body_model_flag.rs`, `body_checks.rs`, `dig_checks.rs`, `aboard_checks.rs` and
`floating_checks.rs`, `crates/sa_net/src/lib.rs`, `scripts/README.md`.

### G-0049
**Gravity everywhere: every system follows the gravity where it is.**
Hearty found that the F5 gravity presets (Moon 0.16 g, Mars 0.38 g, Earth 1 g, Heavy 2.5 g, Crush 4 g) did little for
ships in water, splashes and waves, and wanted gravity complete before later milestones start changing it a lot. An
audit measured the game at 0.16 to 4 g. Falling, weight, buoyancy, flooding, sand and water flow already read the live
gravity. What didn't were numbers tuned at 1 g: the water drag that damps a boat's bob, surface waves, splash and
drip thresholds, the slosh of water in a hold and the detectors' time windows. On the Moon a boat slid in with no bob
and splashes never happened. Each system now follows one of four rules:
- **Stays the same:** how high a boat floats. A heavier planet makes the water weigh more by exactly the factor it makes
  the boat weigh more, so the float level is the same (measured 61–64% under water from 0.16 g to 4 g). Heavy gravity
  does *not* sink a boat in the default "real" model; an "arcade" model that does was planned as a labelled setting.
- **× g:** how hard things are pulled.
- **× √g:** how fast water moves when gravity drives it (flooding, waves, splash and kick speeds).
- **× 1/√g:** how long gravity-driven motions take (bob period, detector windows).

Built in slices. **S0** added one `gravity_here` function every system asks, plus a table of each 1 g number and its
rule; it changed no behaviour (every script's result was identical at 1 g), and put the gravity in the flight log, F3
and reports, with harness flags `--gravity` and `--gravity-sweep`. **S2** made the water surface follow gravity: waves
run at √g, splash speeds scale by √g, detector #12's window by 1/√g
(`water.waves_follow_gravity`, `water.splashes_follow_gravity`, `dev.detectors_follow_gravity`); the network's
`Waves` message now carries the gravity its springs stepped at, so two windows stay in step after a mid-ripple change.
S0 and S2 were merged first. **S1** (floating bodies) made the drag and slosh follow gravity: float drag × √g, slosh
lag × 1/√g (`floating.drag_follows_gravity`, `floating.slosh_follows_gravity`), with the "real" and "arcade" float models
(`floating.gravity_model`, arcade ⚠). It also fixed a sleeping boat ignoring a change of gravity, added the `BobPeriod`
check and detector #15 "floats at the wrong depth", and gave nine `gravity-*` scripts. Measured share under water: Earth
62.1%, Moon 63.1%, Heavy 61.7%. **S3** added the Dumby test bot's Moon and Heavy worlds (its "water top uneven" rule now
follows gravity too, [I-0167](#i-0167)), one F5 group, **Movement → "Gravity follows"** (eight rows, a tick box for the
detectors, and "all on" and "all off (as before)" buttons), and a `gravity-today` preset that switches the four S1 and S2
rules off. A sweep of 265 scripts at five gravities passes 174 on the Moon, 207 on Mars, 265 on Earth, 219 at Heavy and
202 at Crush (S0: 132, 175, 231, 186, 172 of 231). All four slices are merged. Left when last checked: the Moon boat
bobbed once ([E-0076](#e-0076), since fixed, with its period still short), a click check of the F5 group by Hearty, and
the detectors tick box isn't saved to the settings file.

*Shaped:* `crates/sa_server/src/gravity_here.rs`, `water_tuning.rs` and `tuning_table/water.rs`,
`crates/sa_server/src/floating/buoyancy.rs`, `crates/sa_settings/src/dev.rs`,
`crates/sa_net/src/lib.rs` (the `Waves` message), `apps/mq_client/src/debug_panel/gravity_follows.rs`,
`crates/sa_client/src/presets.rs`, `presets/gravity-today.ron`.

### G-0050
**Fix run 11: lost aboard a sunk boat, the water tower beside a tilted deck, spin alarms, awash counts as sunk.**
Built and merged (22 Dec). Fixes from one play session in the harbour. Hearty fell through the floor while the game still thought they were aboard
a sunk boat hundreds of pixels away ([E-0072](#e-0072)), and two false "a floating piece keeps turning" alarms
([E-0070](#e-0070), [E-0071](#e-0071)) came from the same session. What the run changed:
- **Lost aboard:** a player lifted out of the ground used the *ship's* "up", which on a boat lying at about 57° pushed
  them sideways through the hill, and every hand-back to the planet was then refused because their spot was in rock.
  Now they are lifted along the world's up, a blocked step-off goes to the nearest free spot, and a player well
  outside the boat's picture is put back on the planet.
- **A 43 px tower of water** in the same session: a player on a tilted deck pushed water out of a box round their
  middle instead of their feet. This was also the root of the earlier water pillars ([E-0051](#e-0051)). A later find
  ([E-0092](#e-0092): the simulation zone centred on a boat-frame position) showed one more cause of towers near boats.
- **Spin alarm:** the planks block had been swum into and jumped on, so its roll was a fair tumble. The watch now
  ignores turning while a player touches the piece (and for 2 s after); a block that spins by itself is still caught.
- **Log flicker:** a boat rocking at the waterline logged "sunk" and "back up" every 2-5 ticks. The state must now
  hold for `dev.ship_log_hold_ticks` (30) before it is logged.
- **Speed:** the pillar check scanned far too much air; reading upward from the sea's row gives the same answer in
  about 40% of the floating-code time.
- **Capsized deck and awash boats:** putting a player on a capsized ship uses whichever side faces up in the world, and
  a boat hanging awash (`dev.ship_awash_pct`, 99) now counts as sunk, with the log saying so.

Every new number is a setting, and its off value restores the old behaviour. The scripts made from Hearty's recordings
stay private (see "Behind closed doors" in the README); public unit tests and scripts cover the same rules.

*Shaped:* `crates/sa_server/src/player/aboard.rs`, `ship/exit_aboard.rs` and `floating/aboard_tick.rs`,
`crates/sa_server/src/floating/tuning.rs`, `crates/sa_client/src/flight_log.rs`, `scripts/README.md` (the fix-run
section).

### G-0054
**Fix run 15: crumbs on a deck, air round a swimmer, the rumble's reach, water round players.**
The fifteenth fix run (23 Dec), from Hearty's harbour play-test reports. Built and merged with the zone fix of
[E-0092](#e-0092). Each item started as the report replayed, failing, and ended as a script that passes:
- **A.** [E-0084](#e-0084): crumbs lifted the player. Crumbs and sand inside an aboard player's box are pushed out, and the
  lift stops at the hull. Detector #16.
- **B.** [E-0085](#e-0085) and [E-0086](#e-0086): an air gap round a swimmer. Drawing only (`look.swim_gap`).
- **C.** [E-0082](#e-0082): the rumble reached six blocks. It now reaches two (`crumbs.rumble_radius_px`, 16). Detector #17.
- **D.** [E-0083](#e-0083): a false stutter alarm. Only steady seconds teach the refresh guess.
- **E.** [E-0091](#e-0091), with [E-0087](#e-0087): water climbed a gravel cone. A grain from the air pushes water aside
  (`sim.powder_moves_water_aside`).
- **F.** [E-0090](#e-0090): a player held water back. Water flows past players (`sim.water_past_players`). Detector #18.
[E-0099](#e-0099) (far seas never levelled) was fixed in the same merge. About 66 older scripts changed their fingerprint,
each traced to one of the new defaults, and each new setting's off value gives the old result back. Three recordings
needed a decision. `floating-block-rests` is read after the boat has filled, because the smaller rumble leaves crumbs in
the dug hole and the boat floods for longer, which is right. `raft-deck-water-isnt-a-tower` became a quiet guard,
beside a built script (`raft-pour-beside-isnt-a-tower`) that makes a deck spill on purpose. The raft recording of
[E-0088](#e-0088) was re-aimed in fix run 17 ([G-0057](#g-0057)).

*Shaped:* `scripts/README.md` (the fix run 15 part), and the code listed under each issue above.

### G-0055
**Fix run 16: swimming up from the seabed, saves that remember rafts, a slow settle tick, rafts that fell apart.**
The sixteenth fix run (23 Dec), built and merged beside fix run 15.
- **A. Swimming up off the harbour seabed.** The test bot Dumby had filed five "stuck on the seabed, can't swim up"
  reports. The new `harbour-seabed-swim-up` script stands the player on the seabed 152 px under the start and holds
  jump: 60 ticks lift them 119 px, and holding on takes them out of the water. It passes on the unchanged game, so this
  was **not a game fault**. The bot held the key for 30 to 60 ticks and let go short of the surface, or swam up under the
  moored boat's hull. Only the bot's seabed wording changed.
- **B.** [E-0079](#e-0079): a save keeps the scenario's loose-piece list (a new optional save section).
- **C.** [E-0080](#e-0080): the 33 to 37 ms wet-settle tick was particles searching through rock; now 7.8 ms.
- **D.** [E-0088](#e-0088): a dug raft fell apart into grains. Loose powder holds a body up only if it rests on something
  solid (`floating.powder_ground_px`).
- **E.** [E-0089](#e-0089): water spilling off a raft's deck read as a tower. Detector #12 reads standing water only.
Only `dig-debris-body` changed its fingerprint (item D; the setting at 0 gives the old one back).

*Shaped:* the `harbour-seabed-swim-up` script, `scripts/README.md` (the fix run 16 part).

### G-0056
**Room cargo: sand and crumbs inside ships.**
[E-0081](#e-0081) showed that a ship's rooms held water only, so crumbs dug from the cabin roof piled on it and never fell
in. Hearty chose option A: any loose grain (a mining crumb, sand, gravel) that reaches a room's opening falls in and
becomes **room cargo**. It is built in four slices, all merged on 23 Dec. One check was still to do when the note was
last updated: Hearty's click through the F5 group and a two-window try-out. Nothing is ever made or lost: `MaterialTotal`
and `WaterTotal` stay exact on every tick of every new script.
- **A grid for each body.** One byte per picture pixel, only for a body that holds cargo, and only on room pixels. Grains
  move by the ground's own sand rules (fall, slide off diagonally, rest) in the ship's own frame. "Down" snaps to the
  nearest of four picture directions and changes only past `cargo.tip_deg` (45°), so a bobbing boat's cargo goes to sleep
  (after `cargo.sleep_ticks`, 30).
- **How grains get in.** A loose grain in the world cell straight above an opening pixel moves in, at most
  `cargo.enter_cap_px` (32) a tick for each body. A pixel dug from inside a room drops its crumb into the grid. A heap
  resting diagonally above a side opening slumps in.
- **Sharing a room with water.** Water fills only the room's free pixels (the room minus the cargo, built on the free-pixel
  idea of [E-0096](#e-0096)). A grain entering a room whose water no longer fits swaps with one pixel of that water, so the
  total stays exact. Grains fall through water as through air.
- **Weight.** Each grain adds its material's weight to the room water's load. 576 px of dirt sits the `cargo-lab` boat 6.4
  px deeper, and 2,000 px of sand sinks it within a minute. Cargo is a weight, not yet mass: spin and collisions treat a
  loaded ship as empty.
- **Standing on it and taking it.** Aboard, cargo is ground (only the gentle lift applies) and your box is solid to
  grains, so sand rests on your head. You collect cargo crumbs like ground crumbs, a dig scoops a block's worth, and the
  Vacuum takes it, all through the existing haul path. You only reach the rooms your box is in.
- **Pouring out.** A grain whose fall lands on an opening leaves, into air or swapping with water below the waterline. A
  sideways slide leaves only past `cargo.tip_deg` or when capsized, so an upright doorway holds a pile like a sill while a
  floor hole drains. Capsized at 150°, 93% is out in 5 s; at 20°, none. A body dug away, settled or gone puts its cargo
  back into the world (driftmail exports it).
- **Saves.** A critical `!cargo` section written only when some body holds cargo, so other saves are byte for byte as
  before. An older build refuses such a save rather than silently deleting the sand: the plan's default, which Hearty
  could change.
- **Every window.** `ServerMsg::RoomCargo` sends each changed body's grid as (byte, count) runs every 4th tick, with the
  room water news, only to guests, and whole to a joining guest. A guest draws the same pile and lays its water round it
  pixel for pixel like the host. Busiest body 2.5 KB/s (limit 20), link peak 34 KB/s (limit 90).
- **Old behaviour kept.** `cargo.model: today` (and the harness's `--cargo-model today`) makes grains bounce off openings
  as before: every older script gives its exact old result. With no cargo the work costs −0.018 ms a tick (limit +0.05).
Ten `cargo.*` settings (F5 → Floating, "Sand and crumbs in rooms"); detector #19 (a grain left waiting above an open
opening) and #20 (a guest got broken cargo news); `CargoMisplaced` is always 0. Found and fixed on the way: crumbs dug
from inside a hull wall lifted the player 8.1 px (`floating/aboard_cargo.rs`); a resting wreck's cargo was reworked every
tick (harbour soak 2.9 → 1.6 ms); a dug room's new map reached guests before its water; a guest joining a running game
threw away every room map.

*Shaped:* `crates/sa_sim/src/cargo.rs` and `rooms.rs`; in `crates/sa_server/src/`: `floating/room_cargo.rs` with
`room_cargo/take.rs`, `pour.rs`, `release.rs` and `weight.rs`, `floating/aboard_cargo.rs`, `aboard_crumbs.rs`,
`cargo_news.rs`, `cargo_snapshot.rs`, `room_space.rs`, `room_news.rs`, `body_dig.rs`, `body_settle.rs`, `cargo_tuning.rs`,
`tuning_table/cargo.rs`, `collect.rs`, `player/aboard.rs`, `save.rs`, `space/driftmail.rs`; `crates/sa_save/src/cargo.rs`;
`crates/sa_net/src/cargo_news.rs` and `floating.rs`; `crates/sa_client/src/session/room_view.rs`, `flight_log/cargo_log.rs`,
`detectors.rs`; `crates/sa_harness/src/cargo_checks.rs`, `net_cargo_checks.rs` and `cargo_model_flag.rs`;
`apps/mq_client/src/world_view.rs`; `scenarios/cargo-lab.ron`; the `cargo-*`, `net-cargo*`, `capsized-boat-pours-out`,
`stand-on-cargo`, `collect-cargo`, `dig-cargo`, `vacuum-cargo`, `tilt-keeps-cargo`, `sand-slumps-into-cabin` and
`no-cargo-no-change` scripts.

### G-0057
**Fix run 17: rooms meet the world (hatches, drains, crates, bodies in water, falling water).**
The seventeenth fix run (23 Dec), built and merged. The ship tests of [I-0161](#i-0161) had left a list of expected
failures; Hearty wanted them done before the floating milestone (M3) counted as finished. Each fix turned one expected
failure into a pass without loosening its check:
- **A.** [E-0093](#e-0093): water pours into an opening that faces up, at `floating.pour_rate`.
- **B.** [E-0094](#e-0094): room water pours out of an opening that faces down with air outside.
- **C.** [E-0095](#e-0095): the crate safety net only puts a crate back if it left through hull.
- **D.** [E-0096](#e-0096): room water lies on free pixels and floats the bodies in it.
- **E.** [E-0097](#e-0097): falling water beside a body holds nothing up and drags nothing.
- **F.** [E-0092](#e-0092) (the Moon sea heap) went to its own probe, which found the simulation-zone fault.
Eight of the expected-failure ship scripts now pass; 42 older fingerprints moved, each traced to one new setting.
Round 2 settled three things: `flooded-ship-open-top-flies` keeps its thrust on while it turns over, with a new guard,
`flooded-ship-open-top-falls-keeps`, for a ship in free fall; the raft recording of [E-0088](#e-0088) was re-aimed at "the
raft stays a raft" with its old exact numbers kept in a guard; and a guest's water is laid over the same free pixels as
the host's (the network message gained a `covered` field). One caveat was written down: the upside-down open-top ship
spills only because room water then ignored the ship's own acceleration. Ship tests S4 ([G-0058](#g-0058)) fixed that.

*Shaped:* `crates/sa_server/src/floating/pour.rs`, `room_space.rs`, `tuning.rs`, `crates/sa_server/src/tuning_table/floating.rs`,
`crates/sa_net/src/lib.rs`, `apps/mq_client/src/debug_panel/floating_tab.rs`, the `ship-drop-water-*`,
`flooded-ship-*`, `hold-*`, `ram-falling-water` and `net-sea-join` scripts, and `raft-floating-crumbs-hold-nothing-up` (a
private recording, so not in this repository).

### G-0058
**Ship tests run 2: bodies meet water, grains and debris.**
Run 1 of the ship tests ([I-0161](#i-0161)) found, with failing scripts, four rules the game didn't have. This plan builds
them in four slices (S1 to S4), all merged on 24 Dec. Every rule has a setting, and `--loose-rules today` puts the lot
back: every older script then gives its old result, except the few that prove the new rules. Nothing is made or lost, and
a new **momentum ledger** balances on every tick: what a body pays equals what flung grains and the world take.
- **S1, grains give way.** Before: the terrain collider counted loose sand, gravel and crumbs, even falling sand, as
  rock, so a heap was a wall and a pile on a roof could pin a ship. Now a body faster than `bodies.plough_speed` (300 px/s
  × √g) dents loose grains and flings them as `Plough` particles, paying for each out of its own momentum. A flung grain
  is carried along at the body's speed and slides off sideways, and a body that was fast keeps ploughing for a few ticks
  below that speed. Grains never hold a body down. Slow bodies still rest on sand, and **packed crumbs stay firm** (Hearty's
  choice). Heavy flung grains that stop in water sink (`particles.heavy_sink_in_water`).
  Found on the way: one fast piece anywhere set the physics substeps for the *whole world*, so debris falling under the
  sea floor made the harbour drift. Now touching pieces form a group that takes its own steps (`bodies.fast_step_apart`):
  the harbour with blocks falling 3,000 px away is bit for bit the harbour alone. A grain landing at your feet under a
  heap on your head also lifted you 3 px (`floating.aboard.lift_headroom`).
- **S2, knock it loose.** A small piece that settled whole is remembered (up to 16 blocks, 256 pieces; dug, built-on or
  packed pieces are forgotten; not saved). A body faster than `bodies.knock_speed` (120 px/s × √g) breaks it loose again and
  the two share the hit by weight. Coming down on it steeper than 45° leaves it as ground. Bodies meeting fast now bounce
  (`bodies.bounce`, 0.5, only above 120 px/s so nothing at rest rattles). The plan thought the engine bounced already; it
  had none, so bounce 0 is the old world exactly.
- **S3, water slows a body by the mass it meets.** Above `floating.meet_speed` (120 px/s × √g) a body pays for each water
  pixel it newly covers, using S1's meeting rule. A stone block ploughs on through water that stops a planks block of the
  same size (23 times the speed 10 ticks in; the old rule gave 2 times). The plain drag stops growing at that speed and what
  it took counts toward the bill. Spray from water hit in the air streams back past the hull; in a pool it leaves as a crown
  at the waterline (`particles.splash_way`). 115 older scripts moved because the harbour boats drop into the sea faster
  than that speed; each is explained.
- **S4, room water and sand feel thrust.** "Down" inside a ship is the pull it feels: gravity less the ship's own
  speeding up. Thrust presses water and sand to the floor, even upside down; a hard brake throws them forward. Water over
  an opening's edge runs out whichever way it faces (`floating.spill_covered`). Detector #27 reports the pull swinging.
Detectors added: #21 "stopped by grains", #22 "pinned under grains", #30 "bounced off water", #31 "momentum lost", #33
"stopped by settled debris" and #34 "bodies keep rattling". **Known gaps:** loaded bodies (cargo, room water) still hit
and plough as if empty; sand spills more slowly than water; a very fast dive can empty an open hold; ploughed sand keeps a
gap of about 7 px ahead of the hull; the splash crown is thin for a wide ship; and water in a very fast ship leans along
its curved path. The plan check [V-0022](#v-0022) corrected the S2 to S4 designs before they were built.

*Shaped:* in `crates/sa_server/src/`: `physics/plough.rs`, `apart.rs`, `bounce.rs`, `float.rs`, `crumble/plough.rs`,
`knock.rs`, `settle.rs`, `meet.rs`, `particles.rs`, `particle_tuning.rs`, `bodies_tuning.rs`, `tuning_table/bodies.rs`,
`gravity_here.rs`, `floating/aboard_crumbs.rs` and `buoyancy.rs`; `crates/sa_client/src/detectors/plough.rs` and
`water_meet.rs`, `flight_log/plough.rs` and `water_meet.rs`; `crates/sa_harness/src/plough_checks.rs`, `meet_checks.rs`
and `loose_rules_flag.rs`; `crates/sa_harness/tests/far_debris.rs`; `presets/gravity-today.ron`; `scenarios/ship-ram-sand-bed.ron`
and `water-drop-blocks.ron`; the `ram-*`, `block-*`, `plough-soak`, `sand-pile-on-roof-lifts`, `slow-ship-lands-on-heap` and
`ship-drops-into-sea-crown` scripts.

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

### V-0022
**Plan check: the ship-test and wind plans against today's code.**
A read-only check, with nothing run (numbers marked "calculated" were worked out by hand). It compared two plans that
weren't built yet with the game as it stood after room cargo and one kind of body: ship tests S2 to S4
([G-0058](#g-0058)) and the first slice of wind and weather. Three things in S4, one in S3 and three in the wind's first
slice would have gone wrong as written, and each came with the exact correction; the other rows would have misled or were
cosmetic. The ones the code now cites:
- **S2's memory of settled pieces.** The plan hashed a block with `area_fingerprint`, which also hashes the 8 blocks
  round it, loose grains and water included, so one crumb rolling past would make a piece landscape for good. The memory
  hashes the block's own firm pixels instead. A piece that settled with cargo or room water in it must not be remembered
  either: its cargo lies loose in the world now, and a loaded body must not come back as an empty one.
- **S3's splash.** The plan said to reuse S1's `impact_fling`. **The code does something else:** `slide_off` in `meet.rs`.
  `impact_fling` throws a drop sideways at a dice-rolled speed whatever the distance, and with it 179 of 193 drops were
  still ahead of the ship 18 ticks later, which is what Hearty asked not to see. S3 also needed its own set of bodies,
  because S1 only meets grains for bodies it ploughs with and its splash branch ran first.
- **S4's pull.** Water and cargo are a weight, not mass, so a loaded ship falls faster than 1 g and the plan's "gravity
  less the ship's acceleration" could point up. The felt pull is g − a × m ÷ (m + load). A brim-full hatch must not swap
  the same pixels in and out every tick, so water spills only when it stands a whole pixel over the opening.
- **Wind, first slice.** A roof shelters only within `wind.roof_reach` (256 px) above you, because the sky is real world
  up to 102,400 px and one platform in orbit would otherwise becalm the ground below. Every script starts calm. New
  gravity-dependent numbers need a row in the gravity law table. A full ship is blown like an empty one until loads become
  mass.
It also listed five design questions with the default to build on (cargo as real mass: not yet; sand feels thrust as water
does: yes; a storm may fill an open hold: yes, held back by a cap and logged; a roof shelters up to 256 px; wind speed is
the same on every planet).

*Shaped:* `crates/sa_server/src/crumble/knock.rs`, `crates/sa_server/src/meet.rs`.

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

### Q-0027
**"Ships can sink: off": what should it mean?**
Ships can sink by default, with an F5 switch. When the switch is **off**, what happens to a ship with a hole in it?
1. **It still floods and lists, but never goes more than 90% under** (heavy ships are held up too). You see the
   damage; you don't lose the ship.
2. Holes don't leak at all when it's off. Simplest, but there is no flooding to see.

Hearty picked **1** ("use recommendations for now"). The switch is `floating.ships_can_sink` (⚠, on by default) and
the limit is `floating.unsinkable_max_pct` (90). With sinking off, a ship more than 5 points short of the limit gets
extra lift that grows from nothing to exactly its weight, a ramp rather than a hard stop, which would bounce the ship
up and down a pixel row for ever.

*Shaped:* `crates/sa_server/src/floating/sinking.rs` and `tuning.rs`, the `sinking-off-floats` script (a hole below the
waterline lists the boat by at least 5° but it is never more than 90% under for 60 s).

### Q-0028
**The tiny Spike 0 ship is too heavy to float: sink, or lighten it?**
The little ship from Spike 0 is 23 metal blocks, 46 kg, but its outline can push aside only about 35 kg of water. With
honest buoyancy it **sinks** if you land it on the sea. The new boat (wooden hull, stone keel) is built to float.
1. **Keep it honest: it sinks.** Landing a spaceship on the sea should be a mistake you learn from.
2. Lighten its hull so it floats low in the water.

Hearty picked **1**. The tiny ship sinks on water and the boat is the thing that floats.

*Shaped:* `crates/sa_server/src/floating/sinking.rs`: the unit test that drops the tiny ship in a stone tank of still
water, checking that it sinks, and that with `floating.ships_can_sink` off ([Q-0027](#q-0027)) it stays afloat.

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

### Q-0032
**When floating and orbiting pieces fill the 200-piece limit.**
Two kinds of piece never leave the piece limit (`max_pieces`, 200): debris **floating** on water (it never settles)
and wreckage **in orbit** (your pick in [Q-0030](#q-0030): it orbits for ever). Once they fill the limit, every new
collapse anywhere waits for a free slot, so cliffs and ships stop crumbling. A harbour with sinking ships, or a ship
breaking up in orbit, can reach it.
1. **A separate budget for "permanent" pieces** (floating and orbiting; its own setting, default 100), so they can
   never block collapses.
2. Floating debris slowly waterlogs and sinks, and wreckage in a clean orbit "parks" on rails after a minute
   ([I-0088](#i-0088)). ⚠ This would change Q-0030's "real for ever" unless it stays off by default.
3. Just raise the limit. Simple, but it costs physics time and may only delay the stall.

Hearty's answer: "both 1 and 2 are good approaches, and will both likely be needed in the future". So option 1 is
built as the default (`max_permanent_pieces`, 100; 0 = every piece counts, the old way). Option 2 comes later, as
settings that are off by default so Q-0030 holds unless you turn them on. The count only runs when the limit is near,
so ordinary ticks don't pay for it and no fingerprint moved. More permanent pieces than the budget count as ordinary
pieces again, so the total stays bounded at `max_pieces + max_permanent_pieces`.

*Shaped:* `crates/sa_server/src/crumble/budget.rs`, `crates/sa_server/src/crumble.rs`, `tuning.rs` and
`tuning_table/crumble.rs`, the `piece-budget-floating` script (fills the limit with floating pieces, then digs out a
shelf, which must still fall).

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
window, one tick at a time, so results repeat exactly, and `sa_harness --all` runs every script (side by side since
22 Dec 2026; `cargo test` only checks every script can be read). **Layer 2:** `mq_client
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

### I-0070
**Agent windows open behind your work.**
When an AI helper runs the game in agent mode (`--agent`, for scripts and replays), the window used to appear in front
of whatever you were using and could catch a keypress meant for something else. Hearty asked for these windows to
load behind everything else, and later asked for it again when agent windows were opening constantly, with a check
that it doesn't affect the work. Built in fix run 10: any `--agent` window opens behind your windows and never
holds the keyboard. `dev.agent_window_behind` (on; ⚠ the window can flash up for a moment while it opens). The code
notes which window had the keyboard before the game's window existed, sends the game window to the bottom on its
first frames and hands the keyboard back, and prints one line saying how long it held it (for example "held the
keyboard 4 ms"). It goes behind rather than being minimised because a minimised window has no picture to draw into, so
screenshots would come out empty; a covered window still draws in full. It is a small Windows-only module using
`winapi`, which macroquad's window layer already builds, so no new crate. Other systems do nothing.

*Shaped:* `apps/mq_client/src/agent_window.rs`, `main.rs` and `Cargo.toml`, `crates/sa_settings/src/dev.rs`.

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

### I-0088
**On-rails orbits: things in orbit cost nothing until you come near.**
Kerbal Space Program's trick. A ship or piece in orbit with no player near it stops being stepped through physics each
tick. The server stores its orbit (a few numbers) and works out where it is from the clock when someone needs it; when
a player comes within range it goes back "off rails" into Rapier.
- Busy skies (stations, debris fields, wrecks, other players' ships) become affordable, saves stay small, and guests
  can work out rail positions themselves from the same numbers (no bytes on the network).
- Settings it would need: a rail distance (how close before things wake), and a ⚠ "rails while thrusting" that stays
  off, since a thrusting ship is never on rails.
- Risk: the hand-over must not jump. A test would put a piece on rails for ten orbits and wake it within 1 px of where
  real stepping would have put it.

Hearty marked it as interested, and it was placed in Spike 2 (star-system gameplay: planets, moons and a star on set
orbits), where it keeps that cheap. One planet in Spike 1 doesn't need it. A small version could come early as an
**option**: wreckage in a clean orbit for 60 s parks on rails. It would be off by default, so
[Q-0030](#q-0030)'s "real for ever" stands, and it is one answer to [Q-0032](#q-0032) (option 2 there). Nothing of it
is built yet; the code only leaves room for it.

*Cited in:* `crates/sa_server/src/crumble/budget.rs` (the note that wreckage parking is "not built").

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

### I-0104
**Driftmail: what flies off into space is posted, not lost.**
A piece nobody rides that climbs past the lost-above line (`space.lost_above_px`, 20,000 px by default) has left the
planet for good. The first rule just froze it there and counted it. Hearty chose **driftmail** instead: the piece is
written as one small text file into an `outbox/` folder next to `saves/`, then taken out of the world, with an
"exported" line in the conservation ledger so nothing vanishes uncounted. The file lists its pixels by material *name*
(not by this build's numbers), its size, which world it came from and its last velocity. The long-term picture is that
such wreckage turns up in someone else's world as a derelict or a crate; for now the game only writes the files, and
reading them back in is later work. `space.lost_to_space` switches it back to "keep frozen".

*Cited in:* `crates/sa_server/src/space/driftmail.rs`, `tuning.rs` and `tests.rs`, `crates/sa_net/src/space.rs`,
`crates/sa_client/src/session/space.rs`, `apps/mq_client/src/world_saves.rs`, `.gitignore` (the `outbox/` folder).

### I-0112
**The scenario menu: a real menu for the test scenarios.**
By Spike 1 there were 57 scenarios, and the number keys 1–9 with a page key meant flipping through seven pages blind.
Hearty asked for a proper categorised menu ([G-0029](#g-0029) is its plan). Each scenario file now carries a
`category`; files without one fall under "Other" so nothing breaks. The menu has collapsible categories, type-to-filter
search, a Recent group and favourites that keep a number key, so the old 1–9 habit survives as a setting. The menu's
rules (what it shows and what each key does) are kept apart from the drawing, so they can be tested without a window.

*Cited in:* `crates/sa_client/src/scenario_menu.rs`, `apps/mq_client/src/scenario_menu_view.rs`,
`crates/sa_settings/src/menu.rs`.

### I-0116
**Driftwood waterlogs: floating debris slowly soaks up water and sinks.**
Afloat pieces never settle back into blocks, so floating junk would sit in the piece limit for ever (see
[Q-0032](#q-0032)). The idea is that floating debris slowly loses buoyancy, sinks, rests on the seabed and settles like
any other debris, which tidies the sea and frees piece slots. It would be a setting that is off by default, with a
warning label that crates left floating will sink too. Hearty marked it interested, but it is **not built**; the code
only mentions it as the second half of Q-0032's answer.

*Cited in:* `crates/sa_server/src/crumble/budget.rs`.

### I-0121
**Three ways to fly in space: m1a, m1b and m1c.**
After trying the first orbit milestone Hearty proposed two simpler flight models beside the real orbits. **m1a**
(today's): weight pulls the ship down and the "ring push" from sideways speed pushes it up, so speed climbs you.
**m1b** (hover): no weight and no push above the edge of space, so you can stop dead and look down at the planet.
**m1c** (level hold): weight stays, but the speed push is capped at the ship's weight, so enough sideways speed holds
your height and never lifts you. Hearty's thought was that the release might offer all three as ship parts. They are one
switch in the force pass, `space.flight_model` (default m1a), so they were built to try side by side
([G-0027](#g-0027) part A). Only a ship's own flight changes: loose pieces and debris always follow real orbits, and
below the edge of space all three behave the same.

*Cited in:* `crates/sa_server/src/space/flight_model.rs` and `tuning.rs`, `crates/sa_net/src/space.rs`.

### I-0135
**Water flows past the player instead of being held back.**
Hearty's play-test note: a running player acted like a moving wall in water, which piled up in front of them instead of
flowing round. Now the water you walk into goes to the space just behind you at the same height, so it closes in
behind and the surface stays level (`water.flows_past`, default on; off restores the old rule so you can compare). The
player still displaces water, which flows back round; a heavier body such as a vehicle can still push a bow wave.
Built in fix run 2 ([G-0032](#g-0032)); the `water-flows-past` script fails with the setting off (21 px of water
sat on the head).

*Cited in:* `crates/sa_server/src/water.rs`, `water_tuning.rs` and `player.rs`, `crates/sa_server/src/report_view.rs`,
`crates/sa_client/src/flight_log.rs`.

### I-0137
**A taller atmosphere: more room between the ground and space.**
Hearty found the climb to orbit too quick, with too little space between the planet and space. The heights were
already F5 settings, so the fix was new defaults: everything ×2.5. Gravity now starts to fade from 2,500 px (was 1,000),
the edge of space is at 4,000 px (was 1,600) and the air thins over 1,000 px (was 400). They stay sliders, and the
note expects them to become per-planet values later. Built as part C of the flight track ([G-0027](#g-0027)).

*Cited in:* `crates/sa_server/src/space/tuning.rs`, `presets/spike1-defaults.ron`, `scripts/taller-atmosphere.ron`.

### I-0138
**Landing helpers: support thrusters that make landings in air easier.**
Hearty's view is that hard landings are right for a thruster someone put on a little platform, so easier landings
should come from a *part* the default ship carries, not from softer air. As a spike setting for testing it was built
as "both, weak": near the ground, and only inside the atmosphere, on a ship someone rides, the helper slows a fall and keeps the ship upright.
It is off by default and automatic when on; a later version would be toggled from the command chair and might cost
fuel or power. Built as part D of the flight track ([G-0027](#g-0027)).

*Cited in:* `crates/sa_server/src/ship/landing_assist.rs` and `space/tuning.rs`, `scripts/landing-assist-on.ron`.

### I-0139
**Zoom that glides and stays connected.**
Hearty reported that zoom was entirely broken in Spike 1's first milestone: steps cut in instantly, and the scroll
wheel stopped working while riding high. A probe found the cause: while riding, a height rule re-chose the zoom step
every frame and overwrote what the wheel had picked, so wheel notches piled up unseen. The wheel is now an *offset* on
top of the height rule (which sets how far it pulls out; the wheel can still zoom all the way in), wheel movement adds
up instead of counting one notch a frame, and the zoom glides (`camera.zoom_smoothing`, 0.15 s; 0 gives the old cut).
The zoom-out limits differ on foot, in a ship and in space. Built as part B of the flight track ([G-0027](#g-0027)).

*Cited in:* `crates/sa_client/src/camera.rs` and `camera/zoom.rs`, `crates/sa_harness/src/camera_checks.rs`,
`crates/sa_settings/src/space.rs`.

### I-0140
**The visual test bench: try pixel styles and rotation side by side.**
Hearty wasn't sure how the final game should look: Starbound's off-grid pixels, Terraria's smooth entities on a
pixel world, or everything snapped to the pixel grid, and likewise for turning (smooth, pixel-locked or RotSprite-style).
So the F5 **Look** tab switches those live, on a scenario with lanes for a walking player, a spinning piece, crumbs,
water and a ship, and a key cycles named presets. It changes drawing only: the simulation stays smooth, so no script
result changes. RotSprite is re-implemented from its public description, because the `rotsprite` crate is AGPL-3.0
and this game is GPL-3.0. The defaults are today's look ([G-0028](#g-0028) is the plan).

*Cited in:* `crates/sa_client/src/look.rs`, `crates/sa_settings/src/look.rs`, `apps/mq_client/src/look_view.rs`,
`apps/mq_client/src/debug_panel/look_tab.rs`.

### I-0144
**Fix-run numbers as settings.**
The first fix runs left feel numbers hard-coded: how wide water must be to count as a body you can swim in, how far
the waterfall rule looks, the detectors' deck and handover limits, how soon after an auto-report F9 adds to it, and
what leaving a ship's seat does. Under the "options for everything" rule each became a setting with its old value as the
default, labelled where a change could surprise you (for example small `water.body_px` values let you climb
waterfalls again). Built in fix run 3 ([G-0033](#g-0033)), including `dev.report_append_s` and
`floating.aboard.exit_mode`.

*Cited in:* `apps/mq_client/src/dev_settings.rs`, `apps/mq_client/src/report.rs`,
`crates/sa_client/src/report/policy.rs` and `flight_log.rs`, `crates/sa_server/src/floating/tuning.rs`.

### I-0146
**Public falling-water tests.**
The proof scripts for [E-0007](#e-0007) started from a save of Hearty's own world, which stays private, so the public
checks ran only unit tests for that fix. This idea added public scripts that pour a stream on the built-in `arena` and
`dive-pool` scenarios: you can't climb it (`waterfall-no-climb`), you can still stand under it
(`waterfall-ground-stand`), a swimmer beside it still swims (`pool-beside-waterfall-swims`) and it behaves at low gravity
(`waterfall-moon`). It also added unit tests for edge cases the review found: a window across the planet's wrap
seam, above the world's top or below its bottom, and a one-pixel air gap in a pool. Built in fix run 3
([G-0033](#g-0033)).

*Cited in:* `crates/sa_server/src/water_fall.rs`, `scripts/README.md`.

### I-0150
**Player-made wind: fans, turbines and wind tunnels.**
Hearty asked for wind the player makes and uses with blocks: fans, wind turbines and tunnels, simple to read and good for
mini games. Nothing of that is built. It shaped one design choice: wind will be a single function, `wind_at(x, y, t)`,
that adds the seed's weather to a list of local sources (empty at first), so fans can plug in later without reworking
every place that samples wind. The same idea is why the floating-body forces carry an `extra` list of pushes, empty for
now, so wind on boats needs no change there.

*Cited in:* `crates/sa_server/src/physics/float.rs`.

### I-0153
**Threads: the simulation on its own thread.**
Hearty asked whether the game should use asynchronous code. The answer was that async isn't needed (it adds waiting, not
CPU power), but **threads** are: with everything on one thread, a slow world tick made a late frame at 144 Hz. Step 1,
built as [G-0037](#g-0037), runs the world on its own thread (`sim.own_thread`, on) while the window draws from the
latest result. The world still ticks in one fixed order, so replays and fingerprints stay exact. Later steps, not built,
would spread water and sand over several cores in a fixed order and prove identical results at one and many threads
before turning on.

*Cited in:* `crates/sa_client/src/session/sim_thread.rs` and `session.rs`, `crates/sa_settings/src/sim.rs`,
`apps/mq_client/src/sim_view.rs`.

### I-0154
**One kind of body: what a piece can do comes from its shape, not a ship label.**
Hearty asked why ship physics and falling physics should be different systems. They aren't: both are the same physics
body made of pixels. The difference was a ship-only label that switched on rooms that flood, walking aboard in the
body's own frame, and digging into the hull. That broke the sandbox promise: a raft built from debris couldn't take on
water, and the two halves of a broken ship would lose their rooms and your footing at once. The idea is to ask each body
what it is (does it enclose space, is it big enough) and treat "ship" as simply "a body with a seat". It became plan
[G-0045](#g-0045); all five of its steps are now built and merged (rooms by shape, walking aboard and digging any big
body, settings, saves and network), and the first step's nine settings grew to eleven `bodies.*` rows.

*Cited in:* `crates/sa_server/src/bodies_tuning.rs`.

### I-0155
**Mining crumbs: every mined pixel drops, a block's worth near you is collected.**
Hearty's brief: mining the front or the back wall drops a crumb for every pixel; crumbs that land together settle after
a while; when a full block's worth is in a small range round you, they are pulled in and (for now) disappear into a
tally, ready for Spike 5 to turn into a weakly packed block in the inventory. Mixed materials count as the most common
one. Built as part B of [G-0039](#g-0039): `mining.drops_crumbs`, `crumbs.collect_px` (64) and
`crumbs.collect_radius_px`, with the tally kept per player and sent to guests. Crumbs inside a ship's rooms are collected
the same way ([G-0056](#g-0056)), and pixels dug from any body drop crumbs too ([G-0045](#g-0045), step 4).

*Cited in:* `crates/sa_server/src/collect.rs`, `crates/sa_net/src/crumbs.rs`, `apps/mq_client/src/debug_panel.rs`.

### I-0157
**A starter ship and ship foundations before star systems.**
Hearty wants a basic working starter ship, and the foundations for ships in general, before the game moves on to star
systems (Spike 2). Today's ship is a small test box. The idea is a mapped-out ship with a door, landing gear, several
thrusters that share out the thrust (so a lopsided ship turns) and controls, built from ship-part blocks, functional
enough to travel between planets and easy to deepen when ships get their full treatment (Spike 4: wiring, fuel,
building). Nothing of it is built. It matters to the code now because [G-0045](#g-0045) leaves flying, seats, air
drag, heat and cargo as "made as a ship" until this step turns them into parts of the body. Room cargo
([G-0056](#g-0056)) adds weight, not yet mass, so a loaded ship still hits, ploughs and is blown as if it were empty.

*Cited in:* `crates/sa_server/src/crumble/caps.rs`.

### I-0161
**Ship test scenarios: ships against water, grains and debris.**
Hearty asked for a set of test scenarios that put ships against everything loose in the world, to come after
[I-0154](#i-0154) because then a ship and a piece of debris are one kind of body. The four rows (the code's comments say
"row 3b" and so on):
1. **Water falling onto a ship from a height:** onto a flat deck (it runs off, 1a), onto a deck with an opening (it falls
   inside, 1b), through holes in roof and floor (it falls through, 1c).
2. **Flying a ship full of water:** sealed, open at the top, open at the bottom, and both. Hearty then asked for the same
   four cases with crumbs and sand inside, and with loose bodies (a crate, a chunk), and with water and bodies together.
3. **Flying into falling water and still water (3a), crumbs and sand (3b) and debris (3c):** water splashes the other way
   and doesn't slow a ship unless enough still water is in the way; crumbs and sand dent and fling like an impact, as they
   do for the player; debris gains momentum in the ship's direction, taken from the ship by size, so a big enough piece
   can stop it.
4. **The same with crumbs and sand through holes:** flying, falling and still.
Hearty also said this had to be done before M3 counted as finished, so M3 was reopened until it landed.
**Run 1** (23 Dec) changed no game behaviour. It built six test worlds (`ship-drops`, `ship-flood-fly`, `ship-hold-bodies`,
`ship-ram-water`, `ship-ram-grains`, `ship-ram-debris`), 23 scripts and six new checks (`ship_test_checks.rs`), and a "ships
against loose things" focus for the Dumby test bot. A script that passes shows a rule Hearty wanted already held; one
marked as an expected failure names the gap. **Today's game got 7 cases right and 16 wrong.** The gaps became work:
water into a hatch, room water draining at one speed, the crate safety net, room water ignoring bodies, and falling water
over-slowing a ship ([E-0093](#e-0093) to [E-0097](#e-0097), fixed in [G-0057](#g-0057)); grains inside ships (room cargo,
[G-0056](#g-0056)); and grains as walls, settled debris, water slowing by the mass met, splash direction and thrust on room
water (ship tests run 2, [G-0058](#g-0058)). Two later test worlds, `ship-ram-sand-bed` and `water-drop-blocks`, serve run 2.

*Cited in:* `crates/sa_harness/src/ship_test_checks.rs`, `meet_checks.rs`, `plough_checks.rs` and `loose_rules_flag.rs`;
`crates/sa_server/src/` (`crumble/plough.rs`, `knock.rs`, `settle.rs`, `meet.rs`, `physics/plough.rs`, `apart.rs`,
`bounce.rs`, `float.rs`, `particles.rs`, `particle_tuning.rs`, `bodies_tuning.rs`, `gravity_here.rs`,
`floating/aboard_crumbs.rs`, `buoyancy.rs`, `tuning.rs`); `crates/sa_client/src/detectors/` and `flight_log/` (plough,
water meet); `apps/mq_client/src/debug_panel/floating_tab.rs`, `particles_tab.rs` and `gravity_follows.rs`;
`bench/dumby/focus/ships-vs-loose.md`; the `ship-*` scenarios; and the scripts for each row: `ship-drop-*`,
`flooded-ship-*`, `hold-*`, `cargo-ship-*`, `ram-*`, `debris-resting-*`, `block-drop-dents-sand`, `sand-pile-on-roof-lifts`
and the rest named in `scripts/README.md`.

### I-0162
**Crumbs rumble when you mine, so mining stays readable.**
Once every mined pixel became a crumb, a fresh cut stayed full of crumbs and looked un-mined. Hearty's fix: crumbs near
where you mine shuffle sideways a few pixels, so they slide off edges and the cut visibly opens. While you hold a mining
tool, every 4 ticks each loose crumb within 48 px of your aim steps up to 2 px left or right, using dice seeded from the
world seed, tick and pixel (never a clock, so replays stay exact). Crumbs only move into air, never lose their count, and
the rumble stops the tick mining stops. `crumbs.rumble` is labelled ⚠ because heaps near you move. With the rumble on,
a 2-block tunnel was 87% open 3 s after digging against 18% without, which let the collect radius drop from 48 px to 24.
It is sideways-only, so a pit dug straight down stays full until collected (a "hop" option was left as later work). Detector
#14 reports a rumble with nobody mining. Fix run 15 later cut the rumble's reach from 48 px to 16 px, two blocks round the
mining point ([E-0082](#e-0082)).

*Cited in:* `crates/sa_harness/src/crumb_checks.rs`, `crates/sa_client/src/detectors.rs`,
`crates/sa_client/src/session/crumbs_view.rs`, `crates/sa_net/src/codec.rs`.

### I-0167
**The Dumby test bot's "water top uneven" rule follows gravity.**
Dumby is the test bot that plays the game and presses the report key when something looks wrong. One of its rules fires
when the water's top near the player is uneven by more than 48 px at 1 g. In gravity S3's Moon run ([G-0049](#g-0049)),
8 of its 9 presses were normal splash plumes (51 to 111 px). A drop thrown by a falling block rises as high as on Earth
but hangs in the air 1/√g times longer, so the bot sees more of them. Fix (fix run 14): the allowance grows as 1/√g on
lighter worlds (the Moon, 0.16 g: 48 → 120 px), which covers every Moon press measured. It is never stricter than Earth's
on heavy worlds, because nobody has measured what is normal there yet and a smaller allowance could only add false
alarms. The old rule is still there as `--water-spread-fixed` (it reports normal splashes on the Moon), and
`--water-spread <px>` sets the 1 g number. The bot's summary says which rule a run used.

*Cited in:* `bench/dumby/bot.py`, `dumby.py` and `test_menu.py`.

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

### T-0014
**Why some test scripts replay a report's inputs instead of an exact copy.**
A test script made from a play report can replay it two ways. An exact replay checks every tick against the recording; a
`ReplayInputs` replay feeds the same inputs and keeps the checks. Once a fix changes the behaviour the recording
captured, an exact replay *must* differ: "first difference at tick N". It can never pass again, so the script is
switched to `ReplayInputs` with a comment naming the fix or merge that changed things (several scripts say "as T-0014
says"). Other lessons from the same notes, each as symptom → cause → fix:
- **A new tuning field grows the join message.** Every join carries the whole tuning, so `net-sea-join`'s byte window must
  be measured again, from a dry join with a margin of 5%, in the same change.
- **A script started from a report's save fails the pixel total**, because the worlds hold mined crumbs that fade on
  their own, so stone "vanishes". Use the water and material totals instead.
- **Settings can't reach a replay.** A `Set` before a replay is lost, because the replay session reloads the recording's
  own tuning, and a brand-new setting takes its new default inside it. To prove a "watching only" fix, replay the report on
  code with the new physics setting off.
- **Scripts change meaning after a feature lands.** After mining crumbs, a script that digs and expects an empty hole
  turns `mining.drops_crumbs` off; checks that wait for the sea to be still need `Bob(...)`, because springs keep moving.
- **Small traps:** a setting's choice needs the variant's capital letter (`Choice("Never")`), or it is refused with only
  a line on stderr and the script runs with the default; adding a field to a recorded input breaks every recording, so new
  input jobs are appended enum variants; save names can't have spaces.

*Cited in:* the `crumbs-under-water`, `inside-piece-on-deck`, `raft-deck-water-isnt-a-tower` and `walk-on-tipped-keel`
scripts (private recordings, so not in this repository).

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

### N-0036
**"Bug reporting is a living feature": keep the report tools growing.**
A raw note from Hearty about the report key and the test harness ([I-0052](#i-0052)): the feature needs constant
development. An agent that builds something new, or notices something that isn't logged but would help a report, should
add the logging itself (or write a proposal if it is big), and the harness's information should be fed to the agents that
write code. Hearty's worry was that agents forget what they made, so the feature would soon go unused unless it is nudged.
Turned into a standing rule for every agent working on the game: **each new feature logs its own state in the flight log and
gets a detector or check for its most obvious failure, in the same run**; when a report lacks something needed to find its
cause, add the logging; and a fix starts from the report's own folder. That is why the flight log has so many small
files, each opening with "what it's for", and why scripts end with a check that "bug reports see it".

*Cited in:* `crates/sa_client/src/flight_log.rs` and its `flight_log/` files (`cargo_log.rs`, `far_flooding.rs`,
`plough.rs`, `room_finder.rs`, `water_meet.rs`), the `aboard-chunk-settles`, `climb-falling-chunk`, `dig-body-away`,
`dig-body-parts` and `dig-debris-body` scripts.

### N-0052
**A bunch of new test scenarios needed for ships.**
A raw note from Hearty listing four sets of ship tests: water falling onto a ship (flat deck, deck with an opening, holes
top and bottom); flying a ship filled with water (sealed, open top, open bottom, both); flying into falling and still
water, crumbs, sand and debris to see how they react; and crumbs and sand through holes. It asked that they come after
"one kind of body" ([I-0154](#i-0154)), because debris and ships become one system. It became the idea
[I-0161](#i-0161), and most of the test scripts quote a few words of it in their headers.

*Cited in:* the `ship-drops`, `ship-flood-fly`, `ship-ram-debris`, `ship-ram-grains`, `ship-ram-sand-bed` and
`ship-ram-water` scenarios and the `ship-drop-*`, `flooded-ship-*`, `ram-*`, `block-drop-dents-sand` and
`debris-resting-big-stops-ship` scripts.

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
([G-0031](#g-0031) to [G-0036](#g-0036), then fix runs 7 to 10). Some scripts made from play recordings stay private; the recordings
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

### E-0016
**The sea's physics tick took 5–11 ms: too slow for smooth 144 Hz.**
Found in fix run 4 while measuring [E-0014](#e-0014). In the sea scene one world tick took a median of 5.1 ms and a
99th percentile of 10.7 ms. A 144 Hz refresh is 6.9 ms, so frames that ran a tick often missed a refresh, even after
fix run 4's even clock: 23.5% of frames took over 1.5 refreshes. Fix run 4 could only fix the drawing side. Two ideas
were weighed: make the water tick cheaper, or run the tick on its own thread. The first went in first (M3 run 5b), the
second after it ([G-0037](#g-0037)).

The speed-up is about 2.3 times with **exactly the same results**: every older script fingerprint is identical and a
replay of [E-0014](#e-0014) matches all 5,174 ticks. Median 7.0 → 3.0 ms and p99 12.1 → 5.3 ms in the same test, under
one 144 Hz refresh. It is five shortcuts in the pixel simulation that change no pixel, for example skipping a whole row
of water that can only stay put (`motion/still_rows.rs`, with a test that it changes nothing step by step), and reading
"how far is the gap above" from cached bits instead of walking up to 128 pixels (`gap_cache.rs`). Every server tick is
now timed in 12 parts, shown in F9 reports ("server ticks (last 10 s)"), the gameplay log and the speed CSV. A
stutter detector's first live report showed the same shape in `float-boat`, so it was never only the sea. What was left
(drawing waiting for a tick) is what the simulation thread removes. Check: play the sea on a 144 Hz screen and swim by
the waves; F9 shows a server ticks line with p99 about 5 ms.

*Shaped:* `crates/sa_sim/src/motion.rs`, `motion/still_rows.rs` and `motion/liquid.rs`, `crates/sa_sim/src/regions.rs`,
`crates/sa_client/src/flight_log.rs`, `apps/mq_client/src/speed_log.rs`.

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

### E-0021
**A dark sliver under a boat for about a second after a sudden move.**
Found in fix run 6 while checking the underlay ([E-0011](#e-0011)). After a debug "Tip", a dark, cave-coloured sliver
showed under the keel for about a second while the boat righted itself, and a fast-falling crate could show a few
dark pixels at its edge. The world was right: the pixels a hull has just left are air until the water flows back in,
and the underlay is skipped for pieces moving more than 2 px a tick. The fix (M3 run 6a): the window draws
those **air pockets** as the water they are about to become, under the piece and before the pieces are drawn. Only air
that is reached from water, below the waterline and within `look.air_pocket_px` (8; 0 = off) of a floating piece is
painted, so a dry cave, the sky and a ship's sealed rooms never are. ⚠ A real air gap near a floating thing (a
tunnel dug under water) may look like water for a moment. Drawing only: the world is untouched. The
`boat-tip-air-pockets` script takes pictures 2, 6, 15, 30 and 60 ticks after a tip. Check: tip or drop the boat on
`float-boat`: no dark sliver under the hull while it swings back. A follow-up is [E-0053](#e-0053).

*Shaped:* `crates/sa_client/src/look/air_pocket.rs`, `apps/mq_client/src/world_view.rs` and `look_view.rs`,
`crates/sa_settings/src/display.rs`.

### E-0022
**With a little water in the cabin, getting out of the seat put the player inside a piece.**
Found when the boat's drop started splashing about 5 px of water into its cabin through the doorways (correct). With
that water under the seat, the `ship-exit-on-water` script spent 10 ticks inside a piece after standing up. For a
while the script turned flooding off to get past it. The cause: standing in shallow room water, nothing ever
"lands", so the feet rested up to 1 px into the deck and the upright box overlapped the hull. The fix:
`floating.aboard.snap_to_deck` (on) snaps standing feet to the ship's pixel grid, as a landing already did. The
script runs with flooding on again and checks the cabin really holds water. A related report, about jumping in room
water, is [E-0045](#e-0045). Check: let the cabin take a little water, sit in the seat, press E: you step out cleanly
onto the deck.

*Shaped:* `crates/sa_server/src/floating/aboard_tick.rs` and `tuning.rs`, `crates/sa_server/src/tuning_table/floating.rs`,
the `ship-exit-on-water` script.

### E-0023
**A guest joining while the boat was still dropping never agreed with the host.**
A guest that joined `float-boat` one second in, while the boat was still dropping into the basin, never matched the
host: 3–4 chunks differed for good. It looked like a join bug and wasn't. The bobbing boat's two ends change a few
water pixels every tick for ever, and a guest gets each chunk at most every `net.chunk_gap` ticks, so the guest is
always a tick or three behind there and an exact "same on this tick" check can never pass. Every change does reach
the guest. The fix was a better check: `GuestsBehind(max_ticks)`, which passes when every chunk the guest differs on
has been waiting no more than that long (the server now says since which tick a chunk has been waiting for a guest).
The `net-join-during-drop` script joins during the drop and still agrees 10 s later with the boat bobbing. Nothing
changed in what a player sees.

*Shaped:* `crates/sa_harness/src/lib.rs` and `net.rs`, `crates/sa_server/src/clients.rs` and `lib.rs`,
`crates/sa_client/src/session.rs`, the `net-join-during-drop` script.

### E-0025
**Driftmail on/off logged every frame flooded the gameplay log.**
In an agent-mode window, "driftmail on" and "driftmail off" were each logged about once a frame (975 and 974 times in
36 s in the harbour). The gameplay log keeps only 2,000 events, so these pushed the real story (digging, sinking, the
detectors) out of an F9 report. The cause: a script's runner pointed driftmail at its own outbox every tick while the
window, which doesn't save, posted "nowhere" every frame. The fix has two parts. A window that doesn't save now
leaves driftmail alone. And a general guard: **a cap per kind of event** (`dev.flight_log_kind_cap`, 30 per window;
0 = no cap), so any future chatty event is counted instead of listed. A "kind" is the event's text with numbers
replaced by `#`, up to its first `:` or `(`. When a window ends, one line says how many were left out ("driftmail on:
945 more in 10 s were left out"). Check: play the harbour for a minute, press F9: the log has no long run of driftmail
lines.

*Shaped:* `crates/sa_client/src/flight_log/kind_cap.rs` and `flight_log.rs`, `apps/mq_client/src/world_saves.rs` and
`dev_settings.rs`, `crates/sa_settings/src/dev.rs`.

### E-0026
**The harbour never falls fully asleep.**
After 60 s the harbour still had moving surface springs and one floating piece awake (which one depended on the order
boats were listed in), so nothing ever fully rested and it cost tick time every tick. It was explained before it was
fixed. A resting boat dips a fraction of a pixel, so its outline covers a new row of water. That water is pushed
aside, and for a pixel under the middle of a wide hull the nearest free spot was straight *up*, through the hull,
onto the deck. It ran off the deck's ends, landed fast beside the boat, kicked the wave springs, and the waves rocked
the boat again. That is the loop of [E-0041](#e-0041). Which boat stays awake depends on list order only because the
loop is chaotic. While that was being found, a workaround went in: `floating.own_splash_px` (0 = off, 16 = on):
falling water that lands within that many px of a floating body moving slower than `floating.own_splash_speed` (30
px/s) makes no wave kick. It is off by default, because at 16 a boat can rest about 1.4° tilted and seven older
scripts change. The real fix is [E-0041](#e-0041) (fix run 8). Check: in the harbour, after 5–10 s the boats and the
sea go completely still. A measurement test (`harbour_sleep`) isolates each link of the loop.

*Shaped:* `crates/sa_server/src/floating/own_splash.rs` and `tuning.rs`, `crates/sa_server/src/water_waves.rs`,
`crates/sa_server/src/crumble/beside.rs`, `crates/sa_harness/tests/harbour_sleep.rs`, the `harbour-drops` and
`harbour-never-sleeps-own-splash-off` scripts.

### E-0028
**An automatic "fell through the deck" report that was a false alarm.**
The game wrote this report itself, on `float-boat`: walking left at 100 px/s, the player's feet ended up inside the
hull within 60 ticks of standing on the deck. It was a detector fault, not a fall. The boat lay tipped on its side in
the drained basin, and the player walked off its deck onto the *outside* of its keel and along it. The detector looked
for a hull pixel 2 px "above" the feet in the **ship's** frame, which on a boat on its side is *beside* the player in
the world, so it said "inside its hull". The fix (fix run 7): a player who isn't aboard is checked with the world's
up. It changes no behaviour, so a private play-test recording still replays exactly: the `walk-on-tipped-keel` script
failed with one event before the fix and passes after. (Later fix runs changed how the boat settles, so the recording
no longer re-creates that exact moment; the fix itself is unchanged.) Check: walk along the outside of a boat lying
on its side: no "fell through a deck" report.

*Shaped:* `crates/sa_client/src/flight_log.rs` (`ship_facts`), the `walk-on-tipped-keel` script.

### E-0029
**A ship landed in sand drew a black jagged shape beside its cabin.**
Hearty's F9 report in `orbit-sandfall`: "sand and ships not playing nice". The ship had landed against a sand pile, and
a black, jagged shape was drawn where sand was, as if the dark room colour followed the sand's outline. Replaying the
report showed the shape is the **room map**: hull cells that were dug away or eaten, and open to the outside, still
counted as room, so they were drawn in the dark room colour. The fix (fix run 9, together with
[E-0056](#e-0056)): a hole dug into a ship from outside stays outside (`floating.dug_holes_stay_outside`, on): its
pixels join no room (`ShipRooms::dig_keeping_outside`). The `dug-cabin-stays-outside` script cuts a block out of the
harbour boat's cabin roof: the cabin keeps its 576 px (it was 640, the hole having joined it). Side-wall and floor
holes still join the room, because making every hole "outside" stopped boats sinking; [E-0059](#e-0059) covers the
rest. Same play-test session as [E-0030](#e-0030). Check: land the ship in the sand pile: no black shape beside the
cabin.

*Shaped:* `crates/sa_server/src/floating/dig.rs` and `tuning.rs`, `crates/sa_sim/src/rooms.rs`,
`crates/sa_harness/src/lib.rs`, `apps/mq_client/src/debug_panel/floating_tab.rs`, the `dug-cabin-stays-outside` script.

### E-0030
**Getting out of a ship in sand put the player 237 px away.**
An automatic report in `orbit-sandfall`, same session as [E-0029](#e-0029): pressing E with the ship in a sand pile
moved the player 237 px from the seat (the limit is 92) and down into the ground. The exit search found none of its
three usual spots free and then went far. The fix (fix run 7): when those spots are all blocked, look for the nearest
free spot for a player box round the seat, level with it or **above** it (world up) and to either side, within
`floating.aboard.exit_search_px` (32; 0–64). Never below the seat. If there is none, the rider stays seated, a line
says "No room to get out" for 3 s on the flight HUD, and the gameplay log notes it ("E refused: no room to get out
near the seat"). A unit test builds the tiny ship with every usual spot blocked. Check: land a ship in a sand pile and
press E: you step out close by, or stay in with the message.

*Shaped:* `crates/sa_server/src/ship/exit_aboard.rs` and `ship.rs`, `floating/tuning.rs`,
`apps/mq_client/src/flight_hud.rs`, `crates/sa_client/src/flight_log.rs`.

### E-0032
**You couldn't enter a ship from below.**
Hearty's F9 in the harbour: "can not enter sinking ship from below, this also occurs when not flooded". The boat was
sunk and tilted, with a hold open at the bottom where it had broken, and the player swam up under it but didn't get
in. Boarding only happened by standing on the deck (the walk-aboard handover), never by moving into a room through an
opening from outside. The fix (fix run 7): a player in the world who gets within `floating.aboard.enter_reach_px` (2;
0–8) of an **opening** of one of a ship's rooms (a dug hole, a doorway, a broken hull), from any side, swimming or
walking, is handed aboard "with a small lift". A player who has just left through an opening is not handed straight
back through it. The gameplay log says "came aboard through an opening". The `enter-through-hole` script guards it.
The small lift is what [E-0046](#e-0046) later needed to allow for. Check: dig a hole in a floating boat's keel and
swim up under it: you come aboard into the hold, and sink back out the same way.

*Shaped:* `crates/sa_server/src/floating/aboard_tick.rs`, `tuning.rs`, `crates/sa_server/src/floating.rs`,
`crates/sa_server/src/player/aboard.rs`, the `enter-through-hole` script.

### E-0033
**Debris launched in space disappeared.**
Hearty's F9 in `deck-debris`, about 19,700 px up: debris taken into space on a ship and launched vanished from the
screen. This was the design working, not a bug: a piece that flies past the **lost-above line** leaves the world on
purpose as "driftmail" (written to a local file and counted as exported, so nothing is silently lost). The fault was
that nothing said so. The fix (fix run 7) says it rather than keeping the debris: for 3 s after a piece is sent off, a
line on screen says so, the gameplay log records the piece and its pixel count, and the server keeps the tick of the
last one so the window can show it. Check: fling debris past the line in space: a "sent off as driftmail" line shows,
and the F9 log says so.

*Shaped:* `crates/sa_server/src/space/state.rs`, `apps/mq_client/src/flight_hud.rs` and `main.rs`,
`crates/sa_client/src/flight_log.rs`.

### E-0034
**Water climbs floating pieces: a ship's deck never stayed clear of water.**
Hearty's F9 in the harbour: "water climbs physics blocks, ships deck cannot be clear of water". Little bumps of water
stood on the hull ends and the deck edge above the sea line. It is the same churn as [E-0026](#e-0026): water pushed
up through a resting hull lands on its deck. The root fix is [E-0041](#e-0041) (fix run 8). This issue added the
measuring: `floating/deck_water.rs` counts water pixels standing above the waterline on every floating ship's deck or
roof, the gameplay log notes when water starts standing on a deck, and a harness check reads the most seen. The
`deck-stays-dry` script: from 20 s on, no water stands on either boat's deck for 60 s. Check: wait 20 s by the boats in
the harbour: the decks stay clear.

*Shaped:* `crates/sa_server/src/floating/deck_water.rs` and `floating.rs`, `crates/sa_client/src/flight_log.rs`,
`crates/sa_harness/src/lib.rs`, the `deck-stays-dry` script.

### E-0035
**Water beside a heap of rubble kept fidgeting instead of settling.**
Hearty's F9 in the harbour: by a heap of crumbs at the shore the water surface kept spiking and never rested. A
re-measure in fix run 10a, from the report's own end save, found the heap itself was fine: the water beside it is level
within 1 px and its chunks sleep. What still fidgets is the moored boat 500 to 800 px away, off the report's screen. Its
bob of under a pixel covers and uncovers one water pixel at the hull's bottom edge. Covered, the pixel is pushed up into
the gap between boat and quay; uncovered, the leveller sends it back down. That loop keeps four or five chunks awake for
ever. **Only the heap part is fixed**: the loop is a separate fault, and the `water-settles-by-crumbs` script still
expects to fail on it. Check: in the harbour, mine stone, put gravel into the shore water, wait 20 s: the surface beside
the heap is flat and still.

*Shaped:* the `water-settles-by-crumbs` script (it starts from a private recorded play session, so it isn't in this
repository).

### E-0037
**Standing on crumbs under water popped the player up.**
Hearty's F9 in the harbour: standing on a heap of crumbs under water, on top of the sunk boat, "teleports you up". A
ship that settles can carry a player's box into the **world's** crumbs or sand (those aren't part of the ship), and
the push-out lifted the player through the heap in one step. The fix (fix run 7): a player aboard is lifted out of the
world's ground at most `floating.aboard.unstick_px` px a tick (3; up to 256 = at once, as before), so you rise out
smoothly. On the planet the push-out is unchanged. The `crumbs-under-water` script guards it. Check: stand on the sunk
harbour boat under a heap of crumbs: you rise out of them smoothly, no 30 px jump.

*Shaped:* `crates/sa_server/src/player/aboard.rs`, `terrain.rs` and `player.rs`, `crates/sa_server/src/floating/tuning.rs`,
the `crumbs-under-water` script.

### E-0038
**The stutter detector read a clock that alternates even when frames start evenly.**
Found while measuring at 144 Hz for the simulation thread ([G-0037](#g-0037)). macroquad's `get_frame_time()` follows
each frame's own work, so it alternates between about 1 ms and 13 ms when frames alternate between "ran a tick" and
"didn't", even though the frames **start** every 6.94 ms. The stutter detector, the F3 fps line and the report's
frames line all read it, so a steady 144 fps looked like a 15 ms "spread" that the screen never showed. Several
automatic uneven-frames reports had this shape: frame p1 0.3–0.5 ms, p99 about 16 ms, 42% of frames running a tick, at
a steady 144 fps. The fix (fix run 7): the frame numbers use the time between frame **starts** (from a steady clock),
and "work ms", the window's own work per frame, is shown beside it. A unit test feeds alternating 1/13 ms work at
steady starts and expects no report. This was the first half of the stutter story; [E-0048](#e-0048) is the second.

*Shaped:* `crates/sa_client/src/frame_pacing.rs` (`FrameStarts`), `apps/mq_client/src/frame_pacing_view.rs`.

### E-0039
**Float-boat: frames that run a tick spent about 7 ms in the window, not in the tick.**
Also found by the simulation-thread run ([G-0037](#g-0037)): with the thread on or off, frames that ran a tick spent
about 7 ms of work in the **window** while the tick itself took about 1.3 ms. Fix run 7 added the measuring: the
speed CSV got the window's parts (picture sync, world drawing) and `mark_*` milestone columns for each stage of a
frame. That found it: the bobbing boat's **underlay** texture was made new every tick (about 6 ms). Fix run 7 reused
it when the size matched (tick frames 6.4 → 1.8 ms of work). Fix run 8 did the rest: the texture only ever *grows*,
and only its top-left w × h is used, so a boat that changes size as it tilts no longer remakes it. Check: watch the
boats bob in the harbour or `float-boat` for 30 s: frame time stays even, no spikes on tick frames.

*Shaped:* `apps/mq_client/src/world_view.rs` (the grow-only upload), `speed_log.rs`, `agent.rs` and `main.rs`.

### E-0040
**The yellow status line was drawn with most letters missing.**
In a fresh play window, the yellow status line (the "Auto-report saved" notice) read "to r ort d ( r t d …". The letters
that did show were exactly the ones in the hint drawn every frame since the start ("Block: dirt (Q/E)"), so every
letter the window had never drawn at that size was blank. That points at the font's glyph cache: macroquad draws text
from one picture of letters and adds each new letter, at each size, the first time it is drawn; when the picture is
full it is remade twice as big while the frame's text is already queued against the old one. The exact frame order
wasn't pinned down. The fix (fix run 8) is small and safe either way: before the first frame, every printable ASCII
letter is put in the atlas at every size the game draws, so during play no letter is new and the atlas never grows
(about a megabyte of graphics memory, once). The same run shortened the F5 Look tab's labels that ran past the
33-letter label column and added a test that every row fits. Check: open F5 and look at every tab: no label cut off;
after an auto-report the yellow message reads in full.

*Shaped:* `apps/mq_client/src/font_cache.rs` and `main.rs`, `apps/mq_client/src/debug_panel/look_tab.rs`.

### E-0041
**Water pushed aside by a resting hull went up through it onto the deck.**
Found while explaining [E-0026](#e-0026). The loop: a resting boat dips a fraction of a pixel, its outline covers a new
row of water, and the shared quick rule for pushed-aside pixels (`find_room`) picked the nearest free spot, which for a
pixel under the middle of a 136 px wide hull was straight **up**, through the hull. That water ran off the deck's ends,
fell about 10 px, landed at 1 px or more a tick and kicked the wave springs; the waterline beside the boat moved, which
woke and pushed the boat, and it began again. It is also the churn at the float-boat's ends, and the cause of
[E-0034](#e-0034). The fix (fix run 8): water displaced by a **floating body** goes out *beside* it, never up through
it (`floating.water_out_beside`, on; off gives exactly the game before). A far search starts from every such pixel, from
both ends of the row in turn, through water and sideways or down through the hull, never a step up into one. It picks
the nearest spots that rest on the world's water, so the sea rises a little as a thin layer along its surface rather
than in a mound; searching from both ends stops a left-to-right queue giving one side more and resting the boat 2°
tilted. Sand and crumbs a boat pushes on a beach still go the old way. Fail-first test: the old search sends some of
the water under a wide hull up through it. Scripts: `deck-stays-dry` (decks dry for 60 s from 20 s on), `harbour-drops`
(the whole harbour asleep), `deck-wet-beside-off` (the old behaviour). Fix run 9 then capped how high this water may
rise ([E-0047](#e-0047)). Check: wait 20 s by the boats: decks stay dry and the sea goes still.

*Shaped:* `crates/sa_server/src/crumble/beside.rs` and `displace.rs`, `crates/sa_server/src/crumble.rs`,
`crates/sa_server/src/floating/buoyancy.rs`, `deck_water.rs` and `tuning.rs`, `crates/sa_harness/tests/harbour_sleep.rs`.

### E-0042 (example id)
Not a real note. Comments and tests use it as a sample issue number, for example for a report folder renamed
`E-0042-files/` (`crates/sa_client/src/replay.rs` and `report.rs`, `crates/sa_harness/src/to_script.rs`).

### E-0043
**The F5 tick boxes were only light or dark.**
Hearty's report: "checkboxes are either light or dark, not really helpful as a checkbox to what it means", with a note
that this panel will not survive into the finished game, so a low-effort fix is wanted. macroquad's tick box is a plain
19 px square, light when on and dark when off, so nothing says which is which. The fix (fix run 8): one skin for the F5
panel, with a tick box drawn from two small pictures made in code, and every tick box in the panel goes through one
shared function. On shows a white tick on green; off is an empty dark box with a light outline. Check: F5 → Floating:
boxes that are on show a white tick on green; off boxes are empty and dark.

*Shaped:* `apps/mq_client/src/debug_panel/tick_box.rs` and `debug_panel.rs`.

### E-0044
**Thin seam lines in the sky when zoomed out.**
Hearty's F9 over the harbour: "zoom grid lines can been seen in the sky", and then a correction: "the lines can be seen
everywhere". Thin dark lines formed a grid in the lower sky (vertical about every chunk, one horizontal just above the
sea). Classic tile seams: chunk pictures placed at fractional screen positions leave a sub-pixel gap, and the darker
colour behind shows through. At zoom 0.32 a 512 px picture is 163.84 screen px wide, so rounding only the near corner
left gaps. The fix (fix run 8): both corners of each picture land on whole screen pixels, with the far corner worked
out exactly as the next picture's near corner, so neighbours meet with no gap. A fail-first test covers the zoom 0.32
case. Check: in the harbour, zoom out 2–4 notches and look at the sky band: no grid lines.

*Shaped:* `apps/mq_client/src/sky_view.rs` and `world_view.rs`.

### E-0045
**Shallow water inside a ship: you couldn't float and your jump didn't come back.**
Hearty's F9 in `float-boat`: "water inside ship either does not let you float in it, or doesnt reset jump, maybe both".
The report said "on the ground: false" while standing still on the hold floor in knee-deep room water, so the jump was
never reset: in shallow room water the player was neither swimming (too shallow) nor landed. It is the same family as
[E-0022](#e-0022), where the feet were snapped to the deck but standing in shallow room water still didn't count as
landing. The `room-water-jump` script is the guard (fix run 9): it cuts two deck blocks over the bow hold, pours
knee-deep water into it, drops the player in through the hole, and checks that they are **on the ground** on the
floor in that water and that two jumps in a row both rise 20+ px, one at each landing. Then the hold is filled most of
the way and holding jump keeps the player floating near the top. Check: in `float-boat`, stand in ankle-deep hold
water and jump twice: you get the jump back.

*Shaped:* the `room-water-jump` script (the player/ship code it exercises is in
`crates/sa_server/src/player/aboard.rs`).

### E-0046
**Automatic reports: walking-aboard handovers moved the player 2.3–2.5 px.**
Two automatic reports (`float-boat` and the harbour, the second logged as [E-0052](#e-0052)) said a walk-aboard
handover moved the player 2.3 and 2.5 px, just over the detector's 2 px limit. Not a jump. Fix run 7's rule for boarding
through an opening ([E-0032](#e-0032)) hands a box aboard "with a small lift" of up to the reach plus half a pixel, so
a box stopped almost the full 2 px reach under an edge is lifted about 2.4–2.5 px by design. The fix (fix run 9) makes
the detector count only the part of a handover the opening rule did *not* lift on purpose: the server keeps the
biggest handover jump less that allowed lift (`AboardStats::handover_check_max_px`), and the flight log's detector
reads it. A real 3 px jump still reports. Check: climb into the `float-boat` through a floor hole: no handover jump
auto-report.

*Shaped:* `crates/sa_server/src/floating/aboard_tick.rs`, `crates/sa_server/src/player/aboard.rs`,
`crates/sa_client/src/flight_log.rs`.

### E-0047
**A tall spout of water stood above the sea beside a tipping boat.**
Hearty's F9 in `float-boat`: "water going crazy, physics stuff probably". Beside the tipped, sinking boat a thin column
of water stood maybe 150 px above the sea, with a shelf of water round its foot. The water pushed aside by the sinking
hull was being sent straight up. Fix run 8's rule ([E-0041](#e-0041)) sends it beside the hull, but its search walks
through water in every direction, so it also climbed any column already standing above the sea and put the next
pixels on top. The fix (fix run 9): each floating body gets a **ceiling**, the sea's surface round it plus
`floating.beside_max_rise_px` (3; -1 = no ceiling, exactly fix run 8). The surface is the middle value of the top water
pixel in many columns sampled 4–96 px out on each side, so a tower or two among them can't move it (and not the water
body's own "lowest open spot", which can be deep inside a sunk hull). Pixels that find no home under the ceiling go
where fix run 8 put them, so nothing is lost. A new measurement of "water above the sea" feeds the flight log (an event
when water stands `dev.water_tower_px`, 24, or more above it) and the harness. The `sinking-no-tower` script guards
it; `sinking-tower-off` keeps the old behaviour measurable. Check: tip and sink the boat on `float-boat`: no tall spout
stands beside it. The same cause was reported again in the harbour: [E-0051](#e-0051).

*Shaped:* `crates/sa_server/src/floating/beside_ceiling.rs`, `crates/sa_server/src/crumble/beside.rs` and
`displace.rs`, `crates/sa_server/src/floating/tuning.rs`, `crates/sa_client/src/flight_log.rs`,
`crates/sa_settings/src/dev.rs`.

### E-0048
**Automatic reports: uneven frames for 10 s in a row in the harbour.**
The first report with fix run 7's frame-start detector: frames started 1.4 to 12.2 ms apart and the window's own work
reached 11.6 ms at about 143 fps. This one is real, not only the clock fault of [E-0038](#e-0038). Fix run 8 had
already fixed the most likely cause ([E-0039](#e-0039): the boats' underlay picture remade as they tilt). Three more
reports at 143–144 fps in the harbour came later, each with window work p99 of 13–17 ms (the harbour's earlier
measure was 8.1 ms), so the window's work still spiked while ships flooded or sank:

| Report | Doing | frame p1 / p50 / p99 ms | window work p50 / p99 ms |
|---|---|---|---|
| [E-0063](#e-0063) | digging the boat, a room flooding | 0.3 / 4.0 / 16.8 | 2.1 / 16.7 |
| [E-0064](#e-0064) | boat sunk (fully under) | 2.5 / 6.9 / 13.4 | 1.4 / 12.9 |
| [E-0060](#e-0060) | a second ship flooding, swimming | 0.1 / 6.9 / 14.3 | 1.8 / 13.4 |

Fix run 10b found **two causes**.
1. The detector judged the spread of frame starts, so a steady 144 fps with V-sync (a slow frame now and then, caught up
   by a quick one) was called uneven. It now counts **missed refreshes**: a second is uneven when more than
   `dev.uneven_frames_missed` (3 on a 144 Hz screen, about 2%) refreshes showed no new picture. The refresh is guessed
   from the frames themselves. `dev.uneven_frames_rule` chooses `missed_refreshes` (default) or the old `spread`
   (⚠ the old rule reports stutter on a steady screen whenever about one frame in a hundred is slow).
2. The real slow frames: turning the bobbing or flooding boat's picture (the RotSprite look) on the window thread took
   4–27 ms a turn. A faster turner gives **exactly the same pixels** (rows in parallel on `graphics.turn_threads`, 4;
   no work for pixels that can't be hit; one colour when all 64 samples agree; a unit test demands identical pictures
   at many angles and thread counts). One measured harbour case: frame-start p99 14.2 → 8.7 ms and late frames 24% →
   4%; another 11.3 → 10.7 ms.

Only **partly fixed**: 4–14 ms turns remain under load. Next ideas: turn pictures off the window thread, or keep the old
picture until the new one is ready.

*Shaped:* `crates/sa_client/src/detectors/frames.rs`, `frame_pacing.rs` and `look/turn_fast.rs`,
`apps/mq_client/src/frame_pacing_view.rs`, `look_view.rs`, `speed_log.rs` and `report.rs`,
`crates/sa_settings/src/display.rs`.

### E-0049
**Water was blocked by the player; it should flow round.**
Hearty's F9 in `dive-pool`: "water still blocked by player, needs to flow 'around'". Standing in a notch at the pool's
edge, the player's box acted as a wall and the notch behind stayed dry. Fix run 2's `water.flows_past` only helps a body
that is *moving* (the water it walks into goes behind it), so a body standing still dammed the water for ever. The fix
(fix run 9): each tick, for a player on the planet, the box's rows are looked at from the bottom up. Where the column
just beside the box on one side holds water and the other side is empty, one water pixel moves straight across. At most
`water.flows_round_px` (2) pixels a tick; 0 = the player dams water, as before. Only straight across, at the same row,
so it can only even the two sides out, never lift water, and every pixel is moved, never made or lost. The `notch-pool`
scenario and `water-round-player` script check that the notch fills to the pool's level and the player stays on the
ground. Check: stand still at the water's edge in a dive pool or the notch pool: the water flows round you.

*Shaped:* `crates/sa_server/src/water_round.rs`, `water_tuning.rs`, `player.rs` and `lib.rs`, `scenarios/notch-pool.ron`.

### E-0050
**Splashes threw single drips very high.**
Hearty's F9 in `high-dive`: "single drips can rise quite high from splash effect when jumping near them". A lone drip
on the ground got the same kick as a body of water, so landing or jumping beside one flung it far up. The fix (fix run
9): a drop thrown from a **lone** water pixel (none of its 8 neighbours is water) flies at most
`particles.lone_drip_speed` px/s (120, about 8 px high at 1 g; 0 = no limit, as before). Water from a pool keeps its
full speed, so a big splash still looks right. Check: high dive: jump beside single drips and they hop a few pixels,
not fly high.

*Shaped:* `crates/sa_server/src/splash.rs` and `particle_tuning.rs`.

### E-0051
**A sunk ship moving about made spikes of water above the sea.**
Hearty's F9 in the harbour: "sunk ship can cause water ripples above water when moving around". A thin spike of water
about 50 px tall stood above the sea over the sunk, full boat. It had the same cause as [E-0047](#e-0047): displaced
water sent up. Fix run 9's ceiling ([E-0047](#e-0047)) helped, but Hearty reopened it ("same issue, less intense now, but
still noticable"), and [E-0065](#e-0065) added that the *player moving* in the water raises pillars too. The cause found
(fix run 10a): the water **you** push aside was sent up its column to the first air, and deep under the sea that is the
surface right above you, so every push stacked one more pixel: pillars up to 66 px over a swimmer or someone standing on
a sunk ship. Now pushed water lands no higher than the open sea plus 3 px and spreads along the surface
(`water.push_max_rise_px`, 3; -1 = the old way; ⚠). The "water above the sea" reading now sees thin pillars round
players too (it had missed both reports): from 160 px above the sea down, the first thing met is still water, at most
8 px wide with air both sides. A new detector fires when water stands `dev.water_tower_px` (24) px or more above the sea
for 30 ticks in a row. Scripts: `pillar-push-guard`, `pillar-push-ride-down`, `pillar-over-sunk-ship`, `sinking-no-tower`.
Check: in the harbour, dig the bow under, ride the boat down, stand on it sunk for 20 s and swim about: no water
pillar rises over you.

*Shaped:* `crates/sa_server/src/water.rs` and `water_tuning.rs`, `crates/sa_server/src/player.rs`,
`crates/sa_server/src/floating/beside_ceiling.rs`, `buoyancy.rs` and `aboard_tick.rs`, `crates/sa_client/src/detectors.rs`,
`crates/sa_settings/src/dev.rs`.

### E-0052
**Automatic report: a walking-aboard handover moved the player 2.5 px (harbour).**
A second report of the same thing as [E-0046](#e-0046): the 2 px handover detector, just over its limit. Marked a
duplicate and fixed with it (fix run 9).

*Shaped:* the same code as [E-0046](#e-0046): `crates/sa_server/src/floating/aboard_tick.rs`,
`player/aboard.rs`, `crates/sa_client/src/flight_log.rs`.

### E-0053
**A block of water was drawn under the boat after flying it out of the sea.**
An F9 report with no words, in `float-boat`: flying the boat about 120 px above the sea, a flat rectangle of
water-coloured pixels hung under its hull in mid-air. Nothing in the world was there; it was drawing. The air pockets of
[E-0021](#e-0021) are painted in the neighbouring water's colour, and a boat flying over the sea with a thin stream of
water pouring from its hold read as "in the water", so every air pixel under its waterline (the whole box under the
hull) was painted as one flat block. The fix (fix run 9): any painted patch that reaches the picture's edge is
un-painted. A real pocket is air the water closes round, beside or under a hull; air under the waterline that runs out
to the edge of the search box is open air below the water's level, not a pocket. Check: fly a boat with a holed hold out
of the sea: no block of water under it.

*Shaped:* `crates/sa_client/src/look/air_pocket.rs`.

### E-0054
**The build stamp was stale: reports named the wrong commit.**
Every F9 and automatic report says which commit the game was built from (`found_in`). Nine of Hearty's reports named a
commit from hours earlier, though their own text showed newer code was in. The build stamp had not been refreshed when
the code moved on. The exact reason wasn't pinned down, so the fix (fix run 9) is a **fallback that works whatever made
the stamp stale**: the game reads the repository's own history, and if the branch moved to a newer commit after the
stamp was made and before the program file was written, it remembers that commit. A stale stamp is then shown in F3, the
console and every report ("STALE STAMP: built after …") instead of silently naming the wrong commit. A unit test builds
that case (stamped at one time on commit A, branch moved to B later, program written after). Check: play after any
update and press F9: `found_in` names the newest commit, or F3 says STALE STAMP. See also the build stamp idea
([I-0055](#i-0055)).

*Shaped:* `crates/sa_client/src/build_info.rs`, `apps/mq_client/src/report.rs`.

### E-0055
**Automatic report: uneven frames in `float-boat`.**
Real uneven frames, not only the clock effect: window work p50 6.7 ms and p99 11.1 ms at 133 fps, on a build with fix
run 8. It was sent to fix run 9 first and then handled with [E-0048](#e-0048) in fix run 10b: the same two causes (the
detector judging the spread of frame starts, and the slow turning of a bobbing boat's picture on the window thread).
Both are described there, including what is still open.

*Shaped:* `crates/sa_settings/src/display.rs` (`dev.uneven_frames_rule`, `dev.uneven_frames_missed`,
`graphics.turn_threads`), `crates/sa_client/src/detectors/frames.rs`.

### E-0056
**The harbour boat's dark backdrop stuck up above the hull.**
Hearty's F9 in the harbour: "background issues in harbour, in this image, no background was mined with right click,
either something is breaking the background, or the ship spawns broken". The boat's dark room backdrop rose in a jagged
black shape well above the cabin, and the cabin roof planks looked missing. No hull was eaten: the **room map** took in
cells open to the outside. A dug hull pixel that touches the outside was adopted into a room, so holes in the roof
drew the dark room colour instead of sky. The same cause as [E-0029](#e-0029), and the same fix (fix run 9):
`floating.dug_holes_stay_outside` (on). Roof holes stay outside. The `dug-cabin-stays-outside` script cuts a
block from the cabin roof from outside and checks the cabin keeps its 576 px (it was 640). Check: in the harbour, dig a hole in
the cabin roof from above: you see sky through it, not the dark room colour. Digging away *all* the cabin's walls was
left for [E-0059](#e-0059).

*Shaped:* `crates/sa_server/src/floating/dig.rs` and `tuning.rs`, `crates/sa_sim/src/rooms.rs`,
`apps/mq_client/src/debug_panel/floating_tab.rs`, the `dug-cabin-stays-outside` script.

### E-0057
**A floating crate rose on a growing tower of water.**
Hearty's F9 in the harbour: "god mode crate rises from the ocean.. its still going". The planks block floated up on a
thin column of water maybe 300 px tall, with a flat shelf of water above sea level round its foot. A runaway in fix run
8's "water goes beside the hull" rule ([E-0041](#e-0041)): its search also climbed any column already above the sea, so
a small plank sank into its own pushed-aside water, rode up on it, and built a hollow tower a hundred pixels tall in
seconds (a sinking boat raised the sea round the plank and started it). The fix (fix run 9) is the ceiling of
[E-0047](#e-0047), `floating.beside_max_rise_px`. The `crate-no-water-tower` script replays a private play-test
recording of digging the boat until it sinks: at the end no water stands 20–220 px above the quay (with the ceiling off
the towers were thousands of pixels). Check: dig the boat until it sinks and wait 30 s: no column of water rises out of
the sea.

*Shaped:* `crates/sa_server/src/floating/beside_ceiling.rs`, `crates/sa_server/src/crumble/beside.rs`,
`crates/sa_client/src/flight_log.rs`, the `crate-no-water-tower` script.

### E-0058
**A floating block spun for ever like a windmill.**
Hearty's F9 in the harbour: "and now its got infinite rotateing like a windmill". The planks block kept turning on the
water and never stopped, and water stood in a flat shelf above sea level round the boat. Fix run 9 removed the water
plateau (the ceiling of [E-0047](#e-0047)), but the block still spun: only turning buoyancy off stopped it, so the
buoyancy force fed the spin. The cause (fix run 10a): the water beside the block stood a little higher on one side, and
buoyancy pushed straight up at a point that is always on the deep side, so it turned the block the same way at every
angle. Now small bodies (up to `floating.slope_buoyancy_px`, 48 px) are pushed **square to the sloping surface**. The
blocks come to rest **tilted about 45° on a corner**, which is how a square of about half water's density really
floats. A new detector (`dev.float_spin_turns`, 1) reports a floating piece that turns that many whole turns one way
lately; a rocking boat's sway doesn't fire it. The `floating-block-rests` script was an expected failure until this
fix. Check: in the harbour, watch the small planks blocks for 20 s: they settle, maybe tilted on a corner, and stop
turning.

*Shaped:* `crates/sa_server/src/floating/buoyancy.rs`, `waterline.rs` and `tuning.rs`,
`crates/sa_server/src/physics/float.rs`, `crates/sa_client/src/detectors.rs`, `crates/sa_settings/src/dev.rs`, the
`floating-block-rests` script.

### E-0059
**A cabin with its walls dug away still drew its dark room rectangle.**
Found in fix run 9 while replaying [E-0056](#e-0056): once every wall of the cabin is dug away, the room map still held
the cabin's old room, drawn as a dark rectangle standing on the deck. Roof holes already stay outside; side-wall and
floor holes still join the room, because making them all "outside" stopped boats sinking. The cause: rooms were never
removed. The fix (fix run 10a): after a dig, a room with no hull beside or above it and no water in it **dissolves**
(`floating.wall_less_rooms_go`, on). Holes below the waterline keep flooding, since a room with water in it stays. The
`wall-less-cabin-no-room` script checks the cabin box vanishes while the holds stay. Check: in the harbour, dig away the
boat cabin's whole roof from outside: the dark cabin box vanishes, the holds stay.

*Shaped:* `crates/sa_server/src/floating/dig.rs` and `tuning.rs`, `crates/sa_sim/src/rooms.rs`, the
`wall-less-cabin-no-room` script.

### E-0060
**Automatic report: uneven frames in the harbour while a ship floods.**
One of three harbour reports at about 144 fps (frame p1 0.1 ms, p99 14.3 ms; window work p99 13.4 ms) that were
marked duplicates of [E-0048](#e-0048). At a steady frame rate a slow frame now and then, caught up by a quick one, is
not stutter (the clock fault of [E-0038](#e-0038) is the same shape), but here the window's own work really did spike,
so it shares [E-0048](#e-0048)'s root. Handled in fix run 10b: see
[E-0048](#e-0048) for the missed-refresh stutter rule and the faster picture turning.

*Shaped:* `crates/sa_client/src/detectors/frames.rs`, `crates/sa_settings/src/display.rs`.

### E-0061
**Right click put water in the sky instead of mining the back wall.**
Hearty's F9 in the harbour: "right click places water?" With water selected, a small square of water hung in open sky at
the cursor and began to fall. Right click's default job is to mine the back wall ([G-0039](#g-0039)), and there is no back
wall in the sky, so right click had taken the *place* path with the selected block. The cause (fix run 10b): at 144 Hz a
quick right click can go down and up within **one game tick**. The press was kept, but the tool was taken from the last
frame (place a block), so the tick placed your selected block. Now a press released before its tick keeps the tool it
was pressed with. A new gameplay-log watcher notes the place key and its tool ("place key: mine the back wall"), and a
detector fires when the tool changes while the key stays held. The `right-click-tap-sky` script is fail-first: 115
water pixels in the sky before the fix. Check: in the harbour with water selected, quick right clicks in open sky place
nothing; right click still mines the back wall.

*Shaped:* `crates/sa_client/src/session.rs` (`latch_presses`), `session/place_watch.rs`, `recording.rs` and
`sim_play.rs`, `crates/sa_client/src/detectors.rs` and `report/policy.rs`, the `right-click-tap-sky` script.

### E-0062
**Flying the float-boat into space: slow support ticks and 7 ms of window work.**
An automatic uneven-frames report at 126 fps, with the boat flown to about 5,750 px (above the edge of space) at zoom 2.
It held two separate things.
1. **Slow ticks of 19–23 ms in the support pass** while the boat rose. Each new sky chunk row the rising boat reaches
   rebuilds the whole support grid (11 rebuilds, about 20 ms each). **Not fixed here**: it goes to a later work
   scheduler (build the band with a few rows of headroom, or spread the rebuild).
2. **Window work of 7 ms with an almost empty screen.** It did not reproduce, because replays don't restore the camera
   zoom. The faster ship-picture turning of fix run 10b ([E-0048](#e-0048)) cut this report's window work p99 from 12.7
   to 5.6 ms anyway. Unlike the clock fault of [E-0038](#e-0038), this one stays "uneven" under the missed-refreshes
   rule: 126 fps on a 144 Hz screen drops pictures.

*Shaped:* `crates/sa_client/src/detectors/frames.rs`, `crates/sa_settings/src/display.rs`.

### E-0063
**Automatic report: uneven frames in the harbour while digging a ship.**
A second duplicate of [E-0048](#e-0048): 143 fps, frame p1 0.3 ms and p99 16.8 ms, window work p99 16.7 ms while the
player dug the boat and a room flooded. Same two causes and the same fix run 10b changes; a benchmark script
(`bench/agent/window_ab.sh`) can replay a report like this one to compare before and after.

*Shaped:* `crates/sa_client/src/look/turn_fast.rs`, `crates/sa_client/src/detectors/frames.rs`.

### E-0064
**Automatic report: uneven frames in the harbour with a sunk ship.**
A third duplicate of [E-0048](#e-0048): 143 fps, frame p1 2.5 ms and p99 13.4 ms, window work p99 12.9 ms with the boat
fully under water. After the faster picture turning, frame-start p99 on this report fell from 14.2 to 8.7 ms and late
frames from 24% to 4%.

*Shaped:* `crates/sa_client/src/look/turn_fast.rs`, `crates/sa_client/src/detectors/frames.rs`.

### E-0065
**More water pillars above the sea from a sinking ship and player movement.**
Hearty's F9 in the harbour: "more large water pillars from ship sinking and player movement". A thin pillar about 100 px
tall stood on the sea above the sunk, tipped boat while the player swam beside it. The same thing as
[E-0051](#e-0051), marked a duplicate, but with a new part: the **player moving** in the water also raises pillars.
The cause and fix (fix run 10a) are in [E-0051](#e-0051): the water you push aside now lands no higher than the open
sea plus 3 px (`water.push_max_rise_px`), the same ceiling applies to a player standing on a sunk ship, and the
"water above the sea" reading and detector now see pillars round players. Scripts: `pillar-over-sunk-ship`,
`pillar-push-guard`, `pillar-push-ride-down`.

*Shaped:* `crates/sa_server/src/water.rs`, `water_tuning.rs` and `player.rs`,
`crates/sa_server/src/floating/aboard_tick.rs` (a player on a sunk ship never gets a pillar over them),
`crates/sa_client/src/detectors.rs`.

### E-0067
**Ships ignored the gravity setting.**
Hearty's F9 on the float-boat: "ships not effected by gravity setting". Heavy gravity should bob the boat lower, or sink
it, and crush gravity shouldn't let it float. The first finding was that real physics gives the same float level
everywhere: gravity scales the boat's weight and the water's weight by the same factor, so it floats 61–64% under from
0.16 g to 4 g. What did ignore gravity was the *motion*: bob, water drag and slosh were tuned at 1 g. Fix (gravity
everywhere S1, [G-0049](#g-0049)): in the default "real" model the level stays but the bob follows gravity. Heavy bobs
quick and short (0.68 s against Earth's 1.12 s) and the Moon sinks in slowly. An "arcade" model, labelled ⚠ in F5 →
Floating, makes Heavy sink the boat and lifts it high on the Moon. A settled boat now wakes when gravity or the model
changes. Left at the time: the Moon boat bobbed only once ([E-0076](#e-0076)). Check: float-boat, F5 Moon: it sinks in
slowly; Heavy: quick short bobs; Floating → arcade, then Heavy: it sinks.

*Shaped:* the `gravity-boat-heavy` and `gravity-boat-moon` scripts.

### E-0068
**Gravity "heavily underused": a second F9, a minute later.**
The same session as [E-0067](#e-0067), marked a duplicate: gravity needs more work, splashes and waves don't change, ships
don't behave. The water half was built as gravity everywhere S2 ([G-0049](#g-0049)): ripples roll at √g, splash speeds
scale by √g (a slab dropped on the Moon made no drops before and 177 after), two windows agree on gravity, and the
water-tower alert no longer false-alarms on the Moon. The ships half is [E-0067](#e-0067).

*Shaped:* the same two scripts as [E-0067](#e-0067).

### E-0069
**An F9 report said "reports may be broken": the game was running from an agent's work-in-progress copy.**
The report itself said nothing more, and the reports were fine. That game window had been built from a work-in-progress
copy of the project (a git worktree an AI helper was using), so its reports were saved into *that copy's* issues
folder, which the developer's tools weren't watching. Fixed in fix run 12: the build stamp ([E-0054](#e-0054)) now also
records the worktree's name and branch, and a build from such a copy says so in the window title
("(worktree: <name>)"), in F3, in every report, and in the "Report saved" message, which now names its folder.

*Shaped:* `apps/mq_client/build.rs`, `main.rs`, `net_window.rs` and `report.rs`, `crates/sa_client/src/build_info.rs` and
`git_head.rs`.

### E-0070
**Automatic report: a floating piece "keeps turning" (1.1 turns one way).**
Detector #13 fired in the harbour after the player swam into a small planks block and jumped on it until it rolled. That
was a fair tumble, not a runaway spin: the block rolled one whole turn in about 2 s because it was being pushed. The
spin watch now ignores turning while a player touches the piece and for `floating.spin_watch_hands_off_s` (2 s) after
(fix run 11, [G-0050](#g-0050)); it only watches, so nothing moves differently. A block that spins by itself is still
caught. Check: swim into the planks block and jump on it until it rolls, and no "keeps turning" report appears.

*Shaped:* `crates/sa_server/src/floating.rs`, `floating/buoyancy.rs` and `floating/tuning.rs`,
`apps/mq_client/src/debug_panel/floating_tab.rs`, the `floating-piece-tumble` script (a private recording, so not in
this repository).

### E-0071
**Automatic report: a floating piece keeps turning (1.0 turns), a duplicate of E-0070.**
The same detector firing for the same reason in the same session, so it was closed as a duplicate of
[E-0070](#e-0070) and shares its fix.

*Shaped:* the same code as [E-0070](#e-0070).

### E-0072
**Fell through the floor: the game kept the player "aboard" a sunk boat that was no longer near them.**
Hearty's F9 in the harbour, after digging a cave far from a sunk boat. Detector #8 had noticed the player was "aboard"
ship 1 but 65 px outside its picture, and from then on every tick logged "had to stay aboard (no free spot)", so the
player never went back to the planet and fell through the ground. There were two causes. Lifting a stuck player out of
rock used the *boat's* "up", and a boat lying at about 57° pushed them sideways through the hill. Then every hand-back
to the planet was refused because their spot was in rock. Fix run 11 ([G-0050](#g-0050)): lift along the world's up
(`floating.aboard.unstick_world_up`), step a blocked hand-back to the nearest free spot
(`floating.aboard.leave_search_px`), and put a player who is well outside the ship's picture
(`floating.aboard.lost_px`) back on the planet. The same session's 43 px water tower was fixed too: a player on a tilted
deck pushed water out of a box round their middle instead of their feet. Check: sink the boat onto the slope, stand on
it and jump about, and you stay on it or step onto the ground, never into a cave.

*Shaped:* `crates/sa_server/src/player/aboard.rs`, `player/terrain.rs` and `player.rs`,
`crates/sa_server/src/floating/aboard_tick.rs`, `aboard_tests.rs` and `tuning.rs`, `crates/sa_client/src/flight_log.rs`.

### E-0073
**Agent scripts ended with "couldn't save the report: os error 3".**
Found by an AI helper running scripts in the game window. Starting the window with `--script scripts/x.ron` (a path)
gave the report a folder name, so it tried to save into `target/agent/reports/scripts/`, which didn't exist. A script
given as a path is now named by its file alone (`sa_harness::report_name`), for its report and screenshots, and a test
fails with the same error on the old code. This only affects the agent window, not normal play.

*Shaped:* `crates/sa_harness/src/lib.rs`, `apps/mq_client/src/agent.rs`.

### E-0076
**On the Moon a boat bobbed once and stopped.**
Found by the gravity S1 measurements ([G-0049](#g-0049)): lifted 4 px, a Moon boat came back once and then sat still.
The cause was first unknown, because even with no drag the Moon boat bobbed every 1.94 s, only 1.6 to 1.9 times Earth's
instead of the 2.5 times real physics gives. Fix run 14 found it: the physics engine lets a body fall asleep under a fixed
speed (0.05 m/s), tuned for Earth's quicker bobs. The Moon's bob is 2.5 times slower, so after one bob the boat dipped
under that speed and slept, and a sleeping boat wakes only when the waterline beside it moves a whole pixel. The sleep
speed now follows √g, with the same switch as the water drag (`floating.drag_follows_gravity`); at 1 g nothing changes.
A new check, `BobTurns`, counts a body's turns: the Moon boat now turns three times (fail-first: once). **Not fully
right yet:** its bob is still shorter than the law gives (1.88 s), so `gravity-boat-moon` still expects to fail on its
period check. Check: float-boat, F5 Moon: the boat sinks in slowly and bobs two or three times before it settles.

*Shaped:* `crates/sa_server/src/floating/buoyancy.rs` and `tuning.rs`, `crates/sa_server/src/gravity_here.rs`,
`crates/sa_server/src/physics/float.rs`, `crates/sa_harness/src/lib.rs`, the `gravity-boat-moon` script.

### E-0077
**Loading a preset before the first tick broke 13 slabs off a test world.**
Found by gravity S3: in the `fall-lab` test world, loading *any* preset, even "defaults", before its first tick broke 13
slabs off the walls; after 2 s of play nothing broke. It only hit test scripts. A preset is a whole tuning with "break
off at load" on, and loaded before the first tick it undid the harness's start-of-script switch just as the world took
its first look. Fix (fix run 14): a `Preset` before the first tick keeps the script's own choice
(`preset_start.rs`). The new script `preset-at-tick-0` failed with 13 broken slabs before and passes now.
`gravity-today-preset` no longer waits 2 s first, and five flight scripts that load `spike1-defaults` first now start
like every other script (their fingerprints changed, every check still passes).

*Shaped:* `crates/sa_harness/src/lib.rs` and `preset_start.rs`, the `preset-at-tick-0` and `gravity-today-preset` scripts,
`scripts/README.md`.

### E-0079
**A save forgot which pieces the scenario had dropped (rafts became "debris" after a load).**
A scenario can drop loose pieces (a raft, a crate). Only the test harness handed that list back after a load; the game
forgot it, so the flight log called a raft "debris" and the test bench's "ship: 100+" found nothing. Fix (fix run 16): a
new optional save section, `loose` (version 1). It is written last and only when the scenario dropped loose pieces, so
every other save is byte for byte as before, and an older build skips it and loses only the names. The harness no longer
restores the list and `SameAsSaved` compares it. Fail-first: without the section `save-load-raft-flooding` failed three
checks. Check: raft-lab, save and load, then F9: the raft is listed as a body, not debris.

*Shaped:* `crates/sa_save/src/loose.rs`, `format.rs` and `lib.rs`, `crates/sa_save/tests/frozen_sections.rs` and
`save_old_version.rs`, `crates/sa_server/src/floating/loose.rs` and `save.rs`, `crates/sa_harness/src/saves.rs`.

### E-0080
**One tick took 33–37 ms when a raft settled with water in its rooms.**
In the `bodies-soak` test, the stone-keel raft settling with its 1,344 px of room water made a single tick take 33 to
37 ms, far over the 8 ms worst-tick target. Cause (fix run 16): not the settle itself (about 1 ms) but its leftover
pixels turning into flying particles. Each one searched outward for its nearest free cell, through solid rock
(`Particles::add`). Fix: a ready-made nearest-first order that also remembers how far the last answer was
(`particle_search.rs`, behind `sim.shortcuts`). A property test proves it picks the same cell in the same order, and
every particle start is identical with the shortcut on and off. The tick's cost split gained a `settle_drops` part. In
`bodies-soak --cost` the worst tick went from 32.0 to 7.8 ms and the settle part from 30.9 to 1.6 ms.

*Shaped:* `crates/sa_server/src/particle_search.rs`, `particles.rs`, `tick_cost.rs` and `lib.rs`.

### E-0081
**Crumbs couldn't enter a ship's rooms.**
Hearty's F9 in the harbour: "crumbs cannot enter rooms". Digging the cabin roof from above piled crumbs on the roof and
in the hole, but never dropped them into the dark cabin. This was by design so far, not a slip. A room held only water.
Inside a room the world is masked off, so loose grains couldn't enter, and crumbs from a dug body were never placed
inside a room. Three options went to Hearty: room cargo (grains that reach an opening fall in and are kept beside the
room's water), "matter inside ends the room", or leave it. Hearty chose room cargo; it became [G-0056](#g-0056).
Scripts: `crumbs-into-cabin` (the report's own recording: 188 px fall in) and `dig-cabin-roof-crumbs-fall-in` (64 of
64 dug pixels land on the cabin floor); detector #19 reports a crumb left waiting above an open room opening. Check:
harbour, stand on the cabin roof and dig straight down: the crumbs drop through and heap on the cabin floor.

*Shaped:* `crates/sa_server/src/floating/room_cargo.rs` and `room_cargo/take.rs`, `crates/sa_sim/src/cargo.rs`,
`crates/sa_client/src/detectors.rs`, `flight_log/cargo_log.rs` and `report/policy.rs`, `crates/sa_settings/src/dev.rs`,
the `dig-cabin-roof-crumbs-fall-in`, `ship-drop-crumbs-deck-hole` and `ship-drop-sand-deck-hole` scripts, and
`crumbs-into-cabin` (a private recording, so not in this repository).

### E-0082
**The crumb rumble moved crumbs far from the mining point.**
Hearty's F9 in the harbour: the rumble ([I-0162](#i-0162)) moved crumbs on the grass four full blocks away from where
they were mining. The rumble's reach (`crumbs.rumble_radius_px`) was 48 px, which is six 8 px blocks. Fix (fix run 15):
16 px, two blocks round the mining point. A new check, `CrumbsRumbled(far: true)`, reads the furthest a moved crumb was
from the mining point (48 before, 16 now), and detector #17 reports a rumble that reaches too far. The cut still opens
(`crumbs-rumble-opens-cut`: 91 of 105 px). `save-load-particles` pins the old 48 because its timing depends on it.

*Shaped:* `crates/sa_server/src/rumble.rs` and `collect.rs`, `crates/sa_sim/src/rumble.rs`,
`crates/sa_client/src/detectors.rs` and `flight_log.rs`, `crates/sa_harness/src/crumb_checks.rs` and `lib.rs`, the
`save-load-particles` script, and `crumbs-rumble-reach` and `floating-block-rests` (private recordings, so not in this
repository).

### E-0083
**An automatic "uneven frames" report on smooth frames (a false alarm).**
The game reported uneven frames for 10 s in a row at 144 fps, with a frame p99 of 7.3 ms and a worst frame of 7.7 ms:
nothing a player would see. Cause (fix run 15): the stutter rule guesses the screen's refresh time, and one hitchy
second had taught it a wrong guess (6.7 ms), so smooth frames counted as missed refreshes. Fix: only steady seconds teach
the guess (`dev.refresh_guess_steady_pct`, 3). A test in `detectors/frames.rs` shows the old false alarm at 0 and none at
3; real stutter is still caught.

*Shaped:* `crates/sa_client/src/detectors/frames.rs` and `frame_pacing.rs`, `crates/sa_settings/src/display.rs`,
`apps/mq_client/src/frame_pacing_view.rs` and `debug_panel/look_tab.rs`.

### E-0084
**Crumbs on a ship's deck pushed the player upwards.**
Hearty's F9 in the harbour: "crumbs on deck pushing player upwards". The shot shows the player well above the cabin roof
on a thin column of crumbs dug from the hull. Crumbs are world grains, so a bobbing ship carried the player's box into
crumbs resting on their head, and the "unstick" step lifted them 3 px a tick: up through the crumbs and, under the cabin
roof, up through the roof. Fix (fix run 15): crumbs above the feet are pushed out of the body (`floating.aboard.push_crumbs`,
with `crumbs_lift_px` 4 and `crumb_push_px` 32), and the lift stops at the hull (`unstick_not_into_hull`). New check
`CrumbsPushedAboard`, and detector #16, "lifted aboard" (`dev.aboard_lift_px`, 8). Fail-first: with the four new
switches off, the exact replay kept the fault and #16 fired 8 times. Sand and gravel are pushed out the same way, and
under water a pushed crumb swaps with water. Check: in the harbour dig the cabin roof and wall while standing under
them: crumbs never lift you or pop you onto the roof.

*Shaped:* `crates/sa_server/src/floating/aboard_crumbs.rs` and `aboard_tick.rs`, `crates/sa_server/src/player/aboard.rs`,
`crates/sa_server/src/floating.rs`, `tuning.rs` and `tuning_table/floating.rs`, `crates/sa_sim/src/motion.rs`,
`crates/sa_client/src/detectors.rs`, `apps/mq_client/src/debug_panel/floating_tab.rs`, the `crumbs-on-deck-lift` script
(a private recording, so not in this repository).

### E-0085
**Falling into water left a small air pocket at the swimmer's feet.**
Hearty's F9 in the harbour: "falling in water leaves a small air pocket at feet". The shot shows a light gap under the
swimmer's feet in deep water. The server's water was right. The window draws the figure blended up to a tick behind the
player's box, which the body has already pushed dry, so a pocket of air showed round it. Fix (fix run 15), drawing
only: the gap is painted in the water's colour (`look.swim_gap`; tests in `look/swim_gap.rs`). There is no script,
because only the picture was wrong. Check: fall fast into deep water, then walk the seabed: no light sliver at your feet
or front.

*Shaped:* `crates/sa_client/src/look.rs` and `look/swim_gap.rs`, `crates/sa_settings/src/display.rs`,
`apps/mq_client/src/world_view.rs` and `debug_panel/look_tab.rs`.

### E-0086
**The same air pocket, on the left and right of the swimmer.**
A second F9 right after [E-0085](#e-0085), marked a duplicate: the pocket also showed beside the swimmer. Same cause, same
fix.

*Shaped:* the same code as [E-0085](#e-0085).

### E-0087
**Water jumped up beside falling crumbs.**
Hearty's F9 in the harbour: "water jumping up falling crumbs". The shot, taken after the event, shows a pile of sand and
crumbs on the hilltop and small steps in the sea surface either side. Marked a duplicate of [E-0091](#e-0091), which
caught the same fault with a clearer picture: a falling grain was lifting water up the pile. The cause and fix are in
[E-0091](#e-0091).

*Shaped:* the same code as [E-0091](#e-0091).

### E-0088
**A dug raft "exploded into stable sand" while water was poured on it.**
Hearty's F9 on `raft-lab`: "ship exploded into stable sand from spamming water". After a lot of digging and pouring, the
near raft was an open frame with loose grains across its middle. The water wasn't the cause, and matter stayed exact.
Cause (fix run 16): crumbs dug out of the raft floated on the sea under it, and one crumb under one column made "does it
rest on solid ground?" say yes in deep water. The raft then settled into blocks there, and the blocks fell apart into
grains. Fix: loose powder holds a body up only if it rests on rock, the ground or another piece within
`floating.powder_ground_px` (32; ⚠ 0 gives the old rule; F5 → Floating). The recorded play session now ends with the raft
still a body: settled pieces 14 → 13 and rubble 3,558 → 2,160 px (13 are the lab's own start). `dig-debris-body-stays-afloat`
digs a floating chunk and watches it for 15 s. Fix run 17 re-aimed the recorded script at "the raft stays a raft" and
kept its old exact numbers in a guard that replays with fix run 17's two water rules switched back.
Check: raft-lab, dig a lot of the raft and pour water on it: it stays a raft.

*Shaped:* `crates/sa_server/src/floating/buoyancy.rs` and `tuning.rs`, `crates/sa_server/src/tuning_table/floating.rs`,
`tests.rs` and `crates/sa_server/tests/tuning_golden.rs`, `crates/sa_net/src/lib.rs`,
`apps/mq_client/src/debug_panel/floating_tab.rs`, the `dig-debris-body-stays-afloat` script, and
`raft-floating-crumbs-hold-nothing-up` with its `-old-water` guard (private recordings, so not in this repository).

### E-0089
**An automatic "water standing 29 px above the sea" report on a raft (a false alarm).**
In `raft-lab`, water Hearty had placed sat as a sheet on the raft's deck and round the player. A body holds that water,
so it is not a tower. Cause (fix run 16): the read beside a floating body took the *first* water pixel, so a drop
spilling off the deck read as 29 px high for 30 ticks and fired detector #12. Fix: the read now also says whether the
water *stands* on the sea (wet all the way from its top down to the sea's row), and #12 judges only standing water
(`FloatingStats::water_standing_above_sea_px`). The harness checks and the flight log keep the old reach read, so the
spill is still seen (29 px) but no longer reported. The `pillar-*` scripts pass unchanged. Check: raft-lab, pour water on
the deck round you: no "water standing above the sea" report.

*Shaped:* `crates/sa_server/src/floating/beside_ceiling.rs` and `buoyancy.rs`, `crates/sa_client/src/detectors.rs` and
`flight_log.rs`, the `raft-pour-beside-isnt-a-tower` script, and `raft-deck-water-isnt-a-tower` (a private recording, so
not in this repository).

### E-0090
**A player on a ship could hold water back like a wall.**
Hearty's F9 on `raft-lab`: "player can hold back water if on ship". On a raft with a stone pile, a block of water stood
at the player's left up to head height, well above the sea. A player's box is solid to water, so water piled against it
like against a wall. Fix (fix run 15): `sim.water_past_players` (on). Water stopped by a player's box flows through to
the free pixel past it on its row, when it would flow there anyway. Detector #18, "holding back water"
(`dev.water_held_rows`, 8 rows for 30 ticks), reports it: resting water on one side, open space on the other, none under
falling water. Fail-first: with the switch off, #18 fired three times on the recorded session (18, 14 and 17 rows). Check:
raft-lab, pour water onto the stone pile beside you: it runs past you and never stands against your side.

*Shaped:* `crates/sa_sim/src/motion.rs` and `motion/liquid.rs`, `crates/sa_sim/src/lib.rs`,
`crates/sa_server/src/tuning_table/water.rs`, `crates/sa_client/src/detectors.rs` and `flight_log.rs`,
`crates/sa_settings/src/dev.rs`, `crates/sa_net/src/lib.rs`, the `raft-pour-beside-isnt-a-tower` script, and
`water-past-aboard-player` (a private recording, so not in this repository).

### E-0091
**Water climbed a gravel cone as grains fell into a pool.**
Hearty's F9 on the float-boat, placing gravel at a pool's edge: "water climbs gravel as it falls into
water" (the report calls it a second showing of [E-0087](#e-0087)). The shot shows a cone about 250 px high at the pool's
edge with water pixels on its slope, right up to the peak. Cause (fix run 15): a falling grain *swapped* with the water
cell under it, which put the water on top of the grain, and the next grain lifted it again. Water rode up the pile one
pixel per grain, 7 to 34 px of it on the cone and up to about 50 px above the pool. Fix: `sim.powder_moves_water_aside`
(on). A grain coming from the air pushes the water pixel beside it or diagonally below out of the way (two swaps, exact);
under water it still swaps. `water-climbs-gravel` counts water on the cone: 30 px with the switch off (fail-first), 0 on.
The same fix moved the `crumbs-under-water` replay of [E-0037](#e-0037): a sunk boat carried the player into a 20 px sand
column, so sand and gravel are now pushed out of an aboard player's box like crumbs (`floating.aboard.push_sand`). Check:
float-boat, keep placing gravel at the pool's edge: the cone stays dry.

*Shaped:* `crates/sa_sim/src/motion.rs` and `lib.rs`, `crates/sa_server/src/floating/tuning.rs`,
`crates/sa_server/src/tuning_table/tests.rs`, `crates/sa_server/tests/tuning_golden.rs`, `crates/sa_net/src/lib.rs`, and
`water-climbs-gravel` (a private recording, so not in this repository).

### E-0092
**Water "standing 26 px above the sea" on the Moon: a real fault in the simulation zone.**
An automatic report in the harbour at 0.16 g. At first it looked like slow Moon waves. The pale area under the right-hand
boat was air, about 12,000 px of it: a hole the hull had left in the sea when it sank and came back up, with sky showing
through. It should have filled in about a second and took over 40 s. Cause: a player aboard a body keeps their spot in
the *body's* frame, a few pixels from its middle, and the simulation zone read that as a world position near x = 0. So
the whole harbour counted as far away: it stepped only every 4th tick, and the sea never levelled. The water pushed aside
stood 26 to 31 px high, so detector #12 was right. Fix: the zone centres on the player's world position
(`Player::world_centre`; for a player on the planet the number is identical). After it the same replay peaks at 24 px
for two ticks and the hole is gone in about 6 s. 44 scripts changed their fingerprint, all with a player aboard a body.
The harbour round a boat now gets the normal near-zone work (about 0.9 ms a tick more in one test). This probably
explains older tower reports ([E-0047](#e-0047), [E-0051](#e-0051)). It also turned up [E-0099](#e-0099) and
[E-0100](#e-0100). The `sinking-tower-off` script showed towers still form when a sinking boat is far from every player
with the beside ceiling off, so that ceiling is still needed. Check: Moon harbour, sink and refloat a boat while aboard:
the sea round it closes in a few seconds and no "water standing above the sea" report appears.

*Shaped:* `crates/sa_server/src/zone.rs`, the `sinking-tower-off` script, and `harbour-aboard-keeps-sim-near` and
`pillar-beside-tilted-deck-guard` (private recordings, so not in this repository).

### E-0093
**Water couldn't pour into or through a ship's open hatch.**
Found by the ship test scripts ([I-0161](#i-0161)). World water landing on a room's opening only entered by flooding, one
pixel at a time at the underwater leak speed. An open hatch took 6 px of 250 poured on it, and nothing passed through
holes in both roof and floor. Fix (fix run 17): an opening facing within 60° of up takes falling or resting water at
`floating.pour_rate`, 1 px a tick for each opening pixel (`floating/pour.rs`; ⚠ 0 gives the leak alone, as before). The
hatch now takes 245 px (was 6), and 245 px reach the trench through a roof-and-floor hole (was 0). Scripts:
`ship-drop-water-deck-hole` and `ship-drop-water-through`, both expected failures until then.

*Shaped:* `crates/sa_server/src/floating/pour.rs`, `flooding.rs` and `tuning.rs`, `crates/sa_server/src/floating.rs`,
`crates/sa_server/src/tuning_table/floating.rs`, the two scripts above.

### E-0094
**Room water drained at the leak speed, whichever way the hole faced.**
Found by the ship test scripts. Water in a room left only at `floating.leak_speed`, whatever the hole faced and whatever
was outside. An upside-down open hold kept 259 of 300 px after about a second; an open floor in the air still had 157 px
after 1.5 s. Fix (fix run 17): an opening facing down with air outside pours room water out at the same pour rate as
[E-0093](#e-0093) (`pour_max_angle_deg` 60); with water outside it levels as before. An open floor in flight keeps 0 (was
157), a tipped open top spills in a second, and a ship in free fall keeps its water (296 of 300; guard
`flooded-ship-open-top-falls-keeps`). Round 2 kept the thrust on while the ship turns over, so `flooded-ship-open-top-flies`
passes; its comment says it spills only because room water then ignored the ship's own acceleration. Ship tests S4
([G-0058](#g-0058)) later made room water follow that pull.

*Shaped:* `crates/sa_server/src/floating/pour.rs` and `flooding.rs`, `crates/sa_server/src/floating.rs` and
`floating/tuning.rs`, `crates/sa_server/src/tuning_table/tests.rs`, the `flooded-ship-open-bottom-flies`,
`-open-both-flies`, `-open-top-flies`, `-open-top-falls-keeps` and `-open-top-tipped-spills` scripts.

### E-0095
**The crate safety net kept a crate inside a holed ship.**
Found by the ship test scripts. A safety net in `ship/crates.rs` puts back any crate whose middle leaves the ship's
rectangle, even when it falls out through a hole in the hold, so a crate could never leave a holed ship (the net fired 3
to 14 times in `hold-bodies-open-bottom-flies`). Fix (fix run 17): the net puts a crate back only if it left through
*hull* (it tunnelled); through an opening it is let go (`floating.crate_net_hull_only`; ⚠ off gives the old rule). The
flight log notes "a crate fell out of its ship through an opening (let go)". Put-backs: 0 (was 3).

*Shaped:* `crates/sa_server/src/ship.rs` and `ship/crates.rs`, `crates/sa_server/src/floating/tuning.rs`,
`crates/sa_client/src/flight_log.rs`, the `hold-bodies-open-bottom-flies` script.

### E-0096
**Room water ignored the loose bodies in its room.**
Found by the ship test scripts. `FillRoom` put 340 px of water into a hold that had only 256 free pixels beside a crate
and a chunk: the water overlapped them, and a planks crate never floated in it (it moved 0.0 px). Fix (fix run 17):
room water lies only on the room's *free* pixels, those no loose body covers, and it floats the bodies in it
(`floating.room_water_fits_bodies`, `floating.room_water_floats_bodies`; `floating/room_space.rs`). 256 px now fit, and
the crate rises 16.5 px. A guest is told the covered pixels (about one byte a ship, about 25 with an 8 × 8 crate), so both
windows draw the same water pixel for pixel. Room cargo ([G-0056](#g-0056)) later built on these free pixels.

*Shaped:* `crates/sa_server/src/floating/room_space.rs`, `room_water.rs`, `buoyancy.rs`, `flooding.rs` and `tuning.rs`,
`crates/sa_sim/src/rooms.rs`, `crates/sa_net/src/floating.rs`, `crates/sa_client/src/session/room_view.rs`, the
`hold-water-and-bodies` script.

### E-0097
**Falling water took far too much speed from a ship crossing it.**
Found by the ship test scripts. A 46 kg ship at 506 px/s crossing an 8 px wide column of falling water left at 191 px/s
and was pushed down 50 px, though that water could carry only about 5 kg × 500 px/s. Fix (fix run 17): falling water
beside a body reads as dry for floating and drag (`floating.falling_water_lifts`; ⚠ on gives the old behaviour). The ship
now keeps 97% of its speed (was 38%). The flight log counts the columns read as dry. Ship tests S3 ([G-0058](#g-0058))
later added a charge for the mass of water met above a set speed, which this fix leaves alone.

*Shaped:* `crates/sa_server/src/floating/buoyancy.rs`, `flooding.rs`, `waterline.rs` and `tuning.rs`,
`crates/sa_server/src/floating.rs`, `crates/sa_client/src/flight_log.rs`, the `ram-falling-water` script.

### E-0098
**An automatic "the player's box is inside a piece" report on a tilted deck (a false alarm).**
Aboard a ship tilted about 14°, with small loose dirt blocks piled against the player's side, detector #2 said the box was
inside a piece. It never was. Hearty marked the report "not a bug". Cause (fix run 18): aboard, the box is turned with
the deck, and the detector measured an upright box, whose corners stick about 2.7 px out of the turned one. Fix: the
detector measures the turned box (`dev.aboard_box_turned`, on; off gives the old measure). A test shows the old upright
box reads the pile as inside you (2 events, depth 3) and the turned box doesn't (none, depth 1). `PieceDepthPeak` reads
the same measure. Check: harbour, stand at the low end of a tilted boat and pile dirt blocks against you: no "inside a
piece" report.

*Shaped:* `crates/sa_client/src/detectors.rs` and `flight_log.rs`, `crates/sa_settings/src/dev.rs`,
`apps/mq_client/src/dev_settings.rs`, `crates/sa_harness/src/lib.rs`, and `aboard-tilted-deck-loose-pieces` (it starts
from a private report save, so it isn't in this repository).

### E-0099
**The water leveller never levelled a sea far from every player.**
Found with [E-0092](#e-0092). The leveller skipped any water body that was waiting for a rescan, and a moving body far
from every player is always waiting on its due ticks (far chunks step every 4th tick, and rescans are capped at 24 a
tick). So a far sea never levelled at all. Fix (fix run 15, merged with [E-0092](#e-0092)): a far body that was due on a
tick it couldn't be levelled is owed a level on the next fresh tick (`level_owed`). Fail-first test: a far U-bend levelled
0 px in 600 ticks before, and its two sides end at most 2 px apart now. No fingerprint moved. This number is also used as
a sample issue number in a test, for a report folder outside the project (`crates/sa_harness/src/to_script.rs`).

*Shaped:* `crates/sa_sim/src/lib.rs` and `water/level.rs`, and `crates/sa_harness/src/to_script.rs` (the sample use).

### E-0100
**A dug harbour boat didn't sink while the player was far away.**
Found with [E-0092](#e-0092). With the "beside ceiling" on and the player about 860 px up the beach, the dug harbour boat
didn't sink in 3,000 ticks, though it does when the player stays near. Cause (fix run 18): flooding only flows through an
opening with world water against it. As the hull bobs, the hole's world pixels must be refilled by the simulation, and far
away that happens every 4th tick. Fix: a body that moved water to or from the world in the last
`zone.flooding_near_ticks` ticks (60; ⚠ 0 gives the old behaviour; F5 → Groundwork) and isn't already wholly in a player's
zone becomes a zone centre too, so its sea steps every tick. In the test run the bow hold holds 882 px at 20 s and the boat
goes down awash after 852 ticks (before: 570 px, and not down in 2,400; standing near: 912 px, 801 ticks). A later fix
run stopped a full wreck counting as flooding, so the zone lets it go. Flight-log lines say when the zone keeps a far
flooding body at full speed. Check: `far-dug-boat-floods` passes (a holed boat far away floods about as fast as a near one).

*Shaped:* `crates/sa_server/src/zone.rs`, `tuning.rs` and `floating/flooding.rs`,
`crates/sa_server/src/tuning_table/groundwork.rs`, `crates/sa_client/src/flight_log/far_flooding.rs`,
`crates/sa_harness/src/harbour_checks.rs`, `crates/sa_net/src/lib.rs`, the `far-dug-boat-floods` and `sinking-tower-off`
scripts.

### E-0101
**An automatic "fell through a deck: the feet are below its keel" report while standing on a tipped ship (a false alarm).**
The report came from `ship-drops`: the tiny ship (56 × 40 px) lay on its side (−90°) and the player stood on it. Detector
#3 measured "below the keel" along the *ship's* down, which is only right for a player aboard. On a ship lying on its
side that direction is sideways in the world, so walking along its top counted as falling through it. Fix (fix run 19): for
a player who isn't aboard, the keel test and "standing on it" look along the world's down (`dev.keel_world_down`, on; ⚠ off
gives the old measure). An upright ship gives exactly the old test, and a real drop through a tipped ship still fires (unit
tests for both). Before the fix, the scripts that step back on the ship and walk its keel line gave one event each; after,
none. Check: `ship-drops`, tip the tiny ship onto its side, stand on it and walk off its edge: no report.

*Shaped:* `crates/sa_client/src/detectors.rs` and `flight_log.rs`, `crates/sa_settings/src/dev.rs`,
`apps/mq_client/src/dev_settings.rs`, `crates/sa_harness/src/lib.rs`, and `tipped-ship-keel-walk` and
`tipped-ship-keel-replay` (private recordings, so not in this repository).

### E-0102
**The same false alarm with the ship nearly upside down (−153°), a duplicate of E-0101.**
From `ship-flood-fly`: the tiny ship lay almost upside down and the player stood on it. Same cause and fix as
[E-0101](#e-0101).

*Shaped:* the same code as [E-0101](#e-0101), and `upturned-ship-keel-walk` and `upturned-ship-keel-replay` (private
recordings, so not in this repository).
