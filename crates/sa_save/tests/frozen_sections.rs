//! # Frozen sections (outside review SV-09): the next edit to a save struct is caught by a test
//!
//! **Why this exists.** A save section is written with `postcard`, which stores fields in order with no names. So
//! adding, removing or reordering a field in `PlayerSave`, `PieceSave`, `MotionSave`, `BodySave`, `SimSection` or
//! `ShipSave` without bumping that section's version makes every save written since unreadable, and before this file
//! every test still passed (they only round-trip today's structs). The rule (`src/format.rs` header): never change
//! what an existing section version means; write a new version with a new struct and keep reading the old one.
//!
//! **What it checks.** For each section this game writes, a fixed sample value is encoded and compared with bytes
//! committed in `tests/fixtures/sections/<tag>-v<version>.bin`, and the committed bytes are decoded back into the
//! sample. And the list of sections a save holds (tags and versions) must equal [`WRITTEN`]. So:
//! - change a save struct without a new version: the bytes differ, this test fails and says what to do;
//! - bump a version or add a section: [`WRITTEN`] differs: add a sample and a fixture for it here (run the writer).
//!   A section written only when it holds something (the bridge's `!sky`) goes in [`WRITTEN_WHEN_USED`].
//!
//! `BodySave` is shared by `pieces` versions 1 to 3: changing it breaks all three at once. Freeze a copy per version
//! (as `v1::PieceSave` is) before changing it.
//!
//! Run: `cargo test -p sa_save --test frozen_sections`. Missing fixtures are written once (never overwritten) by
//! `cargo test -p sa_save --test frozen_sections -- --ignored write_missing_section_fixtures`.

use sa_save::{
    AuthorsSection, BackChunkSave, BackgroundSection, BodyAuthorSave, BodyCargoSave, BodySave,
    CargoSection, ChunkSave, CollectedSave, CrateSave, CrumbsSection, FloatingSection,
    LooseSection, MotionSave, OutTraySection, ParcelSave, PeopleSection, PieceSave, PiecesSection,
    PlacedRun, PlayerSave, SaveFile, SaveInfo, ShipBackSave, ShipRoomsSave, ShipSave, ShipsSection,
    SimSection, SkyChunkSave, SkySection, TouchSave, WorldSection, floating_v1,
};
use std::path::PathBuf;

/// Every section this game writes, with its version, in file order. Change it only together with a new sample and
/// fixture below (and the old version kept readable in `src/format.rs`).
const WRITTEN: [(&str, u16); 8] = [
    ("info", 1),
    ("world", 1),
    ("chunks", 1),
    ("players", 1),
    ("pieces", 3),
    ("sim", 2),
    ("tuning", 1),
    ("ships", 1),
];

/// Sections written only when they hold something, after [`WRITTEN`]'s (Spike 1 bridge K3: `!sky`, only when the
/// sky holds something; an empty sky writes exactly [`WRITTEN`]; Spike 1 M3 F2: `!floating`, only when a ship's
/// rooms or room water hold something an older build would lose; background walls: `!background`, only when a back
/// wall differs from the natural one; mining crumbs: `crumbs`, only when someone collected something; fix run 16:
/// `loose`, only when the scenario dropped loose pieces; room cargo: `!cargo`, only when a body holds a grain).
const WRITTEN_WHEN_USED: [(&str, u16); 10] = [
    ("!sky", 1),
    ("!floating", 1),
    ("!background", 1),
    ("crumbs", 1),
    // Plan G-0045 slice 2: `!floating` at version 2, only when a body that isn't a ship has rooms worth saving.
    ("!floating", 2),
    // Fix run 16 (E-0079): the scenario's loose-piece list.
    ("loose", 1),
    // Plan G-0056 (room cargo): the grains lying in bodies' rooms (critical).
    ("!cargo", 1),
    // HS-0: who made and touched the bodies, and the blocks players placed (optional).
    ("authors", 1),
    ("people", 1),    // HS-0: whose player number is whose (optional)
    ("!out_tray", 1), // HS-0: pieces on their way off the planet (critical)
];

/// Where the committed section bytes live. A critical tag's `!` is left out of the file name (`sky-v1.bin`).
fn fixture_path(tag: &str, version: u16) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sections")
        .join(format!("{}-v{version}.bin", tag.trim_start_matches('!')))
}

/// A sample of every section, encoded as this game encodes it: (tag, version, bytes). Every field has a value that
/// isn't its default, so a moved or retyped field changes the bytes.
fn samples() -> Vec<(&'static str, u16, Vec<u8>)> {
    let enc = |v: &dyn erased::Encode| v.encode();
    vec![
        ("info", 1, enc(&info())),
        ("world", 1, enc(&world())),
        ("chunks", 1, enc(&chunks())),
        ("players", 1, enc(&players())),
        ("pieces", 3, enc(&pieces())),
        ("sim", 2, enc(&sim())),
        ("tuning", 1, enc(&"(planet_g: 0.38)".to_string())),
        ("ships", 1, enc(&ships())),
        ("!sky", 1, enc(&sky())),
        ("!floating", 1, enc(&floating_as_v1())),
        ("!background", 1, enc(&background())),
        ("crumbs", 1, enc(&crumbs())),
        ("!floating", 2, enc(&floating_v2())),
        ("loose", 1, enc(&loose())),
        ("!cargo", 1, enc(&cargo())),
        ("authors", 1, enc(&authors())),
        ("people", 1, enc(&people())),
        ("!out_tray", 1, enc(&out_tray())),
    ]
}

/// A tiny way to keep different section types in one list.
mod erased {
    pub trait Encode {
        fn encode(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn encode(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("encodes")
        }
    }
}

fn info() -> SaveInfo {
    SaveInfo {
        game_build: "frozen".into(),
        saved_unix_s: 1_800_000_000,
    }
}

fn world() -> WorldSection {
    WorldSection {
        seed: 7,
        chunks_x: 128,
        chunks_y: 32,
        scenario_name: "ship-pad".into(),
        scenario_ron: "(seed: 7)".into(),
        generator_version: 3,
        whole_world: true,
    }
}

fn chunks() -> Vec<ChunkSave> {
    vec![ChunkSave {
        cx: 5,
        cy: 9,
        cells: vec![1, 2, 3, 0x41, 0x81],
    }]
}

fn players() -> Vec<PlayerSave> {
    vec![PlayerSave {
        id: 2,
        x: 100.25,
        y: -3.5,
        vx: 12.0,
        vy: -225.0,
        on_ground: true,
        facing: -1,
        coyote: 0.0625,
        buffered_jump: 0.125,
        jump_was_held: true,
        dig_wait: 3,
        place_wait: 4,
        mining_cell: Some(((1, 2), (3, 4))),
        mining_budget: 1.5,
        pour_budget: 2.5,
        vacuum_budget: 3.5,
        sunk_px: 5,
        sink_progress: 0.75,
        struggle_wait: 6,
        struggle_count: 9,
        struggled: true,
        exit_armed: true,
        swam_up: true,
        place_material: 4,
        place_tool: 1,
        remove_tool: 1,
    }]
}

fn pieces() -> PiecesSection {
    PiecesSection {
        next_id: 5,
        broken_off: 4,
        pieces: vec![PieceSave {
            id: 4,
            w: 2,
            h: 3,
            cells: vec![3, 3, 0, 3, 3, 3],
            origin: (-8, 40),
            x: 4.0,
            y: 48.0,
            angle: 0.25,
            asleep: true,
            body: Some(BodySave {
                x: 0.25,
                y: -3.0,
                cos: 0.5,
                sin: 0.75,
                vx: 0.5,
                vy: -2.0,
                spin: 0.125,
            }),
            last_good: (4.0, 47.5, 0.25),
            frozen: true,
            keep_body: true,
            motion: Some(MotionSave {
                vx: 30.0,
                vy: -120.5,
                spin: 0.75,
                slow_ticks: 12,
                born: 1200,
            }),
        }],
        waiting: vec![(3, 4, 2)],
        dormant: vec![(9, 9, 0xdead_beef)],
        looked: true,
        seam_col: 2,
        carved: Some(vec![(0, 5), (1, 5)]),
        lost_pieces: 1,
    }
}

fn sim() -> SimSection {
    SimSection {
        tick: 1234,
        awake: vec![0, 5],
        crumb_chunks: vec![5],
        held_by_player: vec![(0, vec![1, 2])],
        fades: vec![(100, 40), (255, 127)],
    }
}

fn ships() -> ShipsSection {
    ShipsSection {
        ships: vec![ShipSave {
            id: 1,
            seat: (-12.0, 0.5),
            thruster: (0.25, 20.0),
        }],
        crates: vec![CrateSave {
            id: 2,
            ship: 1,
            home: (8.0, 8.5),
        }],
        riders: vec![(0, 1)],
        interact_held: vec![(0, true)],
        thrusting: vec![0],
    }
}

fn sky() -> SkySection {
    SkySection {
        chunks: vec![SkyChunkSave {
            cx: 7,
            cy: -28,
            cells: vec![3, 4, 0, 0x84],
        }],
        awake: vec![(7, -28)],
        crumb_chunks: vec![(8, -2)],
        held_by_player: vec![(1, vec![(7, -27)])],
    }
}

/// Spike 1 M3 F2: one ship with a doorway, two rooms, water in one and a part-pixel flowing.
fn floating() -> FloatingSection {
    FloatingSection {
        ships: vec![ShipRoomsSave {
            id: 6,
            w: 3,
            h: 2,
            kinds: vec![(1, 2), (2, 1), (0, 3)],
            rooms: vec![(0, 3), (1, 2), (2, 1)],
            water: vec![1, 0],
            lag_angle: 0.125,
            changed: true,
            carry: vec![(1, 0, -0.25), (2, 1, 0.5)],
            made_as_ship: true,
        }],
    }
}

/// [`floating`] as `!floating` version 1 writes it (a ship's entry has no "made as a ship" flag there).
fn floating_as_v1() -> floating_v1::FloatingSection {
    floating_v1::FloatingSection::from(&floating())
}

/// Plan G-0045 slice 2: `!floating` version 2: the same entry for a body that isn't a ship (a raft), plus a ship's.
fn floating_v2() -> FloatingSection {
    let mut f = floating();
    f.ships[0].made_as_ship = false;
    f.ships.push(ShipRoomsSave {
        id: 9,
        w: 1,
        h: 1,
        kinds: vec![(0, 1)],
        rooms: vec![(1, 1)],
        water: vec![1],
        ..ShipRoomsSave::default()
    });
    f
}

/// Background walls (G-0039): one changed back-wall chunk (a built stone pixel, a mined one, natural dirt).
fn background() -> BackgroundSection {
    BackgroundSection {
        chunks: vec![BackChunkSave {
            cx: 9,
            cy: -3,
            cells: vec![0x83, 0, 2],
        }],
        ships: vec![ShipBackSave {
            ship: 2,
            holes: vec![(17, 50)],
        }],
    }
}

/// Mining crumbs (G-0039 part B): one player's tally and one cell waiting to pack.
fn crumbs() -> CrumbsSection {
    CrumbsSection {
        players: vec![CollectedSave {
            id: 1,
            rows: vec![(2, 3, 196), (3, 0, 4)],
        }],
        pack_waits: vec![(-8, 232, 900)],
    }
}

/// Fix run 16 (E-0079): the scenario's loose-piece list, in the scenario's order (not sorted).
fn loose() -> LooseSection {
    LooseSection {
        pieces: vec![7, 3, 300],
    }
}

/// HS-0: one small piece on its way out.
fn out_tray() -> OutTraySection {
    OutTraySection {
        parcels: vec![ParcelSave {
            id: 12,
            tick: 700,
            origin: "orbit-lab".into(),
            size: (3, 2),
            pixels: 4,
            velocity: (12.5, -600.0),
            spin: 0.25,
            legend: vec![('a', "stone".into()), ('b', "wood+loose".into())],
            rows: vec!["aa.".into(), ".ab".into()],
        }],
    }
}

/// HS-0: two people, and a number in between that someone without a key had.
fn people() -> PeopleSection {
    PeopleSection {
        highest: 3,
        known: vec![(0x0123_4567_89ab_cdef_0011_2233_4455_6677, 1), (9, 3)],
    }
}

/// HS-0: one body made and touched, and one run of placed blocks above the ground.
fn authors() -> AuthorsSection {
    AuthorsSection {
        bodies: vec![BodyAuthorSave {
            id: 9,
            made_by: Some(3),
            touched: Some(TouchSave {
                who: 1,
                tick: 900,
                how: 2,
            }),
        }],
        placed: vec![PlacedRun {
            by: -4,
            bx: 1020,
            len: 4,
            who: 3,
        }],
    }
}

/// Plan G-0056 (room cargo): one body's grid, every field away from its default.
fn cargo() -> CargoSection {
    CargoSection {
        bodies: vec![BodyCargoSave {
            id: 9,
            w: 4,
            h: 3,
            cells: vec![(0, 6), (0x44, 3), (4, 2), (0x42, 1)],
            down: 3,
            still_ticks: 12,
            awake: true,
        }],
    }
}

/// What to do when a section's bytes changed (printed by the failing test).
const HOW_TO_FIX: &str = "a save struct changed without a new section version: every save written since can't be read. \
Undo the change, or write the section at a new version with a new struct and keep reading this one (src/format.rs \
header), then add the new version here (WRITTEN, a sample, a fixture)";

#[test]
fn every_section_encodes_exactly_as_frozen() {
    for (tag, version, bytes) in samples() {
        let path = fixture_path(tag, version);
        let frozen = std::fs::read(&path).unwrap_or_else(|e| {
            panic!(
                "{} is missing ({e}): run the ignored writer once (see this file's header)",
                path.display()
            )
        });
        assert!(
            frozen == bytes,
            "'{tag}' v{version}: {HOW_TO_FIX}.\n frozen {frozen:?}\n now    {bytes:?}"
        );
    }
}

#[test]
fn the_frozen_bytes_decode_into_the_samples() {
    // The other direction: today's structs still read the committed bytes, and get exactly the samples back.
    let read =
        |tag: &str, version: u16| std::fs::read(fixture_path(tag, version)).unwrap_or_default();
    let take = |tag: &str, version: u16| format!("'{tag}' v{version}: {HOW_TO_FIX}");
    assert_eq!(
        postcard::from_bytes::<SaveInfo>(&read("info", 1)).ok(),
        Some(info()),
        "{}",
        take("info", 1)
    );
    assert_eq!(
        postcard::from_bytes::<WorldSection>(&read("world", 1)).ok(),
        Some(world()),
        "{}",
        take("world", 1)
    );
    assert_eq!(
        postcard::from_bytes::<Vec<ChunkSave>>(&read("chunks", 1)).ok(),
        Some(chunks()),
        "{}",
        take("chunks", 1)
    );
    assert_eq!(
        postcard::from_bytes::<Vec<PlayerSave>>(&read("players", 1)).ok(),
        Some(players()),
        "{}",
        take("players", 1)
    );
    assert_eq!(
        postcard::from_bytes::<PiecesSection>(&read("pieces", 3)).ok(),
        Some(pieces()),
        "{}",
        take("pieces", 3)
    );
    assert_eq!(
        postcard::from_bytes::<SimSection>(&read("sim", 2)).ok(),
        Some(sim()),
        "{}",
        take("sim", 2)
    );
    assert_eq!(
        postcard::from_bytes::<ShipsSection>(&read("ships", 1)).ok(),
        Some(ships()),
        "{}",
        take("ships", 1)
    );
    assert_eq!(
        postcard::from_bytes::<SkySection>(&read("!sky", 1)).ok(),
        Some(sky()),
        "{}",
        take("!sky", 1)
    );
    assert_eq!(
        postcard::from_bytes::<floating_v1::FloatingSection>(&read("!floating", 1))
            .ok()
            .map(FloatingSection::from),
        Some(floating()),
        "{}",
        take("!floating", 1)
    );
    assert_eq!(
        postcard::from_bytes::<FloatingSection>(&read("!floating", 2)).ok(),
        Some(floating_v2()),
        "{}",
        take("!floating", 2)
    );
    assert_eq!(
        postcard::from_bytes::<BackgroundSection>(&read("!background", 1)).ok(),
        Some(background()),
        "{}",
        take("!background", 1)
    );
    assert_eq!(
        postcard::from_bytes::<CrumbsSection>(&read("crumbs", 1)).ok(),
        Some(crumbs()),
        "{}",
        take("crumbs", 1)
    );
    assert_eq!(
        postcard::from_bytes::<LooseSection>(&read("loose", 1)).ok(),
        Some(loose()),
        "{}",
        take("loose", 1)
    );
}

#[test]
fn a_save_holds_exactly_the_frozen_sections() {
    let bytes = SaveFile::default().to_bytes().unwrap();
    let now = sa_save::sections_in(&bytes).unwrap();
    let frozen: Vec<(String, u16)> = WRITTEN.iter().map(|&(t, v)| (t.to_string(), v)).collect();
    assert_eq!(
        now, frozen,
        "the sections a save holds changed: add a sample and a fixture for the new tag or version here, and keep \
         reading the old version in src/format.rs"
    );
    let tags: Vec<&str> = samples().iter().map(|s| s.0).collect();
    let every: Vec<&str> = WRITTEN
        .iter()
        .chain(&WRITTEN_WHEN_USED)
        .map(|w| w.0)
        .collect();
    assert_eq!(tags, every, "a sample for every section");
}

/// Spike 1 bridge K3: a save whose sky holds something has exactly the frozen sections plus `!sky` at the end.
#[test]
fn a_save_with_a_sky_holds_the_sky_section_last() {
    let file = SaveFile {
        sky: sky(),
        ..SaveFile::default()
    };
    let now = sa_save::sections_in(&file.to_bytes().unwrap()).unwrap();
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&WRITTEN_WHEN_USED[..1]))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
}

/// Spike 1 M3 F2: a save holding the sky and room water has the frozen sections, then `!sky`, then `!floating`.
#[test]
fn a_save_with_room_water_holds_the_floating_section_last() {
    let file = SaveFile {
        sky: sky(),
        floating: floating(),
        ..SaveFile::default()
    };
    let now = sa_save::sections_in(&file.to_bytes().unwrap()).unwrap();
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&WRITTEN_WHEN_USED[..2]))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
}

/// Background walls (G-0039): a save holding the sky, room water and back walls has the frozen sections, then `!sky`,
/// `!floating` and `!background`.
#[test]
fn a_save_with_back_walls_holds_the_background_section_last() {
    let file = SaveFile {
        sky: sky(),
        floating: floating(),
        background: background(),
        ..SaveFile::default()
    };
    let now = sa_save::sections_in(&file.to_bytes().unwrap()).unwrap();
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&WRITTEN_WHEN_USED[..3]))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
}

/// Mining crumbs (G-0039 part B): a save holding everything optional has `crumbs` last.
#[test]
fn a_save_with_collected_crumbs_holds_the_crumbs_section_last() {
    let file = SaveFile {
        sky: sky(),
        floating: floating(),
        background: background(),
        crumbs: crumbs(),
        ..SaveFile::default()
    };
    let now = sa_save::sections_in(&file.to_bytes().unwrap()).unwrap();
    // Plan G-0045 slice 2: every optional section at the version these samples write (`!floating` v1: ships only),
    // so the list's last row (`!floating` v2) isn't one of them.
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&WRITTEN_WHEN_USED[..4]))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
}

/// Plan G-0045 slice 2: a save holding a body that isn't a ship (a raft) has `!floating` at version 2, in the same
/// place, and comes back exactly.
#[test]
fn a_save_with_a_rafts_rooms_writes_floating_version_2() {
    let file = SaveFile {
        floating: floating_v2(),
        ..SaveFile::default()
    };
    let bytes = file.to_bytes().unwrap();
    let now = sa_save::sections_in(&bytes).unwrap();
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&WRITTEN_WHEN_USED[4..5]))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
    assert_eq!(SaveFile::from_bytes(&bytes).unwrap().0, file);
}

/// Fix run 16 (E-0079): a save holding everything optional, the scenario's loose-piece list included, has `loose`
/// last (after `!floating` v2, the row before it in the list) and comes back exactly.
#[test]
fn a_save_with_a_loose_piece_list_holds_the_loose_section_last() {
    let file = SaveFile {
        sky: sky(),
        floating: floating_v2(),
        background: background(),
        crumbs: crumbs(),
        loose: loose(),
        ..SaveFile::default()
    };
    let bytes = file.to_bytes().unwrap();
    let now = sa_save::sections_in(&bytes).unwrap();
    // `!floating` at version 2 here (a raft's rooms), so row 1 (`!floating` v1) isn't one of them.
    let rows = [0, 4, 2, 3, 5].map(|i| WRITTEN_WHEN_USED[i]);
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&rows))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
    assert_eq!(SaveFile::from_bytes(&bytes).unwrap().0, file);
}

/// Plan G-0056 (room cargo): a save holding everything optional, room cargo included, has `!cargo` last (after
/// `loose`, the row before it) and comes back exactly.
#[test]
fn a_save_with_room_cargo_holds_the_cargo_section_last() {
    let file = SaveFile {
        sky: sky(),
        floating: floating_v2(),
        background: background(),
        crumbs: crumbs(),
        loose: loose(),
        cargo: cargo(),
        ..SaveFile::default()
    };
    let bytes = file.to_bytes().unwrap();
    let now = sa_save::sections_in(&bytes).unwrap();
    let rows = [0, 4, 2, 3, 5, 6].map(|i| WRITTEN_WHEN_USED[i]);
    let frozen: Vec<(String, u16)> = (WRITTEN.iter().chain(&rows))
        .map(|&(t, v)| (t.to_string(), v))
        .collect();
    assert_eq!(now, frozen);
    assert_eq!(SaveFile::from_bytes(&bytes).unwrap().0, file);
}

/// Not a check: writes any missing fixture (never overwrites one: a fixture rewritten by a changed struct proves
/// nothing). Run once after adding a section version (see the file header for the command).
#[test]
#[ignore]
fn write_missing_section_fixtures() {
    for (tag, version, bytes) in samples() {
        let path = fixture_path(tag, version);
        if path.exists() {
            println!("kept {}", path.display());
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        println!("wrote {} ({} bytes)", path.display(), bytes.len());
    }
}
