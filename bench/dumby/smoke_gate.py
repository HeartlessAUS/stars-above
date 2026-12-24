"""Stage 1b: the 5-minute smoke gate a model must pass before its full night (no AI, Python stdlib only).

WHY: on the first model night qwen3.8:27b filed nearly only false reports, and qwen3:8b pressed `board` in 68% of its
actions (1,208 of 1,783: a loop). Both were clear inside the first five minutes, yet each played its full 40. Now
`dumby.py --smoke` plays the first `--smoke-minutes` (5), then asks this gate; a model that fails stops there, and
the run's summary and the night table say why.

    first 5 minutes ──► more than half its report presses unsupported (or empty)?  ── yes ──► abort "unsupported"
                    └─► one action (verb) more than 40% of everything it chose?    ── yes ──► abort "loop"
                    └─► otherwise ──► carry on with the full night

What counts is what the model CHOSE (a `board` the driver didn't offer, a report that wasn't filed), not what was
sent in its place.
"""

# The gate's defaults (dumby.py: --smoke-unsupported, --smoke-one-action, --smoke-min-reports).
MAX_UNSUPPORTED = 0.5
MAX_ONE_ACTION = 0.4
MIN_REPORTS = 2  # fewer report presses than this: the unsupported share isn't judged (too few to say)
MIN_ACTIONS = 20  # fewer actions than this: the loop share isn't judged


def verdict(chosen_verbs, outcomes, max_unsupported=MAX_UNSUPPORTED, max_one_action=MAX_ONE_ACTION,
            min_reports=MIN_REPORTS, min_actions=MIN_ACTIONS):
    """The gate's answer: a dict with `passed`, `why` (empty when passed) and the numbers it judged.
    `chosen_verbs`: {verb: count} of what the model chose; `outcomes`: {report outcome: count} of its report presses
    ("filed", "unsupported", "empty", "repeat", "gap", "capped")."""
    actions = sum(chosen_verbs.values())
    reports = sum(outcomes.values())
    bad = outcomes.get("unsupported", 0) + outcomes.get("empty", 0)
    top_verb, top = max(chosen_verbs.items(), key=lambda kv: kv[1]) if chosen_verbs else ("", 0)
    out = {
        "actions": actions,
        "reports": reports,
        "unsupported": bad,
        "unsupported_share": round(bad / reports, 2) if reports else 0.0,
        "top_action": top_verb,
        "top_action_share": round(top / actions, 2) if actions else 0.0,
    }
    why = []
    if reports >= min_reports and bad / reports > max_unsupported:
        why.append(f"{bad} of {reports} report presses unsupported (over {max_unsupported:.0%})")
    if actions >= min_actions and top / actions > max_one_action:
        why.append(f"'{top_verb}' {top} of {actions} actions (over {max_one_action:.0%}: a loop)")
    out["passed"] = not why
    out["why"] = "; ".join(why)
    return out
