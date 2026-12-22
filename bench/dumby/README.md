# Dumby: a sandboxed tester that plays the real game window

Dumby (named after Iron Man's robot) plays Stars Above like a silly human for an hour or two and presses the report
button at anything odd. It isn't smart and doesn't need to be: it does varied, daft things in one area, and the game's
own detectors plus a few simple rules (or a small local model) notice when something goes wrong.

- **Stage 0, the bot** (`--mode bot`): random actions from the menu below, weighted towards tonight's focus notes, and
  a few rules that press report (a detector fired, inside rock, moving impossibly fast, jumped far, uneven water).
  No AI. It's the baseline.
- **Stage 1, the model** (`--mode model --model <tag>`): a local model through Ollama reads the focus notes, the menu
  and the last few text views, and answers one menu line. Any installed tag works.

The question the first nights answer: does the model find more distinct real issues than the bot, and how small can
the model be? `night_table.py` puts the bot and each model side by side.

```mermaid
flowchart TD
  D["bench/dumby/dumby.py<br/>--mode bot | model"] -->|"one menu line<br/>(127.0.0.1, ports 7810-7819)"| W["the real game window<br/>stars-above-mq --agent --dumby PORT"]
  W -->|"ok/error + text view"| D
  D -->|"model mode only"| O["Ollama 127.0.0.1:11434"]
  W -->|"report = the real F9 folder;<br/>detectors auto-report too"| S["target/dumby/reports/&lt;date&gt;/<br/>(sandbox, never notes/)"]
  S --> C["clean.py (no AI): groups + counts"]
  C --> T["night_table.py: bot vs each model"]
```

## How to run a night (by hand)

From the project folder, with Python 3 (standard library only) and nothing else running on ports 7810-7819:

1. Build the agent copy of the game once (never `target/play`, which is Hearty's):
   `cargo build --profile play --target-dir target/agent -p mq_client`
2. Run each driver in turn on the same focus (each opens its own small window and closes it at the end):
   ```
   python bench/dumby/dumby.py --mode bot   --focus harbour --minutes 40 --seed 1
   python bench/dumby/dumby.py --mode model --focus harbour --minutes 40 --model qwen3.8:27b
   python bench/dumby/dumby.py --mode model --focus harbour --minutes 40 --model qwen3:8b
   ```
   Add `--stop-at 03:00` to stop at a fixed time whatever happens.

   **At another gravity** (gravity everywhere S3): `--focus harbour-moon` (0.16 g) or `--focus harbour-heavy` (2.5 g)
   play the same harbour with notes on what's normal and what's wrong at that gravity; the window keeps the gravity
   after every reset, and the run is labelled ("bot at 0.16 g": its own column in the night table, with a `gravity`
   row). `--gravity <g>` sets any gravity for any focus.
3. In the morning:
   ```
   python bench/dumby/clean.py          # groups tonight's reports: target/dumby/reports/<date>/clean.md
   python bench/dumby/night_table.py    # the side-by-side table: …/night-table.md
   ```

`python bench/dumby/smoke.py` checks the whole path in about a minute (one of each line, a report, a reset).
`python -m unittest discover -s bench/dumby -p "test_*.py"` runs the Python tests; `cargo test -p mq_client` runs the
game side's (including the shared menu cases in `menu_cases.txt`).

### dumby.py options
| Option | Default | What it does |
|---|---|---|
| `--mode bot\|model` | (required) | who chooses the actions |
| `--focus <name>` | `harbour` | `focus/<name>.md`: the scenario, the notes the model reads, the bot's weights |
| `--minutes <n>` | 5 | how long to play |
| `--model <tag>` | `qwen3.8:27b` | any installed Ollama tag (`ollama list`); never pulls one |
| `--port <n>` | 7810 | 7810-7819 only |
| `--reset-minutes <n>` | 10 | press reset this often regardless (a stuck Dumby recovers) |
| `--report-gap <s>` | 20 | at least this long between two report presses (a model can't spam) |
| `--seed <n>` | random | the bot's random seed (the same seed plays the same choices) |
| `--stop-at HH:MM` | none | stop at this time at the latest |
| `--gravity <g>` | the focus's `gravity:` line, else the scenario's | play at this gravity (0.16 = the Moon); the window keeps it after every reset |
| `--no-launch` | off | connect to a Dumby window that's already running |
| `--exe`, `--settings` | the agent build, `target/dumby/settings.ron` | relative to the project |

## The action menu

One line per action. `dx dy` are pixels from the player's middle, y pointing DOWN (`dig_at 0 20` digs under your
feet). `walk_to x` takes the x the view prints (pixels from the scenario's start). 60 ticks = 1 second; every count is
1 to 600 (setting `dev.dumby_max_action_ticks`).

| Line | What it does |
|---|---|
| `walk_to <x>` | walk until your x is `<x>`; hops after 20 ticks without progress; ends "arrived", "blocked" or "out of time" |
| `walk left\|right <ticks>` | hold left or right |
| `jump [ticks]` | hold jump (default 20) |
| `dig_at <dx> <dy> [ticks]` | aim and hold dig (default 30 ticks) |
| `place_at <dx> <dy> [material]` | aim and place a block: dirt, stone (default), sand, gravel, water |
| `mine_back_at <dx> <dy> [ticks]` | aim and mine the back wall |
| `swim up\|down <ticks>` | in water: hold jump (up) or let go and sink (down) |
| `board` / `leave` | press E once (get into a ship next to its seat / out while riding); waits 30 ticks |
| `thrust <ticks>` / `tilt left\|right <ticks>` | riding: hold the thruster / tilt |
| `drop_block <dx> [material]` | "drop a crate": a block 40 px above you in open air, which breaks off and falls |
| `wait <ticks>` | nothing |
| `reset` | load the focus scenario again, fresh |
| `report <a few words>` | the big red button: the real F9 report (screenshot, `inputs.rec`, gameplay log, saves) |

Driver-only lines (the bot and the model can't send them): `view` (the text view now), `label <who>` (written into
every report), `quit` (close the window).

Each line gets a reply: `ok <verb> | <note>` (or `error <reason>`), the text view, and a line `end`. The text view:

```
tick 5321 | scenario harbour | resets 2 | 88 s
you: x -120 y -8 | on the ground | swimming: no | riding: no | aboard: ship 1 | can board: ship 1
speed: vx 0 vy 0 px/s | inside rock: no | inside a piece: no
water within 64 px: about 1234 px; its top from y -10 to y -6 (spread 4 px)
near: ship 1 dx -210 dy +8 tilt 2° | piece 7 dx +40 dy +60 tilt 12°
last events: tick 5300: landed at 52 px/s / …
last suspicious: none
```

## The sandbox rules

- **Only menu lines.** The bot and the model get no shell, no files, no code: only lines from the menu. The driver
  checks every line (`menu.py`); the game checks it again (`apps/mq_client/src/dumby/command.rs`); both are tested on
  the same cases (`menu_cases.txt`). A model answer that isn't exactly one menu line is counted as invalid and
  replaced by `wait 30`.
- **Localhost only.** The window listens on 127.0.0.1, ports 7810-7819 (7777 is the normal game's, 7790-7799 the
  two-window checks), one driver at a time.
- **Reports stay in the sandbox.** A `--dumby` window writes every report (its presses, detector auto-reports, crash
  reports) into `target/dumby/reports/<date the window started>/`, never into the project's
  `notes/issues/incoming/`, whatever the other report settings say; the folder is checked before every write. A
  night's folder is capped (`dev.dumby_report_cap_mb`, 500 MB); past it, reports are refused and the refusal goes
  into the gameplay log. Nothing is deleted automatically.
- **No saving.** Started with `--agent` (the driver does), the window never saves the world and uses its own
  settings file (`target/dumby/settings.ron`, made once with auto-reports allowed every 30 s, up to 50, and the F3
  overlay off).
- **Ollama is only asked, never changed.** The driver only lists installed models and asks one for a line; pulling a
  model is a download that needs a person's OK.

## What gets logged

- Every Dumby action goes into the game's gameplay log as an event (`dumby walk: walk left 60`, `dumby walk done:
  held 60 ticks`, `dumby refused: …`, `dumby report saved: …`), so every report shows what Dumby was doing.
- Every Dumby report's "Where and when" has a `dumby: <who>` line (`bot`, `model qwen3:8b`), and Dumby's own presses
  start with `[dumby <who>]`.
- The **Dumby stuck** detector: the player within `dev.dumby_stuck_px` (24 px) of one place for `dev.dumby_stuck_s`
  (180 s) → an auto-report with trigger `dumby_stuck`.
- The driver writes `target/dumby/runs/<date>/<time>-<who>.jsonl` (one line per action: what was sent, by whom, the
  reply, the decision time, any refused model answer) and `….summary.json` (counts), plus the window's console in
  `….game.txt`.

## How the main agent reads the table

`night_table.py` prints one column per driver. Read, in this order:
1. **distinct groups**, **distinct places** and **groups only this one found**: the real measure. A model words each
   press its own way, so its groups split more finely than the bot's fixed sentences: compare places too. A model that
   finds no group the bot didn't is not worth its GPU time; keep the bot.
2. **reports pressed by the driver** vs **auto (detectors)**: the detectors report whatever drives; a driver earns its
   keep with presses that land in new groups.
3. **invalid lines** (model only): above ~20% the model can't follow the menu at that size.
4. **s per decision**: how many actions a night allows (a 2 h night at 5 s a decision is about 1,400 actions).
5. **Dumby stuck** and **resets**: lots of stuck reports mean the driver wedges itself (or found a real trap: open the
   kept report).

Then open each group's kept report (`clean.md` names it), look at `shot.png`, and replay it if it's real
(`cargo run -p sa_harness -- --replay target/dumby/reports/<date>/<folder>`).

## Settings (category Developer, in the window's settings file)

| Key | Default | What it does |
|---|---|---|
| `dev.dumby_reports` | `sandbox` | `sandbox` = `target/dumby/reports/<date>/`; `off` = no reports at all |
| `dev.dumby_report_cap_mb` | 500 | the most MB of reports one night keeps; later reports are refused |
| `dev.dumby_max_action_ticks` | 600 | the longest one action may hold its keys |
| `dev.dumby_stuck_s` | 180 | seconds in one place before "Dumby stuck" (0 = off) |
| `dev.dumby_stuck_px` | 24 | how far the player must move to count as not stuck |
| `dev.dumby_window_width` | 800 | the window shrinks to this width (16:9) when it starts |

## Files

| File | What it is |
|---|---|
| `dumby.py` | the driver: starts the window, plays, writes the run log and summary |
| `bot.py` | stage 0: random weighted actions and the report rules |
| `model.py` | stage 1: Ollama's `/api/chat`, the prompt, strict answer checking |
| `menu.py`, `menu_cases.txt` | the action menu's grammar and the cases both sides are tested on |
| `game.py` | the channel: launch, connect, send, read the reply and the view |
| `clean.py`, `night_table.py` | the morning: groups and the side-by-side table (no AI) |
| `smoke.py`, `test_menu.py` | the one-minute check and the Python tests |
| `focus/<name>.md` | a focus area: scenario, notes for the model, what looks wrong, the bot's weights |

The game side is `apps/mq_client/src/dumby.rs` and `dumby/` (channel, menu, actions, text view, sandbox, stuck
detector) and `apps/mq_client/src/report/dumby_hooks.rs` (the report key's sandbox and button).
