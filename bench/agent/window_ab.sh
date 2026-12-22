#!/usr/bin/env bash
# A/B of two window settings files in the agent window at the monitor's own pace (--realtime), alternating which
# goes first every round (other programs load the PC unevenly, so one round proves nothing). Each run writes a
# per-frame CSV for bench/speed/pacing_csv.py; compare the medians over rounds, never a single pair.
# Usage (from projects/stars-above, after `cargo build --profile play --target-dir target/agent -p mq_client`):
#   ROUNDS=3 bash bench/agent/window_ab.sh <settings A.ron> <settings B.ron> <workload>...
# A workload is a report id (E-0063: replays notes/issues/E-0063-files), rec-<name> (target/agent/recordings/<name>)
# or a script name. Output: target/agent/ab/<workload>-<A|B>-<round>.csv and .log. Settings files should hold
# "dev.report_key": Choice("off"), so a busy PC's uneven frames don't write auto-reports into notes/issues/incoming.
set -u
EXE=${EXE:-target/agent/play/stars-above-mq.exe}
OUT=${OUT:-target/agent/ab}
ROUNDS=${ROUNDS:-3}
A=$1
B=$2
shift 2
mkdir -p "$OUT"
run() { # workload label settings round
  local what=$1 label=$2 settings=$3 round=$4 src
  case "$what" in
    E-*) src=(--replay "notes/issues/$what-files") ;;
    rec-*) src=(--replay "target/agent/recordings/${what#rec-}") ;;
    *) src=(--script "$what") ;;
  esac
  local name="$what-$label-$round"
  echo "== $name $(date +%T)"
  timeout 900 "$EXE" --agent "${src[@]}" --realtime --settings "$settings" --speed-out "$OUT/$name.csv" > "$OUT/$name.log" 2>&1
  echo "   exit $? : $(grep -E '^(PASS|FAIL)' "$OUT/$name.log" | head -1 | cut -c1-120)"
}
for round in $(seq 1 "$ROUNDS"); do
  for what in "$@"; do
    if [ $((round % 2)) -eq 1 ]; then
      run "$what" A "$A" "$round"
      run "$what" B "$B" "$round"
    else
      run "$what" B "$B" "$round"
      run "$what" A "$A" "$round"
    fi
  done
done
echo "ab-done"
