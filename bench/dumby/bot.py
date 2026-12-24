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
    "board": 2, "leave": 1, "thrust": 2, "tilt": 2, "drop_block": 2, "wait": 2, "reset": 0.3, "dig_hull": 3,
}

# The bot's "something looks wrong" rules (thresholds).
FAST_PX_S = 1500.0
JUMP_PX = 400.0
# How uneven (px, top to bottom) the water's top near the player may be at 1 g before the bot presses report. Fix run
# 14 (I-0167): on lighter worlds it grows as 1/sqrt(g) (`water_allowance_px`): splash drops fly higher and hang in the
# air longer there, and a Moon bot run pressed report 8 times out of 9 on normal Moon splash plumes (51-111 px).
# dumby.py options: `--water-spread <px>` (this number) and `--water-spread-fixed` (the old rule: 48 px everywhere).
WATER_SPREAD_PX = 48


def view_gravity(view):
    """The gravity (g, 1.0 = Earth) the view's head line names ("0.16 g (Moon)" -> 0.16). A view without one (an
    older window), or a number that isn't above zero, reads as 1 g."""
    m = re.match(r"\s*([0-9]*\.?[0-9]+)", view.get("gravity") or "")
    g = float(m.group(1)) if m else 1.0
    return g if g > 0 else 1.0


def water_allowance_px(gravity_g, base_px=WATER_SPREAD_PX, follows=True):
    """Fix run 14 (I-0167): how uneven the water's top may be at `gravity_g` before the bot reports it: `base_px` at
    1 g, times 1/sqrt(g) on lighter worlds (the Moon, 0.16 g: 48 -> 120 px).
    WHY 1/sqrt(g): a splash drop thrown by a falling block (its speed x sqrt(g)) rises as high as on Earth but hangs
    in the air 1/sqrt(g) times longer, so the bot sees more plumes; one thrown by the player landing from a jump (the
    same speed on every world) rises 1/g times higher. 1/sqrt(g) is the gravity plan's law for "how long gravity-driven
    motion takes", sits between the two, and covers every Moon press measured (51-111 px under 120).
    WHY never stricter than Earth's on heavy worlds: no heavy night has measured what's normal there yet, and a smaller
    allowance could only add false alarms. `follows=False` is the old fixed rule."""
    if not follows or gravity_g >= 1.0:
        return base_px
    return round(base_px / gravity_g ** 0.5)


def read_weights(focus_text):
    """The `## Bot weights` section of a focus file: lines like `- walk 6` (verb, weight)."""
    weights = {}
    section = re.search(r"^## Bot weights\s*$(.*?)(?=^## |\Z)", focus_text, re.M | re.S)
    if not section:
        return dict(DEFAULT_WEIGHTS)
    for verb, w in re.findall(r"^\s*[-*]\s*([a-z_]+)\s+([0-9.]+)\s*$", section.group(1), re.M):
        weights[verb] = float(w)
    return weights or dict(DEFAULT_WEIGHTS)


def odd_reason(view, last_view, last_line, water_px=WATER_SPREAD_PX, water_follows=True, splash_skip=True,
               notes=None):
    """The bot's simple rules: a reason to press report, or None. `water_px` and `water_follows`: the uneven-water
    rule's 1 g allowance and whether it follows the view's gravity (fix run 14, `water_allowance_px`).
    `splash_skip` (stage 1b): the uneven-water rule says nothing while the view shows a splash's cause
    (`water_excuse`), up to `WATER_HARD_FACTOR` times the allowance. `notes`: a list the skip's reason is added to."""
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
    allowed = water_allowance_px(view_gravity(view), water_px, water_follows)
    if view.get("water_spread", 0) > allowed:
        excuse = water_excuse(view, last_view) if splash_skip else None
        if excuse and view["water_spread"] <= allowed * WATER_HARD_FACTOR:
            if notes is not None:
                notes.append(f"water uneven by {view['water_spread']} px, not reported: {excuse}")
            return None
        why = "" if allowed == water_px else f" (over the {allowed} px allowed at {view_gravity(view):g} g)"
        return f"the water's top is uneven by {view['water_spread']} px near me{why}"
    return None


# Stage 1b: the uneven-water rule ignores waves and splashes. The bot's 40-minute run on 22-23 Dec filed mostly "water
# top uneven" reports, nearly all splashes it made itself (landing in the sea, dropped blocks, a boat rocking). What
# the view offers about a splash's cause, and what this uses:
# - its `last events:` line: a landing, going into or out of the water, falling water, pieces breaking off or
#   settling, digging a body, in the last `SPLASH_TICKS` ticks (the view's head says the tick now);
# - its `near:` line, compared with the view before: a ship or piece within `MOVING_NEAR_PX` of the player that moved
#   `MOVING_PX` or more (its place = the player's place + its dx, dy), so a rocking boat or a falling block.
# A spread over `WATER_HARD_FACTOR` times the allowance is still reported whatever the cause (a real tower of water is
# also the game's own "water above the sea" detector, which the bot reports through `last suspicious`).
SPLASH_TICKS = 120  # about 2 s
SPLASH_EVENTS = ("landed at", "into the water", "out of the water", "under falling water", "out from under falling",
                 "pieces broke off", "pieces settled", "digging into", "stopped digging", "dug into", "a dig cut")
MOVING_PX = 6.0
MOVING_NEAR_PX = 128.0
WATER_HARD_FACTOR = 4


def recent_splash(view):
    """The newest splash-making event in the view's last events within `SPLASH_TICKS` of its tick, or None."""
    now = view.get("tick")
    if now is None:
        return None
    for tick, what in reversed(re.findall(r"tick (\d+): (.*?)(?= / tick \d+: |$)", view.get("events") or "")):
        if now - int(tick) <= SPLASH_TICKS and what.startswith(SPLASH_EVENTS):
            return f"'{what[:40]}' {now - int(tick)} ticks ago"
    return None


def moving_body(view, last_view):
    """A ship or piece near the player that moved `MOVING_PX` or more since the view before, as words, or None."""
    if not last_view or "x" not in view or "x" not in last_view:
        return None
    was = {(k, i): (last_view["x"] + dx, last_view["y"] + dy) for k, i, dx, dy, _t in last_view.get("near") or []}
    for k, i, dx, dy, _t in view.get("near") or []:
        if (k, i) in was and (dx * dx + dy * dy) ** 0.5 <= MOVING_NEAR_PX:
            ox, oy = was[(k, i)]
            moved = ((view["x"] + dx - ox) ** 2 + (view["y"] + dy - oy) ** 2) ** 0.5
            if moved >= MOVING_PX:
                return f"{k} {i} moved {moved:.0f} px nearby"
    return None


def water_excuse(view, last_view):
    """Why uneven water near the player is expected right now (a splash or a moving body), or None."""
    return recent_splash(view) or moving_body(view, last_view)


def _ticks_of(line):
    nums = [int(n) for n in re.findall(r"\b\d+\b", line)]
    return nums[-1] if nums else 0


class Bot:
    """The random tester. `rng` is a seeded random.Random, so a night can be played again. `water_px` and
    `water_follows`: the uneven-water rule (fix run 14; dumby.py `--water-spread`, `--water-spread-fixed`)."""

    def __init__(self, weights, rng, report_gap_s=20.0, water_px=WATER_SPREAD_PX, water_follows=True,
                 splash_skip=True):
        self.weights = weights
        self.rng = rng
        self.report_gap_s = report_gap_s
        self.last_report = -1e9
        self.water_px = water_px
        self.water_follows = water_follows
        self.splash_skip = splash_skip  # stage 1b: dumby.py --water-splashes-count turns it off
        self.water_skipped = []  # stage 1b: each uneven-water press the splash rule held back, with its reason

    def next_line(self, view, last_view, last_line):
        """The next menu line (and whether it's a rule's report press)."""
        reason = odd_reason(view, last_view, last_line, self.water_px, self.water_follows, self.splash_skip,
                            self.water_skipped)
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
