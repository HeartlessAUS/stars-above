"""Dumby: a sandboxed tester that plays the real Stars Above window and presses the report button at anything odd.

    python bench/dumby/dumby.py --mode bot   --focus harbour --minutes 5
    python bench/dumby/dumby.py --mode model --focus harbour --minutes 5 --model qwen3.8:27b
    python bench/dumby/dumby.py --mode bot   --focus harbour-moon --minutes 5    (the harbour at 0.16 g)

It starts the game window (`--agent --dumby <port>`, its own settings file, saving off), connects to it on
127.0.0.1, and plays: one menu line, the reply (a short text view), the next line. Stage 0 (`bot`) picks lines at
random, weighted towards the focus notes, and presses report by simple rules; stage 1 (`model`) asks a local model
through Ollama. Every few minutes it presses reset regardless. At the end it closes the window and writes a run log
and a summary under target/dumby/runs/<date>/; the reports themselves are in target/dumby/reports/<date>/ (the
game's sandbox). Then run clean.py and night_table.py. Python stdlib only; see README.md.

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
import game  # noqa: E402
import menu  # noqa: E402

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


class Run:
    """One run's log (a JSON line per action) and its counters."""

    def __init__(self, args, label):
        now = dt.datetime.now()
        self.date = now.strftime("%Y-%m-%d")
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
        }
        self.decisions = []
        self.verbs = {}
        # Gravity everywhere S3: every gravity the game's views named, with how many views said it ("0.16 g (Moon)").
        self.gravity_seen = {}
        self.started = time.time()

    def write(self, **row):
        row["t"] = round(time.time() - self.started, 2)
        self.log.write(json.dumps(row, ensure_ascii=False) + "\n")
        self.log.flush()


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--mode", choices=("bot", "model"), required=True)
    p.add_argument("--focus", default="harbour", help="bench/dumby/focus/<name>.md")
    p.add_argument("--minutes", type=float, default=5.0)
    p.add_argument("--port", type=int, default=7810, help="7810-7819")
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
    args = p.parse_args(argv)
    if args.port not in game.PORTS:
        p.error("--port must be 7810-7819")

    focus_text, scenario, focus_gravity = read_focus(args.focus)
    gravity = args.gravity if args.gravity is not None else focus_gravity
    label = run_label(args.mode, args.model, gravity)
    run = Run(args, label)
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
        proc = game.launch(PROJECT, exe, args.port, scenario, args.settings, run.game_log, gravity)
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
        run.summary_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")
        print(json.dumps(summary, indent=2, ensure_ascii=False))


def make_brain(args, focus_text):
    if args.mode == "bot":
        rng = random.Random(args.seed)
        return bot_mod.Bot(bot_mod.read_weights(focus_text), rng, args.report_gap)
    import model  # only model mode needs Ollama

    installed = model.tags()
    if args.model not in installed:
        sys.exit(f"model '{args.model}' isn't installed (installed: {', '.join(installed)}); "
                 "pulling one needs Hearty's OK")
    return model.Model(args.model, focus_text)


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
    """The loop: decide, send, read; reset every `reset_minutes`."""
    end = stop_time(args)
    next_reset = time.time() + args.reset_minutes * 60
    last_view, last_line = None, "view"
    last_report = -1e9
    while time.time() < end:
        view = game.parse_view(reply)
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
        if menu.verb_of(line) == "report":
            if time.time() - last_report < args.report_gap:
                run.c["reports_skipped_gap"] += 1
                line, extra["skipped_report"] = "wait 30", line
            else:
                last_report = time.time()
                run.c["reports_pressed"] += 1
        if line == "reset" and source != "schedule":
            run.c["resets_chosen"] += 1
        sent = time.time()
        reply = window.send(line)
        if "skipped_report" in extra and reply:
            # Tell the model its press didn't happen, so it doesn't keep pressing the same button (seen with an 8B).
            reply[0] = (f"skipped {extra['skipped_report']!r}: less than {args.report_gap:.0f} s after your last "
                        f"report, so 'wait 30' was done instead; do something else")
        head = reply[0] if reply else ""
        run.c["actions"] += 1
        run.verbs[menu.verb_of(line)] = run.verbs.get(menu.verb_of(line), 0) + 1
        if head.startswith("error"):
            run.c["game_errors"] += 1
            if menu.verb_of(line) == "report":
                run.c["reports_failed"] += 1
        elif menu.verb_of(line) == "report":
            run.c["reports_saved"] += 1
        run.write(line=line, source=source, head=head, act_s=round(time.time() - sent, 2), **extra,
                  view="\n".join(reply[1:]))
        last_view, last_line = view, line


def decide(args, run, brain, reply, view, last_view, last_line):
    """The bot's or the model's next line (always a valid menu line), its source, and what to log."""
    if args.mode == "bot":
        line, by_rule = brain.next_line(view, last_view, last_line)
        return line, ("bot-rule" if by_rule else "bot"), {}
    view_text = "\n".join(reply[1:]) if reply else ""
    try:
        line, raw, valid, reason, seconds = brain.next_line(view_text, last_line, reply[0] if reply else "")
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
        "minutes": round((time.time() - run.started) / 60, 2),
        **run.c,
        "decision_s_mean": round(statistics.mean(d), 2) if d else None,
        "decision_s_median": round(statistics.median(d), 2) if d else None,
        "verbs": run.verbs,
        "night_folder": night.relative_to(PROJECT).as_posix(),
        "new_report_folders": new_reports,
        "log": run.log_path.relative_to(PROJECT).as_posix(),
    }


if __name__ == "__main__":
    main()
