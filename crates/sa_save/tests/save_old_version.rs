//! `save-old-version`: the committed format-1 save must always load (M6, plan G-0018: "old saves keep loading").
//!
//! `fixtures/v1-drop-lab.sav` was written once by the first save format (the drop lab 20 ticks in, its slab falling;
//! made by the ignored test `write_the_v1_fixture` in `sa_client`). It is never rewritten. If a change to the format
//! makes this test fail, the change broke every old save: keep reading version 1 (see `src/format.rs`) instead.
//! The full load into a running game is tested in `sa_client` (`the_committed_v1_save_still_loads_and_plays_on`).

use sa_save::SaveFile;
use std::path::PathBuf;

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_v1_fixture_loads_with_every_section() {
    let bytes = fixture("v1-drop-lab.sav");
    assert_eq!(&bytes[..8], b"SA-SAVE\0");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    let (file, warnings) = SaveFile::from_bytes(&bytes).expect("format 1 must keep loading");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(file.info.game_build, "fixture");
    assert_eq!(file.world.scenario_name, "drop-lab");
    assert_eq!(
        (file.world.seed, file.world.chunks_x, file.world.chunks_y),
        (1, 128, 32)
    );
    assert!(
        file.world.scenario_ron.contains("seed:1") || file.world.scenario_ron.contains("seed: 1")
    );
    assert!(!file.world.whole_world);
    assert!(!file.chunks.is_empty() && file.chunks.iter().all(|c| c.cells.len() == 64 * 64));
    assert_eq!(file.players.len(), 1);
    assert_eq!(file.pieces.pieces.len(), 1, "the falling slab");
    let slab = &file.pieces.pieces[0];
    assert_eq!((slab.w, slab.h), (48, 16));
    assert!(
        !slab.asleep && slab.body.is_some_and(|b| b.vy < 0.0),
        "falling (y up in the body)"
    );
    assert_eq!(file.sim.tick, 20);
    assert!(file.tuning_ron.contains("planet_g"));
}

/// Fix run 16 (E-0079): every committed save from before the `loose` section loads, with an empty loose-piece list
/// and no warning (the list is optional: a save without it is simply an older save).
#[test]
fn saves_from_before_the_loose_section_load_with_an_empty_list() {
    for name in [
        "v1-drop-lab.sav",
        "f1-pieces3-sim2-ships1-ship-pad.sav",
        "f2-sky-lab.sav",
        "f3-float-boat-flooding.sav",
    ] {
        let (file, warnings) = SaveFile::from_bytes(&fixture(name)).expect(name);
        assert!(warnings.is_empty(), "{name}: {warnings:?}");
        assert!(file.loose.is_empty(), "{name}");
    }
}
