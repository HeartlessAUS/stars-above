//! # Far things never touch near things (I-0161 run 2 S1 finish)
//!
//! **What it's for.** Four recordings made in the harbour passed or failed by how fast debris was falling under the sea
//! floor, far from the boat. The cause: Rapier's whole world took one number of physics substeps a tick, set by the
//! fastest piece that could hit something ANYWHERE. This test plays the harbour twice, once as it is and once with
//! stone blocks falling onto the beach 3,000 px away, and compares everything within 600 px of the boat, bit for bit,
//! on every tick:
//!
//! ```text
//!    harbour alone:            ~~~[sealed]~~~P~S~~[boat]====quay====@ beach
//!    harbour + far debris:     ~~~[sealed]~~~P~S~~[boat]====quay====@ beach . . . 3,000 px . . .  ▣ ▣ ▣ falling
//!                              └────────── must be the same, every tick ──────────┘
//! ```
//!
//! With `bodies.fast_step_apart` off (one count for the whole world, as before) the same comparison must differ: that is
//! the bug, and the proof that the far blocks are fast enough to show it.

use sa_client::session::Session;
use sa_net::{DebugCmd, TuneValue};
use std::path::{Path, PathBuf};

/// How long (ticks) the two harbours are compared: the far blocks land after about 60, the boat floods and the near
/// blocks settle within this.
const TICKS: u32 = 900;

/// How far (px) either side of the boat counts as near.
const NEAR_PX: f64 = 600.0;

/// The far blocks, in the scenario's own words: three stone blocks of 6 x 6, 375 blocks (3,000 px) right of the start,
/// 60 to 100 blocks up, so they come down at more than 500 px/s one after the other.
const FAR_PIECES: &str = "pieces: [
        (material: \"stone\", x: 375, y: -60, w: 6, h: 6),
        (material: \"stone\", x: 385, y: -80, w: 6, h: 6),
        (material: \"stone\", x: 395, y: -100, w: 6, h: 6),";

/// The harbour, from the scenario folder `dir`, with the per-group substep rule `apart` on or off.
fn harbour(dir: &Path, name: &str, apart: bool) -> Session {
    let (mut s, problem) = Session::start(dir.to_path_buf(), name);
    assert_eq!(problem, None);
    s.debug(DebugCmd::BreakOffAtLoad(false));
    s.debug(DebugCmd::Set {
        key: "bodies.fast_step_apart".into(),
        value: TuneValue::Bool(apart),
    });
    s
}

/// Everything near the boat now, exactly: each piece's place and angle (in order of place: the far blocks shift the
/// numbers pieces get), the particles, and the world's pixels.
fn near(s: &Session, boat_x: f64) -> (Vec<[u64; 3]>, u64) {
    let close = |x: f64| (x - boat_x).abs() <= NEAR_PX;
    let mut pieces: Vec<[u64; 3]> = (s.server_pieces().values())
        .filter(|p| close(p.pose.x))
        .map(|p| [p.pose.x, p.pose.y, p.pose.angle].map(f64::to_bits))
        .collect();
    pieces.sort_unstable();
    let mut pixels = 0xcbf2_9ce4_8422_2325u64; // FNV-1a over the cells
    let (x0, x1) = ((boat_x - NEAR_PX) as i64, (boat_x + NEAR_PX) as i64);
    for y in 300..900 {
        for x in x0..x1 {
            pixels = (pixels ^ s.world.get_cell(x, y) as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    (pieces, pixels)
}

/// The first tick on which the two harbours differ near the boat (None: they never do), and how often the far blocks
/// made the tick need substeps.
fn first_difference(dirs: (&Path, &Path), apart: bool) -> (Option<u32>, u32) {
    let mut alone = harbour(dirs.0, "harbour", apart);
    let mut with_far = harbour(dirs.1, "harbour-far", apart);
    let boat_x = alone.server_pieces()[&1].pose.x;
    let mut split = 0;
    for t in 0..TICKS {
        alone.step(Default::default());
        with_far.step(Default::default());
        let n = |s: &Session| s.crumble_stats().physics.substeps;
        split += u32::from(n(&alone) != n(&with_far));
        if near(&alone, boat_x) != near(&with_far, boat_x) {
            return (Some(t), split);
        }
    }
    (None, split)
}

/// See the file header. Fail-first: with the rule off (as before) the two harbours part within the blocks' fall.
#[test]
fn far_debris_never_changes_the_harbour() {
    let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let text = std::fs::read_to_string(scenarios.join("harbour.ron")).unwrap();
    assert_eq!(text.matches("pieces: [").count(), 1);
    let dir = std::env::temp_dir().join(format!("sa-far-debris-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("harbour-far.ron");
    std::fs::write(&file, text.replace("pieces: [", FAR_PIECES)).unwrap();

    let (old, _) = first_difference((&scenarios, &dir), false);
    let (new, split) = first_difference((&scenarios, &dir), true);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
    println!(
        "one count for all: first difference at tick {old:?}; apart: {new:?} ({split} ticks split)"
    );
    assert!(old.is_some(), "the old rule: far blocks change the harbour");
    assert!(
        split > 0,
        "the far blocks did need substeps the harbour didn't"
    );
    assert_eq!(new, None, "far blocks changed something near the boat");
}
