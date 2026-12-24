//! # The weather's timeline: calm to heavy storm, worked out from the seed and the clock
//!
//! **What it's for.** Time is cut into **slots** (5 minutes by default). The seed rolls a die for each slot: which of
//! the six kinds of weather it is, and (slower) which way the wind blows. Nothing is stored, so a save needs no weather
//! in it, every window agrees for free, and a forecast is just "ask about a later tick".
//!
//! ```text
//!   slot 7: storm ───────────────┐ slot 8: calm ────────────────────────────┐ slot 9 …
//!                                └─╮ the start of a slot eases over from ╭──┘
//!                                  ╰── the last slot's weather ──────────╯      (never a jump)
//! ```
//!
//! **A change takes as long as it is big** ([`WeatherRules::length_of`]). The weather at that very moment and the one it
//! turns into are compared: their wind, and how hard it rains. Whichever differs more, counted in **steps** (windy to
//! storm is one), times the setting for one step (45 s). So a storm needs two minutes to calm down, drops to a drizzle
//! sooner, and a change in the middle of another one is measured from what blows right then.
//!
//! **The seed never swings between calm and a heavy storm.** If two slots in a row roll that pair, the second becomes a
//! middle weather (windy, drizzle or storm). Only the two dice are looked at, so nothing has to be remembered; and as a
//! changed slot is always a middle one, it can't clash with the slot after it either.
//!
//! **Someone changes it (F5, a script):** the weather can be held at one kind instead of the dice. What was blowing at
//! that moment is remembered in [`WeatherChange`] (with the tick it happened), because a formula alone can't know what
//! a person did. By hand any change is allowed. Letting go again isn't: after a heavy storm someone held, the seed's
//! own calm waits for the next slot (see [`WeatherChange::not_calm`]).
//!
//! **There is only ever one easing at a time:** from a [`Point`] (all of the weather at the moment the change began) to
//! the steady weather it turns into. That is what makes its length easy to work out, here and on every window.
//!
//! **Gusts slide with the wind.** Each weather brings its own [`GustLayer`]: a noise pattern that moves downwind at that
//! weather's own steady speed, counted from when it began. WHY not one pattern moved by "speed × all the time so far":
//! after an hour, easing the speed from 100 to 200 px/s would drag such a pattern along by 100 × 3,600 px in 45 s, and
//! the gusts would streak past at thousands of px/s during every change. Two patterns, each at its own steady speed,
//! fading into one another, always look like wind.

use super::{TICKS_PER_S, smooth01};
use sa_world::noise::{hash01, periodic_2d};
use serde::{Deserialize, Serialize};

/// Mixed into the seed, so the weather's dice have nothing to do with the hills made from the same seed.
const STATE_SALT: u64 = 0x5EA7_4E12_0000_0001;
const TURN_SALT: u64 = 0x5EA7_4E12_0000_0002;
const GUST_SALT: u64 = 0x5EA7_4E12_0000_0003;
const DRIZZLE_SALT: u64 = 0x5EA7_4E12_0000_0004;

/// The wind's direction is noise over this many slots, so it usually holds for several and turns now and then.
const TURN_SLOTS: f64 = 4.0;

/// Shares of calm, breezy and windy among the slots that are neither storm nor drizzle (30 : 30 : 20).
const QUIET_SHARES: [f64; 3] = [30.0, 30.0, 20.0];

/// One step of change, in wind (px/s: windy to storm with the default settings) and in rain (a storm's rain = 1: from a
/// storm to a heavy storm is one step too).
const STEP_PX_S: f64 = 60.0;
const STEP_RAIN: f64 = 2.0;
/// Even the smallest change takes this many steps' time: 20 s when a step takes 45.
const LEAST_STEPS: f64 = 20.0 / 45.0;

/// Gust patterns begun by a person's change are numbered from here, far above any slot number.
const CHANGED_PATTERN: u64 = 1 << 48;

/// The big gusts' part of a gust, the small ones' is the rest.
const BIG_SHARE: f64 = 0.7;

/// How fast a gust pattern changes its own shape while it slides (px of noise per px slid): without it the same gusts
/// would come round the planet again and again.
const RESHAPE: f64 = 0.15;

/// How many kinds of weather there are.
pub const WEATHERS: usize = 6;

/// The kinds of weather. **Append only:** a kind's place here is its number in saves, messages and the number lists of
/// [`WeatherRules`]. The order people see is [`WeatherState::MENU`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherState {
    /// No wind at all (exactly 0 with the default settings).
    #[default]
    Calm,
    Breezy,
    Windy,
    Storm,
    /// Light rain in any wind: usually light, now and then strong, new dice each time.
    Drizzle,
    /// The hardest wind and a downpour.
    HeavyStorm,
}

impl WeatherState {
    /// Every kind, in the order of the number lists in [`WeatherRules`].
    pub const ALL: [WeatherState; WEATHERS] = [
        WeatherState::Calm,
        WeatherState::Breezy,
        WeatherState::Windy,
        WeatherState::Storm,
        WeatherState::Drizzle,
        WeatherState::HeavyStorm,
    ];

    /// Every kind in the order a menu shows them: the dry ones, then the wet ones, each from weak to strong.
    pub const MENU: [WeatherState; WEATHERS] = [
        WeatherState::Calm,
        WeatherState::Breezy,
        WeatherState::Windy,
        WeatherState::Drizzle,
        WeatherState::Storm,
        WeatherState::HeavyStorm,
    ];

    /// Its name in F3, logs and reports.
    pub fn name(self) -> &'static str {
        match self {
            WeatherState::Calm => "calm",
            WeatherState::Breezy => "breezy",
            WeatherState::Windy => "windy",
            WeatherState::Storm => "storm",
            WeatherState::Drizzle => "drizzle",
            WeatherState::HeavyStorm => "heavy storm",
        }
    }

    /// Calm and a heavy storm (either way round): the one pair the seed never puts side by side.
    pub fn swings_to(self, other: WeatherState) -> bool {
        use WeatherState::{Calm, HeavyStorm};
        matches!((self, other), (Calm, HeavyStorm) | (HeavyStorm, Calm))
    }
}

/// One sliding pattern of gusts (see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GustLayer {
    /// How much it moves the wind up and down: 0.45 = up to 45% stronger or weaker. 0 = no pattern.
    pub amount: f64,
    /// Which pattern (mixed into the seed).
    pub pattern: u64,
    /// The tick it began to slide.
    pub since_tick: u64,
    /// How fast it slides (px/s, + = right).
    pub slide_px_s: f64,
}

impl GustLayer {
    /// No gusts.
    const NONE: GustLayer = GustLayer {
        amount: 0.0,
        pattern: 0,
        since_tick: 0,
        slide_px_s: 0.0,
    };

    /// The pattern's value at column `x` on `tick`: −1 (weakest) to 1 (strongest). It repeats exactly every `width`
    /// px (the planet is round), and `big` / `small` are the sizes of its two kinds of gust (px).
    pub fn at(&self, seed: u64, x: f64, tick: u64, width: f64, (big, small): (f64, f64)) -> f64 {
        let seconds = tick.saturating_sub(self.since_tick) as f64 / TICKS_PER_S;
        let slid = self.slide_px_s * seconds;
        let reshape = slid.abs() * RESHAPE;
        let seed = (seed ^ GUST_SALT).wrapping_add(self.pattern.wrapping_mul(0x9E37_79B9));
        let from = x - slid; // the pattern has moved `slid` px, so what is here now began there
        let b = periodic_2d(seed, from, reshape, width, big);
        let s = periodic_2d(seed.wrapping_add(1), from, reshape, width, small);
        2.0 * (BIG_SHARE * b + (1.0 - BIG_SHARE) * s) - 1.0
    }

    /// The same pattern, `share` as strong.
    fn times(self, share: f64) -> GustLayer {
        GustLayer {
            amount: self.amount * share,
            ..self
        }
    }
}

/// What the weather was at the moment someone changed it: the change eases from this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindThen {
    pub base_px_s: f64,
    /// Its strongest gust pattern. (In the middle of another change there can be up to three; the weaker ones are
    /// dropped, a flicker far smaller than a gust.)
    pub gust: GustLayer,
    pub state: WeatherState,
    /// How hard it rained and how dark it was (a storm = 1). A save from before slice 4b has neither: 0.
    pub rain: f64,
    pub dark: f64,
}

/// The last time a person changed the weather. Saved and sent with the world's settings; nobody edits it by hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherChange {
    pub at_tick: u64,
    /// What to ease from; None = no easing (a world that starts in this weather, or "at once").
    pub from: Option<WindThen>,
    /// The tick the weather held now was picked, if other weather settings were changed since (None = at `at_tick`).
    /// WHY: a held drizzle rolled its wind when it was picked; moving a slider mustn't roll it again.
    pub held_since: Option<u64>,
    /// Two weathers the seed may not turn to for the rest of this slot, because the change began at the other end:
    /// `not_calm` after a heavy storm, `not_heavy` after a calm. If the change is still going when the slot ends, they
    /// count for the next slot too.
    pub not_calm: bool,
    pub not_heavy: bool,
    /// Slice 4c: the tick somebody skipped a change ("get on with it"): one that began by then is over from then on.
    /// The next change, by hand or by the seed, eases as always.
    pub skipped_at: Option<u64>,
}

/// The settings the timeline needs (the server makes this from its `weather.*` and `wind.strength` settings). The lists
/// have one number per kind of weather, in the order of [`WeatherState::ALL`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherRules {
    /// Hold this weather instead of the seed's dice.
    pub held: Option<WeatherState>,
    /// Each weather's wind (px/s) up where it blows fully; the wind's strength setting already counted in. A drizzle's
    /// is the least it blows, and `drizzle_most_px_s` the most.
    pub speeds_px_s: [f64; WEATHERS],
    pub drizzle_most_px_s: f64,
    /// How much each weather gusts (0 to 1).
    pub gusts: [f64; WEATHERS],
    /// How hard it rains and how dark the sky gets (a storm = 1).
    pub rain: [f64; WEATHERS],
    pub dark: [f64; WEATHERS],
    /// The share of slots that are storms (0 to 1), the share of those that are heavy ones, and the share of all the
    /// other slots that drizzle.
    pub storm_share: f64,
    pub heavy_share: f64,
    pub drizzle_share: f64,
    /// How long a slot lasts, and how long a change of one step takes (0 = every change is sudden).
    pub slot_ticks: u64,
    pub change_ticks: u64,
    /// The last change a person made.
    pub change: WeatherChange,
}

/// The weather on one tick: everything about it that is the same all over the planet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeatherNow {
    /// The wind (px/s, + = blowing right) where it blows fully, before height, gusts and shelter.
    pub base_px_s: f64,
    /// The gust patterns sliding now (amount 0 = none): this weather's, and up to two of what it's easing from.
    pub gusts: [GustLayer; 3],
    /// How hard it rains, and how dark the sky is: 0 = dry and clear, 1 = a storm's, more in a heavy one. Looks only.
    pub rain: f64,
    pub dark: f64,
    /// The weather it is, or is changing to; the one it's changing from (the same one when nothing is changing); and
    /// how far the change has got (0 to 1; 1 = done).
    pub state: WeatherState,
    pub from: WeatherState,
    pub blend: f64,
    /// The wind it is heading for (px/s, + = right; the same as `base_px_s` when nothing is changing).
    pub to_px_s: f64,
    /// How long the change going on now takes in all, and how much of that is left (ticks; 0 = nothing is changing).
    pub change_ticks: u64,
    pub change_left: u64,
    /// Ticks until the seed's next slot (None while a person holds the weather).
    pub ticks_left: Option<u64>,
}

impl WeatherNow {
    /// No wind at all (also what `wind.model` off means).
    pub const NONE: WeatherNow = WeatherNow {
        base_px_s: 0.0,
        gusts: [GustLayer::NONE; 3],
        rain: 0.0,
        dark: 0.0,
        state: WeatherState::Calm,
        from: WeatherState::Calm,
        blend: 1.0,
        to_px_s: 0.0,
        change_ticks: 0,
        change_left: 0,
        ticks_left: None,
    };

    /// What to remember when someone changes the weather now ([`WindThen`]).
    pub fn remember(&self) -> WindThen {
        let strongest = |a: GustLayer, b: GustLayer| if b.amount > a.amount { b } else { a };
        let [a, b, c] = self.gusts;
        WindThen {
            base_px_s: self.base_px_s,
            gust: strongest(strongest(a, b), c),
            // Less than half-way through a change it is still mostly the old weather.
            state: if self.blend < 0.5 {
                self.from
            } else {
                self.state
            },
            rain: self.rain,
            dark: self.dark,
        }
    }
}

/// All of the weather at one moment: where an easing starts, or the steady weather it ends in.
#[derive(Clone, Copy, Debug)]
struct Point {
    state: WeatherState,
    base: f64,
    rain: f64,
    dark: f64,
    /// Its gust patterns: one when steady, two in the middle of a change.
    gusts: [GustLayer; 2],
}

impl Point {
    /// What a person's change began from. A damaged save's numbers can't get in.
    fn then(t: &WindThen) -> Point {
        let gust = GustLayer {
            amount: finite(t.gust.amount).clamp(0.0, 1.0),
            slide_px_s: finite(t.gust.slide_px_s),
            ..t.gust
        };
        Point {
            state: t.state,
            base: finite(t.base_px_s),
            rain: finite(t.rain).max(0.0),
            dark: finite(t.dark).max(0.0),
            gusts: [gust, GustLayer::NONE],
        }
    }

    /// The weather `now`, as the start of the next change. (It has at most two patterns whenever this is asked: the
    /// one place with three is the change after that, which starts from steady weather.)
    fn of(now: &WeatherNow) -> Point {
        Point {
            state: now.state,
            base: now.base_px_s,
            rain: now.rain,
            dark: now.dark,
            gusts: [now.gusts[0], now.gusts[1]],
        }
    }
}

/// One change of weather: from what it was when it began, on tick `begun`, to a steady weather, over `takes` ticks, or
/// until somebody skipped the rest of it.
struct Easing {
    from: Option<Point>,
    to: Point,
    begun: u64,
    takes: u64,
    skipped_at: Option<u64>,
}

impl Easing {
    /// The first tick it is over.
    fn over_at(&self) -> u64 {
        let end = self.begun.saturating_add(self.takes);
        // (A skip from before it began was some earlier change's.)
        let skipped = self.skipped_at.filter(|&s| s >= self.begun);
        skipped.map_or(end, |s| s.min(end))
    }

    /// The weather on `tick`: exactly the start on its first tick, exactly the steady weather once it is over.
    fn at(&self, tick: u64) -> WeatherNow {
        let since = tick.saturating_sub(self.begun);
        let to = &self.to;
        let done = WeatherNow {
            base_px_s: to.base,
            gusts: [to.gusts[0], GustLayer::NONE, GustLayer::NONE],
            rain: to.rain,
            dark: to.dark,
            state: to.state,
            from: to.state,
            blend: 1.0,
            to_px_s: to.base,
            change_ticks: 0,
            change_left: 0,
            ticks_left: None,
        };
        let going = since < self.takes && tick < self.over_at();
        let Some(from) = self.from.as_ref().filter(|_| going) else {
            return done;
        };
        let k = smooth01(since as f64 / self.takes as f64);
        WeatherNow {
            base_px_s: mix(from.base, to.base, k),
            gusts: [
                to.gusts[0].times(k),
                from.gusts[0].times(1.0 - k),
                from.gusts[1].times(1.0 - k),
            ],
            rain: mix(from.rain, to.rain, k),
            dark: mix(from.dark, to.dark, k),
            from: from.state,
            blend: k,
            change_ticks: self.takes,
            change_left: self.takes - since,
            ..done
        }
    }
}

impl WeatherRules {
    /// The weather on `tick` of the planet with this seed.
    pub fn at(&self, seed: u64, tick: u64) -> WeatherNow {
        match self.held {
            Some(state) => self.held_easing(seed, state).at(tick),
            None => {
                let slot_ticks = self.slot_ticks.max(1);
                WeatherNow {
                    ticks_left: Some(slot_ticks - tick % slot_ticks),
                    ..self.slot_easing(seed, tick / slot_ticks).at(tick)
                }
            }
        }
    }

    /// What to remember when a person changes these settings on `tick`, with the weather being `now`, to ones that hold
    /// `next` (None = the seed's own). The caller puts the answer into the new settings.
    pub fn changed(
        &self,
        seed: u64,
        tick: u64,
        now: &WeatherNow,
        next: Option<WeatherState>,
    ) -> WeatherChange {
        let then = now.remember();
        // Still raining harder than a storm counts as a heavy storm, whatever it was changing to.
        let heavy = then.state == WeatherState::HeavyStorm
            || then.rain > finite(self.rain[WeatherState::Storm as usize]);
        // What the last change ruled out for this slot stays ruled out: moving a slider mustn't let the calm in.
        let (not_calm, not_heavy) = self.ruled_out(seed, tick / self.slot_ticks.max(1));
        WeatherChange {
            at_tick: tick,
            from: Some(then),
            held_since: next
                .filter(|_| next == self.held)
                .map(|_| self.held_since()),
            not_calm: not_calm || heavy,
            not_heavy: not_heavy || then.state == WeatherState::Calm,
            skipped_at: None, // (or a change begun on the very tick of a skip would be over at once, too)
        }
    }

    /// The most [`WeatherNow::base_px_s`] can move in one tick with these rules (None: changes are sudden). For the
    /// detector that notices a wind that jumps. An easing's steepest tick is 1.5 × the change ÷ its length, and a
    /// change is only quicker than one step a step's time when a short slot cuts it off. WHY 2 and not 1.5: room for
    /// lengths rounded to whole ticks.
    pub fn most_change_a_tick(&self) -> Option<f64> {
        if self.change_ticks == 0 {
            return None;
        }
        let then = self.change.from.map_or(0.0, |t| finite(t.base_px_s).abs());
        let fastest = (self.speeds_px_s.iter())
            .chain([&self.drizzle_most_px_s])
            .fold(then, |a, &b| a.max(finite(b)));
        let by_steps = STEP_PX_S / self.change_ticks as f64;
        let cut_off = 2.0 * fastest / self.slot_ticks.max(1) as f64; // from blowing left to blowing right
        Some(2.0 * by_steps.max(cut_off) + 1e-6)
    }

    /// The weather of a slot: what the seed rolled for it, or a middle weather where that would swing straight between
    /// calm and a heavy storm (see the file header).
    pub fn state_of_slot(&self, seed: u64, slot: u64) -> WeatherState {
        let rolled = self.rolled(seed, slot);
        let last = slot.checked_sub(1).map(|s| self.rolled(seed, s));
        let (not_calm, not_heavy) = self.ruled_out(seed, slot);
        let swings = last.is_some_and(|l| l.swings_to(rolled))
            || (not_calm && rolled == WeatherState::Calm)
            || (not_heavy && rolled == WeatherState::HeavyStorm);
        if !swings {
            return rolled;
        }
        let middles = [
            WeatherState::Windy,
            WeatherState::Drizzle,
            WeatherState::Storm, // (last: with storms switched off it isn't one of them)
        ];
        let kinds = if self.storm_share > 0.0 { 3.0 } else { 2.0 };
        middles[(hash01(seed ^ STATE_SALT, slot as i64, 1) * kinds) as usize]
    }

    /// The slot's own die against the shares, whatever its neighbours are.
    fn rolled(&self, seed: u64, slot: u64) -> WeatherState {
        let share = |v: f64| finite(v).clamp(0.0, 1.0);
        let die = hash01(seed ^ STATE_SALT, slot as i64, 0);
        let quiet = 1.0 - share(self.storm_share);
        let dry = quiet * (1.0 - share(self.drizzle_share));
        let total = QUIET_SHARES[0] + QUIET_SHARES[1] + QUIET_SHARES[2];
        let calm_to = dry * QUIET_SHARES[0] / total;
        let breezy_to = calm_to + dry * QUIET_SHARES[1] / total;
        let storm_to = 1.0 - share(self.storm_share) * share(self.heavy_share);
        if die < calm_to {
            WeatherState::Calm
        } else if die < breezy_to {
            WeatherState::Breezy
        } else if die < dry {
            WeatherState::Windy
        } else if die < quiet {
            WeatherState::Drizzle
        } else if die < storm_to {
            WeatherState::Storm
        } else {
            WeatherState::HeavyStorm
        }
    }

    /// Which way the wind blows in a slot: 1 = right, −1 = left.
    pub fn direction_of_slot(seed: u64, slot: u64) -> f64 {
        // One column of 2D noise whose rows are the slots.
        let n = periodic_2d(seed ^ TURN_SALT, 0.0, slot as f64, 1.0, TURN_SLOTS);
        if n < 0.5 { -1.0 } else { 1.0 }
    }

    /// The slot a person last changed the weather in, and what it was then (None: nobody has, or it was sudden).
    fn changed_slot(&self) -> Option<(u64, Point)> {
        let then = self.change.from.as_ref()?;
        Some((
            self.change.at_tick / self.slot_ticks.max(1),
            Point::then(then),
        ))
    }

    /// (not calm, not a heavy storm): what the last person's change rules out for a slot. It counts in the slot it was
    /// made in, and in the next one if it isn't over by then.
    fn ruled_out(&self, seed: u64, slot: u64) -> (bool, bool) {
        let ruled = (self.change.not_calm, self.change.not_heavy);
        let Some((changed, _)) = self.changed_slot().filter(|_| ruled != (false, false)) else {
            return (false, false);
        };
        let counts = slot == changed
            || (slot == changed.saturating_add(1) && self.held.is_none() && {
                self.slot_easing(seed, changed).over_at() > slot * self.slot_ticks.max(1)
            });
        if counts { ruled } else { (false, false) }
    }

    /// The tick the weather held now was picked.
    fn held_since(&self) -> u64 {
        self.change.held_since.unwrap_or(self.change.at_tick)
    }

    /// How long (ticks) the change from `a` to `b` takes: a step's time for every step between them, by their wind or
    /// their rain, whichever differs more. Never under [`LEAST_STEPS`], and never longer than a slot, or the next one
    /// would begin before it was over.
    fn length_of(&self, a: &Point, b: &Point) -> u64 {
        let wind = (b.base - a.base).abs() / STEP_PX_S;
        let rain = (b.rain - a.rain).abs() / STEP_RAIN;
        let steps = wind.max(rain).max(LEAST_STEPS);
        let ticks = (steps * self.change_ticks as f64).round() as u64;
        ticks.min(self.slot_ticks.max(1))
    }

    /// The change from `from` (None = none, it starts like this) to `to`, begun on tick `begun`.
    fn easing(&self, from: Option<Point>, to: Point, begun: u64) -> Easing {
        Easing {
            takes: from.as_ref().map_or(0, |f| self.length_of(f, &to)),
            from,
            to,
            begun,
            skipped_at: self.change.skipped_at,
        }
    }

    /// `state` blowing steadily in direction `dir`, its gust pattern (and a drizzle's dice) numbered `pattern` and
    /// begun on `since`.
    fn steady(&self, seed: u64, state: WeatherState, dir: f64, pattern: u64, since: u64) -> Point {
        let k = state as usize;
        let mut speed = finite(self.speeds_px_s[k]);
        if state == WeatherState::Drizzle {
            // The die times itself: half of all drizzles stay in the lowest quarter, one in five gets above two thirds.
            let die = hash01(seed ^ DRIZZLE_SALT, pattern as i64, 0);
            speed += (finite(self.drizzle_most_px_s) - speed) * die * die;
        }
        let blows = speed > 0.0;
        // A direction times no wind must be plain 0, never −0.
        let base = if blows { speed * dir } else { 0.0 };
        let amount = if blows {
            finite(self.gusts[k]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let gust = GustLayer {
            amount,
            pattern,
            since_tick: since,
            slide_px_s: base,
        };
        Point {
            state,
            base,
            rain: finite(self.rain[k]).max(0.0),
            dark: finite(self.dark[k]).max(0.0),
            gusts: [gust, GustLayer::NONE],
        }
    }

    /// The weather of a slot, blowing steadily.
    fn slot_steady(&self, seed: u64, slot: u64) -> Point {
        self.steady(
            seed,
            self.state_of_slot(seed, slot),
            Self::direction_of_slot(seed, slot),
            slot,
            slot * self.slot_ticks.max(1),
        )
    }

    /// The seed's weather in a slot: from the slot before it, or from what a person's change left, to its own.
    fn slot_easing(&self, seed: u64, slot: u64) -> Easing {
        let to = self.slot_steady(seed, slot);
        let begun = slot * self.slot_ticks.max(1);
        match self.changed_slot() {
            // Changed or let go in this slot: from what it was then. (What the last slot was no longer matters.)
            Some((changed, then)) if slot == changed => {
                self.easing(Some(then), to, self.change.at_tick)
            }
            // That change may still be going when the next slot begins: from as far as it got.
            Some((changed, _)) if slot == changed.saturating_add(1) => {
                let got_to = self.slot_easing(seed, changed).at(begun);
                self.easing(Some(Point::of(&got_to)), to, begun)
            }
            _ => {
                let last = slot.checked_sub(1).map(|s| self.slot_steady(seed, s));
                self.easing(last, to, begun)
            }
        }
    }

    /// A weather a person is holding. It goes on blowing the way the wind blew when it was picked (out of a calm: the
    /// seed's way at that time). WHY: picking a drizzle in a storm should slow the wind, not turn it round, and a slot
    /// turning the wind half-way through a held storm would be a jump.
    fn held_easing(&self, seed: u64, state: WeatherState) -> Easing {
        let since = self.held_since();
        let then = self.change.from.as_ref().map(Point::then);
        let dir = match then.map_or(0.0, |t| t.base) {
            blew if blew > 0.0 => 1.0,
            blew if blew < 0.0 => -1.0,
            _ => Self::direction_of_slot(seed, since / self.slot_ticks.max(1)),
        };
        let pattern = CHANGED_PATTERN.wrapping_add(since);
        let to = self.steady(seed, state, dir, pattern, since);
        self.easing(then, to, self.change.at_tick)
    }
}

/// From `a` to `b`, `k` of the way (exactly `a` at 0 and `b` at 1).
fn mix(a: f64, b: f64, k: f64) -> f64 {
    a * (1.0 - k) + b * k
}

/// A number that isn't one (a damaged save) counts as 0.
fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

#[cfg(test)]
pub(crate) mod tests;
