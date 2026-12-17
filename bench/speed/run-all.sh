#!/bin/bash
# Speed check runner (Spike 0, P-1): every single-window scenario, V-sync off then on, default then low preset.
# Run from projects/stars-above/target/agent/speed. Writes out/<scenario>-<preset>-<vsync>.csv and log-<...>.txt,
# and appends each SPEED + PASS line to speed-lines.txt.
EXE=../play/stars-above-mq.exe
mkdir -p out
for preset in default low; do
  for sc in default collapse-lab support-lab sandstorm big-pool-swim whole-planet ship-pad; do
    if [ "$preset" = low ]; then script="speed-low-$sc"; else script="speed-$sc"; fi
    for vs in off on; do
      tag="$sc-$preset-vsync$vs"
      timeout 300 "$EXE" --agent --settings "vsync-$vs.ron" --script "$script" --speed-out "out/$tag.csv" > "out/log-$tag.txt" 2>&1
      echo "== $tag exit $?" >> speed-lines.txt
      grep -E "^(SPEED|PASS|FAIL)" "out/log-$tag.txt" >> speed-lines.txt
    done
  done
done
echo ALL_DONE >> speed-lines.txt
