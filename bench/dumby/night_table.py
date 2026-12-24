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
report carries one). Stage 1b rows: reports the driver filed, and the ones it chose but didn't file (unsupported by
the view, a repeat, over the cap, inside the 20 s gap), actions not offered (`board` with "can board: no"), and
each run's 5-minute smoke gate. `--date` defaults to last night (a night keeps its START date: before noon that's
yesterday); several dates, comma-separated, join a night that an older driver split at midnight.
"""

import argparse
import datetime as dt
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent
sys.path.insert(0, str(HERE))

import game  # noqa: E402  (stage 1b: the night's date rule)


def load(date):
    """The night's run summaries and the cleaner's groups. `date` may name several nights ("2026-12-22,2026-12-23"):
    stage 1b, for a night from before the one-folder rule, whose runs and reports were split at midnight."""
    runs, clean = [], {"groups": []}
    for d in [x.strip() for x in date.split(",") if x.strip()]:
        runs_dir = PROJECT / "target" / "dumby" / "runs" / d
        runs += [json.loads(p.read_text(encoding="utf-8")) for p in sorted(runs_dir.glob("*.summary.json"))]
        clean_path = PROJECT / "target" / "dumby" / "reports" / d / "clean.json"
        if clean_path.is_file():
            clean["groups"] += json.loads(clean_path.read_text(encoding="utf-8"))["groups"]
    return runs, clean


def total(rs, key):
    """A stage 1b counter added up over runs, or "-" when no run has it (a run from before stage 1b)."""
    have = [r[key] for r in rs if key in r]
    return sum(have) if have else "-"


def smoke_row(rs):
    """Stage 1b: the smoke gate's verdict for each of this driver's runs ("PASS", "ABORT: why", "-": not asked)."""
    out = []
    for r in rs:
        s = r.get("smoke")
        out.append("-" if not s else ("PASS" if s.get("passed") else "ABORT: " + s.get("why", "")))
    return "; ".join(out) if out else "-"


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
            # Stage 1b: what happened to the presses the driver chose but didn't file.
            "reports filed (driver)": total(rs, "reports_pressed") if any("reports_empty" in r for r in rs) else "-",
            "  not filed: unsupported (incl. empty)": total(rs, "reports_unsupported"),
            "  not filed: repeat": total(rs, "reports_repeat"),
            "  not filed: capped": total(rs, "reports_capped"),
            "  not filed: 20 s gap": sum(r.get("reports_skipped_gap", 0) for r in rs),
            "actions not offered (board with 'can board: no'...)": total(rs, "not_offered"),
            "smoke gate (first 5 min)": smoke_row(rs),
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
    p.add_argument("--date", default=None,
                   help="the night (its START date); several nights comma-separated; default: last night "
                        "(today after noon)")
    args = p.parse_args(argv)
    date = args.date or game.night_date(dt.datetime.now())
    runs, clean = load(date)
    text = f"# Dumby night {date}\n\n" + table(columns(runs, clean))
    print(text)
    out = PROJECT / "target" / "dumby" / "reports" / date.split(",")[0].strip()
    if out.is_dir():
        (out / "night-table.md").write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
