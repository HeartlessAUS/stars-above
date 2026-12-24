"""Talking to one Dumby game window: start it, connect, send a menu line, read the reply.

The window (`stars-above-mq --agent --dumby <port> …`) answers every line with a few lines of text ending in a line
`end`: first `ok <verb> | <note>` or `error <reason>`, then the text view (see the game's
`apps/mq_client/src/dumby/view.rs`). This file only does the plumbing and turns the view into a small dict the bot's
rules can read. Python stdlib only.
"""

import datetime as dt
import re
import socket
import subprocess
import time
from pathlib import Path

# Stage 1b: 7810-7819 for nights, 7820-7829 for builders' checks beside a running night (the window allows both).
PORTS = range(7810, 7830)


def launch(project, exe, port, scenario, settings, log_path, gravity=None, night=None):
    """Start the game window (our own process: the driver stops it at the end). Returns the Popen handle.
    `gravity` (g, e.g. 0.16): the window's `--gravity`, which it applies on every world start, resets included.
    `night` ("2026-12-22"): the window's `--dumby-night`, the folder its reports go into (stage 1b: a night that runs
    over midnight keeps one folder)."""
    if port not in PORTS:
        raise ValueError(f"Dumby's port must be 7810-7829, not {port}")
    args = [str(exe), "--agent", "--dumby", str(port), "--scenario", scenario, "--settings", str(settings)]
    if gravity is not None:
        args += ["--gravity", f"{gravity:g}"]
    if night is not None:
        args += ["--dumby-night", night]
    log = open(log_path, "w", encoding="utf-8", errors="replace")
    return subprocess.Popen(args, cwd=str(project), stdout=log, stderr=subprocess.STDOUT)


def gravity_text(g):
    """0.16 -> "0.16 g", 2.5 -> "2.5 g", 1 -> "1 g" (two decimals at most, as the game writes it)."""
    return f"{g:.2f}".rstrip("0").rstrip(".") + " g"


class Window:
    """One connected game window."""

    def __init__(self, port, connect_timeout_s=120.0):
        deadline = time.time() + connect_timeout_s
        last = None
        while time.time() < deadline:
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=5)
                break
            except OSError as e:  # the window is still starting (building the planet takes a few seconds)
                last = e
                time.sleep(0.5)
        else:
            raise ConnectionError(f"no Dumby window on 127.0.0.1:{port} ({last})")
        self.sock.settimeout(None)
        self.buf = b""

    def send(self, line, timeout_s=90.0):
        """Send one line; return the reply's lines (without the closing `end`)."""
        self.sock.settimeout(timeout_s)
        self.sock.sendall(line.strip().encode("utf-8") + b"\n")
        lines = []
        while True:
            while b"\n" not in self.buf:
                chunk = self.sock.recv(4096)
                if not chunk:
                    raise ConnectionError("the game window closed the channel")
                self.buf += chunk
            raw, self.buf = self.buf.split(b"\n", 1)
            text = raw.decode("utf-8", errors="replace").rstrip("\r")
            if text == "end":
                return lines
            lines.append(text)

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


_NUM = r"([+-]?\d+(?:\.\d+)?)"


def parse_view(lines):
    """The reply's text view as a dict (whatever is missing stays out). Keys: ok, head, tick, scenario, gravity
    (the game's words, e.g. "0.16 g (Moon)"), x, y, footing, swimming, riding, aboard, can_board, vx, vy,
    inside_rock, inside_piece, water_spread, near (list of (kind, id, dx, dy, tilt)), wet ({id: (under %, rooms'
    water px or None)}), events, suspicious."""
    v = {"ok": bool(lines) and lines[0].startswith("ok"), "head": lines[0] if lines else ""}
    text = "\n".join(lines)
    m = re.search(r"^tick (\d+) \| scenario (\S+)", text, re.M)
    if m:
        v["tick"], v["scenario"] = int(m.group(1)), m.group(2)
    m = re.search(r"^tick \d+ \| scenario \S+ \| gravity ([^|]+?) \|", text, re.M)  # gravity S3 (G-0049)
    if m:
        v["gravity"] = m.group(1)
    m = re.search(rf"^you: x {_NUM} y {_NUM} \| ([^|]+) \| swimming: (\w+) \| riding: ([^|]+) \| aboard: ([^|]+) "
                  rf"\| can board: (.+)$", text, re.M)
    if m:
        v["x"], v["y"] = float(m.group(1)), float(m.group(2))
        v["footing"] = m.group(3).strip()
        v["swimming"] = m.group(4) == "yes"
        v["riding"] = m.group(5).strip() != "no"
        v["aboard"] = m.group(6).strip() != "no"
        v["can_board"] = m.group(7).strip() != "no"
    m = re.search(rf"^speed: vx {_NUM} vy {_NUM} px/s \| inside rock: (\w+) \| inside a piece: (\w+)", text, re.M)
    if m:
        v["vx"], v["vy"] = float(m.group(1)), float(m.group(2))
        v["inside_rock"], v["inside_piece"] = m.group(3) == "yes", m.group(4) == "yes"
    m = re.search(r"\(spread (\d+) px\)", text)
    v["water_spread"] = int(m.group(1)) if m else 0
    v["near"] = [
        (k, int(i), float(dx), float(dy), float(t))
        for k, i, dx, dy, t in re.findall(rf"(ship|piece) (\d+) dx {_NUM} dy {_NUM} tilt {_NUM}°", text)
    ]
    # Stage 1b: "(45% under, rooms' water 0 px)" after a body in the water: {id: (under %, rooms' water px or None)}.
    num = r"[+-]?\d+(?:\.\d+)?"  # a number, not captured
    v["wet"] = {
        int(i): (float(u), int(w) if w else None)
        for i, u, w in re.findall(
            rf"(?:ship|piece) (\d+) dx {num} dy {num} tilt {num}° \((\d+)% under(?:, rooms' water (\d+) px)?\)", text)
    }
    m = re.search(r"^last events: (.*)$", text, re.M)
    v["events"] = m.group(1) if m else ""
    m = re.search(r"^last suspicious: (.*)$", text, re.M)
    v["suspicious"] = m.group(1) if m and m.group(1) != "none" else ""
    return v


def night_folder(project, date):
    """Where a Dumby window started on `date` writes its reports (the game's `sandbox.rs`)."""
    return Path(project) / "target" / "dumby" / "reports" / date


def night_date(now, starts_hour=12):
    """Stage 1b: the night `now` (a datetime) belongs to, as "YYYY-MM-DD": its START date. A night runs from
    `starts_hour` (noon by default) to the next day's: 23:45 on the 22nd and 00:25 on the 23rd are both the night
    of the 22nd, so a night over midnight keeps ONE runs folder and ONE reports folder. (A run at 10:00 also counts
    as the night before: pass --night to name another.)"""
    day = now.date()
    if now.hour < starts_hour:
        day -= dt.timedelta(days=1)
    return day.isoformat()
