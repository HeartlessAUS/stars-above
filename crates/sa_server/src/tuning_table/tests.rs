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

/// The rows added after the bridge with no legacy command (set only by `Set`, saves and presets), exactly, in the
/// table's row order: M3 run 5b's piece budget for floating and orbiting pieces (beside `max_pieces` on the pieces
/// tab), fix run 2's and fix run 3's player-and-water settings (G-0032, G-0033; Water tab), the bridge run 3's sky
/// settings (L5), the flight track's flight model and landing helpers (G-0027 A, D), then the Floating tab's rows
/// (M3 slice B's walking aboard, run 3's density, buoyancy and room water, run 4's flooding, run 5a's digging and
/// sinking, run 6a's own splash). M3 run 6a (F1) moved the floating rows off the Water tab onto the Floating tab,
/// which is the table's last, so they now come after the space rows. Fix run 7's three aboard rows follow
/// `snap_to_deck`. Background walls (G-0039) put their support row `background.hold_px` at the end of the
/// Crumble tab, so it comes first. Background walls part B (mining crumbs) put six rows at the end of the Crumbs tab
/// (before the Crumble tab, so first of all) and `floating.back_hole_rate` at the end of the Floating tab (last), after fix run 8's `water_out_beside`.
/// Fix run 9 adds `water.flows_round_px` (Water tab), `particles.lone_drip_speed` (Particles tab) and
/// `floating.beside_max_rise_px` (after `water_out_beside`). Fix run 10a adds `water.push_max_rise_px` (Water tab,
/// after `flows_round_px`), `floating.slope_buoyancy_px` and `floating.wall_less_rooms_go` (after
/// `dug_holes_stay_outside`). Fix run 10c adds `sky.band_headroom_rows` (after `sky.sand_gravity`). Fix run 11 adds
/// five aboard rows (after `exit_search_px`) and `floating.spin_watch_hands_off_s` (after `wall_less_rooms_go`).
/// Gravity everywhere S2 adds `water.waves_follow_gravity` and `water.splashes_follow_gravity` (after
/// `push_max_rise_px`). Crumbs rumble (I-0162) adds four `crumbs.rumble*` rows at the end
/// of the Crumbs tab (after `crumbs.collect_any`).
/// Plan G-0045 slice 1 appends the nine `bodies.*` rows at the very end (the Floating tab's last rows).
/// Gravity everywhere S1 adds four floating rows (after `back_hole_rate`, before the `bodies.*` rows).
/// Plan G-0045 slice 3 appends `bodies.aboard_max_tilt_deg` (the last row); slice 4 appends `bodies.dig_crumbs`.
/// Fix run 15 adds six aboard rows (after `deck_world_up`), `sim.water_past_players` and
/// `sim.powder_moves_water_aside` (end of the Water tab).
/// Fix run 16 adds `floating.powder_ground_px` (after S1's four floating rows, before the `bodies.*` rows).
/// Fix run 17 adds six floating rows after it (`pour_rate` … `falling_water_lifts`), before the `bodies.*` rows.
/// Fix run 18 adds `zone.flooding_near_ticks` (end of the Groundwork tab, between Particles' and Water's rows).
/// Plan G-0056 (room cargo) slice 1 appends six `cargo.*` rows after the `bodies.*` rows (the table's last); slices 2
/// and 3 append `cargo.weight`, `cargo.stand`, `cargo.collect` and `cargo.pours_out` after them.
/// I-0161 run 2 S1 (G-0058) appends twelve `bodies.*` rows at the end of the bodies group (`bodies.grains` …
/// `bodies.fast_step_apart`), `particles.heavy_sink_in_water` after the particles' water drag and
/// `floating.aboard.lift_headroom` after the aboard crumb rows.
/// Spike 1 M4 slice 1 appends the Wind tab's 21 rows (the table's last).
/// I-0161 run 2 S2 (G-0058) appends seven `bodies.*` rows after S1's (`bodies.knock_loose` … `bodies.bounce_speed`).
/// I-0161 run 2 S3 adds `particles.splash_way` and `particles.spray_air_drag` (after the splash throw) and
/// `floating.water_meet` and `floating.meet_speed` (after `falling_water_lifts`).
/// Spike 1 M4 slice 4b adds thirteen `weather.*` rows after `weather.storm_gusts` (`weather.heavy` …
/// `weather.drizzle_share`).
/// Spike 1 M4 slice 2 appends eight `wind.*` rows after `wind.roof_reach` (`wind.pushes` … `wind.particles`).
/// Spike 1 M4 slice 2b appends four `wind.*` rows after those (`wind.player_from` … `wind.walk_with`) and
/// `bodies.rooms_stay_body` at the end of the bodies group.
const SET_ONLY: [&str; 195] = [
    "mining.drops_crumbs", // background walls part B (G-0039): Crumbs tab
    "crumbs.collect_px",
    "crumbs.collect_radius_px",
    "crumbs.collect_s",
    "crumbs.pack_after_s",
    "crumbs.collect_any",
    "crumbs.rumble", // crumbs rumble (I-0162): end of the Crumbs tab
    "crumbs.rumble_px",
    "crumbs.rumble_radius_px",
    "crumbs.rumble_every_ticks",
    "background.hold_px", // background walls (G-0039): Crumble tab, the earliest tab with a set-only row
    "max_permanent_pieces",
    "particles.heavy_sink_in_water", // I-0161 run 2 S1: before lone_drip_speed (its row sits after water_drag)
    "particles.splash_way",          // I-0161 run 2 S3: after the splash throw's legacy row
    "particles.spray_air_drag",
    "particles.lone_drip_speed",  // fix run 9 (E-0050)
    "net.all_players_every_tick", // HS-0 (positions by interest): end of the Network tab
    "net.players_near_most",
    "net.players_crowd_every",
    "net.players_far_every",
    "zone.flooding_near_ticks", // fix run 18 (E-0100): Groundwork tab
    "water.fall_push",
    "water.flows_past",
    "water.body_px",
    "water.held_look_px",
    "water.head_look_px",
    "water.flows_past_px",
    "water.fall_push_swim_top",
    "water.flows_round_px",          // fix run 9 (E-0049)
    "water.push_max_rise_px",        // fix run 10a (E-0051/E-0065)
    "water.waves_follow_gravity",    // gravity everywhere S2 (G-0049)
    "water.splashes_follow_gravity", // gravity everywhere S2 (G-0049)
    "sim.water_past_players",        // fix run 15 (E-0090)
    "sim.powder_moves_water_aside",  // fix run 15 (E-0087, E-0091)
    "sky.blocks_hold",
    "sky.sand_gravity",
    "sky.band_headroom_rows", // fix run 10c (E-0062)
    "space.flight_model",
    "space.landing_assist",
    "space.landing_assist_height_px",
    "space.landing_assist_lift",
    "space.landing_assist_level",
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
    "floating.aboard.snap_to_deck",     // M3 run 5a (E-0022)
    "floating.aboard.enter_reach_px",   // fix run 7 (E-0032)
    "floating.aboard.unstick_px",       // fix run 7 (E-0037)
    "floating.aboard.exit_search_px",   // fix run 7 (E-0030)
    "floating.aboard.unstick_world_up", // fix run 11 (E-0072)
    "floating.aboard.leave_search_px",
    "floating.aboard.lost_px",
    "floating.aboard.push_world_box",
    "floating.aboard.deck_world_up",
    "floating.aboard.push_crumbs", // fix run 15 (E-0084)
    "floating.aboard.crumbs_lift_px",
    "floating.aboard.crumb_push_px",
    "floating.aboard.unstick_not_into_hull",
    "floating.aboard.push_sand", // fix run 15 (crumbs-under-water)
    "floating.aboard.push_crumbs_into_water", // fix run 15 (pillar-over-sunk-ship)
    "floating.aboard.lift_headroom", // I-0161 run 2 S1 finish (crumbs-under-water)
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
    "floating.ships_diggable", // M3 run 5a (E0, E2, design gap 8(3))
    "floating.dig_every_ticks",
    "floating.ships_can_sink",
    "floating.unsinkable_max_pct",
    "floating.room_water_min_g",
    "floating.own_splash_px", // M3 run 6a (E-0026)
    "floating.own_splash_speed",
    "floating.water_out_beside",       // fix run 8 (E-0041)
    "floating.beside_max_rise_px",     // fix run 9 (E-0047/E-0051)
    "floating.dug_holes_stay_outside", // fix run 9 (E-0029/E-0056)
    "floating.slope_buoyancy_px",      // fix run 10a (E-0058)
    "floating.wall_less_rooms_go",     // fix run 10a (E-0059)
    "floating.spin_watch_hands_off_s", // fix run 11 (E-0070/E-0071)
    "floating.back_hole_rate",         // background walls part B (G-0039 step 12)
    "floating.gravity_model",          // gravity everywhere S1 (G-0049)
    "floating.drag_follows_gravity",   // gravity everywhere S1
    "floating.slosh_follows_gravity",  // gravity everywhere S1
    "floating.depth_watch_still_s",    // gravity everywhere S1 (detector #15)
    "floating.powder_ground_px", // fix run 16 (E-0088): after S1's rows, before the `bodies.*` rows
    "floating.pour_rate",        // fix run 17 (E-0093/E-0094)
    "floating.pour_max_angle_deg",
    "floating.room_water_fits_bodies", // fix run 17 (E-0096)
    "floating.room_water_floats_bodies",
    "floating.crate_net_hull_only",     // fix run 17 (E-0095)
    "floating.falling_water_lifts",     // fix run 17 (E-0097)
    "floating.room_water_feels_thrust", // ship tests S4: after fix run 17's six, before the `bodies.*` rows
    "floating.room_water_feel_min_g",
    "floating.spill_covered",
    "floating.water_meet", // I-0161 run 2 S3
    "floating.meet_speed",
    "bodies.model", // plan G-0045 slice 1: after the floating rows, on the same tab
    "bodies.rooms",
    "bodies.aboard",
    "bodies.dig",
    "bodies.wet_settle",
    "bodies.min_size_blocks",
    "bodies.room_min_px",
    "bodies.rooms_max_area_px",
    "bodies.room_builds_per_tick",
    "bodies.aboard_max_tilt_deg", // plan G-0045 slice 3
    "bodies.dig_crumbs",          // plan G-0045 slice 4
    "bodies.grains",              // I-0161 run 2 S1 (G-0058): bodies meet loose stuff
    "bodies.plough_speed",
    "bodies.plough_follows_gravity",
    "bodies.grains_pin",
    "bodies.meet_carry",
    "bodies.fling_share",
    "bodies.plough_max_px",
    "bodies.plough_keep_share",
    "bodies.plough_keep_ticks",
    "bodies.plough_keep_turn_deg",
    "bodies.plough_keep_slowing",
    "bodies.fast_step_apart", // I-0161 run 2 S1 finish: far debris never touches near things
    "bodies.knock_loose",     // I-0161 run 2 S2: settled debris knocked loose, bodies bounce
    "bodies.knock_speed",
    "bodies.knock_max_blocks",
    "bodies.knock_memory",
    "bodies.knock_from_above",
    "bodies.bounce",
    "bodies.bounce_speed",
    "bodies.rooms_stay_body", // Spike 1 M4 slice 2b: a raft ashore stays a raft
    "cargo.model",            // plan G-0056 slice 1 (room cargo): after the bodies rows
    "cargo.enter_cap_px",
    "cargo.tip_deg",
    "cargo.slide",
    "cargo.dig_inside",
    "cargo.sleep_ticks",
    "cargo.weight", // plan G-0056 slice 2
    "cargo.stand",
    "cargo.collect",
    "cargo.pours_out", // plan G-0056 slice 3
    "wind.model",      // Spike 1 M4 slice 1: the Wind tab, the table's last
    "weather.force",
    "weather.storms",
    "weather.slot_s",
    "weather.change_s",
    "weather.calm",
    "weather.breezy",
    "weather.windy",
    "weather.storm",
    "weather.calm_gusts",
    "weather.breezy_gusts",
    "weather.windy_gusts",
    "weather.storm_gusts",
    "weather.heavy", // Spike 1 M4 slice 4b
    "weather.heavy_gusts",
    "weather.drizzle_least",
    "weather.drizzle_most",
    "weather.drizzle_gusts",
    "weather.drizzle_rain",
    "weather.storm_rain",
    "weather.heavy_rain",
    "weather.drizzle_dark",
    "weather.storm_dark",
    "weather.heavy_dark",
    "weather.heavy_share",
    "weather.drizzle_share",
    "wind.strength",
    "wind.ground_share",
    "wind.full_height",
    "wind.gust_big",
    "wind.gust_small",
    "wind.shelter",
    "wind.shelter_reach",
    "wind.roof_reach",
    "wind.pushes", // Spike 1 M4 slice 2: what the wind pushes
    "wind.body_push",
    "wind.wake_accel",
    "wind.wake_afloat",
    "wind.players",
    "wind.player_model",
    "wind.player_share",
    "wind.particles",
    "wind.player_from", // Spike 1 M4 slice 2b: wind on foot
    "wind.player_full",
    "wind.walk_against",
    "wind.walk_with",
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
