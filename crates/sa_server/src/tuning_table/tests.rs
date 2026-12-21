//! Tests for the settings table (Spike 1 bridge, plan G-0025 T1–T3): every row is complete and agrees with
//! `Tuning::default()`'s RON, `Set` clamps and refuses as documented, and loads are lenient and sanitised.

use super::*;

/// The text of `key`'s value inside RON struct text (walking `a.b` paths), as written.
fn ron_value_at(ron_text: &str, key: &str) -> Option<String> {
    let mut text = ron_text.to_string();
    for part in key.split('.') {
        let entries = split_struct(&text)?;
        text = entries.into_iter().find(|(n, _)| n == part)?.1;
    }
    Some(text)
}

/// How RON writes a row's value.
fn ron_text_of(v: &TuneValue) -> String {
    match v {
        TuneValue::Float(f) => ron::to_string(f).unwrap(),
        TuneValue::Int(i) => i.to_string(),
        TuneValue::Bool(b) => b.to_string(),
        TuneValue::Choice(n) => n.clone(),
    }
}

/// The rows added after the bridge with no legacy command (set only by `Set`, saves and presets), exactly: fix run
/// 2's player-and-water settings (G-0032, on the Water tab before the floating rows), Spike 1
/// M3 slice B's walking-aboard settings and M3 run 3's slice C (density and buoyancy) and D (room water) (the
/// floating tab's rows), then the bridge run 3's sky settings (L5), then the flight track's flight model and landing
/// helpers (G-0027 A, D), then fix run 3's (G-0033) water numbers (on the Water tab after fix run 2's), aboard
/// weight in space and the seat exit, then M3 run 4's aboard water push (E-0018) and flooding numbers (D4): in the
/// table's row order.
const SET_ONLY: [&str; 34] = [
    "water.fall_push",
    "water.flows_past",
    "water.body_px",
    "water.held_look_px",
    "water.head_look_px",
    "water.flows_past_px",
    "water.fall_push_swim_top",
    "floating.aboard.frame",
    "floating.aboard.feel",
    "floating.aboard.feel_smoothing_s",
    "floating.aboard.jump_off",
    "floating.aboard.player_weight",
    "floating.aboard.air_reach_px",
    "floating.aboard.leave_margin_px",
    "floating.aboard.player_weight_space",
    "floating.aboard.exit_mode",
    "floating.aboard.push_water",
    "floating.density_model",
    "floating.buoyancy",
    "floating.water_drag",
    "floating.settle_afloat",
    "floating.room_water_weight",
    "floating.slosh_lag_s",
    "floating.leak_speed",
    "floating.leak_k",
    "floating.leak_cap",
    "floating.settle_on_ships",
    "sky.blocks_hold",
    "sky.sand_gravity",
    "space.flight_model",
    "space.landing_assist",
    "space.landing_assist_height_px",
    "space.landing_assist_lift",
    "space.landing_assist_level",
];

/// T1: about 143 rows, every key unique and found at its path in `Tuning::default()`'s RON with the same value.
#[test]
fn every_key_is_unique_and_found_at_its_path_with_the_default() {
    let text = ron::to_string(&Tuning::default()).unwrap();
    let mut seen = BTreeSet::new();
    for r in rows() {
        assert!(seen.insert(r.key), "{} appears twice", r.key);
        let found =
            ron_value_at(&text, r.key).unwrap_or_else(|| panic!("{} not in the RON", r.key));
        assert_eq!(found, ron_text_of(&r.default_value()), "{}", r.key);
    }
    let legacy = rows().iter().filter(|r| !r.legacy.is_empty()).count();
    assert_eq!(legacy, 143, "one row per legacy setting command");
    let set_only: Vec<&str> = (rows().iter())
        .filter(|r| r.legacy.is_empty())
        .map(|r| r.key)
        .collect();
    assert_eq!(
        set_only, SET_ONLY,
        "the rows without a legacy command, exactly"
    );
}

/// T1: every row has help (at least 20 characters), a label, a legacy command, an F5 tab, and its default inside its
/// range.
#[test]
fn every_row_is_complete_and_its_default_is_in_range() {
    for r in rows() {
        assert!(r.help.len() >= 20, "{}: help too short", r.key);
        assert!(
            !r.label.is_empty() && r.label.len() <= 56,
            "{}: label",
            r.key
        );
        assert!(
            !r.legacy.is_empty() || SET_ONLY.contains(&r.key),
            "{}: legacy command",
            r.key
        );
        assert!(
            F5_TABS.contains(&r.tab) && r.tab != "World",
            "{}: tab {}",
            r.key,
            r.tab
        );
        if let Some(risk) = r.risk {
            assert!(risk.len() >= 10, "{}: say why it can surprise", r.key);
        }
        match (&r.kind, r.default_value()) {
            (Kind::Float { min, max }, TuneValue::Float(d)) => {
                assert!(*min <= d && d <= *max, "{}", r.key)
            }
            (Kind::Int { min, max }, TuneValue::Int(d)) => {
                assert!(*min <= d && d <= *max, "{}", r.key)
            }
            (Kind::Bool, TuneValue::Bool(_)) => {}
            (Kind::Choice { names, labels }, TuneValue::Choice(n)) => {
                assert!(
                    names.contains(&n) && names.len() == labels.len(),
                    "{}",
                    r.key
                )
            }
            (k, v) => panic!("{}: kind {k:?} but default {v:?}", r.key),
        }
    }
}

/// T1: a choice's RON names are exactly what RON writes for each option (so saves, presets and `Set` agree).
#[test]
fn choice_names_are_what_ron_writes() {
    let t = Tuning::default();
    for r in rows() {
        let (Kind::Choice { names, .. }, Field::Choice { set, .. }) = (&r.kind, r.field) else {
            continue;
        };
        for (i, name) in names.iter().enumerate() {
            let mut c = t;
            set(&mut c, i);
            let text = ron::to_string(&c).unwrap();
            assert_eq!(
                ron_value_at(&text, r.key).as_deref(),
                Some(name.as_str()),
                "{}",
                r.key
            );
        }
    }
}

/// T2: `Set` clamps like the old command, turns NaN and infinity into the default, refuses the wrong kind, an unknown
/// option and an unknown key, and takes a whole number for a float setting.
#[test]
fn set_clamps_refuses_and_defaults_as_documented() {
    let mut t = Tuning::default();
    assert_eq!(
        t.set_key("space.air_drag", TuneValue::Float(9.0)),
        Ok(After::Nothing)
    );
    assert_eq!(t.space.air_drag, 3.0);
    t.set_key("space.air_drag", TuneValue::Float(f64::NAN))
        .unwrap();
    assert_eq!(t.space.air_drag, 1.0, "NaN → the default");
    t.set_key("planet_g", TuneValue::Float(f64::INFINITY))
        .unwrap();
    assert_eq!(t.planet_g, 1.0, "infinity → the default");
    t.set_key("planet_g", TuneValue::Int(2)).unwrap();
    assert_eq!(t.planet_g, 2.0, "a whole number for a float setting");
    assert!(t.set_key("planet_g", TuneValue::Bool(true)).is_err());
    assert!(t.set_key("no.such", TuneValue::Bool(true)).is_err());
    let e = t.set_key("space.gravity_fade", TuneValue::Choice("Sideways".into()));
    assert!(e.unwrap_err().contains("NeverFades"), "names the options");
    t.set_key("space.gravity_fade", TuneValue::Choice("NeverFades".into()))
        .unwrap();
    assert_eq!(t.space.gravity_fade, sa_net::GravityFade::NeverFades);
    t.set_key("max_pieces", TuneValue::Int(i64::MAX)).unwrap();
    assert_eq!(t.max_pieces, 2000);
    assert_eq!(t.get_key("max_pieces"), Some(TuneValue::Int(2000)));
}

/// T2 (`water.waves`, one row setting four fields): picking a preset through `Set` also sets the springs.
#[test]
fn the_waves_row_sets_the_springs_too() {
    let mut t = Tuning::default();
    t.set_key("water.waves", TuneValue::Choice("Lively".into()))
        .unwrap();
    let lively = sa_sim::water::springs::LIVELY;
    assert_eq!(t.water.wave_stiffness, lively.stiffness as i64);
    assert_eq!(t.water.wave_spread, lively.spread as i64);
}

/// T2: the three rows with an effect, and only they, report it when they change.
#[test]
fn effects_follow_the_rows_that_need_them() {
    let d = Tuning::default();
    let with = |key: &str, v: TuneValue| {
        let mut t = d;
        t.set_key(key, v).unwrap();
        effects_of_change(&d, &t).into_iter().collect::<Vec<_>>()
    };
    assert_eq!(
        with("held_sand", TuneValue::Bool(false)),
        vec![After::LetGoHeldSand]
    );
    assert_eq!(
        with("support.hold_px", TuneValue::Int(40)),
        vec![After::RebuildTerrain]
    );
    assert_eq!(
        with("sim.water_displace", TuneValue::Bool(false)),
        vec![After::WakeWaterRoundPlayers]
    );
    assert!(with("run_speed", TuneValue::Float(150.0)).is_empty());
    let with_after: Vec<&str> = rows()
        .iter()
        .filter(|r| r.after != After::Nothing)
        .map(|r| r.key)
        .collect();
    assert_eq!(
        with_after,
        vec!["sim.water_displace", "held_sand", "support.hold_px"]
    );
}

/// T3: `sanitized` brings every setting 10× outside its range back inside, one warning each; the defaults pass
/// untouched.
#[test]
fn sanitized_clamps_everything_outside_its_range() {
    assert!(Tuning::default().sanitized().1.is_empty());
    let mut t = Tuning::default();
    let mut outside = 0;
    for r in rows() {
        let wild = match r.kind {
            Kind::Float { max, .. } => TuneValue::Float(max * 10.0 + 10.0),
            Kind::Int { max, .. } => TuneValue::Int(max.saturating_mul(10).saturating_add(10)),
            _ => continue,
        };
        write_unclamped(r, &mut t, wild);
        outside += 1;
    }
    let (clean, warnings) = t.sanitized();
    assert_eq!(warnings.len(), outside, "{warnings:?}");
    assert!(clean.sanitized().1.is_empty(), "inside every range now");
}

/// Write a value straight into a row's field, past its range (to make an out-of-range tuning, as a hand-edited save
/// could).
fn write_unclamped(r: &TuningRow, t: &mut Tuning, v: TuneValue) {
    match (r.field, v) {
        (Field::F64(f), TuneValue::Float(x)) => *f(t) = x,
        (Field::I64(f), TuneValue::Int(x)) => *f(t) = x,
        (Field::U32(f), TuneValue::Int(x)) => *f(t) = x.clamp(0, u32::MAX as i64) as u32,
        (Field::U64(f), TuneValue::Int(x)) => *f(t) = x.max(0) as u64,
        (Field::Usize(f), TuneValue::Int(x)) => *f(t) = x.max(0) as usize,
        _ => {}
    }
}

/// T3 (GP-07, fail-first through the save path in `save.rs`): NaN gravity, 4 billion pieces and 0 substeps give
/// finite, in-range values and 3 warnings.
#[test]
fn a_tuning_with_nan_and_wild_numbers_reads_clamped() {
    let (t, dropped, w) =
        Tuning::read_lenient("(planet_g: NaN, max_pieces: 4000000000, piece_substeps: 0)");
    assert!(dropped.is_empty());
    assert_eq!((t.planet_g, t.max_pieces, t.piece_substeps), (1.0, 2000, 1));
    assert_eq!(w.len(), 3, "{w:?}");
}

/// T3 (SV-05): one unreadable field costs only that field; the rest (gravity included) are kept.
#[test]
fn one_unreadable_field_keeps_every_other() {
    let text = "(planet_g: 0.16, step_up_px: \"five\", sim: (fall_px: 3, crumbs: maybe), run_speed: 150.0)";
    let (t, dropped, w) = Tuning::read_lenient(text);
    assert_eq!(
        dropped,
        vec!["step_up_px".to_string(), "sim.crumbs".to_string()]
    );
    assert_eq!((t.planet_g, t.run_speed, t.sim.fall_px), (0.16, 150.0, 3));
    assert_eq!(t.step_up_px, Tuning::default().step_up_px);
    assert_eq!(w.len(), 2, "{w:?}");
}

/// T3: the default tuning's RON reads back with no warnings; text with commas inside strings and comments splits
/// correctly; text that isn't a struct at all gives the defaults and one warning.
#[test]
fn lenient_reading_round_trips_and_splits_safely() {
    let text = ron::to_string(&Tuning::default()).unwrap();
    assert_eq!(
        Tuning::read_lenient(&text),
        (Tuning::default(), vec![], vec![])
    );
    let pretty = ron::ser::to_string_pretty(&Tuning::default(), Default::default()).unwrap();
    assert_eq!(Tuning::read_lenient(&pretty).0, Tuning::default());
    let parts =
        split_struct("Tuning(a: \"x, y\", /* b: 1, */ c: (d: [1, 2]), // e: 3,\n f: 4,)").unwrap();
    let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["a", "c", "f"]);
    let (t, dropped, w) = Tuning::read_lenient("banana");
    assert_eq!((t, dropped.len(), w.len()), (Tuning::default(), 1, 1));
}
