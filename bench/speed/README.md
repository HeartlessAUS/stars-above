# Speed check kit (Spike 0, feature P-1)

Measures frame and tick times in agent windows, so the Spike 0 speed check can be run again, for example on a
GTX 1060-class PC. Results from 17 Dec 2026 (RTX 4090, i9-14900KS): `results-2026-12-17.md`.

**Why it lives here and not in `scripts/`:** these scripts run for 20–60 s each in a real window; keeping them out of
`scripts/` keeps `sa_harness --all` fast.

## How to run it (about 30 minutes, the PC must be otherwise idle)
1. Build the play version into the agent folder (from `projects/stars-above`):
   `cargo build --profile play --target-dir target/agent -p mq_client`
2. Copy this folder's contents into `target/agent/speed/` (the scripts expect `../play/stars-above-mq.exe`, and the
   game reads `scripts/` relative to the folder it runs in).
3. From `target/agent/speed/`: `bash run-all.sh` (single windows, V-sync off and on, default and low preset), then
   `bash run-pair.sh` (host + guest over 127.0.0.1:7798/7799), then `python analyse.py out` for the tables.
   `run-ecore.sh` repeats the single-window runs pinned to the E-cores (a stand-in for a slower CPU).

Each window writes one CSV row per frame (`--speed-out`) and prints a `SPEED` line (fps avg and 1% low, frame and
work ms, the tick split). Code: `apps/mq_client/src/speed_log.rs`.
