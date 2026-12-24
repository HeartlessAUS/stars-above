"""Tests for Dumby's Python side (stdlib unittest, no game window needed).

    python -m unittest discover -s bench/dumby -p "test_*.py" -v
"""

import random
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import bot  # noqa: E402
import clean  # noqa: E402
import game  # noqa: E402
import menu  # noqa: E402
import model  # noqa: E402

VIEW = [
    "ok walk | held 60 ticks",
    "tick 5321 | scenario harbour | resets 2 | 88 s",
    "you: x -120 y -8 | on the ground | swimming: no | riding: no | aboard: ship 1 | can board: ship 1",
    "speed: vx 3 vy -2 px/s | inside rock: no | inside a piece: no",
    "water within 64 px: about 1234 px; its top from y -10 to y -6 (spread 4 px)",
    "near: ship 1 dx -210 dy +8 tilt 2° | piece 7 dx +40 dy +60 tilt -12°",
    "last events: tick 5300: landed at 52 px/s",
    "last suspicious: none",
]


class MenuTests(unittest.TestCase):
    def test_the_shared_cases(self):
        """The same cases the game's Rust parser is tested on (menu_cases.txt)."""
        n = 0
        for case in (HERE / "menu_cases.txt").read_text(encoding="utf-8").splitlines():
            if case.startswith("#") or not case.strip():
                continue
            want, line = case.split(" ", 1)
            got = menu.check(line, allow_driver=True)
            self.assertEqual(got is None, want == "ok", f"{line!r}: {got}")
            n += 1
        self.assertGreaterEqual(n, 40)

    def test_the_model_cannot_send_driver_lines(self):
        for line in ("view", "quit", "label x"):
            self.assertIsNotNone(menu.check(line))

    def test_more_than_one_line_is_refused(self):
        self.assertIsNotNone(menu.check("wait 30\nreset"))
        self.assertIsNotNone(menu.check("wait ٣٠"))

    def test_every_menu_verb_appears_in_the_models_menu(self):
        for v in menu.MODEL_VERBS:
            self.assertIn(v, menu.MODEL_MENU)


class ViewTests(unittest.TestCase):
    def test_parse_view(self):
        v = game.parse_view(VIEW)
        self.assertTrue(v["ok"])
        self.assertEqual((v["x"], v["y"]), (-120.0, -8.0))
        self.assertTrue(v["aboard"] and v["can_board"] and not v["riding"])
        self.assertEqual(v["water_spread"], 4)
        self.assertEqual(v["near"][0], ("ship", 1, -210.0, 8.0, 2.0))
        self.assertEqual(v["suspicious"], "")


class BotTests(unittest.TestCase):
    def test_every_random_line_is_on_the_menu(self):
        b = bot.Bot(dict(bot.DEFAULT_WEIGHTS), random.Random(1))
        for riding in (False, True):
            v = game.parse_view(VIEW)
            v["riding"] = riding
            for _ in range(500):
                line = b.random_line(v)
                self.assertIsNone(menu.check(line), line)

    def test_rules_press_report(self):
        v = game.parse_view(VIEW)
        self.assertIsNone(bot.odd_reason(v, v, "wait 30"))
        fast = dict(v, vy=4000.0)
        self.assertIn("fast", bot.odd_reason(fast, v, "wait 30"))
        det = dict(v, suspicious="tick 9: stuck inside the ground")
        self.assertIn("detector", bot.odd_reason(det, v, "wait 30"))
        far = dict(v, x=v["x"] + 900)
        self.assertIn("jumped", bot.odd_reason(far, v, "jump 10"))
        self.assertIsNone(bot.odd_reason(far, v, "walk_to 780"))

    def test_focus_weights(self):
        text = (HERE / "focus" / "harbour.md").read_text(encoding="utf-8")
        w = bot.read_weights(text)
        self.assertEqual(w["walk"], 6.0)
        self.assertTrue(set(w) <= set(menu.MODEL_VERBS))


class ModelTests(unittest.TestCase):
    def test_answers_are_taken_strictly(self):
        self.assertEqual(model.clean_answer("<think>hmm</think>\n jump 10 \n"), "jump 10")
        self.assertIsNotNone(menu.check(model.clean_answer("jump 10\nbecause it's fun")))
        self.assertIsNotNone(menu.check(model.clean_answer("`jump 10`")))


class CleanTests(unittest.TestCase):
    def write(self, night, name, source, trigger, x, words, label):
        f = night / name
        f.mkdir()
        (f / "report.md").write_text(
            f"---\nid: x\nsource: {source}\ntrigger: {trigger}\nscenario: harbour\ntick: 5\n---\n\n# t\n\n"
            f"## What happened\n{words}\n\n## Where and when\n- player: x {x}, y 600.0, vx 0\n"
            f"- dumby: {label} (night folder 1.0 MB)\n", encoding="utf-8")

    def test_groups_repeats_and_credits_drivers(self):
        with tempfile.TemporaryDirectory() as d:
            night = Path(d)
            self.write(night, "a-f9", "f9", "", 1000.0, "[dumby bot] moving very fast (vx 3000)", "bot")
            self.write(night, "b-f9", "f9", "", 1010.0, "[dumby bot] moving very fast (vx 2500)", "bot")
            self.write(night, "c-auto", "auto", "inside_solid", 1000.0, "stuck", "model qwen3:8b")
            self.write(night, "d-auto", "auto", "inside_solid", 5000.0, "stuck", "bot")
            r = clean.clean(night)
            self.assertEqual(r["reports"], 4)
            self.assertEqual(len(r["groups"]), 3)
            top = r["groups"][0]
            self.assertEqual((top["detector"], top["count"], top["keep"]), ("pressed", 2, "a-f9"))
            self.assertEqual(top["what"], "moving very fast vx")


class GravityTests(unittest.TestCase):
    """Gravity everywhere S3 (G-0049): focus gravity, the window flag, the view's gravity, the night table's label."""

    def test_the_gravity_focuses_name_their_gravity(self):
        import dumby

        self.assertEqual(dumby.read_focus("harbour")[1:], ("harbour", None))
        self.assertEqual(dumby.read_focus("harbour-moon")[1:], ("harbour", 0.16))
        self.assertEqual(dumby.read_focus("harbour-heavy")[1:], ("harbour", 2.5))
        # The variants keep the harbour's bot weights (every verb on the menu).
        for name in ("harbour-moon", "harbour-heavy"):
            weights = bot.read_weights(dumby.read_focus(name)[0])
            self.assertTrue(set(weights) <= set(bot.DEFAULT_WEIGHTS), name)

    def test_labels_and_gravity_words(self):
        import dumby

        self.assertEqual(game.gravity_text(0.16), "0.16 g")
        self.assertEqual(game.gravity_text(2.5), "2.5 g")
        self.assertEqual(game.gravity_text(1.0), "1 g")
        self.assertEqual(dumby.run_label("bot", "x", None), "bot")
        self.assertEqual(dumby.run_label("bot", "x", 0.16), "bot at 0.16 g")
        self.assertEqual(dumby.run_label("model", "qwen3:8b", 2.5), "model qwen3:8b at 2.5 g")

    def test_the_view_says_the_gravity(self):
        lines = list(VIEW)
        lines[1] = "tick 5321 | scenario harbour | gravity 0.16 g (Moon) | resets 2 | 88 s"
        v = game.parse_view(lines)
        self.assertEqual((v["tick"], v["scenario"], v["gravity"]), (5321, "harbour", "0.16 g (Moon)"))
        self.assertNotIn("gravity", game.parse_view(VIEW))  # an older window's view: no gravity, nothing breaks

    def test_the_night_table_labels_each_runs_gravity(self):
        import night_table

        runs = [
            {"label": "bot", "mode": "bot", "minutes": 5.0, "actions": 300},
            {"label": "bot at 0.16 g", "mode": "bot", "minutes": 5.0, "actions": 290, "gravity": "0.16 g"},
        ]
        cols = night_table.columns(runs, {"groups": []})
        self.assertEqual(list(cols), ["bot", "bot at 0.16 g"])
        self.assertEqual(cols["bot"]["gravity"], "scenario's")
        self.assertEqual(cols["bot at 0.16 g"]["gravity"], "0.16 g")
        self.assertIn("| gravity | scenario's | 0.16 g |", night_table.table(cols))


class WaterRuleTests(unittest.TestCase):
    """Fix run 14 (I-0167): the bot's "water top uneven" rule follows gravity. A Moon bot run pressed report 8 of 9
    times on normal Moon splash plumes (51-111 px spread): splash drops fly higher and hang longer on light worlds."""

    def view_at(self, gravity_words, spread):
        lines = list(VIEW)
        if gravity_words:
            lines[1] = f"tick 5321 | scenario harbour | gravity {gravity_words} | resets 2 | 88 s"
        lines[4] = f"water within 64 px: about 1234 px; its top from y -10 to y {spread - 10} (spread {spread} px)"
        # Stage 1b: the landing 321 ticks back, not 21: a landing in the last 2 s now excuses uneven water (a splash).
        lines[6] = "last events: tick 5000: landed at 52 px/s"
        return game.parse_view(lines)

    def test_the_view_gravity_reads_as_a_number(self):
        self.assertEqual(bot.view_gravity(self.view_at("0.16 g (Moon)", 4)), 0.16)
        self.assertEqual(bot.view_gravity(self.view_at("2.5 g", 4)), 2.5)
        self.assertEqual(bot.view_gravity(self.view_at("1 g (Earth)", 4)), 1.0)
        self.assertEqual(bot.view_gravity(game.parse_view(VIEW)), 1.0)  # an older window: no gravity line = 1 g
        self.assertEqual(bot.view_gravity({"gravity": "nonsense"}), 1.0)
        self.assertEqual(bot.view_gravity({"gravity": "0 g"}), 1.0)  # no gravity: never divide by zero

    def test_the_allowance_grows_on_light_worlds_only(self):
        self.assertEqual(bot.water_allowance_px(1.0), 48)
        self.assertEqual(bot.water_allowance_px(0.16), 120)  # 48 / sqrt(0.16) = 48 / 0.4
        self.assertEqual(bot.water_allowance_px(0.25), 96)
        self.assertEqual(bot.water_allowance_px(2.5), 48)  # never stricter than Earth's
        self.assertEqual(bot.water_allowance_px(0.16, follows=False), 48)  # the old fixed rule
        self.assertEqual(bot.water_allowance_px(0.16, base_px=40), 100)

    def test_moon_plumes_are_not_reported_but_earth_ones_are(self):
        last = game.parse_view(VIEW)
        for spread in (51, 80, 111):  # the Moon night's presses (field note #89)
            self.assertIsNone(bot.odd_reason(self.view_at("0.16 g (Moon)", spread), last, "wait 30"), spread)
            self.assertIn("uneven", bot.odd_reason(self.view_at("1 g (Earth)", spread), last, "wait 30"))
        # A real tower on the Moon still counts, and the old fixed rule is one switch away.
        moon_tower = self.view_at("0.16 g (Moon)", 130)
        self.assertIn("uneven by 130 px", bot.odd_reason(moon_tower, last, "wait 30"))
        self.assertIn("uneven", bot.odd_reason(self.view_at("0.16 g (Moon)", 80), last, "wait 30",
                                               water_follows=False))

    def test_the_bot_carries_its_water_rule(self):
        b = bot.Bot(dict(bot.DEFAULT_WEIGHTS), random.Random(1), report_gap_s=0.0, water_px=48, water_follows=True)
        line, pressed = b.next_line(self.view_at("0.16 g (Moon)", 80), game.parse_view(VIEW), "wait 30")
        self.assertFalse(pressed, line)
        b = bot.Bot(dict(bot.DEFAULT_WEIGHTS), random.Random(1), report_gap_s=0.0, water_px=48, water_follows=False)
        line, pressed = b.next_line(self.view_at("0.16 g (Moon)", 80), game.parse_view(VIEW), "wait 30")
        self.assertTrue(pressed and "uneven" in line, line)


if __name__ == "__main__":
    unittest.main()
