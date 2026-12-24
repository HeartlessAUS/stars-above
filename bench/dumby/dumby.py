"""Dumby: a sandboxed tester that plays the real Stars Above window and presses the report button at anything odd.

    python bench/dumby/dumby.py --mode bot   --focus harbour --minutes 5
    python bench/dumby/dumby.py --mode model --focus harbour --minutes 40 --model qwen3.8:27b --smoke
    python bench/dumby/dumby.py --mode bot   --focus harbour-moon --minutes 5    (the harbour at 0.16 g)

It starts the game window (`--agent --dumby <port>`, its own settings file, saving off), connects to it on
127.0.0.1, and plays: one menu line, the reply (a short text view), the next line. Stage 0 (`bot`) picks lines at
random, weighted towards the focus notes, and presses report by simple rules; stage 1 (`model`) asks a local model
through Ollama. Every few minutes it presses reset regardless. At the end it closes the window and writes a run log
and a summary under target/dumby/runs/<night>/; the reports themselves are in target/dumby/reports/<night>/ (the
game's sandbox). Then run clean.py and night_table.py. Python stdlib only; see README.md.

Stage 1b (after the first model night failed, 22-23 Dec): every line the brain chooses is screened before the game
sees it:

    chosen line ──► an action the view says can't work ("board" with "can board: no")? ──► "not offered", no press
                └─► a report? ──► evidence.py: empty / unsupported / repeat / gap / capped ──► not filed, logged
                                                              └─► filed ──► the real F9 press
    --smoke: after the first 5 minutes, smoke_gate.py decides whether this model plays the rest of its night.

Strict rules (Hearty): the bot and the model can only send menu lines (checked here AND in the game); they get no
shell, no files, no code. The driver is the only thing that touches files, and only under target/dumby/.
"""

import argparse
import datetime as dt
import json
import random
import re
import statistics
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import bot as bot_mod  # noqa: E402
import evidence  # noqa: E402
import game  # noqa: E402
import menu  # noqa: E402
import smoke_gate  # noqa: E402

PROJECT = HERE.parent.parent
# Dumby's own settings file (created once if missing; edit it freely). WHY these values: "more is better" (Hearty) -
# a night's tester may auto-report more often than a person's game (5 a session, 2 minutes apart); and the F3
# overlay off, so report screenshots show the world rather than the overlay's text.
DEFAULT_SETTINGS = """// Dumby's window settings (bench/dumby/dumby.py made this file once; edit freely).
{
    "debug.show_overlay": Bool(false),
    "dev.auto_report_max": Int(50),
    "dev.auto_report_cooldown_s": Int(30),
}
"""


def read_focus(name):
    """bench/dumby/focus/<name>.md: its text, the scenario named on its `scenario:` line, and the gravity on its
    optional `gravity:` line (g, e.g. 0.16; None = the scenario's own)."""
    path = HERE / "focus" / f"{name}.md"
    text = path.read_text(encoding="utf-8")
    m = re.search(r"^scenario:\s*(\S+)\s*$", text, re.M)
    g = re.search(r"^gravity:\s*([0-9.]+)\s*$", text, re.M)  # gravity everywhere S3 (G-0049)
    return text, (m.group(1) if m else name), (float(g.group(1)) if g else None)


def run_label(mode, model_tag, gravity):
    """Who is driving, as the night table's column and every report's "dumby:" line say it: "bot" or
    "model <tag>", plus " at 0.16 g" when the run plays at a set gravity (so a Moon night's column is its own)."""
    base = "bot" if mode == "bot" else model_label(model_tag)
    return base if gravity is None else f"{base} at {game.gravity_text(gravity)}"


def model_label(tag):
    return f"model {tag}"


def safe(text):
    return re.sub(r"[^A-Za-z0-9._-]+", "-", text).strip("-")


def report_folders(night):
    return sorted(p.name for p in night.iterdir() if p.is_dir()) if night.is_dir() else []


def count(d, key):
    d[key] = d.get(key, 0) + 1


class Run:
    """One run's log (a JSON line per action) and its counters. `night` = the night's START date (stage 1b: one
    folder for a night that runs over midnight)."""

    def __init__(self, args, label, night):
        now = dt.datetime.now()
        self.date = night
        folder = PROJECT / "target" / "dumby" / "runs" / self.date
        folder.mkdir(parents=True, exist_ok=True)
        stem = f"{now.strftime('%H%M%S')}-{safe(label)}"
        self.log_path = folder / f"{stem}.jsonl"
        self.summary_path = folder / f"{stem}.summary.json"
        self.game_log = folder / f"{stem}.game.txt"
        self.log = open(self.log_path, "w", encoding="utf-8")
        self.c = {
            "actions": 0, "invalid": 0, "game_errors": 0, "reports_pressed": 0, "reports_saved": 0,
            "reports_failed": 0, "resets_scheduled": 0, "resets_chosen": 0, "reports_skipped_gap": 0,
            # Stage 1b: reports chosen but not filed, by reason; actions the view said can't work.
            "reports_unsupported": 0, "reports_empty": 0, "reports_repeat": 0, "reports_capped": 0, "not_offered": 0,
        }
        self.decisions = []
        self.verbs = {}
        self.chosen = {}  # stage 1b: the verbs the brain CHOSE (before any stand-in), for the smoke gate
        self.outcomes = {}  # stage 1b: every chosen report's outcome (filed, unsupported, empty, repeat, gap, capped)
        self.smoke = None  # stage 1b: the smoke gate's verdict, once judged
        # Gravity everywhere S3: every gravity the game's views named, with how many views said it ("0.16 g (Moon)").
        self.gravity_seen = {}
        self.started = time.time()

    def write(self, **row):
        row["t"] = round(time.time() - self.started, 2)
        self.log.write(json.dumps(row, ensure_ascii=False) + "\n")
        self.log.flush()


def parse_args(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--mode", choices=("bot", "model"), required=True)
    p.add_argument("--focus", default="harbour", help="bench/dumby/focus/<name>.md")
    p.add_argument("--minutes", type=float, default=5.0)
    p.add_argument("--port", type=int, default=7810, help="7810-7819 for nights, 7820-7829 for checks beside one")
    p.add_argument("--model", default="qwen3.8:27b", help="any installed Ollama tag")
    p.add_argument("--exe", default="target/agent/play/stars-above-mq.exe", help="relative to the project")
    p.add_argument("--settings", default="target/dumby/settings.ron", help="relative to the project")
    p.add_argument("--no-launch", action="store_true", help="connect to a Dumby window that's already running")
    p.add_argument("--reset-minutes", type=float, default=10.0, help="press reset this often regardless")
    p.add_argument("--report-gap", type=float, default=20.0, help="seconds between two report presses")
    p.add_argument("--seed", type=int, default=None)
    p.add_argument("--stop-at", default=None, help="HH:MM: stop then whatever happens (e.g. 03:00)")
    p.add_argument("--gravity", type=float, default=None,
                   help="play at this gravity (g, e.g. 0.16); overrides the focus's `gravity:` line")
    # Fix run 14 (I-0167): the bot's "water top uneven" rule.
    p.add_argument("--water-spread", type=int, default=bot_mod.WATER_SPREAD_PX,
                   help="bot: how uneven (px) the water's top may be at 1 g before it presses report (grows as "
                        "1/sqrt(g) on lighter worlds: 120 px on the Moon)")
    p.add_argument("--water-spread-fixed", action="store_true",
                   help="bot: the old rule, the same allowance at every gravity (WARNING: on the Moon it reports "
                        "normal splash plumes, 8 presses of 9 in one run)")
    # Stage 1b.
    p.add_argument("--water-splashes-count", action="store_true",
                   help="bot: WARNING the old rule: uneven water counts even right after a splash, a landing or "
                        "beside a moving boat (most of the first bot night's presses were its own splashes)")
    p.add_argument("--night", default=None,
                   help="YYYY-MM-DD: the night this run belongs to (its runs and reports folder); default: today, "
                        "or yesterday before --night-starts")
    p.add_argument("--night-starts", type=int, default=12,
                   help="the hour a new night starts (default 12: a run at 00:25 belongs to the night before)")
    p.add_argument("--report-cap", type=int, default=6,
                   help="model: at most this many reports filed per --cap-minutes (0 = no cap)")
    p.add_argument("--cap-minutes", type=float, default=10.0)
    p.add_argument("--repeat-minutes", type=float, default=10.0,
                   help="model: the same report words (numbers aside) within this long are one report (0 = off)")
    p.add_argument("--no-evidence", action="store_true",
                   help="model: WARNING file reports without quoting the view (the first night's 44 presses: "
                        "nearly all false)")
    p.add_argument("--smoke", action="store_true",
                   help="judge the first --smoke-minutes and stop the run there if it fails the smoke gate")
    p.add_argument("--smoke-minutes", type=float, default=5.0)
    p.add_argument("--smoke-unsupported", type=float, default=smoke_gate.MAX_UNSUPPORTED,
                   help="smoke gate: the largest share of report presses that may be unsupported (0.5)")
    p.add_argument("--smoke-one-action", type=float, default=smoke_gate.MAX_ONE_ACTION,
                   help="smoke gate: the largest share one action may take of everything chosen (0.4)")
    args = p.parse_args(argv)
    if args.port not in game.PORTS:
        p.error("--port must be 7810-7829")
    if args.water_spread < 1:
        p.error("--water-spread must be at least 1 px")
    if args.night is not None and not re.fullmatch(r"\d{4}-\d{2}-\d{2}", args.night):
        p.error("--night must look like 2026-12-22")
    return args


def main(argv=None):
    args = parse_args(argv)
    focus_text, scenario, focus_gravity = read_focus(args.focus)
    gravity = args.gravity if args.gravity is not None else focus_gravity
    label = run_label(args.mode, args.model, gravity)
    night_name = args.night or game.night_date(dt.datetime.now(), args.night_starts)
    run = Run(args, label, night_name)
    night = game.night_folder(PROJECT, run.date)
    before = set(report_folders(night))
    settings = PROJECT / args.settings
    settings.parent.mkdir(parents=True, exist_ok=True)
    if not settings.exists():
        settings.write_text(DEFAULT_SETTINGS, encoding="utf-8")

    brain = make_brain(args, focus_text)
    proc = None
    if not args.no_launch:
        exe = PROJECT / args.exe
        if not exe.exists():
            sys.exit(f"no game at {args.exe}: build it with "
                     "cargo build --profile play --target-dir target/agent -p mq_client")
        proc = game.launch(PROJECT, exe, args.port, scenario, args.settings, run.game_log, gravity, run.date)
    window = None
    try:
        window = game.Window(args.port)
        window.send(f"label {label}")
        reply = window.send("view")
        play(args, run, window, brain, reply)
    finally:
        finish(window, proc)
        after = report_folders(night)
        summary = summarise(args, run, label, scenario, night, sorted(set(after) - before))
        summary["gravity"] = game.gravity_text(gravity) if gravity is not None else "scenario's"  # gravity S3
        summary["gravity_seen"] = run.gravity_seen  # what the game's views said (they should agree)
        if args.mode == "bot":  # fix run 14 (I-0167): which uneven-water rule this run used
            summary["water_rule"] = (f"{args.water_spread} px at 1 g, "
                                     + ("fixed" if args.water_spread_fixed else "x 1/sqrt(g) below 1 g")
                                     + (", splashes count" if args.water_splashes_count else ", splashes skipped"))
            summary["water_skipped"] = len(brain.water_skipped)  # stage 1b
        run.summary_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")
        print(json.dumps(summary, indent=2, ensure_ascii=False))


def make_brain(args, focus_text):
    if args.mode == "bot":
        rng = random.Random(args.seed)
        return bot_mod.Bot(bot_mod.read_weights(focus_text), rng, args.report_gap,
                           water_px=args.water_spread, water_follows=not args.water_spread_fixed,
                           splash_skip=not args.water_splashes_count)
    import model  # only model mode needs Ollama

    installed = model.tags()
    if args.model not in installed:
        sys.exit(f"model '{args.model}' isn't installed (installed: {', '.join(installed)}); "
                 "pulling one needs Hearty's OK")
    return model.Model(args.model, focus_text)


def make_gate(args):
    """Stage 1b: the report gate. The model gets the evidence rule, the repeat rule and the cap; the bot (its reports
    come from fixed rules that already quote the view) only the old gap, so its baseline doesn't change."""
    if args.mode == "bot":
        return evidence.ReportGate(evidence=False, cap=0, repeat_minutes=0, gap_s=args.report_gap)
    return evidence.ReportGate(evidence=not args.no_evidence, cap=args.report_cap, cap_minutes=args.cap_minutes,
                               repeat_minutes=args.repeat_minutes, gap_s=args.report_gap)


def stop_time(args):
    end = time.time() + args.minutes * 60
    if args.stop_at:
        h, m = (int(x) for x in args.stop_at.split(":"))
        now = dt.datetime.now()
        at = now.replace(hour=h, minute=m, second=0, microsecond=0)
        if at <= now:
            at += dt.timedelta(days=1)
        end = min(end, at.timestamp())
    return end


def play(args, run, window, brain, reply):
    """The loop: decide, screen, send, read; reset every `reset_minutes`; the smoke gate once, if asked."""
    end = stop_time(args)
    next_reset = time.time() + args.reset_minutes * 60
    smoke_at = time.time() + args.smoke_minutes * 60 if args.smoke else None
    gate = make_gate(args)
    last_view, last_line, before_text = None, "view", ""
    while time.time() < end:
        view = game.parse_view(reply)
        view_text = "\n".join(reply[1:]) if reply else ""
        # Gravity S3: count what the views say. A view at tick 0 (a fresh world, before its first tick) still shows the
        # scenario's gravity: the window's `--gravity` change is applied on that first tick, so it isn't counted.
        if view.get("gravity") and view.get("tick", 1) > 0:
            run.gravity_seen[view["gravity"]] = run.gravity_seen.get(view["gravity"], 0) + 1
        if time.time() >= next_reset:
            line, source, extra = "reset", "schedule", {}
            run.c["resets_scheduled"] += 1
            next_reset = time.time() + args.reset_minutes * 60
        else:
            line, source, extra = decide(args, run, brain, reply, view, last_view, last_line)
            count(run.chosen, "invalid" if source == "invalid" else menu.verb_of(line))
        told = None
        if source != "schedule":
            line, told = screen(run, gate, line, view, view_text, before_text, extra, args.report_gap)
        if line == "reset" and source != "schedule":
            run.c["resets_chosen"] += 1
        sent = time.time()
        reply = window.send(line)
        if told and reply:
            reply[0] = told  # tell the brain what happened instead of its press
        log_action(run, line, source, reply, sent, extra)
        last_view, last_line, before_text = view, extra.get("chosen", line), view_text
        if smoke_at is not None and run.smoke is None and time.time() >= smoke_at:
            run.smoke = smoke_gate.verdict(run.chosen, run.outcomes, args.smoke_unsupported, args.smoke_one_action)
            print(f"smoke gate after {args.smoke_minutes:g} min: "
                  + ("PASS" if run.smoke["passed"] else "ABORT: " + run.smoke["why"]), flush=True)
            if not run.smoke["passed"]:
                break


def screen(run, gate, line, view, view_text, before_text, extra, report_gap):
    """Stage 1b: check a chosen line against the view before the game sees it. Returns (line to send, what to tell
    the brain instead of the game's head, or None). Lines that aren't sent are replaced by `view` (no key pressed,
    a fresh view comes back) or, for the old 20 s gap, `wait 30` as before; the chosen line is kept in `extra`."""
    why = menu.not_offered(line, view)
    if why:
        run.c["not_offered"] += 1
        extra.update(chosen=line, not_offered=why)
        return "view", why
    if menu.verb_of(line) != "report":
        return line, None
    outcome, reason = gate.decide(line[len("report"):], view_text, before_text, time.time())
    count(run.outcomes, outcome)
    extra.update(report_outcome=outcome, evidence=reason)
    if outcome == "filed":
        run.c["reports_pressed"] += 1
        return line, None
    extra["chosen"] = line
    if outcome == "gap":
        run.c["reports_skipped_gap"] += 1
        extra["skipped_report"] = line
        # Tell the model its press didn't happen, so it doesn't keep pressing the same button (seen with an 8B).
        return "wait 30", (f"skipped {line!r}: less than {report_gap:.0f} s after your last report, so 'wait 30' "
                           "was done instead; do something else")
    run.c["reports_" + ("unsupported" if outcome == "unsupported" else outcome)] += 1
    if outcome == "empty":
        run.c["reports_unsupported"] += 1  # an empty press is never filed: it counts as unsupported too
    return "view", evidence.TOLD[outcome]


def log_action(run, line, source, reply, sent, extra):
    """Count one sent line and write its row to the run log."""
    head = reply[0] if reply else ""
    run.c["actions"] += 1
    count(run.verbs, menu.verb_of(line))
    if head.startswith("error"):
        run.c["game_errors"] += 1
        if menu.verb_of(line) == "report":
            run.c["reports_failed"] += 1
    elif menu.verb_of(line) == "report":
        run.c["reports_saved"] += 1
    run.write(line=line, source=source, head=head, act_s=round(time.time() - sent, 2), **extra,
              view="\n".join(reply[1:]))


def decide(args, run, brain, reply, view, last_view, last_line):
    """The bot's or the model's next line (always a valid menu line), its source, and what to log."""
    if args.mode == "bot":
        line, by_rule = brain.next_line(view, last_view, last_line)
        return line, ("bot-rule" if by_rule else "bot"), {}
    view_text = "\n".join(reply[1:]) if reply else ""
    try:
        line, raw, valid, reason, seconds = brain.next_line(view_text, last_line, reply[0] if reply else "",
                                                            menu.offered_verbs(view))
    except Exception as e:  # Ollama down or slow: count it, stand in, carry on
        line, raw, valid, reason, seconds = "wait 30", "", False, f"ollama: {e}", 0.0
    run.decisions.append(seconds)
    if not valid:
        run.c["invalid"] += 1
    extra = {"decision_s": round(seconds, 2)}
    if not valid:
        extra.update(raw=raw[:300], refused=reason)
    return line, ("model" if valid else "invalid"), extra


def finish(window, proc):
    """Close the window: ask it to quit, then make sure our own process is gone."""
    if window is not None:
        try:
            window.sock.settimeout(5)
            window.sock.sendall(b"quit\n")
        except OSError:
            pass
        window.close()
    if proc is not None:
        try:
            proc.wait(timeout=15)
        except Exception:
            proc.kill()
            proc.wait(timeout=15)


def summarise(args, run, label, scenario, night, new_reports):
    d = run.decisions
    return {
        "label": label,
        "mode": args.mode,
        "model": args.model if args.mode == "model" else None,
        "focus": args.focus,
        "scenario": scenario,
        "date": run.date,
        "night": run.date,
        "minutes": round((time.time() - run.started) / 60, 2),
        **run.c,
        "decision_s_mean": round(statistics.mean(d), 2) if d else None,
        "decision_s_median": round(statistics.median(d), 2) if d else None,
        "verbs": run.verbs,
        "chosen": run.chosen,
        "report_outcomes": run.outcomes,
        "report_rules": {"evidence": not args.no_evidence and args.mode == "model",
                         "cap": f"{args.report_cap} per {args.cap_minutes:g} min" if args.mode == "model" else "off",
                         "repeat_minutes": args.repeat_minutes if args.mode == "model" else 0},
        "smoke": run.smoke,
        "night_folder": night.relative_to(PROJECT).as_posix(),
        "new_report_folders": new_reports,
        "log": run.log_path.relative_to(PROJECT).as_posix(),
    }


if __name__ == "__main__":
    main()
