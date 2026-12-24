//! # The harness's room cargo network checks (plan G-0056 "sand and crumbs inside ships", slice 4)
//!
//! **What it's for.** Slice 4 sends the grains lying in a body's rooms to guests' windows (`ServerMsg::RoomCargo`).
//! These checks let a two-client script say "the guest drew the same grains as the host, at most 4 ticks late, with
//! its room water laid round them pixel for pixel, and the cargo news stayed inside its byte budget":
//!
//! ```text
//!   lib.rs mark_now ──► mark() here: an empty list of samples
//!   lib.rs Runner::tick ──► observe() here: one small sample a tick (a hash of the watched body's grains and of its
//!                           room water picture, on the host and on each guest; each body's cargo news bytes)
//!   lib.rs Runner::check ──(SeesCargo / SeesRoomWaterPixels / CargoNewsBytes / CargoAsleep)──► check() here
//! ```
//!
//! WHY hashes: a picture is up to 9,800 pixels a tick; a 64-bit hash per tick keeps a two-minute soak's samples
//! small, and equal pictures always give equal hashes (a different picture giving the same hash is a 1 in 2^64
//! chance, which is fine for a test).
//! WHY the guests' parts only with guests: hashing the pictures every tick is work every one-client script would pay
//! for nothing.
//! WHY its own file: `lib.rs` is shared with every track; this keeps that file's change to one block of variants,
//! one match arm, one `Mark` field and one line in the tick.

use crate::net::{Guests, SECOND};
use crate::{Check, Mark};
use sa_client::session::Session;
use std::collections::BTreeMap;

/// One tick's sample.
#[derive(Clone, Debug, Default)]
struct Sample {
    /// The watched body's grains (a hash of its cargo grid; 0: none) and room water picture (a hash; 0: none), on
    /// the host, and as each guest draws them (index 0 = client 1).
    host_cargo: u64,
    guest_cargo: Vec<u64>,
    host_water: u64,
    guest_water: Vec<u64>,
    /// This tick's cargo news bytes per body (what ONE guest was sent).
    cargo_bytes: Vec<(u32, u32)>,
}

/// What the network cargo checks remember from a `Mark` on: one [`Sample`] per tick since.
#[derive(Clone, Debug, Default)]
pub(crate) struct NetCargoMark {
    samples: Vec<Sample>,
}

/// What a `Mark` remembers for these checks: nothing yet.
pub(crate) fn mark() -> NetCargoMark {
    NetCargoMark::default()
}

/// A short hash of some bytes (FNV-1a; 0 is kept for "nothing").
fn hash_bytes(bytes: impl Iterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h.max(1)
}

/// The watched body's grains as window `s` draws them (0: none).
fn cargo_hash(s: &Session, id: Option<u32>) -> u64 {
    id.and_then(|id| s.body_cargo(id))
        .map_or(0, |c| hash_bytes(c.cells.into_iter()))
}

/// The watched body's room water picture as window `s` draws it (0: none).
fn water_hash(s: &Session, id: Option<u32>) -> u64 {
    id.and_then(|id| s.room_water_pixels(id))
        .map_or(0, |(_, _, wet)| hash_bytes(wet.into_iter().map(u8::from)))
}

/// Every tick after a `Mark`: one sample (see [`Sample`]).
pub(crate) fn observe(mark: &mut NetCargoMark, s: &Session, guests: &Guests) {
    let n = guests.count() as u32;
    let cargo_bytes = s.cargo_news_stats().body_bytes;
    if n == 0 {
        mark.samples.push(Sample {
            cargo_bytes,
            ..Sample::default()
        });
        return;
    }
    let id = crate::harbour_checks::watched_body(s);
    let seen = |f: fn(&Session, Option<u32>) -> u64| -> Vec<u64> {
        (1..=n)
            .map(|c| guests.get(c).map_or(0, |g| f(g, id)))
            .collect()
    };
    mark.samples.push(Sample {
        host_cargo: cargo_hash(s, id),
        guest_cargo: seen(cargo_hash),
        host_water: water_hash(s, id),
        guest_water: seen(water_hash),
        cargo_bytes,
    });
}

/// On every tick since the mark, does guest `client`'s value (picked by `pick`) equal the host's on that tick or one
/// of the `max_ticks` before it? Ticks closer than `max_ticks` to the mark that match nothing since the mark are
/// skipped (their history is before the mark). Returns (worst lag, late ticks, first late tick, host ever non-zero).
fn lag(
    samples: &[Sample],
    max_ticks: usize,
    host: fn(&Sample) -> u64,
    guest: impl Fn(&Sample) -> u64,
) -> (usize, usize, Option<usize>, bool) {
    let (mut worst, mut late, mut first) = (0, 0, None);
    for (t, s) in samples.iter().enumerate() {
        let seen = guest(s);
        match (0..=max_ticks.min(t)).find(|&k| host(&samples[t - k]) == seen) {
            Some(k) => worst = worst.max(k),
            None if t < max_ticks => {}
            None => {
                late += 1;
                first.get_or_insert(t);
            }
        }
    }
    let ever = samples.iter().any(|s| host(s) != 0);
    (worst, late, first, ever)
}

/// `SeesCargo` / `SeesRoomWaterPixels`: the lag check's verdict and line.
fn lag_check(
    what: &str,
    samples: &[Sample],
    client: u32,
    max_ticks: usize,
    since: &str,
    host: fn(&Sample) -> u64,
    guest: fn(&Sample) -> &Vec<u64>,
) -> (bool, String) {
    let i = (client as usize).saturating_sub(1);
    let (worst, late, first, ever) = lag(samples, max_ticks, host, |s| {
        guest(s).get(i).copied().unwrap_or(0)
    });
    let ok = client > 0 && ever && late == 0;
    (
        ok,
        format!(
            "{what}(client {client}) {max_ticks} ticks: it drew the host's picture from at most {worst} ticks before on every tick but {late} (first: {}) of {} {since}{}",
            first.map_or("none".to_string(), |t| format!("tick {t} after the mark")),
            samples.len(),
            if ever {
                ""
            } else {
                "; the host never had any to draw"
            }
        ),
    )
}

/// `CargoNewsBytes`: the most cargo news bytes one body cost one guest in any [`SECOND`] ticks in a row since the
/// mark: (body, bytes).
fn busiest_body(samples: &[Sample]) -> Option<(u32, u64)> {
    let mut per_body: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
    for (t, s) in samples.iter().enumerate() {
        for &(body, bytes) in &s.cargo_bytes {
            let row = per_body
                .entry(body)
                .or_insert_with(|| vec![0; samples.len()]);
            row[t] += bytes as u64;
        }
    }
    (per_body.into_iter())
        .map(|(body, row)| (body, crate::net::peak_window(&row)))
        .max_by_key(|&(body, peak)| (peak, std::cmp::Reverse(body)))
}

/// Evaluate one of these checks (the `Check` variants are documented in `lib.rs`).
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let samples = &mark.net_cargo.samples;
    match c {
        Check::SeesCargo { client, max_ticks } => lag_check(
            "SeesCargo",
            samples,
            *client,
            *max_ticks,
            since,
            |s| s.host_cargo,
            |s| &s.guest_cargo,
        ),
        Check::SeesRoomWaterPixels { client, max_ticks } => lag_check(
            "SeesRoomWaterPixels",
            samples,
            *client,
            *max_ticks,
            since,
            |s| s.host_water,
            |s| &s.guest_water,
        ),
        Check::CargoNewsBytes { max } => {
            let busiest = busiest_body(samples);
            let peak = busiest.map_or(0, |(_, p)| p);
            let total: u64 = (samples.iter())
                .flat_map(|s| s.cargo_bytes.iter())
                .map(|&(_, b)| b as u64)
                .sum();
            (
                peak <= *max,
                format!(
                    "CargoNewsBytes ≤ {max} B/s a body: busiest {} at {peak} B in {SECOND} ticks; {total} B of cargo news in all {since} ({} messages since the start)",
                    busiest.map_or("— (none sent)".to_string(), |(b, _)| format!("body {b}")),
                    s.cargo_news_stats().msgs
                ),
            )
        }
        Check::CargoAsleep(body) => {
            let cargo = crate::floating_checks::body_id(s, *body).and_then(|id| s.body_cargo(id));
            let (ok, what) = match cargo {
                Some(c) if c.awake => (
                    false,
                    format!(
                        "awake ({} grains)",
                        c.cells.iter().filter(|&&g| g != 0).count()
                    ),
                ),
                Some(c) => (
                    true,
                    format!(
                        "asleep ({} grains)",
                        c.cells.iter().filter(|&&g| g != 0).count()
                    ),
                ),
                None => (true, "no cargo (nothing to step)".to_string()),
            };
            (
                ok,
                format!("CargoAsleep({body:?}): its cargo is {what} now"),
            )
        }
        _ => unreachable!("not a room cargo network check: {c:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample with the host's and one guest's cargo hashes.
    fn at(host: u64, guest: u64) -> Sample {
        Sample {
            host_cargo: host,
            guest_cargo: vec![guest],
            ..Sample::default()
        }
    }

    /// The guest may draw the host's grains up to `max_ticks` late, never later; a host that never had cargo proves
    /// nothing; client 0 is the host, not a guest.
    #[test]
    fn sees_cargo_allows_news_up_to_max_ticks_old() {
        let list: Vec<Sample> = (0..9)
            .map(|t| at(t + 1, (t + 1).saturating_sub(3).max(1)))
            .collect();
        let (ok, text) = lag_check(
            "SeesCargo",
            &list,
            1,
            3,
            "",
            |s| s.host_cargo,
            |s| &s.guest_cargo,
        );
        assert!(ok, "{text}");
        assert!(
            !lag_check(
                "SeesCargo",
                &list,
                1,
                2,
                "",
                |s| s.host_cargo,
                |s| &s.guest_cargo
            )
            .0
        );
        let empty: Vec<Sample> = (0..5).map(|_| at(0, 0)).collect();
        assert!(
            !lag_check(
                "SeesCargo",
                &empty,
                1,
                4,
                "",
                |s| s.host_cargo,
                |s| &s.guest_cargo
            )
            .0
        );
        assert!(
            !lag_check(
                "SeesCargo",
                &list,
                0,
                9,
                "",
                |s| s.host_cargo,
                |s| &s.guest_cargo
            )
            .0
        );
    }

    /// The busiest body is measured over any 60 ticks in a row, body by body (two bodies' bytes never add up).
    #[test]
    fn cargo_news_bytes_are_counted_per_body_over_a_second() {
        let mut list: Vec<Sample> = (0..120).map(|_| Sample::default()).collect();
        for t in (0..120).step_by(4) {
            list[t].cargo_bytes = vec![(3, 100), (5, 60)];
        }
        // 15 messages in any 60 ticks: 1,500 B for body 3, 900 B for body 5.
        assert_eq!(busiest_body(&list), Some((3, 1500)));
        assert_eq!(busiest_body(&[Sample::default()]), None);
    }
}
