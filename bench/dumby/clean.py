"""Dumby's report cleaner (no AI): group a night's reports so the nightly sees one per group, with a count.

    python bench/dumby/clean.py [--date 2026-12-22] [--max-groups 200]

Hearty: "the automated system cleans this up so its not repeats and crud (we do this off local agent, local has
limited context, keep it small)". So this is plain rules, no model:

    every report folder in target/dumby/reports/<date>/ ──► report.md: source, trigger, scenario, where the player
      was, who drove it (the "dumby:" line), the words
    ──► group key = (detector or "pressed", what was said (pressed only, numbers dropped), scenario, place)
        place = the player's spot in 128 px squares, so the same glitch in the same spot is one group
    ──► clean.json + clean.md in the same folder: one kept report per group (the first), the count, who found it

It never deletes or moves a report: removing the extras is the nightly's job, under the workspace's safe-delete
rules. Groups past --max-groups are listed as "over the cap" (the nightly reads only the top ones).
"""

import argparse
import datetime as dt
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent
PLACE_PX = 128
sys.path.insert(0, str(HERE))

import game  # noqa: E402  (stage 1b: the night's date rule)


def read_report(folder):
    """The facts one report folder holds (None if it has no report.md)."""
    md = folder / "report.md"
    if not md.is_file():
        return None
    text = md.read_text(encoding="utf-8", errors="replace")
    front = {}
    m = re.match(r"^---\s*\n(.*?)\n---", text, re.S)
    if m:
        for line in m.group(1).splitlines():
            k, sep, v = line.partition(":")
            if sep:
                front[k.strip()] = v.strip().strip('"')
    words = section(text, "What happened")
    where = section(text, "Where and when")
    pos = re.search(r"player: x (-?[\d.]+), y (-?[\d.]+)", where)
    who = re.search(r"^- dumby: (.+?)(?: \(night folder.*)?$", where, re.M)
    return {
        "folder": folder.name,
        "source": front.get("source", ""),
        "trigger": front.get("trigger", ""),
        "scenario": front.get("scenario", ""),
        "tick": front.get("tick", ""),
        "words": words.strip().splitlines()[0] if words.strip() else "",
        "x": float(pos.group(1)) if pos else None,
        "y": float(pos.group(2)) if pos else None,
        "label": who.group(1).strip() if who else "unknown",
    }


def section(text, title):
    m = re.search(rf"^## {re.escape(title)}\s*$(.*?)(?=^## |\Z)", text, re.M | re.S)
    return m.group(1) if m else ""


def what_key(words):
    """A pressed report's words, made comparable: the "[dumby …]" prefix and numbers dropped, the first 4 words."""
    w = re.sub(r"^\[dumby [^\]]*\]\s*", "", words)
    w = w.replace("'", "").replace("’", "")
    w = re.sub(r"[-+]?\d+(\.\d+)?", "#", w.lower())
    w = re.sub(r"[^a-z# ]+", " ", w)
    return " ".join(w.split()[:4]) or "(no words)"


def group_key(r):
    pressed = r["source"] == "f9"
    detector = "pressed" if pressed else (r["trigger"] or r["source"] or "unknown")
    what = what_key(r["words"]) if pressed else ""
    place = "?" if r["x"] is None else f"{round(r['x'] / PLACE_PX)},{round(r['y'] / PLACE_PX)}"
    return detector, what, r["scenario"], place


def clean(night, max_groups=200):
    reports = [r for r in (read_report(f) for f in sorted(night.iterdir()) if f.is_dir()) if r]
    groups = {}
    for r in reports:
        g = groups.setdefault(group_key(r), {"reports": []})
        g["reports"].append(r)
    out = []
    for (detector, what, scenario, place), g in groups.items():
        rs = g["reports"]
        labels = {}
        for r in rs:
            labels[r["label"]] = labels.get(r["label"], 0) + 1
        out.append({
            "detector": detector, "what": what, "scenario": scenario, "place": place,
            "count": len(rs), "keep": rs[0]["folder"], "words": rs[0]["words"][:200],
            "labels": labels, "folders": [r["folder"] for r in rs],
        })
    out.sort(key=lambda g: (-g["count"], g["keep"]))
    for i, g in enumerate(out):
        g["over_cap"] = i >= max_groups
    return {"night": night.name, "reports": len(reports), "groups": out}


def write_md(result, path):
    rows = ["| # | detector | what | scenario | place (128 px) | count | found by | kept report |",
            "|---|---|---|---|---|---|---|---|"]
    for i, g in enumerate(result["groups"], 1):
        by = ", ".join(f"{k} {v}" for k, v in sorted(g["labels"].items()))
        cap = " (over the cap)" if g["over_cap"] else ""
        rows.append(f"| {i} | {g['detector']} | {g['what']} | {g['scenario']} | {g['place']} | {g['count']} | {by} | "
                    f"{g['keep']}{cap} |")
    text = (f"# Dumby night {result['night']}: {result['reports']} reports in {len(result['groups'])} groups\n\n"
            "Made by bench/dumby/clean.py (no AI). Nothing was deleted.\n\n" + "\n".join(rows) + "\n")
    path.write_text(text, encoding="utf-8")


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--date", default=None,
                   help="the night (its START date); default: last night (today after noon), as dumby.py names it")
    p.add_argument("--max-groups", type=int, default=200)
    p.add_argument("--reports", default="target/dumby/reports", help="relative to the project")
    args = p.parse_args(argv)
    args.date = args.date or game.night_date(dt.datetime.now())
    night = PROJECT / args.reports / args.date
    if not night.is_dir():
        sys.exit(f"no Dumby reports for {args.date} ({night.relative_to(PROJECT).as_posix()})")
    result = clean(night, args.max_groups)
    (night / "clean.json").write_text(json.dumps(result, indent=2, ensure_ascii=False), encoding="utf-8")
    write_md(result, night / "clean.md")
    print(f"{result['reports']} reports, {len(result['groups'])} groups -> "
          f"{(night / 'clean.md').relative_to(PROJECT).as_posix()}")


if __name__ == "__main__":
    main()
