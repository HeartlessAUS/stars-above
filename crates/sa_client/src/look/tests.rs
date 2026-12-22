//! Tests for the look's maths (`look.rs`): defaults are today's numbers, each snap choice, the camera, presets.

use super::*;
use crate::camera::ViewCamera;

/// A spread of awkward positions: fractions either side of a half, negatives, big numbers.
const XS: [f64; 9] = [0.0, 0.25, 0.5, 0.75, 1.49, -3.3, -0.5, 8191.6, 123.999];

#[test]
fn defaults_place_exactly_as_today() {
    // Today's drawing (before the bench): the player floored (`draw_figure`), a level piece rounded and a turned one
    // left alone (`PieceLayer::draw`), particles and waves as given (they are whole numbers already).
    let look = Look::default();
    for &x in &XS {
        for &y in &XS {
            assert_eq!(look.place(x, y, Kind::Player), (x.floor(), y.floor()));
            assert_eq!(look.place(x, y, Kind::Rider), (x, y)); // `ship_view::draw_rider` never snapped
            assert_eq!(
                look.place(x, y, Kind::Piece { level: true }),
                (x.round(), y.round())
            );
            assert_eq!(look.place(x, y, Kind::Piece { level: false }), (x, y));
            assert_eq!(look.place(x, y, Kind::Particle), (x, y));
            assert_eq!(look.place(x, y, Kind::Water), (x, y));
        }
    }
}

#[test]
fn defaults_rotate_is_identity() {
    let look = Look::default();
    for a in [0.0, 0.004, -0.3, 1.0, 3.1, 6.2, -7.5] {
        assert_eq!(look.rotate(a), a);
    }
}

#[test]
fn defaults_camera_is_todays_screen_pixel_snap() {
    // Today: Screen::new used ViewCamera::snapped, whole SCREEN pixels (plus half a pixel on odd sizes).
    let look = Look::default();
    for zoom in [0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 2.6] {
        let cam = ViewCamera {
            drawn: zoom,
            ..ViewCamera::new(0.0, 0.0, zoom)
        };
        for &v in &XS {
            for px in [1280_u32, 1281, 720, 719] {
                assert_eq!(
                    look.camera(v, cam.zoom(), px),
                    cam.snapped(v, px),
                    "v {v} zoom {zoom} px {px}"
                );
            }
        }
    }
}

#[test]
fn defaults_place_a_piece_as_today() {
    // Today: left/top = middle − half size, rounded only when |angle| < 0.01; the texture turned by the angle.
    let look = Look::default();
    for (cx, cy, a) in [
        (10.3, 20.7, 0.0),
        (10.3, 20.7, 0.005),
        (10.3, 20.7, 0.4),
        (-5.5, 3.25, -2.0),
    ] {
        let p = look.place_piece((cx, cy), (33, 8), a);
        let (mut l, mut t) = (cx - 16.5, cy - 4.0);
        if a.abs() < 0.01 {
            (l, t) = (l.round(), t.round());
        }
        assert_eq!(
            (p.left, p.top, p.w, p.h, p.angle, p.step),
            (l, t, 33.0, 8.0, a, None)
        );
    }
}

#[test]
fn attached_things_follow_the_drawn_picture_except_today() {
    let today = Look::default();
    let at = today.place_piece((10.3, 20.7), (33, 8), 0.0); // rounded picture
    assert_eq!(today.attached_centre((10.3, 20.7), &at), (10.3, 20.7)); // today: the exact middle, as before
    let all = Look {
        snap: Snap::All,
        ..Look::default()
    };
    let at = all.place_piece((10.3, 20.7), (33, 8), 0.3);
    assert_eq!(all.attached_centre((10.3, 20.7), &at), at.centre());
}

#[test]
fn off_leaves_everything_where_it_is() {
    let look = Look {
        snap: Snap::Off,
        ..Look::default()
    };
    for kind in [
        Kind::Player,
        Kind::Piece { level: true },
        Kind::Particle,
        Kind::Water,
    ] {
        assert_eq!(look.place(1.25, -2.75, kind), (1.25, -2.75));
    }
}

#[test]
fn all_lands_on_whole_pixels() {
    let look = Look {
        snap: Snap::All,
        ..Look::default()
    };
    for &x in &XS {
        for kind in [
            Kind::Player,
            Kind::Rider,
            Kind::Piece { level: false },
            Kind::Piece { level: true },
            Kind::Particle,
            Kind::Water,
        ] {
            let (a, b) = look.place(x, x * 0.37, kind);
            assert_eq!((a.fract(), b.fract()), (0.0, 0.0), "{kind:?} at {x}");
        }
    }
}

#[test]
fn entities_smooth_snaps_only_the_world_side() {
    let look = Look {
        snap: Snap::EntitiesSmooth,
        ..Look::default()
    };
    assert_eq!(look.place(1.6, 2.4, Kind::Player), (1.6, 2.4));
    assert_eq!(
        look.place(1.6, 2.4, Kind::Piece { level: true }),
        (1.6, 2.4)
    );
    assert_eq!(look.place(1.6, 2.4, Kind::Particle), (2.0, 2.0));
    assert_eq!(look.place(1.6, 2.4, Kind::Water), (2.0, 2.0));
}

#[test]
fn whole_pixel_camera_never_moves_less_than_one_world_pixel() {
    // The camera glides in small steps; in whole-pixel mode what's drawn moves 0 or a whole number of world pixels.
    let look = Look {
        camera: CameraSnap::WholePixels,
        ..Look::default()
    };
    for zoom in [0.25, 1.0, 3.0, 2.6] {
        for px in [1280_u32, 1281] {
            let mut last = look.camera(100.0, zoom, px);
            let mut v = 100.0;
            for _ in 0..500 {
                v += 0.037;
                let now = look.camera(v, zoom, px);
                let moved = (now - last).abs();
                assert!(
                    moved == 0.0 || moved >= 1.0 - 1e-9,
                    "moved {moved} at zoom {zoom}"
                );
                assert!(
                    (moved - moved.round()).abs() < 1e-9,
                    "moved {moved}: not whole pixels"
                );
                last = now;
            }
        }
    }
}

#[test]
fn rotation_steps_step_the_angle() {
    let look = Look {
        rotation_steps: 4,
        ..Look::default()
    };
    let quarter = TAU / 4.0;
    assert_eq!(look.rotate(0.3), 0.0);
    assert!((look.rotate(1.2) - quarter).abs() < 1e-12);
    assert!((look.rotate(-1.2) + quarter).abs() < 1e-12);
}

#[test]
fn pixel_styles_step_at_one_degree_when_steps_are_zero() {
    let look = Look {
        turn: Turn::PixelLocked,
        ..Look::default()
    };
    assert_eq!(look.turn_step(0.0), (0, 360));
    assert_eq!(look.turn_step(TAU / 360.0 * 10.2), (10, 360));
    assert_eq!(look.turn_step(-TAU / 360.0), (359, 360)); // always 0..steps
    let p = look.place_piece((50.2, 60.7), (32, 8), TAU / 4.0);
    assert_eq!((p.w, p.h, p.step), (8.0, 32.0, Some((90, 360))));
}

#[test]
fn a_level_pixel_turned_piece_is_drawn_as_today() {
    let today = Look::default().place_piece((50.2, 60.7), (32, 8), 0.0);
    for turn in [Turn::PixelLocked, Turn::RotSprite] {
        let look = Look {
            turn,
            ..Look::default()
        };
        let p = look.place_piece((50.2, 60.7), (32, 8), 0.001);
        assert_eq!(
            (p.left, p.top, p.w, p.h),
            (today.left, today.top, today.w, today.h)
        );
    }
}

#[test]
fn presets_cycle_in_order_and_back() {
    let mut look = Look::default(); // matches "Today", the last preset
    let mut names = Vec::new();
    for _ in 0..5 {
        let p = next_preset(&look);
        names.push(p.name);
        look = p.look;
    }
    assert_eq!(
        names,
        [
            "Starbound",
            "Terraria",
            "Pixel-perfect",
            "Today",
            "Starbound"
        ]
    );
    let mixed = Look {
        rotation_steps: 32,
        ..Look::default()
    };
    assert_eq!(next_preset(&mixed).name, "Starbound");
}

#[test]
fn words_round_trip() {
    for p in PRESETS {
        let (s, r, c) = words(&p.look);
        assert_eq!(Look::from_words(s, r, c, 0), p.look);
    }
    assert_eq!(Look::from_words("??", "??", "??", -5), Look::default());
}

/// Fix run 10c: a stand-in picture is turned the short way round, by exactly 0 at the same angle (so a same-step
/// stand-in is drawn exactly where the new picture goes), across the 0 / 2π seam too.
#[test]
fn shortest_turn_is_short_and_exact() {
    let step = TAU / 360.0;
    assert_eq!(shortest_turn(0.0, 0.0), 0.0);
    assert_eq!(shortest_turn(17.0 * step, 17.0 * step), 0.0);
    assert!((shortest_turn(0.0, step) - step).abs() < 1e-12);
    assert!((shortest_turn(step, 0.0) + step).abs() < 1e-12);
    assert!((shortest_turn(359.0 * step, step) - 2.0 * step).abs() < 1e-9); // across the seam
    assert!((shortest_turn(-step, 359.0 * step)).abs() < 1e-9); // the same angle written two ways
    for i in -720..720 {
        let d = shortest_turn(0.3, i as f64 * 0.05);
        assert!(d > -std::f64::consts::PI - 1e-12 && d <= std::f64::consts::PI + 1e-12);
    }
}
