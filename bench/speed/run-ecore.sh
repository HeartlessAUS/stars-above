#!/bin/bash
# Speed check on the i9-14900KS's E-cores only (logical CPUs 16-31, mask FFFF0000): a slower-CPU proxy (single-thread
# roughly a Skylake-class desktop) for the GTX 1060-class estimate. V-sync off, default preset.
# Run from projects/stars-above/target/agent/speed.
mkdir -p out-ecore
for sc in default collapse-lab support-lab sandstorm big-pool-swim whole-planet ship-pad; do
  timeout 300 cmd /c "start /b /wait /affinity FFFF0000 ..\play\stars-above-mq.exe --agent --settings vsync-off.ron --script speed-$sc --speed-out out-ecore/$sc-default-vsyncoff.csv" > "out-ecore/log-$sc.txt" 2>&1
  echo "== $sc exit $?"
done
