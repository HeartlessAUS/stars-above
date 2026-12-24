"""Tests for Dumby stage 1b (stdlib unittest, no game window and no model needed).

    python -m unittest discover -s bench/dumby -p "test_*.py" -v

What they hold in place: `board` explained and hidden when the view says it can't work; `dig_hull` on the menu; the
evidence rule, the repeat rule and the cap for model reports; the bot's uneven-water rule skipping splashes; the
5-minute smoke gate; a night keeping its START date; the offline replay of a run log.
"""

import datetime as dt
import json
import sys
import tempfile
import types
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import bot  # noqa: E402
import dumby  # noqa: E402
import evidence  # noqa: E402
import game  # noqa: E402
import menu  # noqa: E402
import model  # noqa: E402
import night_table  # noqa: E402
import replay_evidence  # noqa: E402
import smoke_gate  # noqa: E402


def view_lines(can_board="no", aboard="ship 1", riding="no", swimming="no", tick=5321, events="none",
               near="ship 1 dx -210 dy +8 tilt 2° (45% under, rooms' water 0 px) | piece 7 dx +40 dy +60 tilt -12°",
               spread=4, inside_rock="no", x=-120, y=-8):
    """A view as the window writes it (head line first), with the parts the tests change."""
    return [
        "ok walk | held 60 ticks",
        f"tick {tick} | scenario harbour | gravity 1 g (Earth) | resets 2 | 88 s",
        f"you: x {x} y {y} | on the ground | swimming: {swimming} | riding: {riding} | aboard: {aboard} | "
        f"can board: {can_board}",
        f"speed: vx 3 vy -2 px/s | inside rock: {inside_rock} | inside a piece: no (0 px deep)",
        f"water within 64 px: about 1234 px; its top from y -10 to y {spread - 10} (spread {spread} px)",
        f"near: {near}",
        f"last events: {events}",
        "last suspicious: none",
    ]


def text(lines):
    """The view text the driver keeps (the reply without its head line)."""
    return "\n".join(lines[1:])


class BoardTests(unittest.TestCase):
    """Item 1: `board` explained, and left out when the view says "can board: no"."""

    def test_the_menu_explains_board_against_walking_aboard(self):
        self.assertIn('walking onto its deck already puts you', menu.MODEL_MENU)
        self.assertIn('"can board: ship N"', menu.MODEL_MENU)
        self.assertIn("aboard", model.SYSTEM)
        self.assertIn("dig_hull", menu.MODEL_MENU)

    def test_board_is_not_offered_when_the_view_says_can_board_no(self):
        v = game.parse_view(view_lines(can_board="no"))
        self.assertIn("not offered: can board: no", menu.not_offered("board", v))
        self.assertNotIn("board", menu.offered_verbs(v))
        v = game.parse_view(view_lines(can_board="ship 1"))
        self.assertIsNone(menu.not_offered("board", v))
        self.assertIn("board", menu.offered_verbs(v))

    def test_riding_verbs_need_a_seat_and_an_old_window_offers_everything(self):
        v = game.parse_view(view_lines())
        for line in ("leave", "thrust 30", "tilt left 10"):
            self.assertIn("riding: no", menu.not_offered(line, v))
        self.assertIsNone(menu.not_offered("thrust 30", game.parse_view(view_lines(riding="ship 1"))))
        self.assertIsNone(menu.not_offered("board", {"x": 0.0}))  # no "you:" line: nothing is hidden

    def test_the_model_is_told_what_is_offered_now(self):
        m = model.Model("x", "focus")
        seen = {}

        def chat(messages):
            seen["user"] = messages[-1]["content"]
            return "wait 30"

        m._chat = chat
        v = game.parse_view(view_lines())
        m.next_line(text(view_lines()), "board", "not offered: can board: no", menu.offered_verbs(v))
        self.assertIn("Offered now: walk_to", seen["user"])
        self.assertIn("not now: board, leave, thrust, tilt", seen["user"])

    def test_the_driver_answers_a_board_line_without_a_press(self):
        run, gate = fake_run(), evidence.ReportGate()
        extra = {}
        v = game.parse_view(view_lines())
        line, told = dumby.screen(run, gate, "board", v, text(view_lines()), "", extra, 20.0)
        self.assertEqual(line, "view")
        self.assertTrue(told.startswith("not offered: can board: no"))
        self.assertEqual((run.c["not_offered"], extra["chosen"]), (1, "board"))


class DigHullTests(unittest.TestCase):
    """Item 2: `dig_hull` is a menu line (the window's side is tested in Rust: hull.rs, action.rs, command.rs)."""

    def test_dig_hull_lines(self):
        self.assertIsNone(menu.check("dig_hull"))
        self.assertIsNone(menu.check("dig_hull 90"))
        self.assertIsNotNone(menu.check("dig_hull 0"))
        self.assertIsNotNone(menu.check("dig_hull deep"))
        self.assertIn("dig_hull", menu.offered_verbs(game.parse_view(view_lines())))

    def test_the_view_reads_a_boats_water(self):
        v = game.parse_view(view_lines())
        self.assertEqual(v["wet"], {1: (45.0, 0)})
        self.assertEqual(v["near"][0], ("ship", 1, -210.0, 8.0, 2.0))  # the old reading still works
        v = game.parse_view(view_lines(near="piece 3 dx -5 dy +9 tilt 1° (60% under)"))
        self.assertEqual(v["wet"], {3: (60.0, None)})


class EvidenceTests(unittest.TestCase):
    """Item 3: a model report must quote the view, else it's "unsupported" and not filed."""

    def test_a_number_from_the_view_supports_a_report(self):
        now = text(view_lines(events="tick 5300: landed at 208 px/s"))
        self.assertEqual(evidence.support("landed at 208 px/s", now), "number 208")
        self.assertIsNone(evidence.support("ship 1 is odd", now))  # small numbers prove nothing

    def test_a_named_event_supports_a_report(self):
        now = text(view_lines(events="tick 5300: slow tick: 23 ms (server: pieces 20 ms)"))
        self.assertEqual(evidence.support("slow ticks after digging", now), "event 'slow tick'")
        # An event whose text holds " / " (the uneven-frames line) is still one event.
        now = text(view_lines(events="tick 9: uneven frames (more): frame ms p1 6.0 / p50 6.9 / tick 12: landed at "
                                     "30 px/s"))
        self.assertEqual(evidence.events_of(now)[1], "landed at 30 px/s")
        self.assertIn("uneven", evidence.support("uneven frames again", now))

    def test_a_changed_state_supports_a_report_but_an_unchanged_one_does_not(self):
        before = text(view_lines(swimming="yes"))
        now = text(view_lines(swimming="no"))
        self.assertEqual(evidence.support("can't swim up", now, before), "state changed: swim")
        self.assertIsNone(evidence.support("can't swim up", now, now))
        tipped = text(view_lines(near="ship 1 dx -210 dy +8 tilt 25° (45% under, rooms' water 0 px)"))
        self.assertIn("tilt", evidence.support("boat tilting weird", tipped, before))
        flooded = text(view_lines(near="ship 1 dx -210 dy +8 tilt 2° (60% under, rooms' water 300 px)"))
        self.assertIsNotNone(evidence.support("boat flooding", flooded, before))

    def test_the_first_nights_false_reports_are_unsupported(self):
        # The 27b's views: aboard ship 1, "can board: no" every time, nothing moving.
        v = text(view_lines())
        for words in ("can't board ship", "board fails repeatedly", "boat not sinking after hull dig", "water falls"):
            self.assertIsNone(evidence.support(words, v, v), words)

    def test_the_gate_files_supported_and_counts_the_rest(self):
        gate = evidence.ReportGate(cap=2, cap_minutes=10, repeat_minutes=10, gap_s=20)
        v = text(view_lines(events="tick 5300: landed at 208 px/s / tick 5310: pieces settled (1)"))
        self.assertEqual(gate.decide("", v, v, 0)[0], "empty")
        self.assertEqual(gate.decide("can't board ship", v, v, 0)[0], "unsupported")
        self.assertEqual(gate.decide("landed at 208 px/s", v, v, 0)[0], "filed")
        self.assertEqual(gate.decide("pieces settled oddly", v, v, 5)[0], "gap")
        self.assertEqual(gate.decide("landed at 209 px/s", v, v, 100)[0], "repeat")  # numbers aside, same words
        self.assertEqual(gate.decide("pieces settled oddly", v, v, 100)[0], "filed")
        self.assertEqual(gate.decide("landed hard at 5321", v, v, 200)[0], "capped")  # 2 in 10 min already
        self.assertEqual(gate.decide("landed hard at 5321", v, v, 700)[0], "filed")  # the first one is old now

    def test_the_rule_can_be_switched_off(self):
        gate = evidence.ReportGate(evidence=False, cap=0, repeat_minutes=0, gap_s=0)
        v = text(view_lines())
        self.assertEqual(gate.decide("can't board ship", v, v, 0)[0], "filed")
        self.assertEqual(gate.decide("can't board ship", v, v, 1)[0], "filed")
        self.assertEqual(gate.decide("", v, v, 2)[0], "empty")  # an empty press is never filed

    def test_the_driver_tells_the_model_and_counts(self):
        run, gate = fake_run(), evidence.ReportGate()
        v = view_lines()
        extra = {}
        line, told = dumby.screen(run, gate, "report can't board ship", game.parse_view(v), text(v), text(v), extra,
                                  20.0)
        self.assertEqual((line, extra["report_outcome"]), ("view", "unsupported"))
        self.assertIn("must quote", told)
        self.assertEqual(run.c["reports_unsupported"], 1)
        line, told = dumby.screen(run, gate, "report", game.parse_view(v), text(v), text(v), {}, 20.0)
        self.assertEqual((run.c["reports_empty"], run.c["reports_unsupported"]), (1, 2))
        v = view_lines(inside_rock="yes")
        line, told = dumby.screen(run, gate, "report inside rock", game.parse_view(v), text(v),
                                  text(view_lines()), {}, 20.0)
        self.assertEqual((line, told, run.c["reports_pressed"]), ("report inside rock", None, 1))


class WaterRuleTests(unittest.TestCase):
    """Item 4: the bot's uneven-water rule skips splashes, landings and moving bodies nearby."""

    def test_a_recent_splash_or_landing_excuses_uneven_water(self):
        last = game.parse_view(view_lines())
        splash = game.parse_view(view_lines(spread=90, tick=5321, events="tick 5250: into the water (swimming)"))
        notes = []
        self.assertIsNone(bot.odd_reason(splash, last, "jump 20", notes=notes))
        self.assertIn("into the water", notes[0])
        old = game.parse_view(view_lines(spread=90, tick=5321, events="tick 5000: into the water (swimming)"))
        self.assertIn("uneven by 90", bot.odd_reason(old, last, "jump 20"))  # 321 ticks ago: no excuse
        self.assertIn("uneven", bot.odd_reason(splash, last, "jump 20", splash_skip=False))  # the old rule

    def test_a_moving_body_nearby_excuses_it(self):
        last = game.parse_view(view_lines(near="piece 7 dx +40 dy +20 tilt 0°"))
        now = game.parse_view(view_lines(spread=90, near="piece 7 dx +40 dy +40 tilt 0°"))
        self.assertIn("piece 7 moved 20 px", bot.water_excuse(now, last))
        self.assertIsNone(bot.odd_reason(now, last, "drop_block 0"))
        still = game.parse_view(view_lines(spread=90, near="piece 7 dx +40 dy +20 tilt 0°"))
        self.assertIsNone(bot.water_excuse(still, last))

    def test_a_tower_far_over_the_allowance_is_still_reported(self):
        last = game.parse_view(view_lines())
        tower = game.parse_view(view_lines(spread=200, events="tick 5300: landed at 52 px/s"))
        self.assertIn("uneven by 200", bot.odd_reason(tower, last, "wait 30"))  # 200 > 4 x 48

    def test_the_bot_counts_what_it_held_back(self):
        import random

        b = bot.Bot(dict(bot.DEFAULT_WEIGHTS), random.Random(1), report_gap_s=0.0)
        splash = game.parse_view(view_lines(spread=90, events="tick 5300: landed at 52 px/s"))
        line, pressed = b.next_line(splash, game.parse_view(view_lines()), "jump 20")
        self.assertFalse(pressed, line)
        self.assertEqual(len(b.water_skipped), 1)


class SmokeGateTests(unittest.TestCase):
    """Item 5 (and the main agent's note on qwen3:8b): the 5-minute gate."""

    def test_a_loop_aborts(self):
        v = smoke_gate.verdict({"board": 68, "walk": 20, "wait": 12}, {})
        self.assertFalse(v["passed"])
        self.assertIn("'board' 68 of 100", v["why"])

    def test_mostly_unsupported_reports_abort(self):
        v = smoke_gate.verdict({"walk": 30, "report": 11, "wait": 30, "jump": 30}, {"unsupported": 8, "empty": 1,
                                                                                    "filed": 2})
        self.assertFalse(v["passed"])
        self.assertIn("9 of 11", v["why"])

    def test_a_fair_start_passes_and_tiny_samples_are_not_judged(self):
        self.assertTrue(smoke_gate.verdict({"walk": 30, "jump": 30, "report": 4, "wait": 30},
                                           {"filed": 3, "unsupported": 1})["passed"])
        self.assertTrue(smoke_gate.verdict({"board": 5}, {"unsupported": 1})["passed"])


class NightDateTests(unittest.TestCase):
    """The main agent's (c): a night that runs over midnight keeps its START date for every file."""

    def test_a_night_keeps_its_start_date(self):
        at = dt.datetime
        self.assertEqual(game.night_date(at(2026, 12, 22, 23, 45)), "2026-12-22")
        self.assertEqual(game.night_date(at(2026, 12, 23, 0, 25)), "2026-12-22")
        self.assertEqual(game.night_date(at(2026, 12, 23, 2, 55)), "2026-12-22")
        self.assertEqual(game.night_date(at(2026, 12, 23, 14, 0)), "2026-12-23")
        self.assertEqual(game.night_date(at(2026, 12, 23, 0, 25), starts_hour=0), "2026-12-23")

    def test_the_driver_takes_a_night_and_a_check_port(self):
        args = dumby.parse_args(["--mode", "bot", "--night", "2026-12-22", "--port", "7820"])
        self.assertEqual((args.night, args.port), ("2026-12-22", 7820))
        self.assertIn(7829, game.PORTS)
        self.assertNotIn(7830, game.PORTS)

    def test_the_night_table_joins_a_split_night(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for date, label in (("2026-12-22", "bot"), ("2026-12-23", "model qwen3.8:27b")):
                runs = root / "target" / "dumby" / "runs" / date
                runs.mkdir(parents=True)
                (runs / "x.summary.json").write_text(json.dumps(
                    {"label": label, "mode": label.split()[0], "minutes": 40.0, "actions": 600}), encoding="utf-8")
            old = night_table.PROJECT
            night_table.PROJECT = root
            try:
                runs, _clean = night_table.load("2026-12-22,2026-12-23")
                self.assertEqual(sorted(r["label"] for r in runs), ["bot", "model qwen3.8:27b"])
                self.assertEqual(len(night_table.load("2026-12-22")[0]), 1)
            finally:
                night_table.PROJECT = old

    def test_the_table_has_the_new_rows(self):
        runs = [{"label": "model m", "mode": "model", "minutes": 5.0, "actions": 100, "reports_pressed": 2,
                 "reports_empty": 1, "reports_unsupported": 7, "reports_repeat": 1, "reports_capped": 0,
                 "not_offered": 12, "smoke": {"passed": False, "why": "'board' 60 of 100 actions"}},
                {"label": "bot", "mode": "bot", "minutes": 5.0, "actions": 300}]
        cols = night_table.columns(runs, {"groups": []})
        self.assertEqual(cols["model m"]["  not filed: unsupported (incl. empty)"], 7)
        self.assertEqual(cols["model m"]["actions not offered (board with 'can board: no'...)"], 12)
        self.assertTrue(cols["model m"]["smoke gate (first 5 min)"].startswith("ABORT"))
        self.assertEqual(cols["bot"]["  not filed: capped"], "-")  # an older run: no number, not a zero


class ReplayTests(unittest.TestCase):
    """Item 6: the offline replay reads a run log the way the live driver screens reports."""

    def test_a_replay_judges_each_report_on_the_views_before_it(self):
        quiet = text(view_lines())
        landed = text(view_lines(events="tick 5300: landed at 208 px/s"))
        rows = [
            {"line": "walk left 30", "source": "model", "view": quiet, "t": 1.0},
            {"line": "wait 30", "source": "model", "view": landed, "t": 2.0},
            {"line": "report landed at 208 px/s", "source": "model", "view": quiet, "t": 30.0},
            {"line": "report can't board ship", "source": "model", "view": quiet, "t": 60.0},
            {"line": "wait 30", "source": "model", "skipped_report": "report board fails", "view": quiet, "t": 65.0},
            {"line": "reset", "source": "schedule", "view": quiet, "t": 70.0},
        ]
        results, smoke = replay_evidence.replay(rows, evidence.ReportGate())
        self.assertEqual([r["now"] for r in results], ["filed", "unsupported", "unsupported"])
        self.assertEqual(results[2]["then"], "skipped (20 s gap)")
        self.assertEqual(smoke["reports"], 3)
        first = replay_evidence.replay(rows, evidence.ReportGate(), first=1)[0]
        self.assertEqual(len(first), 1)


def fake_run():
    """Just what `dumby.screen` touches of a Run: its counters."""
    keys = ("not_offered", "reports_pressed", "reports_skipped_gap", "reports_unsupported", "reports_empty",
            "reports_repeat", "reports_capped")
    return types.SimpleNamespace(c={k: 0 for k in keys}, outcomes={})


if __name__ == "__main__":
    unittest.main()
