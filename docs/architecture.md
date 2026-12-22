# Stars Above: how the code is organised

Stars Above is a procedural pixel-art 2D space sandbox written in Rust. This page explains how the code is split and
why, for anyone reading or changing it.

## The rule: the core knows nothing about drawing
The game itself (the world, falling sand, breaking structures, saving, the server) lives in plain Rust crates under
`crates/`. They don't depend on any game engine. The `apps/` folder holds front ends that draw the world, play sound
and read input.

Why:
- the core can be tested quickly with `cargo test`, without opening a window;
- engines could be compared fairly: the same demo was built in Bevy and macroquad, and macroquad was chosen.
  Everything a front end needs that isn't engine-specific is in `crates/sa_client`;
- a later switch of engine only replaces the front end.

```mermaid
flowchart TD
  subgraph core["crates/: engine-free core"]
    W["sa_world: world data"] --> S["sa_sim: sand, water, breaking"] --> P["sa_server: the game loop, one outbox per player"]
    P <--> N["sa_net: messages, packing, byte budget"]
    N <--> L["sa_link: the network link (renet)"]
    C["sa_settings, sa_scenarios"] --> P
    P <--> SV["sa_save: the save file format"]
    V["sa_client: tile pictures, camera maths, sessions, saving and loading"]
  end
  N <--> M["apps/mq_client (macroquad)"]
  L <--> V
  V --> M
```

## Single-player is multiplayer with one player
Even alone, the game runs a built-in server and a client that talk through messages. That way, playing with
friends later doesn't need a rewrite.

## The network (M7)
A second player joins by connecting to the host's game. Only `crates/sa_link` knows the networking library
(renet, MIT OR Apache-2.0); everything else talks in `sa_net` messages, turned into bytes with postcard.
- **One outbox per player** (`crates/sa_server/src/clients.rs`). Each tick the server notes what changed (chunks,
  pieces added, moved, gone) in every player's outbox. The local player gets everything at once, as before. A guest
  gets the most important things first, inside a byte budget (90 KB a second by default; F5 setting): near before
  far, new pieces before poses before chunks, and anything left waiting gains priority every tick, so nothing waits
  for ever. A chunk goes at most every 3 ticks, either whole (run-length packed: a chunk of air is 6 bytes) or as an
  XOR change against the exact copy that guest has, whichever is smaller.
- **Joining.** The guest says which build it is (`Hello`); a different build is refused, because the two would read
  each other's bytes wrongly. The host's `Welcome` carries the scenario and materials as text; the guest builds the
  same planet itself and checks its fingerprint, then receives only the chunks that changed since the start, and
  every piece. If the fingerprints differ, it asks for every chunk.
- **Who decides.** The server alone. A guest sends only its input, and the host overwrites the player id in it with
  the connection's own, so a guest can only ever move its own player.
- **Tests.** The test harness runs a host and a guest in one process, joined by renet's in-memory link: no sockets
  and no clock, so a two-player script sends the same bytes every run (`scripts/README.md`, "Two clients").

## Ticks and input
The server runs fixed ticks, 60 per second, however fast the screen draws. The client sends its player's input
every tick. Presses that start and end between two ticks (a quick click or tap) are remembered until the next tick,
so nothing is lost even at thousands of frames per second. Drawing blends between the last two ticks for smooth
movement.

Developer changes (the F5 debug panel: gravity, step-up, speeds, mining mode) are messages too
(`ClientMsg::Debug`), so the server stays in charge of how the game behaves.

**The world's own thread** (setting `sim.own_thread`, on by default when playing alone). The built-in server can
tick on a thread of its own while the window draws at the monitor's rate, so a slow tick never makes a frame late.
The window sends each tick's messages to that thread and applies the finished ticks' messages to its copy, drawing
one tick behind the newest it asked for (so the blend between ticks stays smooth). After each tick the thread also
copies the numbers the window reads (`ServerView`: ships, pieces, statistics); bigger questions (a fingerprint of
every pixel) are asked between ticks. Saves, loads, hosting and replayed events bring the server back to the window
thread for the moment they need it. The ticks, their order and their messages are exactly those of the plain mode, so
the world is identical either way (`crates/sa_client/src/session/sim_play.rs` tests it tick for tick); the test
harness always uses the plain mode.

## The world
- Planets are flat strips that wrap around: walk far enough and you're back where you started.
- Everything is made of blocks; each block is 8×8 pixels of a material. Digging chips pixels away. Loose material
  (sand, water) flows. Structures with nothing holding them up break off and fall.
- Water is one pixel material for now ("water-lite"): bodies push it aside so pools rise round you, and it flows
  more slowly on low-gravity planets. All of its rules live in two files (`crates/sa_sim/src/motion/liquid.rs` and
  `crates/sa_server/src/water.rs`), so a fuller water model (pressure, waves, flooding) can replace them later.

## Physics
Rigid bodies (falling structures, debris, ships, crates) use **Rapier**, inside the engine-free server. Terrain is
made of voxel colliders, one per block, grouped by chunk and rebuilt when dug. The choice was made by measuring:
`bench/physbench` runs 13 game-shaped tests and stress tests on Rapier and Avian with identical scenes and checks
(`bench.cmd`). The same scenes run live in both front ends' **physics lab** (press Tab).

## Saving
Closing the game saves the world, and starting it again carries on where you left off (`saves/<world>.sav`, with a
few older copies beside it). A save holds only the chunks that changed since the planet was generated, plus the
players, falling pieces, the simulation's state and the tuning; everything else is generated again from the seed, so
an untouched world saves in about 2 KB. The format (`crates/sa_save`) is versioned and made of tagged sections, so
old saves keep loading and a save from a newer game says so instead of crashing. A save is written to a temporary
file first and only then renamed into place, so a crash mid-save never loses the last good one.

## Settings
Every value a player could reasonably want to change is a setting with a category, a default and help text
(`crates/sa_settings`). Options that can cause surprising results are labelled.

## Note ids in comments
Comments sometimes cite design notes such as D-0014 or I-0044. Those notes live in the developer's private
workspace. A comment that cites one always states the decision itself, so you never need the note.
[`design-notes.md`](design-notes.md) summarises every cited note in plain English, for the reasoning behind a rule.

## Licence
GPL-3.0-or-later (see `LICENSE`). Dependencies are checked for compatible licences before they're added.
