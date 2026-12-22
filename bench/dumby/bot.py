"""Stage 0: the bot. Random actions from the same menu the model gets, weighted towards tonight's focus, and a few
simple rules that press the report button. No AI at all: it's the baseline the model must beat (Hearty's question
"do we get any reliable results to make this worth doing?" is answered by comparing the two on the same night).

    view ──► odd_reason(view)? ──yes──► "report <reason>"   (at most one press per `report_gap_s`)
                               └─no──► a random verb (focus weights; ship verbs only when they make sense)
                                       ──► random numbers in sensible ranges ──► one menu line
"""

import random
import re
import time

# Default weights when the focus notes don't list any.
DEFAULT_WEIGHTS = {
    "walk": 6, "walk_to": 4, "jump": 4, "dig_at": 4, "place_at": 2, "mine_back_at": 1, "swim": 3,
    "board": 2, "leave": 1, "thrust": 2, "tilt": 2, "drop_block": 2, "wait": 2, "reset": 0.3,
}

# The bot's "something looks wrong" rules (thresholds).
FAST_PX_S = 1500.0
JUMP_PX = 400.0
WATER_SPREAD_PX = 48


def read_weights(focus_text):
    """The `## Bot weights` section of a focus file: lines like `- walk 6` (verb, weight)."""
    weights = {}
    section = re.search(r"^## Bot weights\s*$(.*?)(?=^## |\Z)", focus_text, re.M | re.S)
    if not section:
        return dict(DEFAULT_WEIGHTS)
    for verb, w in re.findall(r"^\s*[-*]\s*([a-z_]+)\s+([0-9.]+)\s*$", section.group(1), re.M):
        weights[verb] = float(w)
    return weights or dict(DEFAULT_WEIGHTS)


def odd_reason(view, last_view, last_line):
    """The bot's simple rules: a reason to press report, or None."""
    if view.get("suspicious") and view.get("suspicious") != (last_view or {}).get("suspicious"):
        return "detector: " + view["suspicious"][:150]
    riding = view.get("riding")
    if view.get("inside_rock") and not riding:
        return "I'm inside rock"
    if view.get("inside_piece") and not riding:
        return "I'm inside a piece"
    if not riding and max(abs(view.get("vx", 0)), abs(view.get("vy", 0))) > FAST_PX_S:
        return f"moving very fast (vx {view.get('vx', 0):.0f}, vy {view.get('vy', 0):.0f} px/s)"
    if last_view and "x" in view and "x" in last_view and not riding and not last_view.get("riding"):
        moved = abs(view["x"] - last_view["x"]) + abs(view["y"] - last_view["y"])
        short = last_line.split()[0] not in ("walk_to", "reset") and _ticks_of(last_line) <= 60
        if moved > JUMP_PX and short:
            return f"I jumped {moved:.0f} px in one short action ({last_line})"
    if view.get("water_spread", 0) > WATER_SPREAD_PX:
        return f"the water's top is uneven by {view['water_spread']} px near me"
    return None


def _ticks_of(line):
    nums = [int(n) for n in re.findall(r"\b\d+\b", line)]
    return nums[-1] if nums else 0


class Bot:
    """The random tester. `rng` is a seeded random.Random, so a night can be played again."""

    def __init__(self, weights, rng, report_gap_s=20.0):
        self.weights = weights
        self.rng = rng
        self.report_gap_s = report_gap_s
        self.last_report = -1e9

    def next_line(self, view, last_view, last_line):
        """The next menu line (and whether it's a rule's report press)."""
        reason = odd_reason(view, last_view, last_line)
        now = time.time()
        if reason and now - self.last_report >= self.report_gap_s:
            self.last_report = now
            return "report " + reason, True
        return self.random_line(view), False

    def random_line(self, view):
        w = dict(self.weights)
        riding = view.get("riding", False)
        # Ship verbs only when they make sense (a person doesn't press thrust on foot for long).
        if riding:
            w["board"] = 0
            w["thrust"] = w.get("thrust", 0) * 3
            w["tilt"] = w.get("tilt", 0) * 3
            w["leave"] = w.get("leave", 0) * 2
        else:
            w["leave"] = w["thrust"] = w["tilt"] = 0
            if view.get("can_board"):
                w["board"] = w.get("board", 0) * 4
            else:
                w["board"] = 0
        w["report"] = 0  # the bot only reports by its rules
        verbs = [v for v, x in w.items() if x > 0]
        verb = self.rng.choices(verbs, weights=[w[v] for v in verbs])[0]
        return self.args_for(verb, view)

    def args_for(self, verb, view):
        r = self.rng
        side = lambda: r.choice(("left", "right"))  # noqa: E731
        mat = lambda: r.choice(("dirt", "stone", "sand", "gravel", "water"))  # noqa: E731
        if verb == "walk":
            return f"walk {side()} {r.randint(10, 120)}"
        if verb == "walk_to":
            near = view.get("near") or []
            if near and r.random() < 0.6 and "x" in view:
                k, i, dx, dy, t = r.choice(near)
                return f"walk_to {int(view['x'] + dx)}"
            return f"walk_to {int(view.get('x', 0) + r.randint(-300, 300))}"
        if verb == "jump":
            return f"jump {r.randint(5, 40)}"
        if verb == "dig_at":
            return f"dig_at {r.randint(-24, 24)} {r.randint(-24, 32)} {r.randint(10, 90)}"
        if verb == "place_at":
            return f"place_at {r.randint(-24, 24)} {r.randint(-24, 24)} {mat()}"
        if verb == "mine_back_at":
            return f"mine_back_at {r.randint(-24, 24)} {r.randint(-24, 24)} {r.randint(10, 60)}"
        if verb == "swim":
            return f"swim {r.choice(('up', 'up', 'down'))} {r.randint(10, 90)}"
        if verb == "thrust":
            return f"thrust {r.randint(10, 60)}"
        if verb == "tilt":
            return f"tilt {side()} {r.randint(5, 30)}"
        if verb == "drop_block":
            return f"drop_block {r.randint(-32, 32)} {mat()}"
        if verb == "wait":
            return f"wait {r.randint(10, 60)}"
        return verb  # board, leave, reset
