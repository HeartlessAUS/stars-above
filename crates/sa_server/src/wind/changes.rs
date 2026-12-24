//! Tests of drizzle, heavy storms and long changes on the server and in a guest's window (Spike 1 M4, slice 4b): the
//! seed never swings between calm and a heavy storm on either end, the default changes take the time Hearty asked for,
//! an older save's storm becomes today's, and the menu shows every weather.

use super::tests::{hold, planet, set};
use super::*;
use sa_net::{Choices, TuneValue, codec};

/// What a guest makes of the host's settings: only what came over the wire, plus the planet's size.
fn as_a_guest(s: &Server) -> Tuning {
    let mut guest: Tuning = codec::from_bytes(&codec::to_bytes(&s.tuning)).unwrap();
    guest.set_planet(s.world.size());
    guest
}

/// Hearty: "ensure auto cant swap instantly between extreme values as well, such as heavy storm to calm and vise
/// versa". Over 400 seeds and 250 slots each (about 21 hours of weather a seed), with the default settings and with
/// many storms, the host's weather and the one a guest works out are the same bits, and neither is ever changing from
/// one extreme to the other.
#[test]
fn nobody_sees_auto_swing_between_calm_and_a_heavy_storm() {
    let mut s = Server::new(planet(1));
    let mut near_misses = 0;
    for storms in ["Rare", "Often"] {
        set(&mut s, "weather.storms", TuneValue::Choice(storms.into()));
        let share = if storms == "Often" { 0.9 } else { 0.25 };
        set(&mut s, "weather.heavy_share", TuneValue::Float(share));
        let (mut host, mut guest) = (s.tuning, as_a_guest(&s));
        // (These are settings a world starts with, not a change made while playing it.)
        (host.weather.change, guest.weather.change) = Default::default();
        let slot = host.weather_rules().slot_ticks;
        for seed in 0..400 {
            let mut last = host.weather_at(seed, slot - 1).state;
            for n in 1..250 {
                for tick in [n * slot, n * slot + 700, n * slot + slot - 1] {
                    let (h, g) = (host.weather_at(seed, tick), guest.weather_at(seed, tick));
                    assert_eq!(h, g, "seed {seed}, tick {tick}");
                    assert!(!g.from.swings_to(g.state), "seed {seed}, tick {tick}");
                }
                let now = guest.weather_at(seed, (n + 1) * slot - 1).state;
                assert!(!last.swings_to(now), "seed {seed}, slot {n}");
                near_misses += (last == WeatherState::HeavyStorm) as u32;
                last = now;
            }
        }
    }
    assert!(near_misses > 2_000, "{near_misses} heavy storms ended");
}

/// ... "also after a hand-held heavy storm is let go": 200 seeds, let go at an odd time by a real F5 message. Host and
/// guest agree on every tick, and calm waits for the next slot.
#[test]
fn letting_go_of_a_heavy_storm_waits_with_the_calm_on_both_ends() {
    let mut calm_was_due = 0;
    for seed in 0..200u64 {
        let mut s = Server::new(sa_world::World::new_filled(
            sa_world::WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            seed,
            sa_world::Material::Air,
        ));
        let slot = s.tuning.weather_rules().slot_ticks;
        let next_slot = 3 * slot;
        calm_was_due +=
            (s.tuning.weather_at(seed, next_slot - 1).state == WeatherState::Calm) as u32;
        s.tick = slot;
        hold(&mut s, "HeavyStorm");
        s.tick = 2 * slot + 50 + seed * 80;
        assert_eq!(s.tuning.weather_at(seed, s.tick).rain, 3.0, "blown in");
        hold(&mut s, "Auto");
        let guest = as_a_guest(&s);
        for tick in s.tick..next_slot + slot {
            let now = guest.weather_at(seed, tick);
            assert_eq!(
                now,
                s.tuning.weather_at(seed, tick),
                "seed {seed}, tick {tick}"
            );
            assert!(!now.from.swings_to(now.state), "seed {seed}, tick {tick}");
            if tick < next_slot {
                assert_ne!(now.state, WeatherState::Calm, "seed {seed}, tick {tick}");
            }
        }
    }
    assert!(calm_was_due > 30, "auto said calm {calm_was_due} times");
}

/// With the default settings, picked by hand in a real server: how long each change takes (seconds).
#[test]
fn the_default_changes_take_the_time_hearty_asked_for() {
    let mut s = Server::new(planet(9));
    let takes = |s: &mut Server, from: &str, to: &str| {
        set(s, "weather.change_s", TuneValue::Float(0.0));
        hold(s, from);
        set(s, "weather.change_s", TuneValue::Float(45.0));
        s.tick += 40_000;
        hold(s, to);
        s.tuning.weather_at(9, s.tick).change_ticks as f64 / 60.0
    };
    assert_eq!(takes(&mut s, "Windy", "Storm"), 45.0);
    assert_eq!(takes(&mut s, "Storm", "HeavyStorm"), 45.0);
    assert_eq!(takes(&mut s, "Storm", "Calm"), 120.0);
    assert_eq!(takes(&mut s, "HeavyStorm", "Calm"), 150.0);
    assert_eq!(takes(&mut s, "Calm", "HeavyStorm"), 150.0);
    for _ in 0..20 {
        let to_drizzle = takes(&mut s, "Storm", "Drizzle");
        assert!((20.0..115.0).contains(&to_drizzle), "{to_drizzle}");
    }
}

/// A save from before slice 4b holds `storm: 200` and gusts of 0.45 whether anybody chose them or not: those become
/// today's. A number somebody changed stays, and so does a 200 set since. A preset goes the same way.
#[test]
fn an_older_saves_storm_becomes_todays_unless_it_was_changed() {
    let read = |weather: &str| {
        let text = format!("(jump_speed: 200.0, weather: ({weather}))");
        let (t, dropped, warnings) = Tuning::read_lenient(&text);
        assert!(dropped.is_empty() && warnings.is_empty(), "{warnings:?}");
        (t.weather.storm, t.weather.storm_gusts, t.weather.heavy)
    };
    let old = "force: Storm, storms: Rare, windy: 100.0";
    let then = "change: (at_tick: 5, from: Some((base_px_s: 40.0, state: Breezy)))";
    assert_eq!(
        read(&format!("{old}, storm: 200.0, storm_gusts: 0.45, {then}")),
        (160.0, 0.4, 200.0)
    );
    assert_eq!(
        read(&format!("{old}, storm: 230.0, storm_gusts: 0.45")),
        (230.0, 0.4, 200.0),
        "the wind was changed by hand, the gusts weren't"
    );
    assert_eq!(
        read(&format!("{old}, storm: 200.0, storm_gusts: 0.1")),
        (160.0, 0.1, 200.0)
    );
    // Saved by this version, with a storm somebody set to 200.
    let mut t = Tuning::default();
    (t.weather.storm, t.weather.storm_gusts) = (200.0, 0.45);
    let (back, ..) = Tuning::read_lenient(&ron::to_string(&t).unwrap());
    assert_eq!(back.weather, t.weather);
}

/// The menu: auto first, then every weather once, in the order people know them.
#[test]
fn the_menu_shows_every_weather() {
    let held: Vec<_> = WeatherForce::CHOICES.iter().map(|c| c.held()).collect();
    let menu = WeatherState::MENU.map(Some);
    assert_eq!(held[0], None);
    assert_eq!(held[1..], menu);
    let words: Vec<_> = WeatherForce::CHOICES.iter().map(|c| c.label()).collect();
    assert_eq!(words[4..], ["drizzle", "storm", "heavy storm"]);
}

/// Slice 4c: F5's "Skip the weather change". The weather is what it was heading for, for a guest too; the server says
/// "a jump was asked for" (detector #23) on that tick and the next and looks again after; pressed while nothing is
/// changing it does nothing at all.
#[test]
fn a_skipped_change_reaches_the_guests_and_nobody_calls_it_a_jump() {
    let mut s = Server::new(planet(9));
    s.tick = 1_000;
    let skip = |s: &mut Server| s.wind_command(sa_net::WindCmd::SkipChange);
    let untouched = s.tuning;
    set(&mut s, "weather.force", TuneValue::Choice("Calm".into()));
    s.tick += 40_000;
    let settled = s.tuning;
    skip(&mut s);
    assert_eq!(s.tuning, settled, "nothing was changing");
    assert_ne!(untouched, settled);
    hold(&mut s, "HeavyStorm");
    s.tick += 60;
    assert!(s.wind_seen(0.0, 0.0).most_change.is_some());
    skip(&mut s);
    let guest = as_a_guest(&s);
    for later in 0..200 {
        let now = guest.weather_at(9, s.tick);
        assert_eq!(now, s.tuning.weather_at(9, s.tick));
        assert_eq!((now.state, now.rain), (WeatherState::HeavyStorm, 3.0));
        assert_eq!((now.base_px_s.abs(), now.change_left), (200.0, 0));
        let looks = s.wind_seen(0.0, 0.0).most_change.is_some();
        assert_eq!(looks, later > 1, "{later} ticks later");
        s.tick += 1;
    }
}
