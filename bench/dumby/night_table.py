"""Dumby's night table: the bot and each model side by side (no AI).

    python bench/dumby/night_table.py [--date 2026-12-22]

Reads the night's run summaries (target/dumby/runs/<date>/*.summary.json, written by dumby.py) and the cleaner's
groups (target/dumby/reports/<date>/clean.json; run clean.py first) and prints one column per driver ("bot",
"model qwen3.8:27b", "model qwen3:8b", …) so the trial night answers Hearty's questions: does the model find more
distinct issues than the bot, and how small can the model be? Writes the same table to
target/dumby/reports/<date>/night-table.md.

Rows: the gravity each driver's runs played at (gravity everywhere S3: "0.16 g" for a `harbour-moon` run, "scenario's"
when none was set; a run at a set gravity is also its own column, "bot at 0.16 g"), minutes played, actions, seconds
per decision, invalid lines (model answers that weren't a menu line),
reports (pressed by the driver / auto by a detector / Dumby stuck), distinct groups found, groups ONLY this driver
found, resets (scheduled / chosen). A report is credited to the driver named on its "dumby:" line (every Dumby
report carries one).
"""

import argparse
import datetime as dt
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent


def load(date):
    runs_dir = PROJECT / "target" / "dumby" / "runs" / date
    runs = [json.loads(p.read_text(encoding="utf-8")) for p in sorted(runs_dir.glob("*.summary.json"))]
    clean_path = PROJECT / "target" / "dumby" / "reports" / date / "clean.json"
    clean = json.loads(clean_path.read_text(encoding="utf-8")) if clean_path.is_file() else {"groups": []}
    return runs, clean


def gravity_row(rs):
    """Gravity everywhere S3 (G-0049): the gravity each of this driver's runs played at ("0.16 g"; "scenario's"
    when no gravity was set), each once, so a Moon night's table says so."""
    seen = sorted({r.get("gravity", "scenario's") for r in rs})
    return ", ".join(seen) if seen else "-"


def columns(runs, clean):
    """One dict of numbers per driver label, in the order bot first, then models by name."""
    labels = sorted({r["label"] for r in runs} | {k for g in clean["groups"] for k in g["labels"]},
                    key=lambda l: (not l.startswith("bot"), l))
    cols = {}
    for label in labels:
        rs = [r for r in runs if r["label"] == label]
        dec = [r["decision_s_mean"] for r in rs if r.get("decision_s_mean") is not None]
        mine = [g for g in clean["groups"] if label in g["labels"]]
        reports = {"pressed": 0, "auto": 0, "stuck": 0}
        for g in mine:
            n = g["labels"][label]
            if g["detector"] == "pressed":
                reports["pressed"] += n
            elif g["detector"] == "dumby_stuck":
                reports["stuck"] += n
            else:
                reports["auto"] += n
        only = [g for g in mine if set(g["labels"]) == {label}]
        decisions = sum(r["actions"] for r in rs if r["mode"] == "model")
        invalid = sum(r.get("invalid", 0) for r in rs)
        cols[label] = {
            "gravity": gravity_row(rs),
            "runs": len(rs),
            "minutes": round(sum(r["minutes"] for r in rs), 1),
            "actions": sum(r["actions"] for r in rs),
            "s per decision": round(sum(dec) / len(dec), 2) if dec else "-",
            "invalid lines": f"{invalid} ({100 * invalid / decisions:.0f}%)" if decisions else str(invalid),
            "reports (all)": sum(reports.values()),
            "  pressed by the driver": reports["pressed"],
            "  auto (detectors)": reports["auto"],
            "  Dumby stuck": reports["stuck"],
            "distinct groups": len(mine),
            # WHY: a model words each press its own way, so its groups split more finely than the bot's fixed
            # sentences; places (scenario + 128 px square) compare the two fairly.
            "distinct places": len({(g["scenario"], g["place"]) for g in mine}),
            "groups only this one found": len(only),
            "report presses refused by the game": sum(r.get("reports_failed", 0) for r in rs),
            "resets (scheduled / chosen)": f"{sum(r.get('resets_scheduled', 0) for r in rs)} / "
                                           f"{sum(r.get('resets_chosen', 0) for r in rs)}",
        }
    return cols


def table(cols):
    if not cols:
        return "No Dumby runs for this night.\n"
    labels = list(cols)
    rows = ["| | " + " | ".join(labels) + " |", "|---" * (len(labels) + 1) + "|"]
    for key in next(iter(cols.values())):
        rows.append(f"| {key} | " + " | ".join(str(cols[l][key]) for l in labels) + " |")
    return "\n".join(rows) + "\n"


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--date", default=dt.date.today().isoformat())
    args = p.parse_args(argv)
    runs, clean = load(args.date)
    text = f"# Dumby night {args.date}\n\n" + table(columns(runs, clean))
    print(text)
    out = PROJECT / "target" / "dumby" / "reports" / args.date
    if out.is_dir():
        (out / "night-table.md").write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
