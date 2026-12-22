"""Frame pacing of an agent-window run: reads the per-frame CSV that `--speed-out <file>` writes (with `--realtime`).
Prints, per file: frame STARTS (wall_ms: what the screen's pace looks like), missed refreshes, the window's own work,
ticks a frame, and the slowest-work frames with their split (picture sync, drawing, milestones), to find what a slow frame did.

Usage: python bench/speed/pacing_csv.py [--hz 144] [--top 8] [--brief] <file.csv> [...]   (--brief: one line a file)
WHY wall_ms and not frame_ms: macroquad's frame time follows each frame's own work, so it alternates ~1 / ~13 ms on
tick / no-tick frames even at a steady 144 fps (a false "uneven frames"). `analyse.py` beside this one sums up a
whole speed-check folder into markdown tables (averages and 1% lows); this one looks inside a single run's pacing.
"""

import csv
import statistics
import sys

WARM_UP = 10  # frames left out at the start, like speed_log.rs (window and texture set-up)


def pct(values, p):
    """Nearest-rank percentile of `values` (0..1), 0 for an empty list."""
    v = sorted(values)
    if not v:
        return 0.0
    return v[min(len(v) - 1, round(p * (len(v) - 1)))]


def col(rows, name, scale=1.0):
    """One column as floats (0 where the CSV is older and doesn't have it)."""
    return [float(r.get(name) or 0) * scale for r in rows]


def missed_refreshes(wall, refresh_ms):
    """Refresh slots with no new frame: the frames' total time in whole refreshes minus the frames shown.
    WHY this and not the spread: with V-sync the driver queues a frame or two, so a slow frame followed by a quick
    one (14 ms, 0.1 ms) still fills both refreshes; only time that adds up past the frame count is a repeated picture."""
    return max(0, round(sum(wall) / refresh_ms) - len(wall))


def summarise(path, hz, top):
    """Print the pacing block for one CSV."""
    with open(path, newline="") as f:
        rows = list(csv.DictReader(f))[WARM_UP:]
    if not rows:
        print(f"== {path}: no frames after the warm-up")
        return
    refresh = 1000.0 / hz
    wall = col(rows, "wall_ms")
    work = col(rows, "work_ms")
    game = col(rows, "game_ms")
    ticks = [int(float(r.get("ticks") or 0)) for r in rows]
    n = len(rows)
    late = sum(1 for w in wall if w > refresh * 1.08)
    missed = missed_refreshes(wall, refresh)
    print(f"== {path}")
    print(f"frames {n}, fps {n / (sum(wall) / 1000):.1f} (counted over frame starts), screen {hz} Hz")
    print(
        f"frame starts ms p1 {pct(wall, 0.01):.2f} p50 {pct(wall, 0.5):.2f} p99 {pct(wall, 0.99):.2f} "
        f"worst {max(wall):.2f}, stdev {statistics.pstdev(wall):.2f}"
    )
    print(f"late frame starts (> 1.08 refreshes): {late} ({100 * late / n:.1f}%); missed refreshes {missed} ({100 * missed / max(1, n + missed):.1f}%)")
    print(f"window work ms p50 {pct(work, 0.5):.2f} p90 {pct(work, 0.9):.2f} p99 {pct(work, 0.99):.2f} worst {max(work):.2f}")
    print(f"game clock step ms p1 {pct(game, 0.01):.2f} p50 {pct(game, 0.5):.2f} p99 {pct(game, 0.99):.2f}")
    hist = [sum(1 for t in ticks if min(t, 3) == k) for k in range(4)]
    print("ticks a frame 0/1/2/3+: " + ", ".join(f"{100 * h / n:.1f}%" for h in hist))
    tick_work = [w for w, t in zip(work, ticks) if t > 0]
    idle_work = [w for w, t in zip(work, ticks) if t == 0]
    print(
        f"work ms with a tick p50 {pct(tick_work, 0.5):.2f} p99 {pct(tick_work, 0.99):.2f}; "
        f"without p50 {pct(idle_work, 0.5):.2f} p99 {pct(idle_work, 0.99):.2f}"
    )
    parts_block(rows)
    show_slowest(rows, work, top)


# Fix run 10c: the window parts worth a percentile line each (µs columns), and how the turn worker did.
PART_COLUMNS = ["pockets_us", "underlays_us", "turned_us", "turn_cpu_us", "piece_texture_us"]


def parts_block(rows):
    """Fix run 10c: each window part's p50 / p99 / worst over the frames that had any of it (ms), and (with
    `graphics.turn_async` on) how many piece draws used a stand-in picture and how many frames late the worker's
    pictures came, so an A/B shows where the window's work went, not only how much there was."""
    if "turned_us" not in rows[0]:
        return
    for name in PART_COLUMNS:
        v = [x for x in col(rows, name, 0.001) if x > 0]
        if v:
            print(f"  {name[:-3]:<14} ms in {len(v):>5} frames: p50 {pct(v, 0.5):.2f} p99 {pct(v, 0.99):.2f} worst {max(v):.2f}")
    if "turn_stale" in rows[0]:
        stale = sum(col(rows, "turn_stale"))
        late = col(rows, "turn_late_frames")
        worker = [x for x in col(rows, "turn_worker_us", 0.001) if x > 0]
        print(
            f"  turn worker: {len(worker)} frames got pictures (worker ms p50 {pct(worker, 0.5):.2f} p99"
            f" {pct(worker, 0.99):.2f}), {int(sum(late))} frames late in all, {int(stale)} stand-in draws"
        )


def show_slowest(rows, work, top):
    """The `top` frames with the most window work, with where the time went (ms)."""
    if top <= 0:
        return
    order = sorted(range(len(rows)), key=lambda i: -work[i])[:top]
    print(f"slowest {top} frames by work (ms): frame, work, ticks, tick, server, sync, draw, marks ticked/world/layers/overlay, pictures")
    for i in order:
        r = rows[i]
        g = lambda k, s=0.001: float(r.get(k) or 0) * s  # noqa: E731 (a short reader for this one print)
        print(
            f"  {r.get('frame')}: {work[i]:.2f}, {r.get('ticks')}, {g('tick_us'):.2f}, {g('server_us'):.2f}, "
            f"{g('sync_us'):.2f}, {g('draw_us'):.2f}, {g('mark_ticked'):.2f}/{g('mark_world'):.2f}/"
            f"{g('mark_layers'):.2f}/{g('mark_overlay'):.2f}, {r.get('pictures')}"
        )
        if "layer_pieces_us" in r:  # fix run 10b's finer window parts (newer CSVs only)
            layers = [k for k in r if k.startswith("layer_") and g(k) >= 0.5]
            print(
                "      layers ms: " + ", ".join(f"{k[6:-3]} {g(k):.2f}" for k in layers)
                + f" | piece pictures remade {r.get('piece_textures')} ({r.get('piece_texture_px')} px),"
                f" underlays {r.get('underlays')}, air pockets {r.get('pockets')}"
            )
            if "turned_us" in r:
                print(f"      ms: air pockets {g('pockets_us'):.2f}, underlays {g('underlays_us'):.2f}, turned copies {g('turned_us'):.2f} (turning {g('turn_cpu_us'):.2f}), piece pictures {g('piece_texture_us'):.2f}")


def brief(path, hz):
    """One line for A/B tables: fps, frame-start p99, late share, missed refreshes, window work p50/p99/worst."""
    with open(path, newline="") as f:
        rows = list(csv.DictReader(f))[WARM_UP:]
    if not rows:
        print(f"{path}: no frames")
        return
    refresh = 1000.0 / hz
    wall, work = col(rows, "wall_ms"), col(rows, "work_ms")
    n = len(rows)
    late = sum(1 for w in wall if w > refresh * 1.08)
    missed = missed_refreshes(wall, refresh)
    print(
        f"{path}: fps {n / (sum(wall) / 1000):.1f} | starts p99 {pct(wall, 0.99):.2f} | late {100 * late / n:.1f}%"
        f" | missed {100 * missed / max(1, n + missed):.2f}% | work p50 {pct(work, 0.5):.2f} p99 {pct(work, 0.99):.2f}"
        f" worst {max(work):.2f}"
    )


def main(argv):
    """Read the options, then summarise every file named."""
    hz, top, files, short = 144.0, 8, [], False
    it = iter(argv)
    for a in it:
        if a == "--hz":
            hz = float(next(it))
        elif a == "--top":
            top = int(next(it))
        elif a == "--brief":
            short = True
        else:
            files.append(a)
    if not files:
        print(__doc__)
        return 1
    for p in files:
        if short:
            brief(p, hz)
        else:
            summarise(p, hz, top)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
