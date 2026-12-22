"""Dumby's action menu, the Python side: the same strict grammar as the game's
`apps/mq_client/src/dumby/command.rs`.

The driver checks every line here BEFORE it reaches the game, so a model's bad answer is caught, counted and
replaced (by `wait 30`) without the game ever seeing it. The game checks again (it trusts nothing that comes over
its channel). `test_menu.py` keeps the two grammars in step: every line it accepts or refuses here, the Rust tests
accept or refuse too.

Only the menu lines in MODEL_MENU can come from the bot or the model. `view`, `label` and `quit` are for the driver
itself.
"""

MAX_OFFSET_PX = 256
MAX_WALK_TO_PX = 100_000
MAX_WORDS = 200
DEFAULT_MAX_TICKS = 600
MATERIALS = ("dirt", "stone", "sand", "gravel", "water")

# The menu as the model reads it (one line per action). Coordinates: px from your middle, y DOWN (+ = below you);
# walk_to's x is the x the view prints (px from the scenario's start). 60 ticks = 1 second.
MODEL_MENU = """\
walk_to <x>                      walk until your x is <x> (the x the view prints), or blocked
walk left|right <ticks>          hold left or right
jump [ticks]                     hold jump (longer = higher)
dig_at <dx> <dy> [ticks]         dig at dx,dy px from your middle (dy + = below you)
place_at <dx> <dy> [material]    place a block there (dirt, stone, sand, gravel, water)
mine_back_at <dx> <dy> [ticks]   mine the back wall there
swim up|down <ticks>             in water: hold jump to swim up, or let go to sink
board                            press E next to a ship's seat (get in)
leave                            press E while riding (get out)
thrust <ticks>                   riding: hold the thruster
tilt left|right <ticks>          riding: tilt the ship
drop_block <dx> [material]       put a block 40 px above you in the air: it falls
wait <ticks>                     do nothing
reset                            load the test area again, fresh (if stuck or lost)
report <a few words>             the big red button: something looks wrong"""

MODEL_VERBS = (
    "walk_to", "walk", "jump", "dig_at", "place_at", "mine_back_at", "swim", "board", "leave", "thrust",
    "tilt", "drop_block", "wait", "reset", "report",
)
DRIVER_VERBS = ("view", "label", "quit")


def _int(word, low, high, what="number"):
    # WHY the digit check: Python's int() also reads other scripts' digits ("٣"); the game's Rust parser doesn't.
    body = word[1:] if word[:1] in "+-" else word
    if not body or not all("0" <= c <= "9" for c in body):
        raise ValueError(f"'{word}' isn't a whole {what}")
    n = int(word, 10)
    if not low <= n <= high:
        raise ValueError(f"{n} is out of range ({low} to {high})")
    return n


def _offset(word):
    return _int(word, -MAX_OFFSET_PX, MAX_OFFSET_PX)


def _ticks(word, max_ticks):
    return _int(word, 1, max_ticks, "number of ticks")


def _side(word):
    if word not in ("left", "right"):
        raise ValueError(f"'{word}' isn't left or right")


def _material(word):
    if word not in MATERIALS:
        raise ValueError(f"'{word}' isn't one of {', '.join(MATERIALS)}")


def check(line, max_ticks=DEFAULT_MAX_TICKS, allow_driver=False):
    """Check one line. Returns None when it's a valid menu line, else the reason (a short sentence).

    `allow_driver`: also accept `view`, `label …` and `quit` (the driver's own lines; never the model's)."""
    if not isinstance(line, str) or not line.strip():
        return "empty line"
    if any(ord(c) < 32 or ord(c) == 127 for c in line):
        return "control characters (or more than one line) aren't allowed"
    line = line.strip()
    verb, _, rest = line.partition(" ")
    if verb in DRIVER_VERBS and not allow_driver:
        return f"'{verb}' isn't on the menu"
    args = rest.split()
    try:
        if verb == "report":
            if len(rest.strip().strip('"').strip()) > MAX_WORDS:
                return f"report words are too long (at most {MAX_WORDS} characters)"
            return None
        if verb == "label":
            return None if 1 <= len(rest.strip()) <= 80 else "label needs 1 to 80 characters"
        shapes = {
            "walk_to": (1, 1), "walk": (2, 2), "jump": (0, 1), "dig_at": (2, 3), "place_at": (2, 3),
            "mine_back_at": (2, 3), "swim": (2, 2), "board": (0, 0), "leave": (0, 0), "thrust": (1, 1),
            "tilt": (2, 2), "drop_block": (1, 2), "wait": (1, 1), "reset": (0, 0), "view": (0, 0), "quit": (0, 0),
        }
        if verb not in shapes:
            return f"unknown action '{verb}'"
        low, high = shapes[verb]
        if not low <= len(args) <= high:
            return f"{verb}: wrong numbers or words"
        if verb == "walk_to":
            _int(args[0], -MAX_WALK_TO_PX, MAX_WALK_TO_PX)
        elif verb in ("walk", "tilt"):
            _side(args[0])
            _ticks(args[1], max_ticks)
        elif verb in ("jump",) and args:
            _ticks(args[0], max_ticks)
        elif verb in ("dig_at", "mine_back_at"):
            _offset(args[0])
            _offset(args[1])
            if len(args) == 3:
                _ticks(args[2], max_ticks)
        elif verb == "place_at":
            _offset(args[0])
            _offset(args[1])
            if len(args) == 3:
                _material(args[2])
        elif verb == "swim":
            if args[0] not in ("up", "down"):
                return f"swim goes 'up' or 'down', not '{args[0]}'"
            _ticks(args[1], max_ticks)
        elif verb in ("thrust", "wait"):
            _ticks(args[0], max_ticks)
        elif verb == "drop_block":
            _offset(args[0])
            if len(args) == 2:
                _material(args[1])
    except ValueError as e:
        return str(e)
    return None


def verb_of(line):
    """The first word of a line ('' for nothing)."""
    return line.strip().split(" ", 1)[0] if line and line.strip() else ""
