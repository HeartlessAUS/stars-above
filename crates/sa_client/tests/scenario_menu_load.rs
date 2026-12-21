//! # The scenario menu loads exactly like the number keys (plan G-0029 "Proof")
//!
//! The menu (`scenario_menu.rs`) only ever hands back `MenuAction::Load(name)`; the window then saves the world it's
//! leaving and calls [`Session::load_named`], the same function the number keys reach through
//! [`Session::load_numbered`]. These tests check that the two give the same world tick for tick, and that every name
//! the menu can offer is a scenario the session can load.

use sa_client::scenario_menu::{MenuAction, MenuKey, ScenarioMenu};
use sa_client::session::Session;
use sa_net::PlayerInput;
use std::path::PathBuf;

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
}

/// Play `ticks` ticks standing still and give the world's fingerprint and the player's position.
fn play(s: &mut Session, ticks: u32) -> (u64, (f64, f64)) {
    for _ in 0..ticks {
        s.step(PlayerInput::default());
    }
    (s.world.fingerprint(), s.player_draw_pos())
}

#[test]
fn loading_by_name_is_exactly_loading_by_number() {
    let (mut by_number, _) = Session::start(scenarios(), "default");
    let (mut by_name, _) = Session::start(scenarios(), "default");
    let index = (by_number.scenario_names.iter())
        .position(|n| n == "sand-bed")
        .unwrap();
    by_number.load_numbered(index).unwrap();
    by_name.load_named("sand-bed").unwrap();
    assert_eq!(by_number.scenario_name, by_name.scenario_name);
    assert_eq!(by_number.scenario, by_name.scenario);
    assert_eq!(play(&mut by_number, 120), play(&mut by_name, 120));
}

#[test]
fn what_the_menu_loads_is_a_scenario_the_session_loads() {
    let (mut s, _) = Session::start(scenarios(), "default");
    let catalogue = sa_scenarios::catalogue(&s.scenario_dir);
    let names: Vec<&str> = catalogue.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names, s.scenario_names,
        "the menu lists exactly the number keys' list"
    );
    let mut menu = ScenarioMenu::new(catalogue, vec![], vec![], 5);
    menu.open_at(&s.scenario_name);
    for c in "u-bend-seam".chars() {
        menu.key(MenuKey::Char(c));
    }
    let MenuAction::Load(name) = menu.key(MenuKey::Enter) else {
        panic!("Enter should load the match");
    };
    assert_eq!(name, "u-bend-seam");
    s.load_named(&name).unwrap();
    assert_eq!(s.scenario_name, "u-bend-seam");
    assert!(s.load_named("no-such-scenario").is_err());
}
