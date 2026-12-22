//! Tests for the support band (Spike 1 bridge L2, `band.rs`), including the plan's **required proptest**: after every
//! random dig, placement and edge-of-space move on both sides of the line, the incremental answer equals a fresh full
//! build AND an independent reference written here (so a mistake in the band's own rules can't hide behind "both
//! sides agree"). Mutation-checked three ways (the run 3 report lists them): forgetting the top-edge rule, not
//! rebuilding when the edge moves, and treating band rows as anchors each make it fail.

use super::super::{
    BlockPixels, Grid, Kind, Support, SupportTuning, count_block, down_bits, kind_of,
    pixel_classes, side_bit, sweep,
};
use proptest::prelude::*;
use sa_world::{BLOCKS_PER_CHUNK, CHUNK_PX, LOOSE, Material, MaterialTable, World, WorldSize};
use std::collections::BTreeMap;

fn table() -> MaterialTable {
    MaterialTable::builtin()
}

/// A small wrapping world of 3 × 2 chunks (24 × 16 blocks) with a stone bottom row (anchors without bedrock).
fn world() -> World {
    let size = WorldSize {
        chunks_x: 3,
        chunks_y: 2,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for bx in 0..24 {
        w.fill_block(bx, 15, Material::Stone);
    }
    w
}

/// Fill blocks bx, rows y0..y1 (ends excluded), sky rows included.
fn column(w: &mut World, bx: i64, y0: i64, y1: i64, m: Material) {
    for by in y0..y1 {
        w.fill_block(bx, by, m);
    }
}

/// A support for `w` with the edge of space at block row `line`, brought up to date (the server's way). Fix run 10c:
/// with no band headroom ([`t0`]), so these tests keep checking the band's exact size as before.
fn support_with(w: &World, line: Option<i64>) -> Support {
    let mut s = Support::new(w, &table(), &t0());
    s.set_sky_line(line);
    s.update(w, &table(), &t0());
    s
}

/// Fix run 10c: the default numbers with no band headroom (the band exactly as tall as before the setting).
fn t0() -> SupportTuning {
    SupportTuning {
        band_headroom_rows: 0,
        ..SupportTuning::default()
    }
}

/// A shelf at block row −20 hanging off a pillar that stands on the planet (rows −20..15): with the line at −30 (so
/// the shelf is in the band), digging the pillar's base leaves the shelf and the pillar unsupported, as on the ground.
#[test]
fn a_shelf_in_the_band_is_held_by_its_pillar_and_not_once_it_is_dug() {
    let mut w = world();
    column(&mut w, 4, -20, 15, Material::Stone); // the pillar, up into the sky
    for bx in 5..10 {
        w.fill_block(bx, -20, Material::Stone); // the shelf
    }
    let mut s = support_with(&w, Some(-30));
    assert_eq!(s.band_line(), Some(-30), "the band was made");
    assert_eq!(
        s.band_rows(),
        32,
        "4 chunk rows above y = 0 (the lid is row −31)"
    );
    assert_eq!(s.unsupported_count(), 0);
    assert!(s.is_grounded(9, -20), "the shelf's far end");
    w.fill_block(4, 14, Material::Air); // dig the pillar's base
    s.update(&w, &table(), &t0());
    assert!(s.is_unsupported(9, -20) && s.is_unsupported(4, -5));
    assert_eq!(s.unsupported_count(), 5 + 34);
}

/// The top-edge rule: a platform above the edge of space holds itself, so a column hanging under it into the band is
/// held by it (even with nothing under the column).
#[test]
fn a_column_hanging_from_a_station_above_the_line_is_held() {
    let mut w = world();
    for bx in 2..12 {
        w.fill_block(bx, -26, Material::Stone); // the station, above the line
    }
    column(&mut w, 6, -25, -15, Material::Stone); // hanging into the band
    let s = support_with(&w, Some(-25));
    assert_eq!(s.kind(6, -26), Kind::Anchor, "the lid row holds itself");
    assert!((-25..-15).all(|by| s.is_grounded(6, by)));
    // Cut the column: the part below the cut falls; the part above still hangs from the station.
    let mut w2 = w.clone();
    w2.fill_block(6, -20, Material::Air);
    let s2 = support_with(&w2, Some(-25));
    assert!(s2.is_grounded(6, -21) && s2.is_unsupported(6, -19));
}

/// No line (`sky.blocks_hold` = anywhere ⚠) or nothing stored below it: no band, and support is the planet's exactly.
#[test]
fn no_band_without_a_line_or_without_sky_blocks_below_it() {
    let mut w = world();
    column(&mut w, 4, -20, 15, Material::Stone);
    let none = support_with(&w, None);
    assert_eq!((none.band_line(), none.band_rows()), (None, 0));
    assert_eq!(none.kind(4, -5), Kind::Weak, "the sky isn't covered");
    // Line at −60: the pillar's sky part (rows −20..0) is in the band's rows, so a band is made… (run 5b: reaching
    // only to the air row above the highest stored sky chunk, row −3: a stand-in line at −31, its lid in row −4)
    let some = support_with(&w, Some(-60));
    assert_eq!(some.band_line(), Some(-31));
    // …and its planet part is exactly the planet-only answer.
    assert_eq!(some.grounded(), none.grounded());
    assert_eq!(some.kinds(), none.kinds());
    // A sky chunk stored only ABOVE the band's rows makes no band.
    let mut high = world();
    high.fill_block(3, -100, Material::Stone);
    assert_eq!(support_with(&high, Some(-30)).band_line(), None);
}

/// Moving the edge of space rebuilds the band for the new line (one full sweep), like a hold-line change.
#[test]
fn moving_the_edge_rebuilds_the_band() {
    let mut w = world();
    for bx in 2..12 {
        w.fill_block(bx, -26, Material::Stone);
    }
    column(&mut w, 6, -25, -15, Material::Stone);
    let mut s = support_with(&w, Some(-25));
    assert!(s.is_grounded(6, -16));
    let sweeps = s.stats().full_sweeps;
    s.set_sky_line(Some(-40)); // the station is below the line now: nothing holds it
    s.update(&w, &table(), &t0());
    // Run 5b: the band stops at the air row above the station's chunk row (−4): the stand-in line −39.
    assert_eq!(s.band_line(), Some(-39));
    assert_eq!(s.stats().full_sweeps, sweeps + 1);
    assert!(s.is_unsupported(6, -16) && s.is_unsupported(2, -26));
    // Run 5b (finding 4): moving the edge again anywhere above the stored sky changes nothing and sweeps nothing.
    for line in [-41, -64, -200, -1000] {
        s.set_sky_line(Some(line));
        s.update(&w, &table(), &t0());
        assert_eq!(s.stats().full_sweeps, sweeps + 1, "line {line}");
        assert_eq!(s.band_line(), Some(-39));
    }
}

/// Spike 1 M3 run 5b (wrap-up finding 4): with the edge of space far above the stored sky, the capped band gives every
/// block exactly the kind and support the full-height band gives (built here by hand at the real line).
#[test]
fn the_capped_band_answers_like_the_full_one() {
    let mut w = world();
    for bx in 2..12 {
        w.fill_block(bx, -26, Material::Stone); // a station
    }
    column(&mut w, 6, -25, -15, Material::Stone);
    column(&mut w, 14, -12, 15, Material::Stone); // a pillar from the planet
    w.fill_block(15, -12, Material::Stone);
    let t = SupportTuning::default();
    let capped = support_with(&w, Some(-200));
    let full = Support::build(&w, &table(), &t, Some(-200), Some(-200));
    assert_eq!(capped.band_rows(), 40, "the band stops at the air row −5");
    assert_eq!(full.band_rows(), 208);
    for by in -40..16 {
        for bx in 0..24 {
            assert_eq!(
                (capped.kind(bx, by), capped.is_grounded(bx, by)),
                (full.kind(bx, by), full.is_grounded(bx, by)),
                "block ({bx}, {by})"
            );
        }
    }
}

// ---- The required proptest ----

/// The reference's answer: the band's block rows above y = 0, and every block's (kind, grounded) by (bx, by).
type Answer = (i64, BTreeMap<(i64, i64), (Kind, bool)>);

/// The reference answer, written apart from the support code's band handling: every block from the band's top (or
/// y = 0, when no band is needed) to the bottom, with its kind and whether it's grounded, plus the band's block rows.
fn reference(w: &World, t: &SupportTuning, line: Option<i64>) -> Answer {
    let per = BLOCKS_PER_CHUNK;
    let size = w.size();
    let (wb, hb) = (size.width_blocks(), size.height_blocks());
    // A band is needed when the line is above y = 0 and some stored sky chunk reaches the lid's chunk row or below.
    let top_row = line.filter(|&l| l < 0).map(|l| (l - 1).div_euclid(per));
    let needed = top_row.filter(|&top| w.sky_chunks().any(|(_, cy, _)| cy >= top));
    let top_by = needed.map_or(0, |top| top * per);
    let rows = (hb - top_by) as usize;
    let classes = pixel_classes(&table());
    let mut px = vec![BlockPixels::default(); rows * wb as usize];
    let mut kinds = vec![Kind::Weak; px.len()];
    for r in 0..rows as i64 {
        let by = top_by + r;
        for bx in 0..wb {
            let cells = w.chunk_cells(bx.div_euclid(per), by.div_euclid(per));
            let (lx, ly) = (bx.rem_euclid(per) * 8, by.rem_euclid(per) * 8);
            let p = count_block(cells, lx as usize, ly as usize, &classes);
            let i = (r * wb + bx) as usize;
            px[i] = p;
            kinds[i] = match needed.and(line) {
                Some(l) if by < l - 1 => Kind::Weak,
                Some(l) if by == l - 1 => {
                    if p.bedrock || p.rock as u32 >= t.hold_px {
                        Kind::Anchor
                    } else {
                        Kind::Weak
                    }
                }
                _ => kind_of(&p, by == hb - 1, t),
            };
        }
    }
    let g = Grid {
        wb: wb as usize,
        hb: rows,
        off: 0,
        lid: None,
    };
    let links: Vec<u8> = (0..px.len())
        .map(|i| side_bit(g, &px, &kinds, t, i) | down_bits(g, &px, &kinds, t, i))
        .collect();
    let mut grounded = vec![false; px.len()];
    sweep(g, &kinds, &links, &mut grounded, &mut Vec::new());
    let mut out = BTreeMap::new();
    for (i, (&k, &gr)) in kinds.iter().zip(&grounded).enumerate() {
        let (bx, r) = (i as i64 % wb, i as i64 / wb);
        out.insert((bx, top_by + r), (k, gr));
    }
    (-top_by, out)
}

/// One random change to the test world (sky rows included) or to the numbers.
#[derive(Clone, Debug)]
enum Op {
    Block {
        bx: i64,
        by: i64,
        what: u8,
    },
    Run {
        bx: i64,
        by: i64,
        len: i64,
        down: bool,
        what: u8,
    },
    Pixels {
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        what: u8,
    },
    Line(Option<i64>),
    Hold(u32),
    HeapHolds(bool),
    Budget(u32),
    /// Fix run 10c: the band's headroom (chunk rows of air built above the highest stored sky chunk).
    Headroom(u32),
}

/// The pixel byte for a random choice: air, stone, dirt, sand, water, a loose dirt crumb, bedrock.
fn cell_for(what: u8) -> u8 {
    match what % 7 {
        0 => 0,
        1 => Material::Stone as u8,
        2 => Material::Dirt as u8,
        3 => Material::Sand as u8,
        4 => Material::Water as u8,
        5 => Material::Dirt as u8 | LOOSE,
        _ => Material::Bedrock as u8,
    }
}

fn apply(w: &mut World, t: &mut SupportTuning, line: &mut Option<i64>, op: &Op) {
    match *op {
        Op::Block { bx, by, what } => w.fill_block_cells(bx, by, cell_for(what)),
        Op::Run {
            bx,
            by,
            len,
            down,
            what,
        } => {
            for k in 0..len {
                let (x, y) = if down { (bx, by + k) } else { (bx + k, by) };
                if y < 16 {
                    w.fill_block_cells(x, y, cell_for(what));
                }
            }
        }
        Op::Pixels {
            x,
            y,
            w: ww,
            h,
            what,
        } => {
            for py in y..(y + h).min(16 * 8) {
                for px in x..x + ww {
                    w.set_cell(px, py, cell_for(what));
                }
            }
        }
        Op::Line(l) => *line = l,
        Op::Hold(px) => t.hold_px = px,
        Op::HeapHolds(on) => t.heap_holds = on,
        Op::Budget(n) => t.search_budget = n,
        Op::Headroom(h) => t.band_headroom_rows = h,
    }
}

/// Random changes: mostly stone and dirt blocks on both sides of the line (towers up from the planet, stations
/// above the line, shelves and hanging columns in the band), pixel digs, and moves of the line itself.
fn op() -> impl Strategy<Value = Op> {
    // Sky rows −24..0 (three chunk rows) and the planet's 16; the line moves between −26 and 2.
    let what = prop_oneof![4 => Just(1u8), 3 => Just(2u8), 3 => Just(0u8), 1 => 0u8..7];
    let run_what = prop_oneof![4 => Just(1u8), 2 => Just(3u8), 2 => Just(0u8), 1 => 0u8..7];
    prop_oneof![
        10 => (0i64..24, -24i64..15, what).prop_map(|(bx, by, what)| Op::Block { bx, by, what }),
        6 => (0i64..24, -24i64..15, 2i64..12, any::<bool>(), run_what)
            .prop_map(|(bx, by, len, down, what)| Op::Run { bx, by, len, down, what }),
        5 => (0i64..192, -192i64..120, 1i64..12, 1i64..12, 0u8..7)
            .prop_map(|(x, y, w, h, what)| Op::Pixels { x, y, w, h, what }),
        3 => prop_oneof![4 => (-26i64..=2).prop_map(Some), 1 => Just(None)].prop_map(Op::Line),
        1 => (1u32..=64).prop_map(Op::Hold),
        1 => any::<bool>().prop_map(Op::HeapHolds),
        1 => prop_oneof![Just(0u32), 1u32..40, Just(20_000u32)].prop_map(Op::Budget),
        2 => prop_oneof![Just(0u32), 1u32..6].prop_map(Op::Headroom), // fix run 10c
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    /// **The band's exactness test (required by the plan, L2):** after every random step, the incremental answer
    /// equals a fresh build with the same line, and both equal the independent reference. Fix run 10c: the band's
    /// headroom changes at random too. With headroom 0 the support grid must equal a fresh build exactly (the old
    /// rule); with headroom the grid may be a few rows taller (built earlier, kept while it fits), but every block's
    /// answer must still equal the reference, and the band never covers less than the capped band nor reaches higher
    /// than the headroom allows.
    #[test]
    fn incremental_support_with_a_band_equals_a_fresh_build_and_the_reference(
        setup in prop::collection::vec(op(), 0..50),
        steps in prop::collection::vec(op(), 1..40),
    ) {
        let mut w = world();
        let mut t = SupportTuning::default();
        let mut line = Some(-12);
        for o in &setup {
            apply(&mut w, &mut t, &mut line, o);
        }
        let mut s = Support::new(&w, &table(), &t);
        s.set_sky_line(line);
        for (k, o) in steps.iter().enumerate() {
            apply(&mut w, &mut t, &mut line, o);
            s.set_sky_line(line);
            s.update(&w, &table(), &t);
            let mut fresh = Support::new(&w, &table(), &t);
            fresh.set_sky_line(line);
            fresh.update(&w, &table(), &t);
            if t.band_headroom_rows == 0 {
                prop_assert_eq!(s.band, fresh.band, "band after step {} {:?}", k, o);
                prop_assert_eq!(&s.kinds, &fresh.kinds, "kinds after step {} {:?}", k, o);
                prop_assert_eq!(&s.links, &fresh.links, "links after step {} {:?}", k, o);
                prop_assert_eq!(&s.grounded, &fresh.grounded, "grounded after step {} {:?}", k, o);
            }
            let (rows, want) = reference(&w, &t, line);
            // Run 5b (finding 4): the band reaches only to the air row above the highest stored sky chunk; the
            // reference keeps the full height, and every block's answer must still match it (below).
            let highest = w.sky_chunks().map(|(_, cy, _)| cy).min().unwrap_or(0);
            let capped = if rows == 0 { 0 } else { rows.min((1 - highest) * BLOCKS_PER_CHUNK) };
            // Fix run 10c: up to `headroom` chunk rows taller, never past the real line's band.
            let most = rows.min(capped + t.band_headroom_rows as i64 * BLOCKS_PER_CHUNK);
            let got = s.band_rows();
            prop_assert!(
                (capped..=most).contains(&got) && (got == 0) == (capped == 0),
                "band rows {} not in {}..={} after step {} {:?}", got, capped, most, k, o
            );
            for (&(bx, by), &(kind, grounded)) in &want {
                prop_assert_eq!(
                    (s.kind(bx, by), s.is_grounded(bx, by)),
                    (kind, grounded),
                    "block ({}, {}) after step {} {:?} (line {:?})", bx, by, k, o, line
                );
                prop_assert_eq!(
                    (fresh.kind(bx, by), fresh.is_grounded(bx, by)),
                    (kind, grounded),
                    "fresh block ({}, {}) after step {} {:?} (line {:?})", bx, by, k, o, line
                );
            }
        }
    }
}

/// Fix run 10c (E-0062): a tower rising into the sky one chunk row at a time rebuilds the support grid at every new
/// row with no headroom (as before), and once every `h + 1` rows with headroom `h`; every block's answer is the same
/// both ways at every step.
#[test]
fn headroom_rebuilds_less_often_with_the_same_answers() {
    let line = Some(-400); // the edge of space far above the tower
    let rising = |h: u32| {
        let t = SupportTuning {
            band_headroom_rows: h,
            ..SupportTuning::default()
        };
        let mut w = world();
        column(&mut w, 4, 0, 15, Material::Stone); // the tower's planet part
        let mut s = Support::new(&w, &table(), &t);
        s.set_sky_line(line);
        s.update(&w, &table(), &t);
        let (mut rebuilds, mut answers) = (0, Vec::new());
        for k in 1..=12i64 {
            column(&mut w, 4, -8 * k, -8 * (k - 1), Material::Stone); // one more chunk row of tower
            let before = s.band_line();
            s.update(&w, &table(), &t);
            rebuilds += (s.band_line() != before) as u32;
            let step: Vec<(Kind, bool)> = (-8 * k..16)
                .flat_map(|by| (0..24).map(move |bx| (bx, by)))
                .map(|(bx, by)| (s.kind(bx, by), s.is_grounded(bx, by)))
                .collect();
            answers.push(step);
        }
        (rebuilds, answers)
    };
    let (plain, plain_answers) = rising(0);
    let (roomy, roomy_answers) = rising(4);
    assert_eq!(
        plain, 12,
        "no headroom: a rebuild at every new sky chunk row"
    );
    assert_eq!(roomy, 3, "headroom 4: rows 1, 6 and 11");
    assert_eq!(plain_answers, roomy_answers);
    // The tower stands on the planet: at the last step every block of it is held up.
    assert!((-96..15).all(|by| roomy_answers[11][((by + 96) * 24 + 4) as usize].1));
}

/// Fix run 10c: headroom 0 is exactly the old rule (the band a fresh build wants, and only that band fits).
#[test]
fn no_headroom_is_the_old_rule() {
    use super::{band_fits, band_wanted, band_with_headroom};
    let mut w = world();
    column(&mut w, 6, -20, 15, Material::Stone);
    for line in [None, Some(-60), Some(-30), Some(-12), Some(-1), Some(3)] {
        let want = band_wanted(line, &w);
        assert_eq!(band_with_headroom(line, &w, 0), want, "{line:?}");
        assert!(band_fits(want, line, &w, 0), "{line:?}");
        for other in [None, Some(-31), Some(-39), Some(-60), Some(-30)] {
            if other != want {
                assert!(!band_fits(other, line, &w, 0), "{line:?} {other:?}");
            }
        }
    }
}

/// The sky rows in pixels the proptest writes into, for the record: three chunk rows above y = 0.
#[test]
fn the_proptest_covers_three_sky_chunk_rows() {
    assert_eq!(-24 * 8 / CHUNK_PX, -3);
}
