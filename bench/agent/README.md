# Agent helpers: fingerprints, bisecting and window A/B

Small shell scripts the agents use while fixing bugs and speeding things up. They used to live in git-ignored
`target/agent/` folders and were lost with each clean-up; they live here so the next fix run (and anyone checking
our numbers) can use them. Run them from `projects/stars-above` in a bash shell (Git Bash on Windows).

| Script | What it does |
|---|---|
| `fingerprints.sh <harness output>` | one sorted `RESULT name fingerprint` line per harness script, to diff two runs |
| `bisect.sh "<harness args>" <commit>...` | builds the harness at each commit (own source copy and target folder) and saves its fingerprints |
| `window_ab.sh <A.ron> <B.ron> <workload>...` | the agent window at the monitor's pace with two settings files, alternating order each round; CSVs for `bench/speed/pacing_csv.py` |

Reading the CSVs: `python bench/speed/pacing_csv.py target/agent/ab/*.csv` prints frame starts (what the screen's
pace looks like), missed refreshes, the window's own work and the slowest frames' split. Judge pacing by frame
STARTS (`wall_ms`), never by macroquad's frame time, which alternates with each frame's work. Frame A/B claims:
at least three rounds, medians and ratios, because other programs on the PC load it unevenly.

Fingerprints: compare two harness runs with
`sh bench/agent/fingerprints.sh before.txt > a.fp; sh bench/agent/fingerprints.sh after.txt > b.fp; diff a.fp b.fp`.
