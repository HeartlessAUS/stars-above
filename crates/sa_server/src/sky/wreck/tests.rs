//! Tests for wreckage in the sky (Spike 1 bridge L3–L4, `wreck.rs`) and for what holds sky blocks up (L2) through the
//! server: the band from `Tuning.sky` and the edge of space, and break-off in it.

use crate::Server;
use crate::tests::flat_world;
use sa_net::SkyBlocksHold;
use sa_world::{BLOCK_PX, Material, World};

/// The flat test world (16 × 8 chunks, ground at y = 200) with the edge of space 1,000 px above the ground.
fn server(w: World) -> Server {
    let mut s = Server::new(w);
    s.tuning.space.atmosphere_top_px = 1000.0;
    s
}

/// Where the edge of space is (world y) for these tunings.
fn edge_y(s: &Server) -> i64 {
    (s.tuning.planet.ground_y_px - s.tuning.space.atmosphere_top_px) as i64
}

/// A stone platform 20 blocks wide at world y `y` (2 blocks thick).
fn platform(w: &mut World, y: i64) {
    for bx in 20..40 {
        for by in [y / BLOCK_PX, y / BLOCK_PX + 1] {
            w.fill_block(bx, by, Material::Stone);
        }
    }
}

/// A rock dropped above a sky platform falls onto it, rests and settles into it (wreck-settles-on-station as a unit
/// test): no pieces left, every pixel kept, and the rock's pixels in the sky.
#[test]
fn a_rock_dropped_on_a_station_settles_into_it() {
    let probe = server(flat_world());
    let y = edge_y(&probe) - 400; // 400 px above the edge of space
    let mut w = flat_world();
    platform(&mut w, y);
    let mut s = server(w);
    let before = s.material_totals();
    let id = s.add_rock((240, y - 80), 16, 16, Material::Stone as u8);
    assert_eq!(s.crumble.pieces().len(), 1);
    assert!(s.crumble.pieces().contains_key(&id));
    for _ in 0..600 {
        s.tick();
        if s.crumble.pieces().is_empty() {
            break;
        }
    }
    assert!(s.crumble.pieces().is_empty(), "it settled");
    let stone = Material::Stone as usize;
    assert_eq!(
        s.material_totals()[stone],
        before[stone] + 256,
        "the rock's 256 px, kept"
    );
    assert_eq!(s.orbiting_pieces(), 0);
}

/// `sky.blocks_hold`: a shelf in the air below the edge of space (on a pillar from the ground) breaks off once its
/// pillar is cut with the default; with "anywhere" ⚠ it stays. Above the edge a station's cut-off part stays too.
#[test]
fn a_shelf_below_the_edge_breaks_off_unless_blocks_hold_anywhere() {
    let run = |hold: SkyBlocksHold| -> (usize, i64) {
        let mut w = flat_world();
        for by in -40..25 {
            w.fill_block(60, by, Material::Stone); // the pillar, from the ground up to y = −320
        }
        for bx in 61..70 {
            w.fill_block(bx, -40, Material::Stone); // the shelf at its top
        }
        let mut s = server(w);
        s.tuning.sky.blocks_hold = hold;
        s.tuning.grace_ticks = 0;
        for _ in 0..3 {
            s.tick();
        }
        let band = s.support_band_rows();
        assert_eq!(s.crumble.pieces().len(), 0, "held at the start");
        // Cut the pillar 10 blocks up (y = 120..128): everything above it hangs on nothing. (Support and break-off
        // see the change through the chunk's change counter.)
        s.world.fill_block(60, 15, Material::Air);
        for _ in 0..10 {
            s.tick();
        }
        (s.crumble.pieces().len(), band)
    };
    let (pieces, band) = run(SkyBlocksHold::AboveEdgeOfSpace);
    assert_eq!(
        pieces, 1,
        "the shelf and the pillar above the cut broke off"
    );
    assert!(band > 0, "the band was made: {band} rows");
    let (pieces, band) = run(SkyBlocksHold::Anywhere);
    // With ⚠ anywhere the sky part holds itself; only the planet part of the pillar under y = 0 can break off.
    assert_eq!(band, 0, "no band");
    assert!(pieces <= 1, "{pieces}");
}

/// A world that already has blocks in the air below the edge of space (sky-lab, a loaded save) gets support's band
/// while the server is made (`sky::support_for`), so its first tick doesn't build it: that build (about 35 ms in a
/// release build) was the sky-soak's worst tick. Failed before: no band until the first tick, which swept everything.
#[test]
fn a_world_with_blocks_below_the_edge_gets_its_band_when_the_server_is_made() {
    let mut w = flat_world();
    for by in -40..25 {
        w.fill_block(60, by, Material::Stone); // a pillar from the ground up to y = −320 (the edge is at −1,400)
    }
    let mut s = Server::new(w);
    assert!(
        s.support_band_rows() > 0,
        "the band is there before any tick"
    );
    let sweeps = s.support_stats().full_sweeps;
    s.tick();
    assert_eq!(
        s.support_stats().full_sweeps,
        sweeps,
        "the first tick built nothing again"
    );
    assert_eq!(
        Server::new(flat_world()).support_band_rows(),
        0,
        "an untouched sky: no band"
    );
}

/// Q-0029 at settling: a rock resting in the air BELOW the edge of space (the default edge, 1,600 px above the
/// ground) with nothing under it can't hold itself: its pixels settle as rubble (loose crumbs), as on the ground.
/// Failed before L2 (every sky block held itself: 256 px of rock stayed hanging in the air). Its twin above the edge
/// is `crumble/settle.rs`'s `a_piece_resting_in_the_sky_settles_into_sky_cells`.
#[test]
fn a_rock_resting_in_the_air_below_the_edge_of_space_becomes_rubble() {
    let mut s = Server::new(flat_world());
    s.tuning.gravity = 0.0;
    s.add_rock((200, -300), 16, 16, Material::Stone as u8);
    let before = s.material_totals();
    for _ in 0..60 {
        s.tick();
    }
    let solid_rock = (-308..-276)
        .flat_map(|y| (196..220).map(move |x| (x, y)))
        .filter(|&(x, y)| s.world().get_cell(x, y) == Material::Stone as u8)
        .count();
    assert!(s.crumble.pieces().is_empty(), "it settled");
    assert_eq!(solid_rock, 0, "no rock block left hanging in the air");
    assert!(s.crumble.stats.rubble_px > 0, "it became rubble");
    assert_eq!(s.material_totals()[1..], before[1..]);
}
