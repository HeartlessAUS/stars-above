//! Tests for the grass: where shoots stand (pure), how one moves (pure), and a whole field in the wind.

use super::shoots::{FLOWERS, Placer, Wall, roots_in};
use super::sway::{Blade, drive_of, spring_of};
use super::*;
use sa_server::Tuning;
use sa_server::wind::WeatherForce;
use sa_sim::wind::ShelterMap;
use sa_world::{Material, WorldSize, generate};

const SEED: u64 = 11;
/// The flat test field's grass row.
const TOP: i64 = 800;

fn size() -> WorldSize {
    WorldSize {
        chunks_x: 32,
        chunks_y: 16,
    }
}

/// A flat field of grass, `TOP` px down, all round a small planet.
fn field() -> World {
    let mut w = World::new_filled(size(), SEED, Material::Air);
    for x in 0..size().width_px() {
        for y in TOP..TOP + 8 {
            w.set(x, y, Material::Grass);
        }
    }
    w
}

/// Long grass everywhere: the field that shows most.
fn long() -> GrassLook {
    GrassLook {
        long_share: 1.0,
        ..Default::default()
    }
}

/// The game's own wind, in this weather from tick 0, with the ground at the field's height.
fn tuning(weather: WeatherForce) -> Tuning {
    let mut t = Tuning::default();
    t.weather.start_with(weather);
    t.planet.ground_y_px = TOP as f64;
    t
}

fn wind<'a>(t: &Tuning, tick: u64, shelter: Option<&'a ShelterMap>) -> WindField<'a> {
    WindField {
        rules: t.field_rules(SEED, size()),
        weather: t.weather_at(SEED, tick),
        time: tick,
        sources: &[],
        shelter,
    }
}

fn ground<'a>(world: &'a World, materials: &'a MaterialTable) -> Ground<'a> {
    Ground {
        world,
        materials,
        generation: 1,
        materials_version: 0,
    }
}

/// A view `wide` px wide round world column `x`, with the field in its middle.
fn view(x: f64, wide: f64) -> ViewRect {
    ViewRect {
        x0: x - wide / 2.0,
        y0: TOP as f64 - 120.0,
        x1: x + wide / 2.0,
        y1: TOP as f64 + 120.0,
    }
}

/// Run a field for `ticks` in `weather`; `passers` says who is where on each tick.
fn run(
    grass: &mut GrassField,
    world: &World,
    weather: WeatherForce,
    view: ViewRect,
    ticks: std::ops::Range<u64>,
    passers: impl Fn(u64) -> Vec<Passer>,
) {
    let (t, table) = (tuning(weather), MaterialTable::builtin());
    let map = ShelterMap::of(world);
    for tick in ticks {
        let w = wind(&t, tick, Some(&map));
        grass.step(view, ground(world, &table), &w, &passers(tick));
    }
}

fn nobody(_: u64) -> Vec<Passer> {
    Vec::new()
}

// ---- where shoots stand ----

/// The settings mean what they say: half the columns grow one, an eighth of the ground is long grass in patches, three
/// in a hundred have a flower, lengths and widths stay in their ranges, and the same seed gives the same grass.
#[test]
fn the_seed_places_shoots_as_the_settings_say() {
    let width = 8192;
    let look = GrassLook::default();
    let (a, b) = (
        Placer::new(look, 5, width as f64),
        Placer::new(look, 5, width as f64),
    );
    let (mut shoots, mut long, mut flowers, mut wide, mut lens) = (0, 0, 0, 0, vec![0; 50]);
    for x in 0..width {
        assert_eq!(a.at(x), b.at(x), "column {x}");
        let patch = a.long_depth(x) > 0.0;
        long += patch as i64;
        let Some(p) = a.at(x) else { continue };
        shoots += 1;
        flowers += p.flower.is_some() as i64;
        wide += (p.wide == 2) as i64;
        assert!(p.flower.is_none_or(|f| FLOWERS.contains(&f)));
        lens[p.len as usize] += 1;
        let (lo, hi) = if patch { look.long_px } else { look.short_px };
        assert!((lo..=hi).contains(&p.len), "column {x}: {p:?}");
        assert!((1..=2).contains(&p.wide));
    }
    let share = |n: i64, of: i64| n as f64 / of as f64;
    assert!((share(shoots, width) - 0.5).abs() < 0.03, "{shoots}");
    assert!((share(long, width) - 0.12).abs() < 0.02, "{long}");
    assert!((share(flowers, shoots) - 0.03).abs() < 0.012, "{flowers}");
    assert!((0.15..0.45).contains(&share(wide, shoots)), "{wide}");
    // Every length there can be is there: "various lengths to test".
    assert!(lens[2..=5].iter().all(|&n| n > 0), "{lens:?}");
    assert!(
        lens[8..=24].iter().filter(|&&n| n > 0).count() > 12,
        "{lens:?}"
    );
    let other = Placer::new(look, 6, width as f64);
    assert!(
        (0..width).any(|x| a.at(x) != other.at(x)),
        "another seed, other grass"
    );
}

/// Shares of 0 and 1, and lengths the wrong way round, are fine too.
#[test]
fn the_edges_of_the_settings_place_what_they_say() {
    let place = |look| Placer::new(look, 3, 2048.0);
    let d = GrassLook::default();
    let none = place(GrassLook { density: 0.0, ..d });
    assert!((0..2048).all(|x| none.at(x).is_none()));
    let all = place(GrassLook {
        density: 1.0,
        long_share: 1.0,
        long_px: (30, 4),
        flower_chance: 0.0,
        ..d
    });
    assert!((0..2048).all(|x| all.at(x).is_some_and(|p| p.len == 30 && p.flower.is_none())));
    let short = place(GrassLook {
        density: 1.0,
        long_share: 0.0,
        ..d
    });
    assert!((0..2048).all(|x| short.at(x).is_some_and(|p| p.len <= 5)));
}

/// On a real planet, shoots stand on the ground line; digging a pixel or a pit away grows none further down, covering
/// the grass takes it away, and a grass block someone places has some.
#[test]
fn dug_and_covered_ground_loses_its_grass_at_once() {
    let mut w = generate(3, size());
    let line = w.natural_back().top.clone();
    let x = (0..size().width_px())
        .find(|&x| {
            (x - 12..x + 12).all(|k| {
                let k = k.rem_euclid(size().width_px());
                w.get(k, line[k as usize] as i64) == Material::Grass
                    && line[k as usize] == line[x as usize]
            })
        })
        .expect("a flat bit of grass");
    let y = line[x as usize] as i64;
    let has = |w: &World, x: i64, y: i64| {
        roots_in(w, x.div_euclid(CHUNK_PX), y.div_euclid(CHUNK_PX)).contains(&(x, y))
    };
    assert!(has(&w, x, y), "grass on the ground line");
    for k in x - 4..x + 4 {
        for down in 0..3 {
            w.set(k, y + down, Material::Air);
        }
    }
    for down in 0..8 {
        assert!(!has(&w, x, y + down), "{down} px down a pit");
    }
    assert!(has(&w, x + 8, y), "beside the pit it still grows");
    w.set(x + 8, y - 1, Material::Stone);
    assert!(!has(&w, x + 8, y), "covered");
    // A grass block on a pole: its top row grows some, its other rows (even bare ones) don't.
    let (bx, by) = (x.div_euclid(8) * 8, (y - 80).div_euclid(8) * 8);
    for k in 0..64 {
        w.set(bx + k % 8, by + k / 8, Material::Grass);
    }
    assert!(has(&w, bx + 3, by));
    w.set(bx + 3, by, Material::Air);
    assert!(!has(&w, bx + 3, by + 1));
}

// ---- one shoot ----

fn blade(len: f32) -> Blade {
    Blade {
        len,
        rest: 0.0,
        spring: spring_of(len, 1.0),
        walls: [Wall {
            free: f32::INFINITY,
            tall: 0.0,
        }; 2],
    }
}

/// Nothing a player can set makes a shoot blow up: 2 to 12 points, any length, limp to stiff, the wind snapping round
/// every few ticks and hard knocks. Every point is always its exact distance from the one below, unless the ground or
/// a wall is holding it.
#[test]
fn a_shoot_is_steady_with_every_setting() {
    for n in 1..MOST_NODES {
        for len in [1.0f32, 5.0, 16.0, 48.0] {
            for stiffness in [0.0, 1.0, 5.0] {
                let b = blade(len);
                let mut now = vec![[0.0; 2]; n];
                b.settle(&mut now, 0.0, 1.0);
                let mut before = now.clone();
                for tick in 0..600 {
                    let gust = if tick / 7 % 2 == 0 { 400.0 } else { -400.0 };
                    let kick = if tick % 90 == 0 { 40.0 } else { 0.0 };
                    let ok = b.step(&mut now, &mut before, drive_of(gust), stiffness, |p| {
                        p[0] += kick
                    });
                    let what = format!("{n} points, {len} px, stiffness {stiffness}, tick {tick}");
                    assert!(ok.is_some(), "{what}: broke");
                    let mut from = [0.0f32; 2];
                    for p in &now {
                        let d = (p[0] - from[0]).hypot(p[1] - from[1]);
                        let part = len / n as f32;
                        assert!(p[1] >= 0.5 - 1e-4, "{what}: in the ground: {p:?}");
                        assert!(d <= part + 0.51, "{what}: {d} px apart, not {part}");
                        from = *p;
                    }
                }
            }
        }
    }
}

/// A steady wind holds a shoot over, more in a stronger one, less when it is stiffer; without wind it comes back
/// upright within two seconds.
#[test]
fn a_shoot_leans_with_the_wind_and_stands_up_again() {
    let settled = |speed: f32, stiffness: f32| {
        let b = blade(16.0);
        let mut now = [[0.0, 0.0]; 3];
        b.settle(&mut now, 0.0, 1.0);
        let mut before = now;
        for _ in 0..240 {
            b.step(&mut now, &mut before, drive_of(speed), stiffness, |_| ());
        }
        let blown = b.lean_deg(now[2]);
        for _ in 0..120 {
            b.step(&mut now, &mut before, 0.0, stiffness, |_| ());
        }
        assert!(b.lean_deg(now[2]).abs() < 1.0, "back up: {now:?}");
        blown
    };
    let (breeze, wind, storm) = (settled(24.0, 1.0), settled(60.0, 1.0), settled(120.0, 1.0));
    println!("breeze {breeze:.0}, wind {wind:.0}, storm {storm:.0} degrees");
    assert!((3.0..15.0).contains(&breeze), "{breeze}");
    assert!((15.0..40.0).contains(&wind), "{wind}");
    assert!((40.0..70.0).contains(&storm), "{storm}");
    assert!(settled(-120.0, 1.0) < -40.0, "the other way");
    assert!(settled(120.0, 3.0) < storm - 10.0, "stiffer leans less");
}

/// A shoot beside a wall lies against it, not in it.
#[test]
fn a_shoot_never_leans_into_a_wall() {
    let mut b = blade(16.0);
    b.walls[1] = Wall {
        free: 3.0,
        tall: 40.0,
    };
    let mut now = [[0.0, 0.0]; 3];
    b.settle(&mut now, 0.0, 1.0);
    let mut before = now;
    for _ in 0..200 {
        assert!(
            b.step(&mut now, &mut before, drive_of(200.0), 1.0, |_| ())
                .is_some()
        );
        assert!(now.iter().all(|p| p[0] <= 3.0), "{now:?}");
    }
    assert!(now[2][0] > 2.5, "it leans on the wall: {now:?}");
}

/// Something that isn't a number is noticed, counted by the caller, and the shoot stands up again.
#[test]
fn a_broken_shoot_is_stood_up_again() {
    let b = blade(16.0);
    let mut now = [[f32::NAN, 3.0]; 3];
    let mut before = now;
    assert_eq!(b.step(&mut now, &mut before, 1.0, 1.0, |_| ()), None);
    assert!(b.step(&mut now, &mut before, 1.0, 1.0, |_| ()).is_some());
}

// ---- a field of it ----

/// The grass's lean, averaged over each of `cells` stretches of 16 px from column `from` on.
fn profile(g: &GrassField, from: i64, cells: usize) -> Vec<f64> {
    let mut sum = vec![(0.0, 0); cells];
    for (x, _, _, lean) in g.leans() {
        let k = (x - from).div_euclid(16);
        if (0..cells as i64).contains(&k) {
            sum[k as usize].0 += lean;
            sum[k as usize].1 += 1;
        }
    }
    sum.iter().map(|&(s, n)| s / n.max(1) as f64).collect()
}

/// What grass is for: Hearty's "that wavyness that moves over grass, not at the same time". In a storm nearly
/// everything leans with the wind, but never all alike; and the pattern of who leans most moves along with the wind.
#[test]
fn a_gust_rolls_across_the_field() {
    let world = field();
    let mut g = GrassField::default();
    g.set_look(long());
    let v = view(1000.0, 1200.0);
    run(&mut g, &world, WeatherForce::Storm, v, 0..180, nobody);
    let base = tuning(WeatherForce::Storm).weather_at(SEED, 0).base_px_s;
    let (mut n, mut over) = (0, 0);
    for (.., lean) in g.leans() {
        n += 1;
        over += (lean * base.signum() >= 10.0) as i32;
    }
    assert!(
        over as f64 >= 0.9 * n as f64,
        "{over} of {n} lean 10 degrees"
    );
    let (cells, gap) = (70, 12u64);
    let (mut spreads, mut slides) = (Vec::new(), Vec::new());
    for k in 0..12 {
        let before = profile(&g, 440, cells);
        let from = 180 + k * gap;
        run(
            &mut g,
            &world,
            WeatherForce::Storm,
            v,
            from..from + gap,
            nobody,
        );
        let after = profile(&g, 440, cells);
        let least = before.iter().fold(f64::MAX, |a, b| a.min(b.abs()));
        let most = before.iter().fold(0.0f64, |a, b| a.max(b.abs()));
        spreads.push(most - least);
        // Which slide (cells) makes the old pattern look most like the new one?
        let like = |by: i64| -> f64 {
            (6..cells as i64 - 6)
                .map(|c| (after[c as usize] - before[(c - by) as usize]).powi(2))
                .sum()
        };
        let best = (-6..=6).min_by(|&a, &b| like(a).total_cmp(&like(b)));
        slides.push(best.unwrap_or(0));
    }
    println!("spread (degrees): {spreads:.0?}; slides (16 px cells in {gap} ticks): {slides:?}");
    let spread = spreads.iter().sum::<f64>() / spreads.len() as f64;
    assert!(
        spread > 25.0,
        "a gust must stand out from a lull: {spreads:?}"
    );
    // 200 px/s for 12 ticks is 40 px: 2 or 3 cells, downwind, nearly every time.
    let good = (slides.iter())
        .filter(|&&s| (2..=3).contains(&(s * base.signum() as i64)))
        .count();
    assert!(good >= 10, "the wave rolls with the wind: {slides:?}");
}

/// After a storm, calm grass stands within 2 degrees of its rest in 5 seconds, comes to rest, and then costs nothing:
/// no look at the wind, no point moved. Someone walking in wakes only the grass near them.
#[test]
fn calm_grass_comes_to_rest_and_costs_nothing() {
    let world = field();
    let mut g = GrassField::default();
    g.set_look(long());
    let v = view(1000.0, 600.0);
    run(&mut g, &world, WeatherForce::Storm, v, 0..120, nobody);
    assert!(g.stats.wind_looks > 0 && g.stats.moved == g.stats.shoots);
    run(&mut g, &world, WeatherForce::Calm, v, 120..420, nobody);
    let worst = g.leans().map(|l| l.3.abs()).fold(0.0, f64::max);
    assert!(worst < 2.0, "{worst} degrees");
    run(&mut g, &world, WeatherForce::Calm, v, 420..900, nobody);
    assert!(g.stats.shoots > 200, "{:?}", g.stats);
    let did = (g.stats.moved, g.stats.node_steps, g.stats.wind_looks);
    assert_eq!(did, (0, 0, 0));
    run(&mut g, &world, WeatherForce::Calm, v, 900..901, |_| {
        vec![walker(1000.0, 90.0)]
    });
    assert!(g.stats.moved > 0 && g.stats.moved < g.stats.shoots / 2);
    assert_eq!(g.stats.resets, 0);
}

/// Somebody as big as a player, walking on the field at `vx` px/s.
fn walker(x: f64, vx: f64) -> Passer {
    Passer {
        x,
        y: TOP as f64 - 11.0,
        half_w: 5.0,
        half_h: 11.0,
        vx,
        vy: 0.0,
    }
}

/// Hearty's "grass get knocked and swayed by things when going past them based on speed": a fast runner lays the grass
/// behind them over the way they run, a slow walker much less, and the knock setting counts.
#[test]
fn passers_knock_grass_by_their_speed() {
    let world = field();
    let knocked = |vx: f64, knock: f64| {
        let mut g = GrassField::default();
        g.set_look(GrassLook { knock, ..long() });
        let v = view(1000.0, 600.0);
        let at = |t: u64| 900.0 + vx * t as f64 / 60.0;
        let end = (160.0 / vx * 60.0) as u64;
        run(&mut g, &world, WeatherForce::Calm, v, 0..end, |t| {
            vec![walker(at(t), vx)]
        });
        // The 16 px just behind them.
        let here = at(end) as i64 - 6;
        let leans: Vec<f64> = (g.leans())
            .filter(|l| (here - 16..here).contains(&l.0))
            .map(|l| l.3)
            .collect();
        leans.iter().sum::<f64>() / leans.len() as f64
    };
    let (run, stroll, limp) = (knocked(180.0, 1.0), knocked(30.0, 1.0), knocked(180.0, 0.2));
    println!("run {run:.0}, stroll {stroll:.0}, weak knock {limp:.0} degrees");
    assert!(run >= 20.0, "{run}");
    assert!(run > stroll + 8.0, "{run} and {stroll}");
    assert!(run > limp + 5.0, "{run} and {limp}");
}

/// The wrap seam shows no line: a view across it has every column's grass once, and the same grass as a view that
/// reaches it from the other side; the lean doesn't step there.
#[test]
fn the_seam_shows_no_line() {
    let world = field();
    let width = size().width_px();
    let grow = |x: f64| {
        let mut g = GrassField::default();
        g.set_look(long());
        let v = view(x, 500.0);
        run(&mut g, &world, WeatherForce::Windy, v, 0..200, nobody);
        let mut all: Vec<_> = g.leans().collect();
        all.sort_by_key(|l| l.0);
        all
    };
    let (a, b) = (grow(0.0), grow(width as f64));
    assert_eq!(a, b, "the same place, one lap on");
    let mut columns: Vec<i64> = a.iter().map(|l| l.0).collect();
    columns.dedup();
    assert_eq!(columns.len(), a.len(), "each column once");
    let near = |from: i64, to: i64| {
        let l: Vec<f64> = (a.iter())
            .filter(|l| (from..to).contains(&l.0))
            .map(|l| l.3)
            .collect();
        assert!(l.len() > 5);
        l.iter().sum::<f64>() / l.len() as f64
    };
    let (left, right) = (near(width - 24, width), near(0, 24));
    assert!((left - right).abs() < 12.0, "{left} and {right}");
}

/// Grass that isn't on screen isn't there at all; a view of the sky has none; a view wider than the planet has each
/// shoot once; and past the limit the furthest shoots stand still.
#[test]
fn only_grass_in_view_costs_anything() {
    let world = field();
    let (t, table) = (tuning(WeatherForce::Storm), MaterialTable::builtin());
    let mut g = GrassField::default();
    g.set_look(long());
    let stats = |g: &mut GrassField, v: ViewRect| {
        for tick in 0..2 {
            g.step(v, ground(&world, &table), &wind(&t, tick, None), &[]);
        }
        g.stats
    };
    let narrow = stats(&mut g, view(1000.0, 200.0));
    let wide = stats(&mut g, view(1000.0, 800.0));
    assert!(narrow.shoots < wide.shoots / 2, "{narrow:?} {wide:?}");
    // One look at the wind per 8 px of ground (whole chunks: the view, its margin, a chunk), every other tick.
    assert!(narrow.wind_looks * 16 <= 200 + 4 * 64 + 32, "{narrow:?}");
    let mut sky = view(1000.0, 800.0);
    (sky.y0, sky.y1) = (0.0, 200.0);
    assert_eq!(stats(&mut g, sky).shoots, 0);
    let all = stats(&mut g, view(1000.0, 9000.0));
    let width = size().width_px() as f64;
    assert!((all.shoots as f64 / width - 0.5).abs() < 0.05, "{all:?}");
    g.set_look(GrassLook {
        max_shoots: 300,
        ..long()
    });
    let few = stats(&mut g, view(1000.0, 800.0));
    assert!(few.moved <= 300 && few.moved > 200 && few.shoots > 300);
}

/// Digging beside a swaying shoot makes its patch again, but the shoots that stay go on as they were.
#[test]
fn digging_does_not_jolt_the_grass_beside_it() {
    let mut world = field();
    let mut g = GrassField::default();
    g.set_look(long());
    let v = view(1000.0, 400.0);
    run(&mut g, &world, WeatherForce::Storm, v, 0..100, nobody);
    let was: Vec<_> = g.leans().filter(|l| l.0 > 1000).collect();
    for x in 980..990 {
        for y in TOP..TOP + 8 {
            world.set(x, y, Material::Air);
        }
    }
    let (t, table) = (tuning(WeatherForce::Storm), MaterialTable::builtin());
    g.cover(v, ground(&world, &table), &wind(&t, 100, None));
    let now: Vec<_> = g.leans().filter(|l| l.0 > 1000).collect();
    assert_eq!(was, now);
    assert!(!g.leans().any(|l| (980..990).contains(&l.0)), "the pit");
}

/// What is drawn: whole pixels, joined up, no longer than the shoot; and grass standing still draws the very same
/// rectangles every tick (nothing shimmers).
#[test]
fn shoots_are_drawn_as_joined_whole_pixels() {
    let world = field();
    let mut g = GrassField::default();
    g.set_look(long());
    let v = view(1000.0, 400.0);
    run(&mut g, &world, WeatherForce::Calm, v, 0..300, nobody);
    let runs =
        |g: &GrassField| -> Vec<Vec<pixels::Run>> { g.runs().map(|r| r.1.to_vec()).collect() };
    let still = runs(&g);
    run(&mut g, &world, WeatherForce::Calm, v, 300..330, nobody);
    assert_eq!(still, runs(&g));
    let paint = Paint {
        foot: (10, 50),
        wide: 2,
        len: 12.0,
        rgb: [86, 160, 70],
        shine: 0.0,
        flower: Some([1, 2, 3]),
    };
    let mut out = Vec::new();
    paint.runs(&[[1, 3], [3, 7], [7, 10]], &mut out);
    let last = out.last().expect("drawn");
    assert_eq!((last.x, last.y, last.rgb), (17, 40, [1, 2, 3]), "flower");
    assert_eq!((out[0].x, out[0].y + out[0].h as i16 - 1), (10, 50), "foot");
    for pair in out.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        // Each begins on the last one's row or the one above, and touches it (corners count).
        let up = a.y - (b.y + b.h as i16 - 1);
        assert!((0..=1).contains(&up), "{out:?}");
        assert!(
            b.x <= a.x + a.w as i16 && a.x <= b.x + b.w as i16,
            "{out:?}"
        );
    }
}
