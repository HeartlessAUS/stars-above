//! Tests of the weather's timeline: the dice, how long changes take, that nothing ever jumps, and that the seed never
//! swings straight between calm and a heavy storm.

use super::*;
use WeatherState::{Breezy, Calm, Drizzle, HeavyStorm, Storm, Windy};

/// The default settings' numbers (the server's own test checks its defaults give these).
pub(crate) fn rules() -> WeatherRules {
    WeatherRules {
        held: None,
        speeds_px_s: [0.0, 40.0, 100.0, 160.0, 10.0, 200.0],
        drizzle_most_px_s: 150.0,
        gusts: [0.0, 0.2, 0.35, 0.4, 0.2, 0.45],
        rain: [0.0, 0.0, 0.0, 1.0, 0.33, 3.0],
        dark: [0.0, 0.0, 0.0, 1.0, 0.3, 1.2],
        storm_share: 0.08,
        heavy_share: 0.25,
        drizzle_share: 0.13,
        slot_ticks: SLOT,
        change_ticks: 2_700,
        change: WeatherChange::default(),
    }
}

const SLOT: u64 = 18_000;

/// Seconds in ticks.
const fn s(seconds: u64) -> u64 {
    seconds * 60
}

/// A person holds `next` (None = lets go) on `tick`, as the server does it.
fn pick(r: &mut WeatherRules, seed: u64, tick: u64, next: Option<WeatherState>) {
    let now = r.at(seed, tick);
    r.change = r.changed(seed, tick, &now, next);
    r.held = next;
}

/// The rules of a world that has always been in this weather, blowing right.
fn always(state: WeatherState) -> WeatherRules {
    WeatherRules {
        held: Some(state),
        ..rules()
    }
}

/// The seed's shares come out as asked over many slots, also after the swings have been taken out; "off" never storms,
/// "often" storms a fifth of the time; and the direction holds for a while but does turn.
#[test]
fn the_dice_give_the_shares_and_the_wind_turns_now_and_then() {
    let share = |r: &WeatherRules, want| {
        let n = (0..20_000)
            .filter(|&s| r.state_of_slot(7, s) == want)
            .count();
        n as f64 / 20_000.0
    };
    let r = rules();
    for (state, want) in [
        (Calm, 0.30),
        (Breezy, 0.30),
        (Windy, 0.20),
        (Drizzle, 0.12),
        (Storm, 0.06),
        (HeavyStorm, 0.02),
    ] {
        let got = share(&r, state);
        assert!((got - want).abs() < 0.015, "{state:?}: {got}");
    }
    let with = |storm_share| WeatherRules { storm_share, ..r };
    let storms = |r: &WeatherRules| share(r, Storm) + share(r, HeavyStorm);
    assert_eq!(storms(&with(0.0)), 0.0);
    assert!((storms(&with(0.2)) - 0.2).abs() < 0.015);
    let turns = (1..2000)
        .filter(|&s| {
            WeatherRules::direction_of_slot(7, s) != WeatherRules::direction_of_slot(7, s - 1)
        })
        .count();
    assert!((100..700).contains(&turns), "{turns} turns in 2,000 slots");
}

/// Hearty: "ensure auto cant swap instantly between extreme values as well, such as heavy storm to calm and vise
/// versa". Two million slots of 1,000 seeds, with rare and with many storms: calm and a heavy storm are never side by
/// side, though the dice alone would have put them there thousands of times. The changed ones are middle weathers, and
/// a slot whose dice don't swing keeps its own.
#[test]
fn auto_never_swings_between_calm_and_a_heavy_storm() {
    for (storm_share, heavy_share) in [(0.08, 0.25), (0.5, 0.9)] {
        let r = WeatherRules {
            storm_share,
            heavy_share,
            ..rules()
        };
        let mut would_have = [0u64; 2];
        for seed in 0..1_000 {
            let mut last = r.state_of_slot(seed, 0);
            let mut last_die = r.rolled(seed, 0);
            for slot in 1..1_000 {
                let (now, die) = (r.state_of_slot(seed, slot), r.rolled(seed, slot));
                assert!(!last.swings_to(now), "seed {seed}, slot {slot}");
                if last_die.swings_to(die) {
                    would_have[(die == Calm) as usize] += 1;
                    assert!(matches!(now, Windy | Drizzle | Storm), "{now:?}");
                } else {
                    assert_eq!(now, die, "seed {seed}, slot {slot}");
                }
                (last, last_die) = (now, die);
            }
        }
        assert!(would_have.iter().all(|&n| n > 1_000), "{would_have:?}");
    }
    // Storms switched off: nothing is changed into one.
    let dry = WeatherRules {
        storm_share: 0.0,
        change: WeatherChange {
            at_tick: 100,
            from: Some(WindThen::default()),
            not_calm: true,
            ..WeatherChange::default()
        },
        ..rules()
    };
    for seed in 0..500 {
        let got = dry.state_of_slot(seed, 0);
        assert!(!matches!(got, Calm | Storm | HeavyStorm), "{got:?}");
    }
}

/// ... "also after a hand-held heavy storm is let go": whenever that is in a slot, blown in or only half-way, with
/// somebody moving a slider just after, and whatever the seed rolled. From the moment the heavy storm is let go, calm
/// only begins to blow in once some middle weather has fully arrived and a new slot begun; and the other way round
/// after a calm.
#[test]
fn letting_go_of_a_held_weather_does_not_swing_either() {
    let mut waited = 0;
    for seed in 0..400u64 {
        for (held, other) in [(HeavyStorm, Calm), (Calm, HeavyStorm)] {
            // Often enough heavy for both ways round to come up.
            let mut r = WeatherRules {
                storm_share: 0.4,
                heavy_share: 0.8,
                ..rules()
            };
            let slot = 3 + seed % 5;
            // Any time in the slot, its first and last seconds included.
            let let_go =
                slot * SLOT + [0, 1, 40, 4_000, 9_000, 17_000, 17_700, 17_999][seed as usize % 8];
            let held_for = if seed % 3 == 0 { 5_000 } else { 20_000 };
            pick(&mut r, seed, let_go - held_for, Some(held));
            let label = r.at(seed, let_go).remember();
            pick(&mut r, seed, let_go, None);
            let rolled = r.rolled(seed, slot);
            if label.state != held {
                continue; // it never got there: nothing to come back from
            }
            assert_ne!(r.at(seed, let_go).state, other, "seed {seed}");
            waited += (rolled == other) as u32;
            if seed % 2 == 0 {
                // Someone moves a slider a while later, in the same slot.
                let later = let_go + (slot + 1) * SLOT / 1_000_000 + 2_000;
                if later / SLOT == slot {
                    pick(&mut r, seed, later, None);
                }
            }
            let (mut arrived, mut before) = (None, r.at(seed, let_go).from);
            for tick in let_go..let_go + 3 * SLOT {
                let now = r.at(seed, tick);
                assert!(!now.from.swings_to(now.state), "seed {seed}, tick {tick}");
                if now.blend >= 1.0 && now.state != before {
                    assert!(!before.swings_to(now.state), "seed {seed}, tick {tick}");
                    before = now.state;
                    arrived.get_or_insert(now.state);
                }
                if now.state == other && arrived.is_none_or(|a| a == held) {
                    let near = now.from;
                    assert!(near != held, "seed {seed}, tick {tick}: straight there");
                }
                if now.state == other {
                    assert!(tick >= (slot + 1) * SLOT, "seed {seed}: in the same slot");
                    break;
                }
            }
        }
    }
    assert!(waited > 100, "the seed wanted the other end {waited} times");
}

/// How long changes take, from one steady weather to another: the numbers Hearty's list asks for.
#[test]
fn a_change_takes_as_long_as_it_is_big() {
    let takes = |from: WeatherState, to: WeatherState| {
        let mut r = always(from);
        pick(&mut r, 5, 100, Some(to));
        r.at(5, 100).change_ticks
    };
    assert_eq!(takes(Windy, Storm), s(45), "one step, as before");
    assert_eq!(takes(Breezy, Windy), s(45));
    assert_eq!(takes(Calm, Breezy), s(30));
    assert_eq!(takes(Storm, HeavyStorm), s(45));
    assert_eq!(takes(Storm, Calm), s(120), "at least two minutes");
    assert_eq!(takes(HeavyStorm, Calm), s(150), "the longest");
    assert_eq!(takes(Calm, HeavyStorm), s(150), "allowed by hand");
    assert_eq!(takes(Calm, Calm), s(20), "never under 20 s");
    // A drizzle rolls its own wind: storm to drizzle is always quicker than storm to calm, and usually clearly so.
    let to_drizzle: Vec<u64> = (0..2_000)
        .map(|seed| {
            let mut r = always(Storm);
            pick(&mut r, seed, 100, Some(Drizzle));
            r.at(seed, 100).change_ticks
        })
        .collect();
    let average = to_drizzle.iter().sum::<u64>() / 2_000;
    assert!(to_drizzle.iter().all(|&t| (s(20)..s(115)).contains(&t)));
    assert!((s(70)..s(85)).contains(&average), "{average} ticks");
    // It scales with the setting, and 0 is still "at once".
    let mut r = WeatherRules {
        change_ticks: 0,
        ..always(HeavyStorm)
    };
    pick(&mut r, 5, 100, Some(Calm));
    assert_eq!(r.at(5, 100).base_px_s, 0.0);
    // Never longer than a slot.
    let mut r = WeatherRules {
        slot_ticks: s(60),
        ..always(Storm)
    };
    pick(&mut r, 5, 100, Some(Calm));
    assert_eq!(r.at(5, 100).change_ticks, s(60));
}

/// In the middle of another change the length is measured from the weather at that moment: a storm a quarter of the way
/// in calms down much sooner than a whole one. The rain and the sky go on from where they were too.
#[test]
fn a_change_in_the_middle_of_another_starts_from_what_blows_then() {
    let mut r = always(Calm);
    pick(&mut r, 5, 0, Some(HeavyStorm));
    let half = r.at(5, s(75));
    assert!((half.base_px_s.abs() - 100.0).abs() < 1.0 && (half.rain - 1.5).abs() < 0.01);
    pick(&mut r, 5, s(75), Some(Calm));
    let after = r.at(5, s(75));
    assert_eq!(
        (after.base_px_s, after.rain, after.dark),
        (half.base_px_s, half.rain, half.dark)
    );
    assert_eq!(after.change_ticks, s(75), "100 px/s to go, not 200");
    // Half-way to a drizzle, back up to a heavy storm: now the rain has further to go than the wind.
    let mut r = always(Storm);
    r.speeds_px_s[Drizzle as usize] = 150.0;
    pick(&mut r, 5, 0, Some(Drizzle));
    pick(&mut r, 5, s(20), Some(HeavyStorm));
    let by_rain = (3.0 - 0.33) / 2.0 * 45.0 * 60.0;
    assert_eq!(r.at(5, s(20)).change_ticks, by_rain as u64 + 1);
}

/// Nothing ever jumps, whatever people do: over 60 slots of each of 8 seeds, with somebody picking a weather, letting
/// go or moving a slider at odd times, the wind moves by at most the detector's line a tick, the rain and the darkness
/// by at most theirs, and every slot nobody touched reaches its own weather exactly.
#[test]
fn the_weather_never_jumps() {
    for seed in 0..8u64 {
        let mut r = WeatherRules {
            storm_share: 0.4,
            slot_ticks: 9_000,
            ..rules()
        };
        let mut last = r.at(seed, 0);
        let mut next_pick = 20_000;
        for tick in 1..60 * r.slot_ticks {
            if tick == next_pick {
                let die = |k| hash01(99 + seed, tick as i64, k);
                let next = match (die(0) * 10.0) as usize {
                    0..=5 => Some(WeatherState::MENU[(die(1) * 6.0) as usize]),
                    6 | 7 => None,
                    _ => r.held, // a slider: the same weather, another number
                };
                pick(&mut r, seed, tick - 1, next);
                next_pick += 100 + (die(2) * die(2) * 40_000.0) as u64;
            }
            let now = r.at(seed, tick);
            let most = r.most_change_a_tick().unwrap();
            let moved = (now.base_px_s - last.base_px_s).abs();
            assert!(moved <= most, "seed {seed}, tick {tick}: {moved} > {most}");
            let most = 2.0 * (STEP_RAIN / 2_700.0f64).max(3.0 / 9_000.0);
            assert!((now.rain - last.rain).abs() <= most, "rain, tick {tick}");
            assert!((now.dark - last.dark).abs() <= most, "sky, tick {tick}");
            assert!(now.gusts.iter().map(|g| g.amount).sum::<f64>() <= 0.4501);
            last = now;
            if r.held.is_none()
                && tick % r.slot_ticks == r.slot_ticks - 1
                && tick > r.change.at_tick + 9_000
            {
                assert_eq!(now.state, r.state_of_slot(seed, tick / r.slot_ticks));
                assert!(now.blend > 0.999_999, "tick {tick}: {}", now.blend);
            }
        }
    }
}

/// The detector's line is no looser than it must be: an easing's steepest tick gets to two thirds of it.
#[test]
fn the_detectors_line_follows_the_change_times() {
    for change_s in [10, 45, 200] {
        let mut r = WeatherRules {
            change_ticks: s(change_s),
            slot_ticks: s(3_600),
            ..always(Calm)
        };
        pick(&mut r, 5, 0, Some(HeavyStorm));
        let most = r.most_change_a_tick().unwrap();
        let steepest = (0..r.at(5, 0).change_ticks)
            .map(|t| (r.at(5, t + 1).base_px_s - r.at(5, t).base_px_s).abs())
            .fold(0.0, f64::max);
        let share = steepest / most;
        assert!((0.7..0.76).contains(&share), "{change_s} s: {share}");
    }
}

/// Calm is exactly no wind: plain 0 (not −0), no gusts, no rain, whichever way it would blow.
#[test]
fn calm_is_exactly_nothing() {
    for seed in 0..20 {
        let now = always(Calm).at(seed, 12_345);
        assert_eq!(now.base_px_s.to_bits(), 0.0f64.to_bits());
        assert!(now.gusts.iter().all(|g| g.amount == 0.0));
        assert_eq!((now.rain, now.dark), (0.0, 0.0));
    }
}

/// A drizzle's wind is different every time, usually light, now and then strong, inside its two settings (whichever way
/// round they are); it is always a drizzle's rain. Held, it keeps its wind while other settings are moved, and rolls
/// again when it is picked again.
#[test]
fn a_drizzle_blows_as_it_likes() {
    let winds: Vec<f64> = (0..4_000)
        .map(|slot| rules().steady(9, Drizzle, 1.0, slot, 0).base)
        .collect();
    let part = |from: f64, to: f64| {
        winds.iter().filter(|w| (from..to).contains(*w)).count() as f64 / winds.len() as f64
    };
    assert!(winds.iter().all(|w| (10.0..=150.0).contains(w)));
    assert!((part(0.0, 45.0) - 0.5).abs() < 0.03, "{}", part(0.0, 45.0));
    assert!(
        (part(100.0, 151.0) - 0.2).abs() < 0.03,
        "{}",
        part(100.0, 151.0)
    );
    let turned = WeatherRules {
        drizzle_most_px_s: 5.0, // below the least
        ..rules()
    };
    let base = turned.steady(9, Drizzle, -1.0, 3, 0).base;
    assert!((-10.0..=-5.0).contains(&base), "{base}");

    let mut r = always(Storm);
    pick(&mut r, 9, 1_000, Some(Drizzle));
    let wind = r.at(9, 30_000).base_px_s;
    assert_eq!(r.at(9, 30_000).rain, 0.33);
    pick(&mut r, 9, 40_000, Some(Drizzle)); // (a slider)
    pick(&mut r, 9, 40_001, Some(Drizzle));
    assert_eq!(r.at(9, 60_000).base_px_s, wind, "the same drizzle");
    pick(&mut r, 9, 60_000, Some(Windy));
    pick(&mut r, 9, 70_000, Some(Drizzle));
    assert_ne!(r.at(9, 90_000).base_px_s, wind, "a new one");
}

/// Picking another weather by hand never turns the wind round, however long the last one was held; out of a calm it
/// blows the seed's way.
#[test]
fn a_hand_picked_weather_keeps_the_winds_direction() {
    let mut turned = 0;
    for seed in 0..50 {
        let mut r = always(Storm);
        let blew = r.at(seed, 9).base_px_s;
        let much_later = 10 * SLOT + 77;
        pick(&mut r, seed, much_later, Some(Windy));
        assert_eq!(
            r.at(seed, much_later + SLOT).base_px_s,
            100.0 * blew.signum()
        );
        turned += (WeatherRules::direction_of_slot(seed, 10) != blew.signum()) as i32;
        let mut r = always(Calm);
        pick(&mut r, seed, much_later, Some(Storm));
        let seeds_way = WeatherRules::direction_of_slot(seed, 10);
        assert_eq!(r.at(seed, much_later + SLOT).base_px_s, 160.0 * seeds_way);
    }
    assert!(turned > 10, "the seed's own wind had turned {turned} times");
}

/// A gust rolls downwind: the pattern a second later is the pattern `slide` px further along (nearly: it also
/// changes shape slowly), stays within −1 to 1, and has no seam round the planet.
#[test]
fn gusts_slide_downwind_and_wrap() {
    let g = GustLayer {
        amount: 0.45,
        pattern: 4,
        since_tick: 0,
        slide_px_s: 200.0,
    };
    let at = |x: f64, tick| g.at(9, x, tick, 8192.0, (512.0, 96.0));
    let (mut with, mut against) = (0.0, 0.0);
    for k in 0..400 {
        let x = k as f64 * 20.0;
        let now = at(x, 6_000);
        assert!((-1.0..=1.0).contains(&now));
        with += (at(x + 200.0, 6_060) - now).abs();
        against += (at(x - 200.0, 6_060) - now).abs();
        assert_eq!(now.to_bits(), at(x + 8192.0, 6_000).to_bits(), "x {x}");
    }
    assert!(with * 3.0 < against, "downwind {with}, upwind {against}");
    assert!((at(8191.999, 6_000) - at(0.0, 6_000)).abs() < 0.01, "seam");
}

/// A damaged save's numbers (not a number, infinite, a tick at the end of time) can't put anything but a number into
/// the weather, or stop the game.
#[test]
fn broken_numbers_never_get_out() {
    let bad = GustLayer {
        amount: f64::NAN,
        slide_px_s: f64::INFINITY,
        ..GustLayer::default()
    };
    for (at_tick, slot_ticks) in [(90, 0), (u64::MAX, 0), (u64::MAX, 7), (90, 100)] {
        let r = WeatherRules {
            speeds_px_s: [0.0, 40.0, f64::NAN, f64::NAN, f64::INFINITY, f64::NAN],
            drizzle_most_px_s: f64::NAN,
            gusts: [f64::NAN; WEATHERS],
            rain: [f64::NAN; WEATHERS],
            dark: [f64::NEG_INFINITY; WEATHERS],
            storm_share: f64::NAN,
            heavy_share: f64::NAN,
            drizzle_share: f64::NAN,
            slot_ticks,
            change: WeatherChange {
                at_tick,
                from: Some(WindThen {
                    base_px_s: f64::NAN,
                    gust: bad,
                    state: Windy,
                    rain: f64::NAN,
                    dark: f64::INFINITY,
                }),
                held_since: Some(u64::MAX),
                not_calm: true,
                not_heavy: true,
                skipped_at: Some(at_tick),
            },
            ..rules()
        };
        for held in WeatherState::ALL.map(Some).into_iter().chain([None]) {
            let r = WeatherRules { held, ..r };
            for tick in [0, 90, 100, 5_000] {
                let now = r.at(1, tick);
                let all = [now.base_px_s, now.blend, now.rain, now.dark, now.to_px_s];
                assert!(all.iter().all(|v| v.is_finite()), "{now:?}");
                for g in now.gusts {
                    assert!(g.amount.is_finite() && g.slide_px_s.is_finite());
                }
            }
        }
    }
}

/// The lists have every weather once.
#[test]
fn every_weather_is_in_both_lists() {
    for (k, state) in WeatherState::ALL.into_iter().enumerate() {
        assert_eq!(state as usize, k, "ALL is in the number lists' order");
        assert_eq!(
            WeatherState::MENU.iter().filter(|&&m| m == state).count(),
            1
        );
    }
}

/// Slice 4c: a skipped change is over on that very tick, whether a person made it or the seed; what the tick before saw
/// stays as it was; and the change after it takes its time again, even one made on the tick of the skip.
#[test]
fn a_skipped_change_is_over_at_once_and_only_that_one() {
    for held in [Some(HeavyStorm), None] {
        for seed in 0..200 {
            // By hand: picked (or let go) at 100 s of slot 5. By the seed: slot 6 begins.
            let mut r = always(Calm);
            let begun = match held {
                Some(_) => {
                    pick(&mut r, seed, 5 * SLOT + s(100), held);
                    5 * SLOT + s(100)
                }
                None => {
                    r.held = None;
                    6 * SLOT
                }
            };
            let skip = begun + s(7);
            let before = r;
            r.change.skipped_at = Some(skip);
            assert_eq!(r.at(seed, skip - 1), before.at(seed, skip - 1));
            let (now, end) = (r.at(seed, skip), before.at(seed, begun + SLOT - 1));
            assert_eq!((now.change_left, now.blend), (0, 1.0));
            assert_eq!((now.base_px_s, now.rain), (end.base_px_s, end.rain));
            assert_eq!(now.state, end.state);
            // The seed's next slot still eases in, from exactly this weather.
            let next = r.at(seed, 7 * SLOT);
            if held.is_none() {
                assert_eq!(next.base_px_s, now.base_px_s, "seed {seed}");
                assert!(next.change_left > 0, "seed {seed}");
            }
            pick(&mut r, seed, skip, Some(Calm));
            assert!(r.at(seed, skip).change_left >= s(20), "seed {seed}");
        }
    }
}
