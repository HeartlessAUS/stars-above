//! # The bench measures real play, and survives a planet that falls over
//!
//! Short checks on real planets. No time is measured, so a busy PC can't fail them.

use sa_loadtest::activity::{Activity, SECOND};
use sa_loadtest::fair::Fair;
use sa_loadtest::keeper::{Pace, Planet, Rules, Until, run};
use sa_loadtest::planet::{GamePlanet, Spec, Spots};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn scenarios() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"))
}

fn build(spec: Spec) -> GamePlanet {
    GamePlanet::build(spec, &scenarios()).expect("a planet")
}

/// Every activity's player really walks, digs, sails or flies; no pixel is made or lost; and the bytes counted here
/// are exactly the bytes the server says it sent.
#[test]
fn nobody_is_idle_in_any_activity() {
    std::thread::scope(|s| {
        for activity in Activity::ALL {
            s.spawn(move || {
                let mut p = build(Spec::one(activity, 0));
                if !activity.is_event() {
                    p.run_ticks(8 * SECOND);
                }
                p.begin_measuring();
                p.run_ticks(5 * SECOND);
                let name = activity.name();
                assert_eq!(p.idle_reason(), None, "{name}: {}", p.deeds().words());
                assert_eq!(p.lost_or_made(), [], "{name}");
                let sent = p.net_stats(1).expect("player 1").total_bytes;
                assert!(sent > 0);
                assert_eq!(p.packed_bytes(1), sent, "{name}: bytes");
            });
        }
    });
}

/// Twenty players fit on one planet: the server itself has no limit (the game's own is applied by its network link).
#[test]
fn twenty_players_play_on_one_planet() {
    for spots in [Spots::Crowded, Spots::Spread] {
        let mut p = build(Spec {
            players: 20,
            spots,
            ..Spec::one(Activity::WalkDig, 0)
        });
        p.begin_measuring();
        p.run_ticks(5 * SECOND);
        assert_eq!(p.players().len(), 20);
        assert_eq!(
            p.idle_reason(),
            None,
            "{}: {}",
            spots.name(),
            p.deeds().words()
        );
        assert_eq!(p.lost_or_made(), []);
        for id in 1..=20 {
            assert!(p.packed_bytes(id) > 0, "player {id} was sent nothing");
        }
    }
}

/// A real planet that panics on its 20th tick (in the middle of its work), beside ones that don't.
struct Faulty {
    planet: GamePlanet,
    panics: bool,
}

impl Planet for Faulty {
    fn step(&mut self) {
        self.planet.step();
        let fatal = self.panics && self.planet.life() == 20;
        assert!(!fatal, "this planet falls over on purpose");
    }
}

/// One real planet crashes. The program lives, the crash is reported, and the others end exactly as if alone.
#[test]
fn a_real_planet_crashing_leaves_the_others_exactly_as_they_were() {
    let kinds = [Activity::WalkDig, Activity::Fly, Activity::Harbour];
    let mut alone = kinds.map(|a| build(Spec::one(a, 0)));
    alone.iter_mut().for_each(|p| p.run_ticks(60));
    for pace in Pace::ALL {
        let planets = (kinds.into_iter())
            .map(|a| Faulty {
                planet: build(Spec::one(a, 0)),
                panics: a == Activity::Fly,
            })
            .collect();
        let rules = Rules {
            pace,
            workers: 2,
            until: Until::Ticks(60),
            on_the_clock: false,
            catch_up_ticks: 15,
            stagger: true,
            fair: Fair::default(),
        };
        let done = run(planets, &rules, &AtomicBool::new(false));
        let crash = done.planets[1].crash.as_ref().expect("it crashed");
        assert_eq!(crash.after_ticks, 19);
        assert!(crash.why.contains("on purpose"), "{}", crash.why);
        for i in [0, 2] {
            let k = &done.planets[i];
            assert_eq!((k.ticks, k.crash.is_none()), (60, true));
            assert_eq!(k.planet.planet.fingerprint(), alone[i].fingerprint());
        }
    }
}
