#!/bin/bash
# Speed check, two windows (host + guest over UDP on 127.0.0.1:$2) with V-sync $1 (on/off).
# Run from projects/stars-above/target/agent/speed. The host starts first; the guest joins 3 s later.
EXE=../play/stars-above-mq.exe
vs=$1
port=$2
mkdir -p out
"$EXE" --agent --host "$port" --settings "vsync-$vs.ron" --script speed-pair-host --speed-out "out/pair-host-vsync$vs.csv" > "out/log-pair-host-vsync$vs.txt" 2>&1 &
host=$!
sleep "${3:-3}"
timeout 300 "$EXE" --agent --join "127.0.0.1:$port" --settings "vsync-$vs-guest.ron" --script speed-pair-guest --speed-out "out/pair-guest-vsync$vs.csv" > "out/log-pair-guest-vsync$vs.txt" 2>&1
echo "guest exit $?"
wait $host
echo "host exit $?"
