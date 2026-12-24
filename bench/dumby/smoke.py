"""Dumby smoke test: start a Dumby window, send one of each kind of line, print the replies, close it.

    python bench/dumby/smoke.py [--port 7810] [--focus harbour]

What it proves (about a minute): the window listens on 127.0.0.1, every menu line is answered, a bad line is refused
with a reason, reset loads the focus scenario again, and report writes a real report folder into the sandbox
(target/dumby/reports/<date>/), nowhere else. It prints each reply's first line and the folders that appeared.
"""

import argparse
import datetime as dt
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import dumby  # noqa: E402
import game  # noqa: E402

LINES = [
    "view", "label smoke test", "walk left 60", "jump 20", "walk_to -150", "dig_at 0 20 30", "place_at 12 0 sand",
    "drop_block 8 stone", "swim up 20", "board", "wait 30", "fly to mars", "wait 9999", "report smoke test: the red button",
    "reset", "view",
]
# Stage 1b, `--hull`: walk onto the harbour boat and dig its hull below the waterline; the views should show the dig
# ("digging into ship", "stopped digging a ship: N px dug out") and the boat's rooms' water growing.
HULL_LINES = [
    "view", "label hull proof", "walk_to -175", "view", "dig_hull", "wait 120", "view", "dig_hull", "wait 240",
    "view", "dig_hull", "wait 600", "view", "wait 600", "view",
]


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--port", type=int, default=7810)
    p.add_argument("--focus", default="harbour")
    p.add_argument("--exe", default="target/agent/play/stars-above-mq.exe")
    p.add_argument("--hull", action="store_true", help="stage 1b: the dig_hull proof instead of one of each line")
    args = p.parse_args(argv)
    lines = HULL_LINES if args.hull else LINES
    _, scenario, gravity = dumby.read_focus(args.focus)
    project = dumby.PROJECT
    night = game.night_folder(project, dt.date.today().isoformat())
    before = set(dumby.report_folders(night))
    settings = project / "target" / "dumby" / "settings.ron"
    settings.parent.mkdir(parents=True, exist_ok=True)
    if not settings.exists():
        settings.write_text(dumby.DEFAULT_SETTINGS, encoding="utf-8")
    log = project / "target" / "dumby" / "smoke-game.txt"
    proc = game.launch(project, project / args.exe, args.port, scenario, "target/dumby/settings.ron", log, gravity)
    window = None
    try:
        window = game.Window(args.port)
        for line in lines:
            t = time.time()
            reply = window.send(line)
            print(f"{line!r:40} -> {reply[0] if reply else '(nothing)'}  [{time.time() - t:.1f} s]")
            if args.hull and line in ("view", "dig_hull") and reply:
                print("    " + "\n    ".join(r for r in reply[1:] if r.startswith(("you:", "near:", "last events"))))
        print("\nlast view:\n" + "\n".join(reply[1:]))
    finally:
        dumby.finish(window, proc)
    new = sorted(set(dumby.report_folders(night)) - before)
    print(f"\nnew report folders in {night.relative_to(project).as_posix()}: {new}")


if __name__ == "__main__":
    main()
