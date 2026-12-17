"""Speed check analysis (Spike 0, P-1): read out/*.csv (one row per frame, from --speed-out) and print markdown rows.

Leaves out: the first 10 frames (window and texture set-up), frames with no tick (a Screenshot step or the script's
end: tick_us == 0) and the frame right after one (its frame time holds the PNG export, which isn't game work).
"""
import csv
import glob
import os
import sys

WARM_UP = 10


def load(path):
    with open(path, newline="") as f:
        rows = [{k: float(v) for k, v in r.items()} for r in csv.DictReader(f)]
    keep = []
    for i, r in enumerate(rows):
        if i < WARM_UP:
            continue
        if r["tick_us"] == 0 or rows[i - 1]["tick_us"] == 0:
            continue
        keep.append(r)
    return rows, keep


def stats(rows):
    n = len(rows)
    frame = [r["frame_ms"] for r in rows]
    total_s = sum(frame) / 1000.0
    fps = n / total_s
    slow = sorted(frame, reverse=True)
    worst = slow[: max(1, n // 100)]
    low = 1000.0 / (sum(worst) / len(worst))
    p99 = slow[min(n // 100, n - 1)]
    over = sum(1 for t in frame if t > 1000.0 / 60.0)

    def am(key):
        v = [r[key] for r in rows]
        return sum(v) / n, max(v)

    return dict(
        n=n,
        fps=fps,
        low=low,
        frame=am("frame_ms"),
        p99=p99,
        over=over,
        work=am("work_ms"),
        tick=am("tick_us"),
        sim=am("sim_us"),
        support=am("support_us"),
        pieces=am("pieces_us"),
        physics=am("physics_us"),
        particles=am("particles_us"),
        net=am("net_us"),
        most_pieces=max(r["pieces"] for r in rows),
        most_particles=max(r["particles"] for r in rows),
    )


def fmt_us(p):
    return f"{p[0] / 1000:.2f} / {p[1] / 1000:.2f}"


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "out"
    print(
        "| run | frames | fps avg | 1% low | frame ms avg / p99 / max | > 16.7 ms | work ms avg / max | "
        "tick ms avg / max | sim | support | pieces | physics | particles | outbox | pieces / particles max |"
    )
    print("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    for path in sorted(glob.glob(os.path.join(out, "*.csv"))):
        name = os.path.basename(path)[:-4]
        rows, keep = load(path)
        s = stats(keep)
        print(
            f"| {name} | {s['n']} | {s['fps']:.0f} | {s['low']:.0f} | "
            f"{s['frame'][0]:.2f} / {s['p99']:.2f} / {s['frame'][1]:.2f} | {s['over']} | "
            f"{s['work'][0]:.2f} / {s['work'][1]:.2f} | {fmt_us(s['tick'])} | {fmt_us(s['sim'])} | "
            f"{fmt_us(s['support'])} | {fmt_us(s['pieces'])} | {fmt_us(s['physics'])} | "
            f"{fmt_us(s['particles'])} | {fmt_us(s['net'])} | {s['most_pieces']:.0f} / {s['most_particles']:.0f} |"
        )
        # The worst kept frames, for finding causes.
        worst = sorted(keep, key=lambda r: -r["frame_ms"])[:3]
        sys.stderr.write(
            name
            + " worst: "
            + "; ".join(
                f"f{r['frame']:.0f} {r['frame_ms']:.1f} ms (work {r['work_ms']:.1f}, tick {r['tick_us'] / 1000:.1f}, "
                f"sim {r['sim_us'] / 1000:.1f})"
                for r in worst
            )
            + f" | first frames (all rows) max {max(r['frame_ms'] for r in rows[:WARM_UP]):.0f} ms\n"
        )


main()
