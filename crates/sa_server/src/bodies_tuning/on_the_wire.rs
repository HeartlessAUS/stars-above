//! # Body settings nobody touched cost a guest nothing extra (the same idea as `wind/on_the_wire.rs`)
//!
//! **What it's for.** The host's whole `Tuning` goes to every guest that joins, inside the guest's byte budget with the
//! world round them. The seven settings of "knock it loose" (and slice 2b's `rooms_stay_body`) would add 30 bytes,
//! nearly always the defaults, which the guest's own copy of the game already knows; in six scripts those bytes made the
//! guest's world complete a tick later. So on the wire only those that differ from the default are sent:
//!
//! ```text
//!   Tuning.bodies ──► [which of the eight differ: 1 byte] [every earlier field] [the differing numbers]
//!                     all as they come: 3 bytes more than without them; a switch that differs needs no number
//!   saves, presets, reports (RON text) ──► always every number: a later version may change a default
//! ```
//!
//! WHY not a struct of their own inside `bodies` (which `wind/on_the_wire.rs` could send as it is): a setting's key is
//! its path in the text, so they would have to be called `bodies.something.bounce`.
//!
//! Host and guest must have the same defaults for this: the join already refuses another `PROTOCOL_VERSION`, so **a
//! changed default of these eight needs a new `PROTOCOL_VERSION`** (`the_left_out_defaults_are_pinned` fails to say
//! so). A field appended to `BodiesTuning` after them must be added to [`tail_bytes`] and [`numbers`].

use super::BodiesTuning;
use sa_net::codec;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The bytes of `b`'s last eight fields, in the struct's order.
fn tail_bytes(b: &BodiesTuning) -> Vec<u8> {
    codec::to_bytes(&(
        b.knock_loose,
        b.knock_speed,
        b.knock_max_blocks,
        b.knock_memory,
        b.knock_from_above,
        b.bounce,
        b.bounce_speed,
        b.rooms_stay_body,
    ))
}

/// The five numbers among them, in order (both whole numbers fit an f64 exactly).
fn numbers(b: &BodiesTuning) -> [f64; 5] {
    [
        b.knock_speed,
        b.knock_max_blocks as f64,
        b.knock_memory as f64,
        b.bounce,
        b.bounce_speed,
    ]
}

/// The bits of the three switches in the "which differ" byte (the numbers have bits 0 to 4, in [`numbers`]' order). It
/// is full: the next setting needs a second byte.
const LOOSE: u8 = 1 << 5;
const FROM_ABOVE: u8 = 1 << 6;
const ROOMS_STAY: u8 = 1 << 7;

/// `#[serde(with)]`: write `b` (see the file header).
pub fn serialize<S: Serializer>(b: &BodiesTuning, s: S) -> Result<S::Ok, S::Error> {
    if s.is_human_readable() {
        return b.serialize(s);
    }
    let d = BodiesTuning::default();
    let (mut head, tail) = (codec::to_bytes(b), tail_bytes(b));
    debug_assert!(head.ends_with(&tail), "tail_bytes isn't the struct's end");
    head.truncate(head.len() - tail.len());
    let mut which = 0u8;
    which |= if b.knock_loose != d.knock_loose {
        LOOSE
    } else {
        0
    };
    which |= if b.knock_from_above != d.knock_from_above {
        FROM_ABOVE
    } else {
        0
    };
    which |= if b.rooms_stay_body != d.rooms_stay_body {
        ROOMS_STAY
    } else {
        0
    };
    let mut changed: Vec<f64> = Vec::new();
    for (i, (now, old)) in numbers(b).into_iter().zip(numbers(&d)).enumerate() {
        // By their bits: -0.0, or a number that isn't one, is sent too.
        if now.to_bits() != old.to_bits() {
            which |= 1 << i;
            changed.push(now);
        }
    }
    (which, head, changed).serialize(s)
}

/// `#[serde(with)]`: read what [`serialize`] wrote.
pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BodiesTuning, D::Error> {
    if d.is_human_readable() {
        return BodiesTuning::deserialize(d);
    }
    let bad = || D::Error::custom("body settings that don't add up");
    let (which, mut bytes, changed) = <(u8, Vec<u8>, Vec<f64>)>::deserialize(d)?;
    let as_it_comes = BodiesTuning::default();
    bytes.extend(tail_bytes(&as_it_comes));
    let mut b: BodiesTuning = codec::from_bytes(&bytes).map_err(|_| bad())?;
    let mut n = numbers(&as_it_comes);
    let mut changed = changed.into_iter();
    for (i, n) in n.iter_mut().enumerate() {
        if which & (1 << i) != 0 {
            *n = changed.next().ok_or_else(bad)?;
        }
    }
    b.knock_loose ^= which & LOOSE != 0;
    b.knock_from_above ^= which & FROM_ABOVE != 0;
    b.rooms_stay_body ^= which & ROOMS_STAY != 0;
    b.knock_speed = n[0];
    b.knock_max_blocks = n[1] as u32;
    b.knock_memory = n[2] as u32;
    b.bounce = n[3];
    b.bounce_speed = n[4];
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tuning;

    fn sent(t: &Tuning) -> (usize, Tuning) {
        let bytes = codec::to_bytes(t);
        (bytes.len(), codec::from_bytes(&bytes).unwrap())
    }

    /// Whatever is touched, a guest reads exactly what the host has, for 8 bytes a number and nothing a switch. Text
    /// always carries every number.
    #[test]
    fn a_guest_reads_exactly_the_hosts_body_settings() {
        let plain = Tuning::default();
        let (least, got) = sent(&plain);
        assert_eq!(got.bodies, plain.bodies);
        type Change = fn(&mut BodiesTuning);
        let changes: [(usize, Change); 11] = [
            (0, |b| b.rooms_stay_body = false), // Spike 1 M4 slice 2b
            (0, |b| b.plough_speed = 250.0),    // an earlier field
            (0, |b| b.knock_loose = false),
            (0, |b| b.knock_from_above = true),
            (8, |b| b.knock_speed = 1.5),
            (8, |b| b.knock_max_blocks = 64),
            (8, |b| b.knock_memory = 4_096),
            (8, |b| b.bounce = 0.0),
            (8, |b| b.bounce_speed = 60.0),
            (16, |b| (b.knock_speed, b.bounce) = (7.0, 1.0)),
            (8, |b| (b.knock_loose, b.bounce) = (false, 0.0)), // the harness's `--loose-rules today`
        ];
        for (i, (extra, change)) in changes.into_iter().enumerate() {
            let mut t = plain;
            change(&mut t.bodies);
            let (bytes, got) = sent(&t);
            assert_eq!((bytes, got.bodies), (least + extra, t.bodies), "change {i}");
        }
        let text = ron::to_string(&plain).unwrap();
        assert!(text.contains("knock_max_blocks:16") && text.contains("bounce_speed:120.0"));
        assert_eq!(ron::from_str::<Tuning>(&text).unwrap().bodies, plain.bodies);
    }

    /// The defaults two PCs must share. If this fails, one of them changed: raise `PROTOCOL_VERSION`, then write the
    /// new numbers here.
    #[test]
    fn the_left_out_defaults_are_pinned() {
        let want = codec::to_bytes(&(true, 120.0f64, 16u32, 256u32, false, 0.5f64, 120.0f64, true));
        assert_eq!(tail_bytes(&BodiesTuning::default()), want);
    }
}
