#!/bin/sh
# Builds the harness at each given commit (each in its own source copy AND its own target folder) and saves every
# script's fingerprints, to find which commit moved a fingerprint (or brought a bug back).
# Usage (from projects/stars-above): sh bench/agent/bisect.sh "<harness args, e.g. --all>" <commit>...
# Output: target/agent/bisect/<commit>.txt (harness output), <commit>.fp (fingerprints), progress.txt.
# WHY a target folder per commit: copies of the same crates share names and versions, so one shared folder made
# cargo mix the trees up (stale or failed builds). WHY `pwd -W`: cargo is a native Windows program and doesn't
# understand MSYS paths (/c/...); given one, it builds into a stray C:\c\... folder.
args=$1
shift
here=$(pwd -W 2>/dev/null || pwd)
prefix=$(git rev-parse --show-prefix) # this project's folder inside the repo, e.g. projects/stars-above/
root=$(git rev-parse --show-toplevel)
out="$here/target/agent/bisect"
mkdir -p "$out"
for c in "$@"; do
  src="$out/src-$c"
  mkdir -p "$src"
  (cd "$root" && git archive "$c" "$prefix" | tar -x -C "$src")
  cd "$src/$prefix" || exit 1
  if ~/.cargo/bin/cargo build -p sa_harness --target-dir "$out/build-$c" -j 2 > "$out/$c.build.log" 2>&1; then
    # shellcheck disable=SC2086 # the harness arguments are meant to split into words
    "$out/build-$c/debug/sa_harness.exe" $args > "$out/$c.txt" 2>&1
    sh "$here/bench/agent/fingerprints.sh" "$out/$c.txt" > "$out/$c.fp"
    echo "done $c" >> "$out/progress.txt"
  else
    echo "BUILD FAILED $c" >> "$out/progress.txt"
  fi
  cd "$here" || exit 1
done
echo all-done >> "$out/progress.txt"
