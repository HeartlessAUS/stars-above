//! Tests for the sky on the server (Spike 1 bridge K2–K4): what counts as changed, and saves that hold the sky.

use super::*;
use crate::tests::flat_world;
use sa_net::ServerMsg;
use sa_world::Material;

/// The flat test world with a stone platform 1,200 px above y = 0 (24 × 2 blocks), built in before the server starts,
/// as a scenario's structures are.
fn world_with_platform() -> World {
    let mut w = flat_world();
    for by in -150..-148 {
        for bx in 10..34 {
            w.fill_block(bx, by, Material::Stone);
        }
    }
    w
}

/// Save `s` and load it onto a fresh copy of `base` (the bytes round trip included).
fn round_trip(s: &mut Server, base: &World) -> Server {
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let (file, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (loaded, warnings) =
        Server::restore(base.clone(), sa_world::MaterialTable::builtin(), &file).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    loaded
}

/// K2: a structure in the sky is there when the world starts and isn't "changed"; writing there makes its chunk
/// changed (planet chunks first, then sky chunks top row first).
#[test]
fn a_sky_structure_is_not_changed_until_something_happens_there() {
    let base = world_with_platform();
    assert_eq!(
        base.get(100, -1196),
        Material::Stone,
        "the platform is real cells"
    );
    let mut s = Server::new(base);
    assert_eq!(
        s.sky_chunk_count(),
        4,
        "24 blocks = 192 px over chunk columns 1–4 (x 80..272), one row"
    );
    assert!(
        s.changed_chunks().is_empty(),
        "built at the start: not changed"
    );
    s.world.set(100, -1201, Material::Sand); // on the deck
    s.world.set(20, 120, Material::Stone); // and something on the planet
    assert_eq!(s.changed_chunks(), vec![(0, 1), (1, -19)]);
    // A chunk nobody built, made non-air and dug back to air: stored, but nothing to save or send.
    s.world.set(700, -3000, Material::Dirt);
    s.world.set(700, -3000, Material::Air);
    assert_eq!(s.changed_chunks(), vec![(0, 1), (1, -19)]);
    // The platform's chunk dug back to air must be saved/sent: the start had stone there.
    for x in 192..256 {
        for y in -1200..-1184 {
            s.world.set(x, y, Material::Air);
        }
    }
    assert!(
        s.changed_chunks().contains(&(3, -19)),
        "{:?}",
        s.changed_chunks()
    );
}

/// K3: the sky is saved in `!sky` and comes back exactly; the loaded world's changed list is the same (the next save
/// keeps it, a late joiner gets it); a platform chunk dug to air comes back as air, not as the scenario built it.
#[test]
fn the_sky_comes_back_from_a_save() {
    let base = world_with_platform();
    let mut s = Server::new(base.clone());
    s.world.set(100, -1201, Material::Sand);
    s.world.set(130, -2000, Material::Dirt); // a new chunk nobody built
    for x in 192..256 {
        for y in -1200..-1184 {
            s.world.set(x, y, Material::Air);
        }
    }
    let file = s.snapshot(false);
    assert!(file.chunks.is_empty(), "nothing changed on the planet");
    let rows: Vec<(u32, i32)> = file.sky.chunks.iter().map(|c| (c.cx, c.cy)).collect();
    assert_eq!(rows, vec![(2, -32), (1, -19), (3, -19)], "top row first");
    let loaded = round_trip(&mut s, &base);
    assert_eq!(loaded.world.fingerprint(), s.world.fingerprint());
    assert_eq!(
        loaded.world.get(200, -1190),
        Material::Air,
        "dug, not rebuilt"
    );
    assert_eq!(loaded.changed_chunks(), s.changed_chunks());
    assert_eq!(loaded.material_totals()[1..], s.material_totals()[1..]);
}

/// K3: an untouched sky writes no `!sky` section (the save's sections are exactly the ones before the bridge).
#[test]
fn an_untouched_sky_writes_no_sky_section() {
    let base = world_with_platform(); // a sky built by the scenario, but nothing changed up there
    let mut s = Server::new(base);
    s.world.set(20, 120, Material::Stone);
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let tags = sa_save::sections_in(&bytes).unwrap();
    assert!(tags.iter().all(|(t, _)| t != "!sky"), "{tags:?}");
    assert_eq!(tags.len(), 8);
}

/// K3: a sky chunk at or below y = 0, above the ceiling, outside the planet's columns or of the wrong size is a
/// damaged save: refused, nothing built.
#[test]
fn a_damaged_sky_chunk_is_refused() {
    let base = flat_world();
    let mut file = Server::new(base.clone()).snapshot(false);
    for (cx, cy, len) in [(1, 0, 4096), (1, -1601, 4096), (99, -2, 4096), (1, -2, 10)] {
        file.sky.chunks = vec![SkyChunkSave {
            cx,
            cy,
            cells: vec![3; len],
        }];
        let e = Server::restore(base.clone(), sa_world::MaterialTable::builtin(), &file)
            .err()
            .unwrap_or_default();
        assert!(e.contains("damaged"), "({cx}, {cy}, {len}): {e}");
    }
}

/// The chunk messages guest `id` gets this tick, as (cx, cy) (the link always has room).
fn chunks_sent(s: &mut Server, id: sa_net::PlayerId) -> Vec<(i64, i64)> {
    s.tick();
    (s.messages_for(id, sa_net::Room::plenty()).iter())
        .filter_map(|m| match m {
            ServerMsg::Chunk { cx, cy, .. }
            | ServerMsg::ChunkRle { cx, cy, .. }
            | ServerMsg::ChunkDelta { cx, cy, .. } => Some((*cx, *cy)),
            _ => None,
        })
        .collect()
}

/// K4: a guest that joins late is sent the sky's changed chunks (the scenario's untouched platform it builds itself);
/// a resync sends every stored sky chunk too; nothing about the messages changed.
#[test]
fn a_late_guest_and_a_resync_get_the_sky() {
    let mut s = Server::new(world_with_platform());
    s.add_player(0, 100.0, 150.0);
    s.world.set(100, -1201, Material::Sand); // on the platform: chunk (1, -19)
    s.world.set(130, -2000, Material::Dirt); // a new chunk: (2, -32)
    s.join_player(1, 40.0, 150.0);
    let first = chunks_sent(&mut s, 1);
    assert!(
        first.contains(&(1, -19)) && first.contains(&(2, -32)),
        "{first:?}"
    );
    assert!(
        !first.contains(&(3, -19)),
        "the untouched platform: built by the guest itself"
    );
    let _ = chunks_sent(&mut s, 1);
    s.resync_all(1);
    // A guest's byte budget spreads a resync over several ticks.
    let again: Vec<(i64, i64)> = (0..100).flat_map(|_| chunks_sent(&mut s, 1)).collect();
    for c in [(1, -19), (2, -19), (3, -19), (4, -19), (2, -32)] {
        assert!(again.contains(&c), "{c:?} in {again:?}");
    }
}

/// K4: the receiving end stores a sky chunk a message brings, and refuses one above the ceiling (so a bad message
/// can't make a client allocate); a guest applying the server's sky messages ends with the same world.
#[test]
fn a_client_applies_sky_chunks_and_refuses_ones_above_the_ceiling() {
    let mut s = Server::new(flat_world());
    s.add_player(0, 100.0, 150.0);
    s.world.set(130, -2000, Material::Dirt);
    s.dirty.insert((2, -32)); // as an edit reports it
    let mut copy = flat_world();
    let msgs = s.tick(); // the local player's messages come back from the tick
    for m in &msgs {
        crate::clients::apply_chunk(&mut copy, m);
    }
    assert_eq!(copy.fingerprint(), s.world.fingerprint());
    assert_eq!(copy.sky().len(), 1);
    let bad = ServerMsg::Chunk {
        cx: 0,
        cy: -1601,
        cells: vec![3; 4096],
    };
    assert_eq!(crate::clients::apply_chunk(&mut copy, &bad), None);
    assert_eq!(copy.sky().len(), 1, "nothing stored above the ceiling");
}

/// Bridge run 3 (L1, the plan's P10): sand mid-fall above the sky platform, saved and loaded, carries on exactly as
/// if it had never been saved: 600 ticks later both worlds have the same fingerprint. The save's `!sky` section holds
/// the sky's awake chunks (before L1 those lists stayed empty, and the loaded sand hung still in the air).
#[test]
fn sand_mid_fall_in_the_sky_carries_on_exactly_after_a_load() {
    let base = world_with_platform();
    let mut s = Server::new(base.clone());
    s.tuning.space.atmosphere_top_px = 0.0; // the platform holds itself (above the edge), so only the sand moves
    for x in 120..150 {
        for y in -1400..-1380 {
            s.world.set(x, y, Material::Sand);
        }
    }
    s.wake_rect(120, -1400, 150, -1380);
    for _ in 0..20 {
        s.tick();
    }
    let file = s.snapshot(false);
    assert!(
        !file.sky.awake.is_empty(),
        "the falling sand's chunks are saved awake"
    );
    let mut loaded = round_trip(&mut s, &base);
    loaded.tuning.space.atmosphere_top_px = 0.0;
    assert_eq!(loaded.world.fingerprint(), s.world.fingerprint());
    for _ in 0..600 {
        s.tick();
        loaded.tick();
    }
    assert_eq!(
        loaded.world.fingerprint(),
        s.world.fingerprint(),
        "the same 600 ticks"
    );
    let sand = Material::Sand as usize;
    assert_eq!(loaded.material_totals()[sand], 600, "all of it, kept");
    assert!(
        (120..150).all(|x| loaded.world.get(x, -1390) != Material::Sand),
        "it fell"
    );
}
