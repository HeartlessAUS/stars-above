# sa_loadtest: the server load bench

How many planets with players on them can one hosted server keep at 60 ticks a second, what gives way first, and does
one planet in trouble slow the others? The aim is a hosted server with 20 players on 20 planets, then 50.

It builds real planets (one game server each) with scripted players who really walk, dig, sail and fly, and ticks them
on a few worker threads. No window, no network. **It only measures:** nothing in the game uses it, and it changes no rule.

## Run it
In the project folder. Use the optimised build; the ordinary one is several times slower and its numbers mean nothing.

```
cargo run --profile play --target-dir target/agent -p sa_loadtest -- paced --players 20 --workers 4
cargo run --profile play --target-dir target/agent -p sa_loadtest -- help
```

| Run | The question |
|---|---|
| `exact` | Do planets end exactly the same on 1, 2, 4 and 8 workers, in every way of keeping time? |
| `alone` | What does each activity cost by itself, and which part of the tick is it? |
| `paced` | How many planets hold 60 ticks a second? |
| `bad` | Do one or several far too heavy planets slow the others? |
| `together` | What do many players on ONE planet cost, crowded and spread out? |
| `rush` | What do the others feel while 20 new planets are built at once? |
| `bytes` | What is one player sent, joining and playing? |
| `memory` | How much memory does one planet take? |
| `all` | All of these, one after another |

`help` lists every option with its default. Tables go to the screen and, with more detail, to
`target/agent/loadtest/<run>.md` and `.json`. A run stops itself before it uses more than half the PC's memory. Ctrl+C
stops it at once; every table finished before that is already saved.

## Three ways of keeping time
- **Locked:** every planet ticks once, then all wait for the slowest before the next round.
- **Own pace:** each planet has its own due time. A free worker takes the planet that is furthest behind. Nobody waits.
- **Fair:** own pace, and planets in trouble go into a slow lane that may use only some of the workers. Planets inside
  their share go first. The bad ones get slower, the others don't notice. `src/fair.rs` has the rule; `help` lists its
  numbers.

`--pace own,fair` compares ways in one run (`both` = locked and own); without it every run does all three.

A tick is **late** when it ends after that planet's next tick was due. A planet may owe at most 0.25 s of ticks
(`--catch-up`); older ones are dropped, and its game runs in slow motion.

## Reading the numbers
- They belong to the PC they were measured on. "Other programs %" beside each row says how busy it was with other
  things; for numbers to keep, run it with nothing else open.
- A processor with fast and slow cores gives different times for the same work, depending on where the system puts a
  thread, and a low-priority run may well land on the slow ones. The report says which priority it ran at.
- **Anything about a rented server is an estimate:** the same work on cores half as fast.
- Not measured: the network itself (packet headers, resending, encryption), saving while playing, hostile players.
- The two one-off events (`collapse`, `sandstorm`) are measured from their first tick, so their averages fall as
  `--seconds` grows. Their worst tick doesn't.

## In the code
Start at `src/lib.rs`, which has a map. The tests hold no time limits, so a busy PC can't fail them.
