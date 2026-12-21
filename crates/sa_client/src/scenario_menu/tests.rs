//! Tests for the scenario menu's rules (plan G-0029 "Proof"): the search, the grouping (counts add up to every
//! scenario), Recent's order and length, the favourites star and number keys, keyboard moves that wrap, Esc, and
//! double-clicks. They use small made-up catalogues, plus the real `scenarios/` folder for the counts.

use super::*;
use std::path::PathBuf;

/// A made-up scenario in category `cat` (empty = none, so "Other").
fn info(name: &str, cat: &str, desc: &str) -> ScenarioInfo {
    ScenarioInfo {
        name: name.into(),
        title: format!("Title of {name}"),
        description: desc.into(),
        category: cat.into(),
        tags: vec![],
    }
}

/// Six scenarios over three categories (in `list` order: default first, then A-Z).
fn sample() -> Vec<ScenarioInfo> {
    vec![
        info("default", "Start", "A fresh planet."),
        info("sand-bed", "Sand and crumbs", "Loose sand over stone."),
        info("sandstorm", "Sand and crumbs", "A slab of sand drops."),
        info("sea", "Water", "A beach and a sea."),
        info("swim-pool", "Water", "A pool to swim in."),
        info("u-bend", "Water", "Two arms of water that level."),
    ]
}

fn menu() -> ScenarioMenu {
    ScenarioMenu::new(sample(), vec!["sea".into(), "default".into()], vec![], 5)
}

/// The names of the chosen group's rows.
fn names(m: &ScenarioMenu) -> Vec<String> {
    (m.lines().into_iter())
        .filter_map(|l| match l {
            Line::Item(i) => Some(m.entries()[i].name.clone()),
            Line::Heading { .. } => None,
        })
        .collect()
}

/// Choose the group called `label`.
fn choose(m: &mut ScenarioMenu, label: &str) {
    let g = m.groups().iter().position(|g| g.label() == label).unwrap();
    m.click_group(g);
}

#[test]
fn groups_are_recent_favourites_all_then_categories_in_plan_order() {
    let m = menu();
    let labels: Vec<&str> = m.groups().iter().map(Group::label).collect();
    assert_eq!(
        labels,
        [
            "Recent",
            "Favourites",
            "All",
            "Start",
            "Water",
            "Sand and crumbs"
        ]
    );
    let no_recent = ScenarioMenu::new(sample(), vec![], vec![], 0);
    assert_eq!(
        no_recent.groups()[0],
        Group::Favourites,
        "recent_count 0 hides it"
    );
}

#[test]
fn a_scenario_without_a_category_goes_under_other_last() {
    let mut list = sample();
    list.push(info("odd-one", "", "No category."));
    list.push(info("weird", "Zebra things", "An unknown category."));
    let m = ScenarioMenu::new(list, vec![], vec![], 5);
    let labels: Vec<&str> = m.groups().iter().map(Group::label).collect();
    assert_eq!(&labels[labels.len() - 2..], ["Zebra things", "Other"]);
}

#[test]
fn typing_filters_by_name_title_description_category_and_tags_and_jumps_to_all() {
    let mut m = menu();
    m.open_at("sea");
    assert_eq!(m.groups()[m.group()], Group::Category("Water".into()));
    for c in "sand".chars() {
        m.key(MenuKey::Char(c));
    }
    assert_eq!(
        m.groups()[m.group()],
        Group::All,
        "the first letter jumps to All"
    );
    assert_eq!(names(&m), ["sand-bed", "sandstorm"]);
    // Every word must match, in any case; the description counts.
    m.key(MenuKey::Backspace);
    m.key(MenuKey::Backspace);
    m.key(MenuKey::Backspace);
    m.key(MenuKey::Backspace);
    assert_eq!(m.filter(), "");
    for c in "WATER LEVEL".chars() {
        m.key(MenuKey::Char(c));
    }
    assert_eq!(names(&m), ["u-bend"], "two words, both must match");
    // Tags are searched too.
    let mut tagged = sample();
    tagged[4].tags = vec!["spike-1".into(), "M2".into()];
    let mut t = ScenarioMenu::new(tagged, vec![], vec![], 5);
    t.open_at("default");
    for c in "spike-1".chars() {
        t.key(MenuKey::Char(c));
    }
    assert_eq!(names(&t), ["swim-pool"]);
}

#[test]
fn control_characters_never_reach_the_search_box() {
    let mut m = menu();
    m.open_at("default");
    for c in ['\t', '\r', '\u{8}', '\u{1b}'] {
        m.key(MenuKey::Char(c));
    }
    assert_eq!(m.filter(), "");
}

#[test]
fn all_shows_a_heading_per_category_with_its_count() {
    let mut m = menu();
    m.open_at("nothing-like-this");
    assert_eq!(
        m.groups()[m.group()],
        Group::All,
        "an unknown current scenario opens All"
    );
    let headings: Vec<(String, usize)> = (m.lines().into_iter())
        .filter_map(|l| match l {
            Line::Heading { category, count } => Some((category, count)),
            Line::Item(_) => None,
        })
        .collect();
    assert_eq!(
        headings,
        [
            ("Start".to_string(), 1),
            ("Water".to_string(), 3),
            ("Sand and crumbs".to_string(), 2)
        ]
    );
    assert_eq!(
        names(&m),
        [
            "default",
            "sea",
            "swim-pool",
            "u-bend",
            "sand-bed",
            "sandstorm"
        ],
        "grouped in the left column's order"
    );
}

#[test]
fn up_and_down_wrap_round_and_left_right_change_group_and_wrap() {
    let mut m = menu();
    m.open_at("sea");
    assert_eq!(m.selected().unwrap().name, "sea");
    m.key(MenuKey::Up);
    assert_eq!(
        m.selected().unwrap().name,
        "u-bend",
        "up from the top wraps to the bottom"
    );
    m.key(MenuKey::Down);
    assert_eq!(
        m.selected().unwrap().name,
        "sea",
        "down from the bottom wraps to the top"
    );
    m.key(MenuKey::Right);
    assert_eq!(m.groups()[m.group()].label(), "Sand and crumbs");
    m.key(MenuKey::Right);
    assert_eq!(
        m.groups()[m.group()].label(),
        "Recent",
        "past the last group: the first"
    );
    m.key(MenuKey::Left);
    assert_eq!(m.groups()[m.group()].label(), "Sand and crumbs");
    assert_eq!(
        m.selected().unwrap().name,
        "sand-bed",
        "a new group selects its first row"
    );
    m.key(MenuKey::PageDown);
    assert_eq!(
        m.selected().unwrap().name,
        "sandstorm",
        "page down stops at the end"
    );
}

#[test]
fn enter_loads_the_selection_and_closes_and_esc_just_closes() {
    let mut m = menu();
    m.open_at("sea");
    m.key(MenuKey::Down);
    assert_eq!(m.key(MenuKey::Enter), MenuAction::Load("swim-pool".into()));
    assert!(!m.is_open());
    m.open_at("sea");
    assert!(m.is_open());
    assert_eq!(m.key(MenuKey::Escape), MenuAction::Close);
    assert!(!m.is_open());
    // Nothing selected (a search with no match): Enter does nothing.
    m.open_at("sea");
    for c in "zzz".chars() {
        m.key(MenuKey::Char(c));
    }
    assert_eq!(m.key(MenuKey::Enter), MenuAction::None);
    assert!(m.is_open());
}

#[test]
fn recent_is_newest_first_without_repeats_and_capped() {
    let mut m = ScenarioMenu::new(sample(), vec![], vec![], 3);
    for n in ["default", "sea", "u-bend", "sea", "sand-bed"] {
        m.loaded(n);
    }
    assert_eq!(m.recent(), ["sand-bed", "sea", "u-bend"]);
    choose(&mut m, "Recent");
    assert_eq!(names(&m), ["sand-bed", "sea", "u-bend"]);
    m.set_recent_cap(2);
    assert_eq!(
        m.recent(),
        ["sand-bed", "sea"],
        "a smaller cap drops the oldest"
    );
    assert_eq!(
        m.groups()[m.group()],
        Group::Recent,
        "the chosen group stays chosen"
    );
    m.set_recent_cap(0);
    assert!(m.recent().is_empty() && !m.groups().contains(&Group::Recent));
}

#[test]
fn the_star_toggles_a_favourite_and_number_keys_follow_the_list() {
    let mut m = menu();
    assert_eq!(m.favourite_for_key(1).as_deref(), Some("sea"));
    assert_eq!(m.favourite_for_key(2).as_deref(), Some("default"));
    assert_eq!(m.favourite_for_key(3), None);
    assert_eq!(
        m.favourite_for_key(0),
        None,
        "0 opens the menu, it never loads"
    );
    assert_eq!(m.toggle_favourite("u-bend"), MenuAction::FavouritesChanged);
    assert_eq!(
        m.favourite_key("u-bend"),
        Some(3),
        "a new favourite goes last"
    );
    m.toggle_favourite("sea");
    assert_eq!(m.favourites(), ["default", "u-bend"]);
    assert_eq!(m.favourite_for_key(1).as_deref(), Some("default"));
    // The * key stars the selected row; in the Favourites group, unstarring takes it out of the list.
    m.open_at("default");
    choose(&mut m, "Favourites");
    assert_eq!(names(&m), ["default", "u-bend"]);
    m.key(MenuKey::Char('*')); // typed: goes to the search box, not a toggle
    m.key(MenuKey::Backspace);
    choose(&mut m, "Favourites");
    m.key(MenuKey::ToggleFavourite);
    assert_eq!(names(&m), ["u-bend"]);
    assert_eq!(m.selected().unwrap().name, "u-bend");
}

#[test]
fn a_favourite_that_no_longer_exists_is_kept_but_gets_no_key() {
    let m = ScenarioMenu::new(sample(), vec!["gone".into(), "sea".into()], vec![], 5);
    assert_eq!(m.favourites(), ["gone", "sea"], "kept in the setting");
    assert_eq!(m.favourite_for_key(1).as_deref(), Some("sea"));
    assert_eq!(m.favourite_key("gone"), None);
}

#[test]
fn ten_favourites_give_keys_1_to_9_and_the_tenth_none() {
    let mut list = sample();
    for i in 0..6 {
        list.push(info(&format!("x{i}"), "Water", "more"));
    }
    let favs: Vec<String> = list.iter().map(|e| e.name.clone()).take(10).collect();
    let m = ScenarioMenu::new(list, favs.clone(), vec![], 5);
    assert_eq!(m.favourite_key(&favs[8]), Some(9));
    assert_eq!(
        m.favourite_key(&favs[9]),
        Some(0),
        "listed, but past the number keys"
    );
}

#[test]
fn a_double_click_loads_and_two_slow_clicks_only_select() {
    let mut m = menu();
    m.open_at("sea");
    let swim = names(&m).iter().position(|n| n == "swim-pool").unwrap();
    assert_eq!(m.click_line(swim, 10.0), MenuAction::None);
    assert_eq!(m.selected().unwrap().name, "swim-pool");
    assert_eq!(m.click_line(swim, 11.0), MenuAction::None, "too slow");
    assert_eq!(
        m.click_line(swim, 11.0 + DOUBLE_CLICK_S * 0.5),
        MenuAction::Load("swim-pool".into())
    );
    // A heading line does nothing.
    m.open_at("unknown");
    assert_eq!(m.click_line(0, 1.0), MenuAction::None);
}

#[test]
fn the_selection_scrolls_into_view_and_the_wheel_scrolls_freely() {
    let mut list = Vec::new();
    for i in 0..30 {
        list.push(info(&format!("s{i:02}"), "Water", "x"));
    }
    let mut m = ScenarioMenu::new(list, vec![], vec![], 5);
    m.open_at("s00");
    assert_eq!(m.scroll_for(10), 0);
    for _ in 0..15 {
        m.key(MenuKey::Down);
    }
    assert_eq!(m.selected_line(), Some(15));
    assert_eq!(m.scroll_for(10), 6, "line 15 is the last of 10 shown");
    m.scroll_by(-100, 10);
    assert_eq!(
        m.scroll_for(10),
        0,
        "the wheel isn't undone by the selection"
    );
    m.scroll_by(100, 10);
    assert_eq!(m.scroll_for(10), 20, "never past the end");
    m.key(MenuKey::Up); // back to following the selection
    assert_eq!(m.scroll_for(10), 14);
}

/// Plan G-0029 proof: on the real `scenarios/` folder, the categories' counts add up to every scenario (none lost,
/// none counted twice), and "All" holds them all.
#[test]
fn real_catalogue_counts_add_up_to_every_scenario() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let entries = sa_scenarios::catalogue(&dir);
    let total = entries.len();
    assert_eq!(total, sa_scenarios::list(&dir).len());
    assert!(total >= 58, "{total}");
    let m = ScenarioMenu::new(entries, vec![], vec![], 5);
    let mut sum = 0;
    for (g, group) in m.groups().iter().enumerate() {
        if let Group::Category(_) = group {
            sum += m.group_count(g);
        }
    }
    assert_eq!(sum, total);
    assert_eq!(
        m.group_count(m.groups().iter().position(|g| *g == Group::All).unwrap()),
        total
    );
    assert!(
        !m.groups().contains(&Group::Category(OTHER.into())),
        "every shipped scenario has a category"
    );
}
