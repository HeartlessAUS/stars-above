//! # The same planets on any number of threads
//!
//! The one thing a many-threaded server must never do is change what happens in a planet. Here eight planets, each
//! with something different going on, are ticked by 1, 2, 4 and 8 worker threads, in both ways of keeping time, and
//! must end exactly (every pixel, body and flying grain; every player's place and speed) as when one plain loop
//! ticks them one after another.
//!
//! **How it stays short.** Building eight planets for each of the eight settings would take minutes in a test build.
//! So one set of planets runs a relay: 45 ticks with the first setting, 45 with the next, and so on, compared after
//! every leg with the plain loop's planets at the same tick. A planet that goes wrong stays wrong, so the first leg
//! that differs names the guilty setting. `sa_loadtest exact` does the long version, each setting from fresh planets.
//!
//! No time is measured here: this belongs to the gate runs, and a busy PC must not be able to fail it.

use sa_loadtest::activity::Activity;
use sa_loadtest::fair::Fair;
use sa_loadtest::keeper::{Pace, Planet, Rules, Until, run};
use sa_loadtest::planet::{GamePlanet, Spec};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const LEG: u32 = 45;

fn scenarios() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"))
}

/// Eight planets with eight different things going on (standing still has nothing to get wrong).
fn build_eight() -> Vec<GamePlanet> {
    let kinds = (Activity::ALL.into_iter()).filter(|&a| a != Activity::Stand);
    std::thread::scope(|s| {
        let builders: Vec<_> = (kinds.enumerate())
            .map(|(i, a)| s.spawn(move || GamePlanet::build(Spec::one(a, i as u64), &scenarios())))
            .collect();
        (builders.into_iter())
            .map(|b| b.join().expect("no panic").expect("a planet"))
            .collect()
    })
}

#[test]
fn eight_planets_end_the_same_on_1_2_4_and_8_workers_in_every_pace() {
    let mut plain = build_eight();
    let mut relay = build_eight();
    let mut changed = 0;
    for pace in Pace::ALL {
        for workers in [1, 2, 4, 8] {
            for planet in &mut plain {
                let before = planet.fingerprint();
                (0..LEG).for_each(|_| planet.step());
                changed += usize::from(planet.fingerprint() != before);
            }
            let rules = Rules {
                pace,
                workers,
                until: Until::Ticks(LEG),
                on_the_clock: false,
                catch_up_ticks: 15,
                stagger: true,
                fair: Fair::default(),
            };
            let done = run(relay, &rules, &AtomicBool::new(false));
            relay = done.planets.into_iter().map(|k| k.planet).collect();
            assert_eq!(relay.len(), plain.len());
            for (a, b) in plain.iter().zip(&relay) {
                let what = format!(
                    "{} on {workers} workers, {} pace, tick {}",
                    a.spec.activity.name(),
                    pace.name(),
                    a.life()
                );
                assert_eq!(a.life(), b.life(), "{what}: the number of ticks");
                assert_eq!(a.fingerprint(), b.fingerprint(), "{what}: the world");
                assert_eq!(a.players(), b.players(), "{what}: the players");
                assert_eq!(
                    a.packed_bytes(1),
                    b.packed_bytes(1),
                    "{what}: the bytes sent"
                );
            }
        }
    }
    // Worlds that never change would pass this test whatever the threads did.
    assert!(changed >= 60, "only {changed} of 96 legs changed a world");
}
