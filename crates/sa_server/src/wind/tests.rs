//! Tests of the server's wind (Spike 1 M4): the same wind on both ends for ten minutes, calm and a wind that pushes
//! nothing change nothing, changes ease in, a preset can't bring another world's clock, and the local sources.

use super::*;
use sa_net::{ClientMsg, DebugCmd, TuneValue, codec};
use sa_world::{Material, WorldSize};

/// A planet of the game's real size: air, with a stone floor from the row where its average ground is.
pub(super) fn planet(seed: u64) -> World {
    let size = WorldSize::SPIKE0;
    let mut w = World::new_filled(size, seed, Material::Air);
    let mut t = Tuning::default();
    t.set_planet(size);
    let ground = t.planet.ground_y_px as i64;
    for y in ground..ground + 16 {
        for x in 0..size.width_px() {
            w.set(x, y, Material::Stone);
        }
    }
    w
}

pub(super) fn set(s: &mut Server, key: &str, value: TuneValue) {
    s.handle(ClientMsg::Debug(DebugCmd::Set {
        key: key.into(),
        value,
    }));
}

impl Server {
    /// Tests that measure something else to the pixel want still air (Spike 1 M4 slice 2): a new server has its seed's
    /// own weather, and that wind now pushes. The script harness starts every script calm for the same reason.
    pub(crate) fn in_calm(mut self) -> Server {
        self.tuning.weather.force = WeatherForce::Calm;
        self
    }
}

pub(super) fn hold(s: &mut Server, weather: &str) {
    set(s, "weather.force", TuneValue::Choice(weather.into()));
}

/// The bits of everything the seed part of a sample says.
fn bits(s: &WindSample) -> [u64; 5] {
    [s.vx, s.vy, s.base_px_s, s.height, s.gust].map(f64::to_bits)
}

/// P9 (the plan's pass criterion 2): for ten minutes (36,000 ticks) at 64 places a tick, a window that only has the
/// world's seed and size, the tick, and the settings **as they arrived over the wire** works out exactly the server's
/// wind, bit for bit, while people change the weather. The full field with shelter agrees too, with the map the window
/// made from its own copy of the world.
#[test]
fn ten_minutes_of_wind_are_the_same_bits_on_both_ends() {
    let mut s = Server::new(planet(21));
    let copy = s.world.clone();
    let (seed, size) = (copy.seed(), copy.size());
    let map = ShelterMap::of(&copy);
    let send = |t: &Tuning| {
        let bytes = codec::to_bytes(t);
        let mut guest: Tuning = codec::from_bytes(&bytes).unwrap();
        guest.set_planet(size);
        guest
    };
    // A short slot, so ten minutes see several automatic changes as well as the people's.
    set(&mut s, "weather.slot_s", TuneValue::Float(60.0));
    set(&mut s, "weather.change_s", TuneValue::Float(20.0));
    let mut guest = send(&s.tuning);
    let mut states = std::collections::BTreeSet::new();
    let mut blew = 0u64;
    for tick in 1..=36_000u64 {
        match tick {
            6_000 => hold(&mut s, "Storm"),
            6_700 => hold(&mut s, "Breezy"), // in the middle of the storm's easing in
            7_100 => hold(&mut s, "HeavyStorm"),
            9_500 => hold(&mut s, "Drizzle"),
            12_000 => hold(&mut s, "Auto"),
            20_000 => set(&mut s, "wind.strength", TuneValue::Float(1.7)),
            _ => {}
        }
        // Only the wind's part of the tick: the rest of the server has nothing to do with it (and ten minutes of
        // whole ticks would take minutes).
        s.tick = tick;
        s.wind_begin_tick();
        if matches!(tick, 6_000 | 6_700 | 7_100 | 9_500 | 12_000 | 20_000) {
            guest = send(&s.tuning); // as `ServerMsg::Tuning` brings it, after a change
        }
        let window = WindField {
            rules: guest.field_rules(seed, size),
            weather: guest.weather_at(seed, tick),
            time: tick,
            sources: &[],
            shelter: Some(&map),
        };
        let server = s.wind_field();
        states.insert(server.weather.state.name());
        for k in 0..64u64 {
            // Places spread over the planet and its sky, moving about, the seam's both sides included.
            let x = (k * 131 + tick * 7) as f64 * 0.77 - 300.0;
            let y = 700.0 - ((k * 37 + tick) % 1400) as f64;
            let (a, b) = (server.seed_part(x, y), window.seed_part(x, y));
            assert_eq!(bits(&a), bits(&b), "tick {tick}, ({x}, {y})");
            assert_eq!(server.at(x, y), window.at(x, y), "tick {tick}, ({x}, {y})");
            blew += (a.vx != 0.0) as u64;
        }
    }
    assert!(
        states.len() >= 3,
        "the test saw several weathers: {states:?}"
    );
    assert!(
        blew > 1_000_000,
        "and wind most of the time: {blew} samples"
    );
}

/// Calm is the game without wind, to the last bit: a busy scene (falling sand, water, pieces breaking off, a player
/// running and jumping) comes out the same every tick in calm, with the wind off, and in a storm whose three "what it
/// pushes" settings are turned off. With them on, the same storm changes it.
#[test]
fn only_a_wind_that_pushes_changes_anything() {
    let run = |weather: &str, model: &str, pushes: bool| {
        let mut w = planet(4);
        let ground = 614;
        let mut fill = |x0: i64, y0: i64, wide: i64, tall: i64, m| {
            for y in y0..y0 + tall {
                for x in x0..x0 + wide {
                    w.set(x, y, m);
                }
            }
        };
        fill(300, ground - 80, 40, 30, Material::Sand);
        fill(400, ground - 60, 30, 30, Material::Water);
        fill(500, ground - 120, 48, 16, Material::Stone); // a slab with nothing under it
        let mut s = Server::new(w);
        s.add_player(0, 250.0, ground as f64 - 60.0);
        set(&mut s, "weather.change_s", TuneValue::Float(0.0));
        set(&mut s, "wind.model", TuneValue::Choice(model.into()));
        if !pushes {
            set(&mut s, "wind.pushes", TuneValue::Choice("Nothing".into()));
            set(&mut s, "wind.players", TuneValue::Choice("Never".into()));
            set(&mut s, "wind.particles", TuneValue::Float(0.0));
        }
        hold(&mut s, weather);
        s.wake_rect(280, ground - 140, 560, ground);
        let mut marks = Vec::new();
        for k in 0..240 {
            let input = sa_net::PlayerInput {
                move_x: 1,
                jump: k % 40 < 20,
                ..Default::default()
            };
            s.handle(ClientMsg::Input(0, input));
            s.tick();
            let me = s.players()[0];
            marks.push((s.world.fingerprint(), me.x.to_bits(), me.y.to_bits()));
        }
        (marks, s.wind_at(250.0, 100.0).vx, s.wind.stats)
    };
    let (storm, wind, seen) = run("Storm", "On", true);
    let (held, _, unused) = run("Storm", "On", false);
    let (calm, still, cost) = run("Calm", "On", true);
    let (off, none, _) = run("Storm", "Off", true);
    assert!(wind.abs() > 50.0, "it is blowing: {wind}");
    assert_eq!((still, none), (0.0, 0.0));
    assert!(calm.last() != calm.first(), "the scene moves");
    assert!(calm == off, "calm changed the world");
    assert!(held == off, "a storm that pushes nothing changed the world");
    assert!(storm != off, "a storm changed nothing");
    assert_eq!((unused.samples_max, cost.samples_max), (0, 0), "no looks");
    assert!(seen.samples_max > 0);
}

/// Picking a weather eases in from what blows now, over the change time; picking it again, or a setting that has
/// nothing to do with weather, doesn't start the easing again.
#[test]
fn a_change_of_weather_eases_in_once() {
    let mut s = Server::new(planet(9));
    s.tuning.weather.start_with(WeatherForce::Calm);
    s.tick();
    assert_eq!(s.wind_at(100.0, 0.0), WindSample::NONE);
    hold(&mut s, "Storm");
    let change = s.tuning.weather.change;
    assert_eq!(change.at_tick, 1);
    s.tick = 1_000;
    hold(&mut s, "Storm");
    set(&mut s, "wind.shelter", TuneValue::Bool(false));
    set(&mut s, "sim_speed", TuneValue::Int(2));
    assert_eq!(s.tuning.weather.change, change, "not a new change");
    s.wind_begin_tick();
    let half_way = s.wind.weather;
    assert_eq!(half_way.state, WeatherState::Storm);
    assert_eq!(half_way.from, WeatherState::Calm);
    assert!(half_way.base_px_s.abs() > 1.0 && half_way.base_px_s.abs() < 159.0);
    s.tick = 1 + 120 * 60;
    s.wind_begin_tick();
    assert_eq!(s.wind.weather.base_px_s.abs(), 160.0, "two minutes later");
    // Never more in one tick than the detector's line allows, here or across a second change.
    let line = s.wind_seen(0.0, 0.0).most_change.unwrap();
    let mut last = s.wind.weather.base_px_s;
    hold(&mut s, "Calm");
    for _ in 0..7_300 {
        s.tick += 1;
        s.wind_begin_tick();
        let now = s.wind.weather.base_px_s;
        assert!((now - last).abs() <= line, "{last} to {now}, line {line}");
        last = now;
    }
    assert_eq!(last, 0.0, "calm again");
}

/// Loading an F5 preset brings its weather, eased in on THIS world's clock: the stamp in the preset's own file (from
/// whatever world it was saved in) is never used.
#[test]
fn a_presets_weather_uses_this_worlds_clock() {
    let mut s = Server::new(planet(9));
    s.tuning.weather.start_with(WeatherForce::Calm);
    for _ in 0..5 {
        s.tick();
    }
    let mut preset = Tuning::default();
    preset.weather.force = WeatherForce::Storm;
    preset.weather.change.at_tick = 999_999;
    let load = |s: &mut Server, t: &Tuning| {
        let data = codec::to_bytes(t);
        s.handle(ClientMsg::SetTuning { data });
    };
    load(&mut s, &preset);
    assert_eq!(s.tuning.weather.force, WeatherForce::Storm);
    assert_eq!(s.tuning.weather.change.at_tick, 5);
    let change = s.tuning.weather.change;
    s.tick();
    load(&mut s, &preset); // the same weather again: nothing to ease
    assert_eq!(s.tuning.weather.change, change);
}

/// The local sources: added in order, indoors too, cleared together, no more than the most allowed, and none with the
/// wind off.
#[test]
fn local_sources_come_and_go() {
    let mut s = Server::new(planet(9));
    s.tuning.weather.start_with(WeatherForce::Calm);
    let fan = WindCmd::AddSource {
        x0: 100.0,
        y0: 100.0,
        x1: 200.0,
        y1: 200.0,
        vx: 0.0,
        vy: -300.0,
        edge_px: 0.0,
        strength: 0.5,
    };
    let send = |s: &mut Server, c| s.handle(ClientMsg::Debug(DebugCmd::Wind(c)));
    send(&mut s, fan);
    s.tick();
    assert_eq!(s.wind_at(150.0, 150.0).vy, -150.0);
    assert_eq!(s.wind_at(250.0, 150.0), WindSample::NONE);
    send(&mut s, fan);
    assert_eq!(s.wind_at(150.0, 150.0).vy, -300.0, "two add up");
    set(&mut s, "wind.model", TuneValue::Choice("Off".into()));
    assert_eq!(s.wind_at(150.0, 150.0), WindSample::NONE, "wind off");
    set(&mut s, "wind.model", TuneValue::Choice("On".into()));
    for _ in 0..MAX_SOURCES + 5 {
        send(&mut s, fan);
    }
    s.tick();
    assert_eq!(s.wind_seen(0.0, 0.0).stats.sources as usize, MAX_SOURCES);
    send(&mut s, WindCmd::ClearSources);
    assert_eq!(s.wind_at(150.0, 150.0), WindSample::NONE);
}

/// A ship put somewhere else in a storm (into orbit, or by a command) isn't spun: on that tick its piece still says the
/// old place, and the wind once pushed there, hundreds of px from the ship. Failed first, spinning at 53 degrees a second.
#[test]
fn a_ship_moved_in_a_storm_is_not_spun() {
    let mut s = Server::new(World::new_filled(WorldSize::SPIKE0, 0, Material::Air));
    set(&mut s, "weather.change_s", TuneValue::Float(0.0));
    hold(&mut s, "Storm");
    let plan = crate::ShipPlan {
        top_left: (4000, 100),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.tick();
    let to = sa_net::SpaceCmd::PlaceShip(1400.0, 0.0, 0.0);
    s.handle(ClientMsg::Debug(DebugCmd::Space(to)));
    for _ in 0..60 {
        s.tick();
        let spin = s.crumble.physics().unwrap().piece_motion(ship).unwrap();
        assert!(spin.spin.to_degrees().abs() < 0.01, "{}", spin.spin);
    }
    assert!(s.pieces()[&ship].velocity().0.abs() > 1.0, "it is blown");
}

/// The planet's own air decides where wind has anything to push with: thick at the ground, none in space.
#[test]
fn the_air_thins_out_to_nothing_in_space() {
    let s = Server::new(planet(9));
    let ground = s.tuning.planet.ground_y_px;
    let top = s.tuning.space.atmosphere_top_px;
    assert_eq!(s.wind_seen(0.0, ground).air, 1.0);
    let high = s.wind_seen(0.0, ground - top / 2.0).air;
    assert!(high > 0.0 && high < 1.0);
    assert_eq!(s.wind_seen(0.0, ground - top).air, 0.0);
}
