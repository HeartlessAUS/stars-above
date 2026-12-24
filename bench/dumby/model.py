"""Stage 1: a local model through Ollama chooses Dumby's next action from the same menu as the bot.

Strict sandbox (Hearty: "strict rules, no file editing, no code editing"): the model gets no tools, no shell and no
files. It reads the focus notes, the menu and the last few text views, and answers ONE menu line. The driver checks
the line (`menu.check`); anything else is counted as invalid and replaced by `wait 30`. Small context on purpose
(the last ~10 views): a local model with a long history loops and drifts.

Ollama's HTTP API (`POST /api/chat`, stream false) through urllib; any installed tag works (`--model`). Thinking is
switched off (`think: false`) when the model supports it; if Ollama refuses the field, it's dropped once and the run
carries on.
"""

import json
import re
import time
import urllib.error
import urllib.request

import menu

OLLAMA = "http://127.0.0.1:11434"
INVALID_STAND_IN = "wait 30"

SYSTEM = """You are Dumby, a game tester. You play a 2D pixel sandbox game (Stars Above) like a curious, silly human:
walk around, jump, dig, build, swim, walk onto boats, sink them, drop blocks, try odd things in the test area below.
When something in the view looks wrong (you glitched into rock, something flew off, water stands up in a tower, a boat
is in a strange place, you fell through a floor, you can't move), press the big red button: report <a few words>.
A report must quote what you SAW in the view: a number shown there ("landed at 208 px/s"), an event from "last events"
or "last suspicious", or a state that just changed ("swimming: no" after "swimming: yes"). A report without one is
not filed. Never report what you expected to happen; report what the view shows.

Boats: walking onto a boat's deck already puts you aboard (the view says "aboard: ship 1"). That is NOT a problem
and needs no `board`. `board` only takes a ship's seat to fly it, and only works when the view says
"can board: ship N"; when it says "can board: no", board is not offered. To sink a boat use `dig_hull` (it digs the
hull under the water); the boat's line in "near:" shows how much of it is under water and the water in its rooms.

You answer with exactly ONE line from this menu and nothing else (no explanation, no quotes, no numbering):
{menu}

Each turn also says which actions are offered right now; use only those.
Coordinates: dx and dy are pixels from your middle; dy + is BELOW you, dy - is above. The world is made of 8 px
blocks; you are about 10 px wide and 22 px tall. walk_to takes the x the view prints. 60 ticks = 1 second.
If you are stuck or lost, answer: reset

Tonight's test area and notes:
{focus}
"""


def tags(base=OLLAMA, timeout_s=10):
    """The installed model tags (GET /api/tags)."""
    with urllib.request.urlopen(f"{base}/api/tags", timeout=timeout_s) as r:
        data = json.load(r)
    return [m.get("name", "") for m in data.get("models", [])]


def clean_answer(text):
    """The model's answer with any <think>…</think> block removed and outer whitespace trimmed. Nothing else is
    forgiven: extra lines, quotes or words make the line invalid."""
    text = re.sub(r"<think>.*?</think>", "", text or "", flags=re.S)
    return text.strip()


class Model:
    """One model's conversation: the system prompt plus the last `keep` turns."""

    def __init__(self, tag, focus_text, base=OLLAMA, keep=10, temperature=0.8, max_ticks=menu.DEFAULT_MAX_TICKS):
        self.tag = tag
        self.base = base
        self.keep = keep
        self.temperature = temperature
        self.max_ticks = max_ticks
        self.system = SYSTEM.format(menu=menu.MODEL_MENU, focus=focus_text.strip())
        self.turns = []  # (user, assistant) pairs
        self.think_field = True

    def next_line(self, view_text, last_line, last_head, offered=None):
        """Ask for the next line. Returns (line to send, raw answer, valid, reason, seconds). `offered`: the verbs
        offered right now (stage 1b: `menu.offered_verbs`); None = the whole menu."""
        user = f"Your last action: {last_line} -> {last_head}\nWhat you see now:\n{view_text}\n"
        if offered is not None:
            hidden = [v for v in menu.MODEL_VERBS if v not in offered]
            user += "Offered now: " + ", ".join(offered)
            user += f" (not now: {', '.join(hidden)})\n" if hidden else "\n"
        user += "Your one line:"
        messages = [{"role": "system", "content": self.system}]
        for u, a in self.turns[-self.keep:]:
            messages += [{"role": "user", "content": u}, {"role": "assistant", "content": a}]
        messages.append({"role": "user", "content": user})
        started = time.time()
        raw = self._chat(messages)
        seconds = time.time() - started
        answer = clean_answer(raw)
        reason = menu.check(answer, self.max_ticks)
        line = answer if reason is None else INVALID_STAND_IN
        # The history keeps what the model said (so it can learn from the refusal it sees next).
        self.turns.append((user, answer if answer else "(nothing)"))
        if reason is not None:
            self.turns[-1] = (user, f"{answer}\n[refused: {reason}; did '{INVALID_STAND_IN}' instead]")
        return line, raw, reason is None, reason, seconds

    def _chat(self, messages):
        body = {
            "model": self.tag,
            "messages": messages,
            "stream": False,
            "keep_alive": "15m",
            "options": {"temperature": self.temperature, "num_predict": 48, "num_ctx": 8192},
        }
        if self.think_field:
            body["think"] = False
        try:
            return self._post(body)
        except urllib.error.HTTPError as e:
            detail = e.read().decode("utf-8", errors="replace")
            if self.think_field and "think" in detail.lower():
                self.think_field = False  # this model has no thinking switch: ask without it
                body.pop("think", None)
                return self._post(body)
            raise RuntimeError(f"Ollama said {e.code}: {detail[:200]}")

    def _post(self, body):
        req = urllib.request.Request(
            f"{self.base}/api/chat",
            data=json.dumps(body).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req, timeout=300) as r:
            data = json.load(r)
        return (data.get("message") or {}).get("content", "")
