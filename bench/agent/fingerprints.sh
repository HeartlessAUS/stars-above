#!/bin/sh
# Lists every harness script's result and fingerprint from a saved `sa_harness --all` output, one sorted line each
# ("PASS name 1a2b3c..."), so two runs can be compared with `diff` or `join` (which fingerprints moved, and why).
# Usage (from projects/stars-above): sh bench/agent/fingerprints.sh <harness output> > <fingerprints file>
# WHY grep -a: the harness output can hold a byte that makes grep treat the file as binary and stop listing early.
grep -a -E "^(PASS|FAIL|XFAIL) " "$1" | sed -E 's/^(PASS|FAIL|XFAIL) ([^:]+):.* fingerprint ([0-9a-f]+).*/\1 \2 \3/' | sort
