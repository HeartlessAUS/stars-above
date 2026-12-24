"""Stage 1b: the evidence rule, the repeat rule and the cap for Dumby's report presses (no AI, Python stdlib only).

WHY: the first model night (qwen3.8:27b, 22-23 Dec) filed 44 reports and nearly all were false: "can't board ship"
while the view said it was already aboard, "boat not sinking" after digging its own deck, "report" with no words.
A person testing writes what they SAW. So a model's report is only filed (the real F9 press) when its words quote a
fact from the view it just read or the one before:

    report words ──► empty? ─────────────────────────────► not filed: "empty"
                 └─► quotes a fact from the last two views? ─ no ──► not filed: "unsupported" (logged, counted)
                       │ a number shown there (10 or more, or with a decimal point: "landed at 208 px/s")
                       │ a named event from "last events" / "last suspicious" (its first two words: "slow tick")
                       │ a state word that CHANGED between the two views ("swimming" yes -> no, a ship's tilt, the
                       │   water in its rooms)
                       ▼ yes
                     the same words (numbers dropped) filed in the last `repeat_minutes`? ── yes ──► "repeat"
                     less than `gap_s` after the last filed press? ── yes ──► "gap" (the old 20 s rule)
                     `cap` reports filed in the last `cap_minutes` already? ── yes ──► "capped"
                     otherwise ──► "filed"

Everything not filed is still written into the run log with its outcome and reason, and the night table counts it.
The rule is mechanical on purpose: it can't tell a real bug from a dull fact ("landed at 208 px/s" passes), but it
stops presses that point at nothing, which were most of the first night's.
"""

import re

import game

# A number in the report counts when it's at least this big (or has a decimal point): "ship 1", "0" and "2" are in
# almost every view, so they prove nothing.
MIN_NUMBER = 10
# Words too common to name an event.
STOP = {"with", "into", "from", "that", "this", "than", "more", "were", "left", "rest", "your", "after", "about",
        "over", "then", "them", "they", "have", "been", "still", "only", "some"}
# Words too common to name an event on their own (an event called just "water" proves nothing about "water falls").
GENERIC = {"water", "ship", "ships", "piece", "pieces", "block", "boat", "world", "player", "ground"}
# State fields of the view: when one CHANGED between the two views, these words in a report quote it.
STATE_WORDS = {
    "footing": ("ground", "air", "fall", "land", "float"),
    "swimming": ("swim",),
    "riding": ("rid", "seat"),
    "aboard": ("aboard",),
    "can_board": ("board",),
    "inside_rock": ("rock",),
    "inside_piece": ("piece", "inside"),
}
# A ship's numbers in the `near:` line: how much must change for it to count, and the words that quote it.
TILT_DEG = 10
UNDER_PCT = 10
ROOM_WATER_PX = 8
TILT_WORDS = ("tilt", "tip", "spin", "flip", "upside", "roll", "turn", "capsiz")
SINK_WORDS = ("sink", "sank", "sunk", "under", "flood", "float")
FLOOD_WORDS = ("flood", "water", "sink", "leak", "fill")


def words_of(text):
    """Lower-case words (letters and apostrophes) of `text`."""
    return re.findall(r"[a-z']+", (text or "").lower())


def has_word(tokens, stems):
    """Does any token start with any of `stems`? ("ticks" matches "tick", "swimming" matches "swim".)"""
    return any(t.startswith(s) for t in tokens for s in stems)


def numbers_of(text):
    """The numbers in `text` that count as a quotable fact, without their sign ("-12.5" -> "12.5", "+149" -> "149")."""
    out = set()
    for n in re.findall(r"\d+(?:\.\d+)?", text or ""):
        if "." in n or int(n) >= MIN_NUMBER:
            out.add(n.rstrip("0").rstrip(".") if "." in n else str(int(n)))
    return out


def events_of(view_text):
    """The events on the view's `last events:` and `last suspicious:` lines, as plain texts without "tick N: ".
    WHY a regex, not a split on " / ": an event's own text holds " / " ("frame ms p1 6.0 / p50 6.9")."""
    out = []
    for name in ("last events", "last suspicious"):
        m = re.search(rf"^{name}: (.*)$", view_text or "", re.M)
        if m and m.group(1) != "none":
            out += [e.strip() for e in re.findall(r"tick \d+: (.*?)(?= / tick \d+: |$)", m.group(1))]
    return out


def event_key(event):
    """An event's name: its first two telling words ("slow tick: 23 ms (server…" -> ("slow", "tick")), or one word
    of 5+ letters when it has only one ("landed at 208 px/s" -> ("landed",)). None: nothing telling to quote."""
    head = re.split(r"[(]", re.sub(r"\d+(\.\d+)?", " ", event), maxsplit=1)[0]
    telling = [w for w in words_of(head) if len(w) >= 4 and w not in STOP]
    if len(telling) >= 2:
        return tuple(telling[:2])
    # One word only names an event when it isn't a word half the views hold anyway ("into the water": "water").
    if telling and len(telling[0]) >= 5 and telling[0] not in GENERIC:
        return (telling[0],)
    return None


def ship_numbers(view):
    """{ship id: (tilt, under %, rooms' water px)} from a parsed view (None for what the view doesn't say)."""
    out = {}
    for kind, i, _dx, _dy, tilt in view.get("near") or []:
        if kind == "ship":
            under, water = (view.get("wet") or {}).get(i, (None, None))
            out[i] = (tilt, under, water)
    return out


def changed_states(now, before):
    """The words a report may use because the view's state changed between `before` and `now` (parsed views)."""
    stems = []
    for field, words in STATE_WORDS.items():
        if field in now and field in before and now[field] != before[field]:
            stems += words
    was = ship_numbers(before)
    for i, (tilt, under, water) in ship_numbers(now).items():
        if i not in was:
            continue
        t0, u0, w0 = was[i]
        if abs(tilt - t0) >= TILT_DEG:
            stems += TILT_WORDS
        if under is not None and u0 is not None and abs(under - u0) >= UNDER_PCT:
            stems += SINK_WORDS
        if water is not None and w0 is not None and abs(water - w0) >= ROOM_WATER_PX:
            stems += FLOOD_WORDS
    return stems


def support(words, now_text, before_text=""):
    """Why the report `words` are supported by the view `now_text` (and the one before), or None if they aren't.
    The answer is a short phrase for the run log ("number 208", "event 'slow tick'", "state changed: swim")."""
    tokens = words_of(words)
    seen = numbers_of(now_text) | numbers_of(before_text)
    quoted = sorted(numbers_of(words) & seen)
    if quoted:
        return f"number {quoted[0]}"
    for event in events_of(now_text) + events_of(before_text):
        key = event_key(event)
        if key and all(has_word(tokens, (k[:5] if len(k) > 5 else k,)) for k in key):
            return f"event '{' '.join(key)}'"
    if before_text:
        now = game.parse_view(["view"] + now_text.splitlines())
        before = game.parse_view(["view"] + before_text.splitlines())
        stems = changed_states(now, before)
        hit = [s for s in stems if has_word(tokens, (s,))]
        if hit:
            return f"state changed: {hit[0]}"
    return None


def repeat_key(words):
    """Report words made comparable for the repeat rule: lower case, numbers dropped, punctuation gone."""
    w = re.sub(r"\d+(\.\d+)?", "#", (words or "").lower())
    return " ".join(re.findall(r"[a-z#']+", w))


class ReportGate:
    """Decides, press by press, whether a report is filed. Settings (dumby.py options):
    `evidence` (the evidence rule on), `cap` filed reports per `cap_minutes` (0 = no cap), `repeat_minutes` (0 = no
    repeat rule), `gap_s` (the least time between two filed presses)."""

    def __init__(self, evidence=True, cap=6, cap_minutes=10.0, repeat_minutes=10.0, gap_s=20.0):
        self.evidence = evidence
        self.cap = cap
        self.cap_s = cap_minutes * 60
        self.repeat_s = repeat_minutes * 60
        self.gap_s = gap_s
        self.filed = []  # (time, repeat key)

    def decide(self, words, now_text, before_text, t):
        """("filed" | "empty" | "unsupported" | "repeat" | "gap" | "capped", why). `t` = seconds (any clock)."""
        words = (words or "").strip().strip('"').strip()
        if not words:
            return "empty", "a report with no words"
        why = "evidence rule off"
        if self.evidence:
            why = support(words, now_text, before_text)
            if why is None:
                return "unsupported", "no number, event or changed state from the view in its words"
        key = repeat_key(words)
        if self.repeat_s > 0:
            for at, k in reversed(self.filed):
                if k == key and t - at < self.repeat_s:
                    return "repeat", f"the same words were filed {(t - at) / 60:.1f} min ago"
        if self.filed and t - self.filed[-1][0] < self.gap_s:
            return "gap", f"less than {self.gap_s:.0f} s after the last filed report"
        if self.cap > 0:
            recent = [at for at, _ in self.filed if t - at < self.cap_s]
            if len(recent) >= self.cap:
                return "capped", f"{len(recent)} reports filed in the last {self.cap_s / 60:.0f} min already"
        self.filed.append((t, key))
        return "filed", why


# What the model is told when its press wasn't filed (the next turn's "Your last action" line).
TOLD = {
    "empty": "not filed: a report needs a few words saying what you saw",
    "unsupported": ("not filed (unsupported): a report must quote something from the view: a number shown there, an "
                    "event from 'last events' or 'last suspicious', or a state that just changed; nothing was pressed"),
    "repeat": "not filed (repeat): you already reported that; it is counted once; try something else",
    "capped": "not filed (cap): enough reports for now; keep playing and look for something new",
}
