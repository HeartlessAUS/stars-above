//! Tests of who made and who touched a body (`crumble/authors.rs`), through the real server: players place blocks, dig
//! them free, and the bodies that fall carry the right numbers, over a landing, a cut in two and a save.

use super::*;
use crate::Server;
use crate::tests::flat_world;
use sa_net::{ClientMsg, PlayerInput};
use sa_world::{Material, MaterialTable};

/// The flat test world's ground starts at this row of blocks.
const GROUND: i64 = 25;

/// A server whose players 3 and 5 stand on the flat world's ground (nobody is player 0: these are guests' numbers).
fn two_players() -> Server {
    let mut s = Server::new(flat_world());
    s.add_player(3, 100.0, 178.0);
    s.add_player(5, 300.0, 178.0);
    s.tuning.particles.chip_max_px = 0; // pieces keep every pixel
    s
}

/// A stone tower one block wide and `tall` high at column `bx`, whose blocks above the lowest `player` placed. (Placed
/// through the memory, not by hand: these tests are about what happens to blocks that have a maker.)
fn tower(s: &mut Server, bx: i64, tall: i64, player: PlayerId) {
    let blocks: Vec<(i64, i64)> = (1..=tall).map(|n| (bx, GROUND - n)).collect();
    for &(x, y) in &blocks {
        s.world.fill_block(x, y, Material::Stone);
    }
    s.crumble.note_placed(player, &blocks);
    // The support count notices the new blocks as it does any change made outside a tick.
    s.set_materials(MaterialTable::builtin());
    s.tick();
}

/// Player `who` holds the mining tool on the middle of block (bx, by) for `ticks` ticks.
fn dig(s: &mut Server, who: PlayerId, (bx, by): (i64, i64), ticks: u32) {
    let input = PlayerInput {
        dig: true,
        aim_x: (bx * BLOCK_PX) as f64 + 4.0,
        aim_y: (by * BLOCK_PX) as f64 + 4.0,
        ..Default::default()
    };
    s.handle(ClientMsg::Input(who, input));
    for _ in 0..ticks {
        s.tick();
    }
    s.handle(ClientMsg::Input(who, PlayerInput::default()));
}

/// Tick until a body exists (at most two seconds), and give its id and names.
fn first_body(s: &mut Server) -> (u32, Authors) {
    for _ in 0..120 {
        if let Some(p) = s.pieces().values().next() {
            return (p.id, p.authors);
        }
        s.tick();
    }
    panic!("nothing broke off");
}

fn who_touched(a: Authors) -> Option<(PlayerId, How)> {
    a.touched.map(|t| (t.who, t.how))
}

/// Player 3's tower, dug free by player 5: made by 3, touched by 5. The log's news says the same.
#[test]
fn a_built_tower_dug_free_is_its_builders_and_touched_by_the_digger() {
    let mut s = two_players();
    tower(&mut s, 40, 6, 3);
    dig(&mut s, 5, (40, GROUND - 1), 60);
    let (_, a) = first_body(&mut s);
    assert_eq!(a.made_by, Some(3));
    assert_eq!(who_touched(a), Some((5, How::Dug)));
}

/// Natural ground broken loose is made by nobody; whoever dug it free has touched it.
#[test]
fn natural_rock_dug_free_is_made_by_nobody() {
    let mut s = two_players();
    tower(&mut s, 40, 6, 3);
    s.crumble.authors.placed.clear(); // as if the planet had been made with it
    dig(&mut s, 5, (40, GROUND - 1), 60);
    let (_, a) = first_body(&mut s);
    assert_eq!(a.made_by, None);
    assert_eq!(who_touched(a), Some((5, How::Dug)));
}

/// It lands, settles and is ground again; dug through in the middle, both halves are still player 3's.
#[test]
fn both_halves_of_a_body_cut_in_two_keep_its_maker() {
    let mut s = two_players();
    tower(&mut s, 40, 9, 3);
    dig(&mut s, 5, (40, GROUND - 1), 60);
    first_body(&mut s);
    for _ in 0..600 {
        s.tick();
    }
    assert!(s.pieces().is_empty(), "it settled");
    assert_eq!(
        s.crumble.placed_blocks(),
        8,
        "its blocks are player 3's again"
    );
    // Wherever it came to rest: two islands made of its blocks, one from each half.
    let blocks: Vec<(i64, i64)> = (s.crumble.authors.placed.keys())
        .map(|&(by, bx)| (bx, by))
        .collect();
    let (mut one, mut other) = (blocks[..3].to_vec(), blocks[4..].to_vec());
    one.sort_unstable();
    other.sort_unstable();
    for half in [one, other] {
        assert_eq!(s.crumble.authors_of_island(&half).made_by, Some(3));
        assert_eq!(
            s.crumble.authors_of_island(&half).made_by,
            None,
            "they left the ground"
        );
    }
}

/// Half is the line: a cliff with a few placed blocks on it isn't theirs, and of two builders the bigger share wins.
#[test]
fn most_of_a_body_must_be_placed_for_it_to_have_a_maker() {
    let mut m = AuthorMemory::default();
    let island: Vec<(i64, i64)> = (0..10).map(|bx| (bx, 7)).collect();
    let place = |m: &mut AuthorMemory, blocks: std::ops::Range<i64>, who| {
        m.placed.extend(blocks.map(|bx| ((7, bx), who)));
    };
    place(&mut m, 0..4, 3);
    assert_eq!(m.maker_of(&island, 1024), None, "4 of 10");
    place(&mut m, 4..5, 9);
    assert_eq!(
        m.maker_of(&island, 1024),
        Some(3),
        "5 of 10, most of them 3's"
    );
    place(&mut m, 5..8, 9);
    assert_eq!(
        m.maker_of(&island, 1024),
        Some(3),
        "4 each: the lower number"
    );
    place(&mut m, 8..9, 9);
    assert_eq!(m.maker_of(&island, 1024), Some(9));
}

/// A dig counts beside a body, corners too, across the planet's seam, newest first, and for a minute.
#[test]
fn the_newest_dig_beside_a_body_counts_for_a_minute() {
    let touch = |who, tick| Touch {
        who,
        tick,
        how: How::Dug,
    };
    let mut m = AuthorMemory::default();
    let island = [(1023, 7), (1024, 7), (1025, 7)]; // across the seam of a planet 1,024 round
    m.touch_spot(vec![(2, 8)], touch(4, 100)); // block 2 is 1026: a corner away from 1025
    assert_eq!(m.last_touch(&island, 1024, 200), Some(touch(4, 100)));
    m.touch_spot(vec![(3, 7)], touch(5, 150)); // two away: not beside it
    assert_eq!(m.last_touch(&island, 1024, 200), Some(touch(4, 100)));
    m.touch_spot(vec![(1022, 6)], touch(6, 160));
    assert_eq!(m.last_touch(&island, 1024, 200), Some(touch(6, 160)));
    assert_eq!(m.last_touch(&island, 1024, 160 + TOUCH_TICKS), None);
    m.forget_old(60 * 60 * 10);
    assert!(m.spots.is_empty());
    // Digging on in the same place is one spot, however long it takes.
    (0..50).for_each(|t| m.touch_spot(vec![(9, 9)], touch(4, t)));
    assert_eq!(m.spots.len(), 1);
    assert_eq!(m.spots[0].touch.tick, 49);
}

/// A placed block that is mined away is nobody's any more.
#[test]
fn a_mined_block_loses_its_maker() {
    let mut s = two_players();
    s.tuning.mining.drops_crumbs = false; // or its own crumbs pack into a new block in the same place
    tower(&mut s, 40, 1, 3);
    assert_eq!(s.crumble.placed_blocks(), 1);
    dig(&mut s, 5, (40, GROUND - 1), 300);
    assert_eq!(s.crumble.placed_blocks(), 0);
}

/// Placing a block with the real tool writes the player's number down.
#[test]
fn placing_a_block_remembers_the_player() {
    let mut s = two_players();
    let input = PlayerInput {
        place: true,
        aim_x: 128.0,
        aim_y: (GROUND * BLOCK_PX) as f64 - 4.0,
        place_material: Material::Stone as u8,
        ..Default::default()
    };
    s.handle(ClientMsg::Input(3, input));
    s.tick();
    let placed: Vec<_> = s.crumble.authors.placed.clone().into_iter().collect();
    assert_eq!(placed, [((GROUND - 1, 16), 3)]);
}

/// A body in the air and the placed blocks of the ground keep their names over a save. A save from before the section
/// loads as nobody's.
#[test]
fn a_save_keeps_the_names_and_an_old_save_has_none() {
    let mut s = two_players();
    tower(&mut s, 40, 6, 3);
    tower(&mut s, 60, 3, 5);
    dig(&mut s, 5, (40, GROUND - 1), 60);
    let (id, a) = first_body(&mut s);
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let (mut file, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let load = |file: &sa_save::SaveFile| {
        let (s, _) = Server::restore(flat_world(), MaterialTable::builtin(), file).unwrap();
        s
    };
    let loaded = load(&file);
    assert_eq!(loaded.pieces()[&id].authors, a);
    assert_eq!(loaded.crumble.authors.placed, s.crumble.authors.placed);
    assert_eq!(loaded.fingerprint(), s.fingerprint());
    file.authors = Default::default();
    let old = load(&file);
    assert!(old.pieces()[&id].authors.is_nobody());
    assert_eq!(old.crumble.placed_blocks(), 0);
}

/// A ship is touched by whoever steers it; what it knocks loose is touched by them too.
#[test]
fn a_hit_passes_the_touch_on() {
    let mut s = two_players();
    let mut block = |x| {
        let cells = vec![Material::Stone as u8; 64];
        let b = crate::Bitmap { w: 8, h: 8, cells };
        (s.crumble).add_body(
            b,
            (x, 40),
            crate::BodyKind::Debris,
            &s.materials,
            &s.tuning,
            &s.world,
        )
    };
    let (hitter, other) = (block(200), block(400));
    s.crumble.pass_touch(hitter, other);
    assert_eq!(who_touched(s.pieces()[&other].authors), None, "nobody's");
    s.crumble.touch_body(hitter, 7, How::Steered);
    s.crumble.pass_touch(hitter, other);
    assert_eq!(
        who_touched(s.pieces()[&other].authors),
        Some((7, How::Knocked))
    );
}
