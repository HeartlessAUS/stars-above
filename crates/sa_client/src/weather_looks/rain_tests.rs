//! Tests for slice 4c: rain that lands on boats, ships and loose pieces, a drizzle that is only a few drips, and storms
//! in open sky exactly as they were.
//!
//! The rain is judged by a second, slower way of asking ([`Shown::cover`]): from a drawn pixel, walk up the drop's own
//! slant, row by row, and see whether anything solid of a body as it is drawn lies over it.

use super::tests::{SEED, TOP, VIEW, tuning, wind, world};
use super::*;
use crate::look::{Look, PiecePlace, pixel_turn::source_point};
use sa_net::{DebugCmd, PlayerInput, TuneValue};
use sa_server::wind::WeatherForce;
use sa_sim::wind::ShelterMap;

/// How far up a drop's slant [`Shown::cover`] looks (px).
const LOOK_UP: i64 = 400;

fn start(scenario: &str, weather: &str) -> Session {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let mut s = Session::start(dir, scenario).0;
    for (key, value) in [
        ("weather.change_s", TuneValue::Float(0.0)),
        ("weather.force", TuneValue::Choice(weather.into())),
    ] {
        let key = key.into();
        s.debug(DebugCmd::Set { key, value });
    }
    s
}

/// The window's view at this zoom, on `(x, y)`.
fn view_at((x, y): (f64, f64), zoom: f64) -> ViewRect {
    let (w, h) = (640.0 / zoom, 360.0 / zoom);
    ViewRect {
        x0: x - w,
        y0: y - h,
        x1: x + w,
        y1: y + h,
    }
}

/// One body as this frame draws it: its place, its size, every pixel that rain can't pass (hull and room water), and
/// which pixels are in a room (None: it has no rooms).
type ShownBody = (PiecePlace, (i64, i64), Vec<bool>, Option<Vec<bool>>);

/// All bodies as this frame draws them, and the planet's width (px).
struct Shown(Vec<ShownBody>, f64);

impl Shown {
    fn of(s: &Session, look: &Look) -> Shown {
        let bodies = s.pieces.values().map(|p| {
            let pose = s.piece_draw_pose(p);
            let at = look.place_piece((pose.x, pose.y), (p.w, p.h), pose.angle);
            let mut solid: Vec<bool> = p.cells.iter().map(|&c| c != 0).collect();
            solid
                .iter_mut()
                .zip(s.room_water_pixels(p.id).into_iter().flat_map(|w| w.2))
                .for_each(|(s, wet)| *s |= wet);
            let rooms = s.ship_room_pixels(p.id).map(|r| r.2);
            (at, (p.w, p.h), solid, rooms)
        });
        Shown(bodies.collect(), s.world.size().width_px() as f64)
    }

    /// The spot of body `k`'s own picture under the middle of world pixel (x, y). None: beside it.
    fn spot(&self, k: usize, x: i64, y: i64) -> Option<(i64, i64)> {
        let (at, (w, h), ..) = &self.0[k];
        let (cx, cy) = at.centre();
        let from_middle = (
            sa_world::shortest_dx(cx, x as f64 + 0.5, self.1),
            y as f64 + 0.5 - cy,
        );
        let (u, v) = source_point(from_middle, at.angle.sin_cos(), (*w as f64, *h as f64));
        let (u, v) = (u.floor() as i64, v.floor() as i64);
        ((0..*w).contains(&u) && (0..*h).contains(&v)).then_some((u, v))
    }

    /// Is some body solid there?
    fn solid(&self, x: i64, y: i64) -> bool {
        (0..self.0.len()).any(|k| {
            let (_, (w, _), solid, _) = &self.0[k];
            self.spot(k, x, y)
                .is_some_and(|(u, v)| solid[(v * w + u) as usize])
        })
    }

    /// Is this drop well under the sea's surface, with unbroken water over it? There is a slit of air in the world's
    /// water along a hull's edge (it is drawn as water), so the water a few px to either side counts too. What is in a
    /// body's room isn't in the sea, whatever the world's pixels say there.
    fn under_water(&self, world: &sa_world::World, d: &rain::Drop) -> bool {
        let (x, y) = (d.x.floor() as i64, d.y as i64);
        let in_room = |k: usize| {
            let (_, (w, _), _, rooms) = &self.0[k];
            let (spot, rooms) = (self.spot(k, x, y), rooms.as_ref());
            spot.is_some_and(|(u, v)| rooms.is_some_and(|r| r[(v * w + u) as usize]))
        };
        let wet = |dx| (0..=6).all(|up| world.get(x + dx, y - up) == sa_world::Material::Water);
        [-3, 0, 3].into_iter().any(wet) && !(0..self.0.len()).any(in_room)
    }

    /// Should a body have kept this drop out: is there anything solid up its slant, or where it is itself?
    fn cover(&self, d: &rain::Drop) -> bool {
        (0..LOOK_UP).any(|k| {
            let column = (d.x - d.lean * k as f64).floor() as i64;
            self.solid(column, d.y.floor() as i64 - k)
        })
    }

    /// Everything that must be true of the rain on every frame. Returns how many splashes are on bodies. `sea`: the
    /// world, to look for rain under water too. (None only while the sea spills over a rim as a thin sheet with air
    /// under it: rain may fall into that.)
    fn judge(&self, looks: &WindLooks, sea: Option<&sa_world::World>, when: &str) -> usize {
        let covered = looks.rain.drops.iter().filter(|d| self.cover(d)).count();
        assert_eq!(covered, 0, "{when}: drops in or under a body");
        let drops = looks.rain.drops.iter();
        let sunk = drops.filter(|d| sea.is_some_and(|w| self.under_water(w, d)));
        assert_eq!(sunk.count(), 0, "{when}: drops under water");
        assert_eq!(looks.rain_inside, 0, "{when}: what detector #37 counts");
        let on_ground = looks.rain.splashes.len() - looks.rain.on_bodies;
        for p in &looks.rain.splashes[on_ground..] {
            let on_it = (-1..=1).any(|dx| (0..=2).any(|dy| self.solid(p.x + dx, p.y + dy)));
            assert!(
                on_it,
                "{when}: a splash hangs in the air at {}, {}",
                p.x, p.y
            );
        }
        looks.rain.on_bodies
    }
}

/// Stones in the pond of storm-camp, sinking and lying on its bottom: the rain ends on the water over them.
#[test]
fn no_rain_under_water_onto_a_sunken_stone() {
    // (Calm until the stone is in the pond: a storm would blow it past.)
    let mut s = start("storm-camp", "Calm");
    s.debug(DebugCmd::Particles(sa_net::ParticleCmd::Settle(false)));
    let mut looks = WindLooks::default();
    let look = Look::default();
    let mut sunk = 0;
    for tick in 0..900 {
        if tick == 70 {
            let (key, value) = (
                "weather.force".into(),
                TuneValue::Choice("HeavyStorm".into()),
            );
            s.debug(DebugCmd::Set { key, value });
        }
        s.step(PlayerInput::default());
        let Some(stone) = s.pieces.get(&4) else {
            continue; // before the first tick
        };
        let (x, y) = (stone.pose.x, stone.pose.y);
        let over = s.world.get(x as i64, y as i64 - 2 * stone.h);
        sunk += (over == sa_world::Material::Water) as u32;
        let view = view_at((x, y - 60.0), 2.0);
        looks.follow(&mut s, view, &LookChoices::default(), &look);
        Shown::of(&s, &look).judge(&looks, Some(&s.world), &format!("tick {tick}"));
    }
    assert!(sunk > 300, "under water for {sunk} ticks");
}

/// The harbour boat in a storm and a heavy storm, afloat and then tipped over: no drop in its hull or its rooms, none in
/// the water under it, and splashes on its roof and deck.
#[test]
fn no_rain_inside_the_harbour_boat() {
    for weather in ["Storm", "HeavyStorm"] {
        let mut s = start("harbour", weather);
        let mut looks = WindLooks::default();
        let look = Look::default();
        let (mut splashes, mut drops) = (0, 0);
        for tick in 0..400 {
            if tick == 200 {
                let tip = sa_net::FloatingCmd::Tip { ship: 0, deg: 25.0 };
                s.debug(DebugCmd::Floating(tip));
            }
            s.step(PlayerInput::default());
            let boat = s.pieces.values().next().expect("the boat").pose;
            let view = view_at((boat.x, boat.y), 2.0);
            looks.follow(&mut s, view, &LookChoices::default(), &look);
            splashes += Shown::of(&s, &look).judge(
                &looks,
                Some(&s.world),
                &format!("{weather}, tick {tick}"),
            );
            drops += looks.rain.drops.len();
        }
        assert!(
            drops > 5_000 && splashes > 1_000,
            "{weather}: {drops} drops, {splashes} splashes"
        );
    }
}

/// A ship sliding at 300 px/s and rolling 20 degrees either way, drawn more often than the world ticks: on every single
/// frame, in every look, the rain ends on the roof as that frame draws it. And no dry gap: rain reaches right down to it.
#[test]
fn rain_lands_on_a_flying_ship_on_every_frame() {
    for look in [
        Look::default(),
        Look::from_words("all", "rotsprite", "smooth", 0),
    ] {
        let mut s = start("aboard-pad", "HeavyStorm");
        let path = sa_net::TestPath::SlideRoll {
            lift_px: 80.0,
            speed: 300.0,
            roll_deg: 20.0,
            period_s: 2.0,
        };
        s.debug(DebugCmd::Floating(sa_net::FloatingCmd::TestPath(path)));
        let mut looks = WindLooks::default();
        let (mut splashes, mut close, mut between) = (0, 0, 0);
        for frame in 0..1_100 {
            let ticks = s.update(1.0 / 144.0, PlayerInput::default());
            let Some(ship) = s.pieces.values().next().map(|p| p.pose) else {
                continue; // before the first tick
            };
            let view = view_at((ship.x, ship.y), 3.0);
            looks.follow(&mut s, view, &LookChoices::default(), &look);
            let shown = Shown::of(&s, &look);
            splashes += shown.judge(&looks, Some(&s.world), &format!("{look:?}, frame {frame}"));
            between += (ticks == 0) as u32;
            // A drop falls 11 px a tick, so some are always about to hit.
            close += (looks.rain.drops.iter())
                .filter(|d| {
                    let below = |k: i64| (d.x + d.lean * k as f64).floor() as i64;
                    (1..=3).any(|k| shown.solid(below(k), d.y as i64 + k))
                })
                .count();
        }
        println!("{look:?}: {splashes} splashes, {close} drops 3 px over it, {between} frames");
        assert!(splashes > 500 && close > 300 && between > 300);
    }
}

/// With its deck cut open rain falls into the boat's bow hold, down to the floor or the water in it; the stern hold
/// beside it stays dry.
#[test]
fn an_open_hold_gets_rain_and_a_closed_one_stays_dry() {
    let mut s = start("harbour", "HeavyStorm");
    let look = Look::default();
    s.step(PlayerInput::default());
    let open = |s: &mut Session, bx| {
        let hole = sa_net::FloatingCmd::OpenHole { ship: 0, bx, by: 4 };
        s.debug(DebugCmd::Floating(hole));
    };
    (1..=5).for_each(|bx| open(&mut s, bx));
    let mut looks = WindLooks::default();
    let [mut bow, mut stern, mut lowest, mut lowest_wet] = [0_i64; 4];
    for tick in 0..900 {
        if tick == 450 {
            let fill = sa_net::FloatingCmd::FillRoom {
                ship: 0,
                room: 2,
                px: 700,
            };
            s.debug(DebugCmd::Floating(fill));
        }
        s.step(PlayerInput::default());
        let boat = s.pieces.values().next().expect("the boat").pose;
        looks.follow(
            &mut s,
            view_at((boat.x, boat.y), 3.0),
            &LookChoices::default(),
            &look,
        );
        let shown = Shown::of(&s, &look);
        let sea = (tick < 450).then_some(&s.world); // from then on the flooded boat lies so low that the sea spills in
        shown.judge(&looks, sea, &format!("tick {tick}"));
        for d in &looks.rain.drops {
            // The boat is the first body; its holds are rows 40 to 63, the bow's columns 8 to 63.
            let Some((u, v)) = shown.spot(0, d.x.floor() as i64, d.y as i64) else {
                continue;
            };
            if (40..64).contains(&v) {
                bow += (u < 64) as i64;
                stern += (u >= 72) as i64;
                let deepest = if tick < 450 {
                    &mut lowest
                } else {
                    &mut lowest_wet
                };
                *deepest = v.max(*deepest);
            }
        }
    }
    println!("{bow} drops in the bow hold, {stern} in the stern; row {lowest}, then {lowest_wet}");
    assert!(bow > 200 && stern == 0);
    assert!(lowest >= 62 && lowest_wet < 60, "{lowest}, {lowest_wet}");
}

/// Every pixel of every streak as this frame draws it, that lies in a hull or a room of a body as this frame draws it.
/// (Asked of [`Shown`], not of the pictures the streaks themselves ask.)
fn streaks_in_bodies(looks: &WindLooks, shown: &Shown) -> usize {
    let in_room = |x, y| {
        (0..shown.0.len()).any(|k| {
            let (_, (w, _), _, rooms) = &shown.0[k];
            let spot = shown.spot(k, x, y);
            spot.is_some_and(|(u, v)| rooms.as_ref().is_some_and(|r| r[(v * w + u) as usize]))
        })
    };
    let drawn = looks.streaks.list.iter().flat_map(|s| s.pixels());
    drawn
        .filter(|&(x, y)| shown.solid(x, y) || in_room(x, y))
        .count()
}

/// Fix run 22: wind streaks end at the harbour's boats, afloat and tipped over, and never start in their rooms;
/// there are as good as always some about. Before, thousands of their pixels were drawn across the hulls.
#[test]
fn no_wind_streak_crosses_the_harbour_boat() {
    let mut s = start("harbour", "HeavyStorm");
    let (mut looks, look) = (WindLooks::default(), Look::default());
    let (mut inside, mut seen) = (0, 0);
    for tick in 0..900 {
        if tick == 300 {
            let tip = sa_net::FloatingCmd::Tip { ship: 0, deg: 25.0 };
            s.debug(DebugCmd::Floating(tip));
        }
        s.step(PlayerInput::default());
        let boat = s.pieces.values().next().expect("the boat").pose;
        let view = view_at((boat.x, boat.y), 2.0);
        looks.follow(&mut s, view, &LookChoices::default(), &look);
        inside += streaks_in_bodies(&looks, &Shown::of(&s, &look));
        seen += (looks.streaks.list.iter())
            .map(|k| k.pixels().count())
            .sum::<usize>();
    }
    println!("{seen} streak pixels, {inside} of them in a body");
    assert_eq!(inside, 0, "streak pixels in a hull or a room");
    assert!(seen > 20_000, "{seen} pixels");
}

/// The same for a ship sliding at 300 px/s and rolling, on every frame, also those between two ticks, in both looks.
#[test]
fn no_wind_streak_crosses_a_flying_ship_on_any_frame() {
    for look in [
        Look::default(),
        Look::from_words("all", "rotsprite", "smooth", 0),
    ] {
        let mut s = start("aboard-pad", "HeavyStorm");
        let path = sa_net::TestPath::SlideRoll {
            lift_px: 80.0,
            speed: 300.0,
            roll_deg: 20.0,
            period_s: 2.0,
        };
        s.debug(DebugCmd::Floating(sa_net::FloatingCmd::TestPath(path)));
        let mut looks = WindLooks::default();
        let (mut inside, mut seen, mut cut, mut between) = (0, 0, 0, 0);
        for _ in 0..1_100 {
            let ticks = s.update(1.0 / 144.0, PlayerInput::default());
            let Some(ship) = s.pieces.values().next().map(|p| p.pose) else {
                continue; // before the first tick
            };
            let view = view_at((ship.x, ship.y), 3.0);
            looks.follow(&mut s, view, &LookChoices::default(), &look);
            inside += streaks_in_bodies(&looks, &Shown::of(&s, &look));
            seen += looks.streaks.list.len();
            let short = |k: &&streaks::Streak| k.pixels().count() < k.len().round() as usize;
            cut += looks.streaks.list.iter().filter(short).count();
            between += (ticks == 0) as u32;
        }
        println!("{look:?}: {seen} streaks, {cut} cut short, {inside} pixels in the ship");
        assert_eq!(inside, 0, "{look:?}");
        assert!(
            seen > 1_000 && cut > 0 && between > 300,
            "{seen}, {cut}, {between}"
        );
    }
}

/// A number for everything rain draws over many ticks, a bit different if any drop or splash is.
fn fingerprint(weather: WeatherForce, view: ViewRect) -> u64 {
    let w = world();
    let map = ShelterMap::of(&w);
    let t = tuning(weather);
    let mut rain = Rain::default();
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |v: u64| h = (h ^ v).wrapping_mul(0x0100_0000_01b3);
    for tick in (0..900).chain(50_000..50_100) {
        let slide = (tick % 300) as f64 / 2.0; // the camera moves too
        let view = ViewRect {
            x0: view.x0 + slide,
            x1: view.x1 + slide,
            ..view
        };
        rain.step(view, &w, &map, &wind(&t, &w, tick, &map), 1.0);
        for d in &rain.drops {
            add(d.x.to_bits());
            add(d.y.to_bits());
            add(d.len as u64 * 4 + d.bright as u64 * 2 + d.pour as u64);
        }
        for p in &rain.splashes {
            add(p.x as u64);
            add(p.y as u64);
            add(p.age.to_bits() ^ p.pour as u64);
        }
    }
    h
}

/// "Heavy rain looks good": where no body is about, a storm and a heavy storm draw exactly the drops they drew before
/// slice 4c. (The numbers were made with the code before it.)
#[test]
fn storms_in_open_sky_are_bit_for_bit_what_they_were() {
    let wide = ViewRect {
        x0: -500.0,
        y0: TOP as f64 - 560.0,
        x1: 780.0,
        y1: TOP as f64 + 160.0,
    };
    let got = [WeatherForce::Storm, WeatherForce::HeavyStorm]
        .map(|f| [fingerprint(f, VIEW), fingerprint(f, wide)]);
    // (Made with the code of slice 4b.)
    let before = [
        [0x94ce_2bdc_2731_c3ff, 0x63c9_f3a7_7bb5_e208],
        [0x4c1a_26a8_e9b9_2e0a, 0x5953_0081_5d50_987a],
    ];
    assert_eq!(got, before, "{got:#x?}");
}

/// The harbour with six bodies: its two boats and four loose pieces, all in view at zoom 1.
fn six_bodies(weather: &str) -> Session {
    let mut s = start("harbour", weather);
    let mut sc = s.scenario.clone();
    for x in [-52, -14] {
        let mut more = sc.pieces[0].clone();
        more.x = x;
        sc.pieces.push(more);
    }
    s.load("six".into(), sc);
    for (key, value) in [
        ("weather.change_s", TuneValue::Float(0.0)),
        ("weather.force", TuneValue::Choice(weather.into())),
    ] {
        let key = key.into();
        s.debug(DebugCmd::Set { key, value });
    }
    s.debug(DebugCmd::Particles(sa_net::ParticleCmd::Settle(false))); // a stone at rest stays a body
    s
}

/// What the looks cost a window over a harbour with six bodies in a heavy storm (medians): the frame after a tick, and
/// a frame between two ticks. `cargo test --release -p sa_client --lib what_rain_on_bodies_costs -- --ignored
/// --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn what_rain_on_bodies_costs() {
    for zoom in [3.0, 1.0, 0.5] {
        let mut s = six_bodies("HeavyStorm");
        let mut looks = WindLooks::default();
        let mut times = [Vec::new(), Vec::new()];
        for tick in 0..900 {
            s.step(PlayerInput::default());
            let boat = s.pieces.values().next().expect("the boat").pose;
            let view = view_at((boat.x, boat.y), zoom);
            for part in &mut times {
                let clock = std::time::Instant::now();
                looks.follow(&mut s, view, &LookChoices::default(), &Look::default());
                if tick > 100 {
                    part.push(clock.elapsed().as_nanos() as f64 / 1000.0);
                }
            }
        }
        let [tick, between] = times.map(|mut t| {
            t.sort_by(f64::total_cmp);
            (t[t.len() / 2], t[t.len() * 99 / 100])
        });
        println!(
            "zoom {zoom}: {} bodies, {} drops | after a tick {:.1} us (p99 {:.1}) | between ticks {:.2} us (p99 {:.2})",
            s.pieces.len(),
            looks.rain.drops.len(),
            tick.0,
            tick.1,
            between.0,
            between.1
        );
    }
}

/// Drizzle at the three nearest zooms, as the window would show it: how many drops there are on each tick, and for
/// every column of sky the ticks a new drop came by.
fn drizzle_seen(zoom: f64, ticks: u64) -> (Vec<usize>, Vec<Vec<u64>>) {
    let w = world();
    let map = ShelterMap::of(&w);
    let t = tuning(WeatherForce::Drizzle);
    let view = view_at((1_400.0, TOP as f64 - 300.0 / zoom), zoom);
    let mut rain = Rain::default();
    let row = view.y0 + 40.0;
    let (mut counts, mut passed) = (Vec::new(), std::collections::BTreeMap::new());
    for tick in 1..=ticks {
        rain.step(view, &w, &map, &wind(&t, &w, tick, &map), 1.0);
        counts.push(rain.drops.len());
        for d in rain.drops.iter().filter(|d| d.y >= row && d.y < row + 7.0) {
            // The lane it is in: where it crosses the row.
            let lane = ((d.x - (d.y - row) * d.lean) / 3.0).floor() as i64;
            passed.entry(lane).or_insert_with(Vec::new).push(tick);
        }
    }
    (counts, passed.into_values().collect())
}

/// Hearty: "make rain amount entirely random on low, so only a few drips come randomly". Few drops at every zoom, now
/// and then hardly any, now and then more; and nowhere do they come one after the other in an even beat.
#[test]
fn a_drizzle_is_a_few_random_drips() {
    for (zoom, most_usual) in [(3.0, 9.0), (2.0, 18.0), (1.0, 60.0)] {
        let (counts, lanes) = drizzle_seen(zoom, 7_200);
        let mean = counts.iter().sum::<usize>() as f64 / counts.len() as f64;
        let share = |f: &dyn Fn(f64) -> bool| {
            counts.iter().filter(|&&c| f(c as f64)).count() as f64 / counts.len() as f64
        };
        let (hardly, plenty) = (share(&|c| c <= mean / 4.0), share(&|c| c >= mean * 1.6));
        println!("zoom {zoom}: {mean:.1} drops, hardly any {hardly:.2}, plenty {plenty:.2}");
        assert!(mean > most_usual / 6.0 && mean < most_usual, "{mean} drops");
        assert!(hardly > 0.05 && plenty > 0.05, "{hardly} and {plenty}");
        // An even beat would be the same time between one drop and the next, over and over: how far the gaps of each
        // stretch of sky are from its usual gap, all stretches together. (Steady lanes: about 0. Pure chance: 0.74.)
        let (mut off, mut all) = (0.0, 0.0);
        for passed in lanes.iter().filter(|p| p.len() >= 5) {
            let gaps: Vec<f64> = passed.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
            let usual = gaps.iter().sum::<f64>() / gaps.len() as f64;
            off += gaps.iter().map(|g| (g - usual).abs() / usual).sum::<f64>();
            all += gaps.len() as f64;
        }
        println!("zoom {zoom}: gaps {:.2} off the beat", off / all);
        assert!(all > 100.0 && off / all > 0.5, "an even beat");
    }
}

/// Every window draws the same drizzle, whenever it began to look.
#[test]
fn every_window_has_the_same_drizzle() {
    let w = world();
    let map = ShelterMap::of(&w);
    let t = tuning(WeatherForce::Drizzle);
    let (mut long, mut late) = (Rain::default(), Rain::default());
    let mut seen = 0;
    for tick in 1..=2_000 {
        let now = wind(&t, &w, tick, &map);
        long.step(VIEW, &w, &map, &now, 1.0);
        if tick >= 1_500 {
            late.step(VIEW, &w, &map, &now, 1.0);
            assert_eq!((&long.drops, &long.splashes), (&late.drops, &late.splashes));
            seen += late.drops.len();
        }
    }
    assert!(seen > 100, "{seen}");
    assert_eq!(SEED, w.seed());
}
