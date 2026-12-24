"""Stage 1b: replay a Dumby run log through the evidence rule, the repeat rule, the cap and the smoke gate, offline.

    python bench/dumby/replay_evidence.py target/dumby/runs/2026-12-23/002528-model-qwen3.8-27b.jsonl [--first 34]

No window and no model: the run log already holds, for every action, the line the model chose and the view it got
back. For each report the model chose (filed then, or skipped by the old 20 s gap), the rule reads the view the model
had just seen (the row before's) and the one before that, exactly as the live driver now does, and says whether it
would have been filed. It also says what the 5-minute smoke gate would have decided. Read-only: it prints, and with
--out writes the same lines to a file.
"""

import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import evidence  # noqa: E402
import menu  # noqa: E402
import smoke_gate  # noqa: E402


def read_log(path):
    """The run log's rows (one JSON object per line)."""
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def chosen_line(row):
    """What the brain chose on this row (a gap-skipped report is the report, not its `wait 30` stand-in; stage 1b
    logs write it as `chosen`); None for a driver's own line (a scheduled reset)."""
    if row.get("source") == "schedule":
        return None
    return row.get("chosen") or row.get("skipped_report") or row.get("line", "")


def replay(rows, gate, first=None, smoke_s=300.0):
    """Every report the brain chose, with its new outcome; and the smoke gate's verdict on the first `smoke_s`.
    `first`: only the first N reports that were FILED at the time (to match a count read mid-night)."""
    results, verbs, smoke_outcomes = [], {}, {}
    smoke = None
    filed_then = 0
    for i, row in enumerate(rows):
        line = chosen_line(row)
        if line is None:
            continue
        verb = "invalid" if row.get("source") == "invalid" else menu.verb_of(line)
        if row.get("t", 0) <= smoke_s:
            verbs[verb] = verbs.get(verb, 0) + 1
        if verb != "report":
            continue
        if first is not None and filed_then >= first:
            break
        if "skipped_report" not in row and row.get("report_outcome", "filed") == "filed":
            filed_then += 1
        now = rows[i - 1]["view"] if i >= 1 else ""
        before = rows[i - 2]["view"] if i >= 2 else ""
        outcome, why = gate.decide(line[len("report"):], now, before, row.get("t", 0))
        results.append({"t": row.get("t"), "line": line, "then": "skipped (20 s gap)" if "skipped_report" in row
                        else "filed", "now": outcome, "why": why})
        if row.get("t", 0) <= smoke_s:
            smoke_outcomes[outcome] = smoke_outcomes.get(outcome, 0) + 1
    smoke = smoke_gate.verdict(verbs, smoke_outcomes)
    return results, smoke


def summary_lines(results, smoke, label):
    """The printed answer: counts, then one line per report."""
    count = {}
    for r in results:
        count[r["now"]] = count.get(r["now"], 0) + 1
    filed_then = [r for r in results if r["then"] == "filed"]
    then_count = {}
    for r in filed_then:
        then_count[r["now"]] = then_count.get(r["now"], 0) + 1
    out = [f"# {label}",
           f"reports the model chose: {len(results)} ({len(filed_then)} filed then, "
           f"{len(results) - len(filed_then)} skipped by the 20 s gap)",
           "now, all chosen: " + ", ".join(f"{k} {v}" for k, v in sorted(count.items())),
           "now, of those filed then: " + ", ".join(f"{k} {v}" for k, v in sorted(then_count.items())),
           f"smoke gate (first 5 min): {'PASS' if smoke['passed'] else 'ABORT: ' + smoke['why']} "
           f"({smoke['actions']} actions, top '{smoke['top_action']}' {smoke['top_action_share']:.0%}; "
           f"{smoke['reports']} reports, {smoke['unsupported']} unsupported)", ""]
    for r in results:
        out.append(f"{r['t']:>8.1f} s  {r['then']:<18} -> {r['now']:<11} {r['line'][:60]!r:<62} {r['why']}")
    return out


def water_replay(rows, water_px=None):
    """Stage 1b, item 4: on a BOT run's log, how many views the uneven-water rule would flag with splashes counted
    (the old rule) and with them skipped (the new one), and the excuses the new rule used."""
    import bot
    import game

    px = water_px or bot.WATER_SPREAD_PX
    old = new = 0
    why = {}
    for i in range(2, len(rows)):
        view = game.parse_view(["view"] + rows[i - 1]["view"].splitlines())
        last = game.parse_view(["view"] + rows[i - 2]["view"].splitlines())
        line = rows[i - 1].get("line", "wait 30")
        r_old = bot.odd_reason(view, last, line, px, True, splash_skip=False)
        if not (r_old and "uneven" in r_old):
            continue
        old += 1
        notes = []
        r_new = bot.odd_reason(view, last, line, px, True, splash_skip=True, notes=notes)
        if r_new and "uneven" in r_new:
            new += 1
        elif notes:
            kind = "moved" if "moved" in notes[0] else notes[0].split("'")[1].split(" ")[0]
            why[kind] = why.get(kind, 0) + 1
    return old, new, why


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("log", help="a run log (.jsonl) written by dumby.py")
    p.add_argument("--first", type=int, default=None, help="only up to the first N reports filed at the time")
    p.add_argument("--report-cap", type=int, default=6)
    p.add_argument("--cap-minutes", type=float, default=10.0)
    p.add_argument("--repeat-minutes", type=float, default=10.0)
    p.add_argument("--report-gap", type=float, default=20.0)
    p.add_argument("--out", default=None, help="also write the lines to this file")
    p.add_argument("--bot-water", action="store_true",
                   help="a bot's log: count the views its uneven-water rule flags, splashes counted vs skipped")
    args = p.parse_args(argv)
    if args.bot_water:
        old, new, why = water_replay(read_log(args.log))
        print(f"uneven-water views: {old} with splashes counted, {new} with them skipped; excuses: {why}")
        return
    gate = evidence.ReportGate(True, args.report_cap, args.cap_minutes, args.repeat_minutes, args.report_gap)
    results, smoke = replay(read_log(args.log), gate, args.first)
    label = Path(args.log).name + (f" (first {args.first} filed reports)" if args.first else "")
    text = "\n".join(summary_lines(results, smoke, label))
    print(text)
    if args.out:
        Path(args.out).write_text(text + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
