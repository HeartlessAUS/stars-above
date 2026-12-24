# Stars Above

*(Working title — codename "Project: Stars Above".)*

A procedural pixel-art 2D space sandbox: Starbound's look, with seamless flight from open space down to a planet's
surface and back, deep physics for every block and item, planet-scale destruction, and a living universe of
trade and law — with arcade-feel controls on top.

**Status: Spike 1 is in progress (December 2026).** It's a technical prototype, not a game yet. Spike 0 ("Wrap &
Crumble") built one small planet that wraps around (walk far enough and you're back where you started), falling sand
and water, structures that crumble into physics pieces and settle back into pixels, a tiny ship with a crate in its
hold, saves, and a second player over the network on one PC. Spike 1 so far adds flying up through a thinning
atmosphere into orbit (three flight models to compare), the sky as real buildable world, water that levels and waves,
wood that floats, boats that right themselves, flood and sink, cargo and water that move about inside ships, walking
aboard a moving ship, weather with wind that pushes what it should (drizzle to heavy storms, grass that bends, shelter
behind walls), a load test for hosted servers, and a recorder that replays a play session tick for tick. Still to come
in Spike 1: wind on water and sand, then sails. After that, **Spike 2**: a whole star system to fly around in.
Single-player first, built so co-op and hosted servers can be switched on later.

## Try it
Windows, with Rust installed ([rustup.rs](https://rustup.rs)).
1. Double-click `run.cmd` (or run `cargo run --profile play -p mq_client`). The first build takes about 30 seconds.
2. **Move:** A/D run, Space or W jump, left mouse dig, right mouse place, Q/E pick a block, mouse wheel zoom.
3. **Test rooms:** F1 opens the scenario menu: every test room by category (sand, water, collapsing towers, the
   ship pad…), with search, favourites and recent. With F3 on, number keys 1–9 load your favourites.
   By the ship's seat, **E** gets in and out; **W** fires the thruster, **A/D** tilt.

All keys can be changed in `settings.ron`. F3 shows what the game is doing, F5 opens the debug panel (every tuning
number, live), F6 shows which pixels are holding each other up. Your world saves when you
quit (Esc) and comes back next time; `run.cmd --new` starts fresh. F5 → Network → "Open a second window" starts a
second player.

## Tests
[![checks](https://github.com/HeartlessAUS/stars-above/actions/workflows/checks.yml/badge.svg)](https://github.com/HeartlessAUS/stars-above/actions/workflows/checks.yml)
Every push runs all of the below on Windows (and on Linux for information) through GitHub Actions
(`.github/workflows/checks.yml`).
- `cargo test --workspace`: unit and property tests (about 1,500).
- `cargo run -p sa_harness -- --all`: **383 scripted play-throughs** in `scripts/` (walk, dig, collapse, swim, fly to
  orbit, float, flood, storms, save and load, two players). Each one plays the real game without a window and checks what
  happened, e.g. "nothing made or lost", "the crate stayed in the hold", "the guest saw the same world".
- `--record --verify-replay` records every script and replays it tick for tick; `--replay <folder>` replays one
  recording.
- `--agent --script <name>` plays a script in a real window and saves screenshots; `bench/speed/` measures frame
  times (60 fps held everywhere on the development PC, worst frame 12.4 ms).

## How it's built
An engine-free game **server** (the world, the sand and water simulation, crumble rules, Rapier physics for loose
pieces, players and ships) and a **macroquad** front end that only draws and sends input. Even single-player runs
through the server, so multiplayer is the same code. See [`docs/architecture.md`](docs/architecture.md).

| Folder | What's in it |
|---|---|
| `crates/sa_world` | the wrapping planet: chunks, materials, generation |
| `crates/sa_sim` | falling sand, water, crumbs, the support rule |
| `crates/sa_server` | the game rules: players, digging, crumble, physics pieces, ships, saves, network outbox |
| `crates/sa_net`, `sa_link`, `sa_client` | the messages, the connection, the client's copy of the world |
| `crates/sa_save`, `sa_settings`, `sa_scenarios` | save files, settings, test rooms |
| `crates/sa_harness` | the scripted play-throughs |
| `crates/sa_loadtest` | the load test: many planets and players on one server |
| `apps/mq_client` | the macroquad window: drawing, input, debug panel |
| `data/`, `scenarios/`, `scripts/` | materials, test rooms, test scripts (all plain text, `.ron`) |

## Settings
Every value that could reasonably be a player choice is a setting, grouped by category with defaults and help
text; options that can cause surprising results are labelled. Your changes are saved in `settings.ron` (only the
ones you changed). Settings that aren't wired up yet say "Not active yet".

## Behind closed doors
**The code, docs, tests and licence are public; the design notes are not.** Stars Above is made with AI agents inside
Hearty's private workspace. The day-to-day notes live there: ideas, open questions, decisions and agent session
logs. What reaches this repository is the public face: this README, the code (`crates/`, `apps/`), data, test
scripts and docs. When a design decision shapes the code, it's explained in `docs/` or in code comments, so nothing
you need to understand or change the game is hidden. Before each update, an automatic check makes sure no keys,
personal details or local paths are included. Networking runs on 127.0.0.1 only for now and isn't secured: don't
expose it to the internet.

Code comments cite those notes by id (such as `V-0010` or `G-0017`): [`docs/design-notes.md`](docs/design-notes.md) summarises every one in plain English.

## Credits
Libraries (all permissive licences, compatible with the GPL):

| Library | What for | Licence |
|---|---|---|
| [macroquad](https://github.com/not-fl3/macroquad) | window, drawing, input | MIT or Apache-2.0 |
| [Rapier](https://rapier.rs) (rapier2d, parry2d) | physics for falling pieces and ships | Apache-2.0 |
| [renet](https://github.com/lucaspoffo/renet) (renet, renet_netcode) | networking | MIT or Apache-2.0 |
| [serde](https://serde.rs), [RON](https://github.com/ron-rs/ron), [postcard](https://github.com/jamesmunns/postcard) | data files, messages, saves | MIT or Apache-2.0 |
| [lz4_flex](https://github.com/PSeitz/lz4_flex) | save compression | MIT |
| [image](https://github.com/image-rs/image) | smaller bug-report screenshots (already used by macroquad) | MIT or Apache-2.0 |
| [proptest](https://github.com/proptest-rs/proptest) | property tests | MIT or Apache-2.0 |

Techniques borrowed from other projects are credited in code comments where they're used.

## Licence
**GPL-3.0-or-later** — see [LICENSE](LICENSE). You may use, study, change and share Stars Above; any version you
share must stay under the same licence, with its source code. (Art and sound will get their own licence when they
exist — likely CC BY-SA 4.0.)
