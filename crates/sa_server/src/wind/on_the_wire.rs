//! # Wind settings nobody touched cost a guest 3 bytes (Spike 1 M4, slice 1)
//!
//! **What it's for.** The host's whole `Tuning` goes to every guest that joins and after every F5 change. The wind's
//! numbers would add over 200 bytes to it, nearly always the defaults, which the guest's own copy of the game already
//! knows. WHY it matters: the join shares the guest's byte budget with the world around them, and in five scripts those
//! bytes made the guest's world complete a tick or more later. So on the wire an untouched struct is one "as it
//! comes" byte, and one where only the weather was picked says just that:
//!
//! ```text
//!   Tuning.wind    ─ all defaults? ──► [0]                 else [1, every number]
//!   Tuning.weather ─ all defaults? ──► [which weather, 0]
//!                    only picked?  ──► [which weather, 2, when and what blew then]   (slice 4b; about 55 bytes)
//!                    else          ──► [which weather, 1, every number]
//!   saves, presets, reports (RON text) ──► always every number: a later version may change a default
//! ```
//!
//! Host and guest must have the same defaults for this: the join already refuses another `PROTOCOL_VERSION`, so **a
//! changed wind default needs a new `PROTOCOL_VERSION`** (`the_untouched_bytes_are_pinned` below fails to say so).
//! "The same" means the same bits: −0.0, or a number that isn't one, is sent.

use super::{WeatherForce, WeatherTuning, WindTuning};
use sa_net::codec;
use sa_sim::wind::WeatherChange;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A settings struct that is usually as it comes.
pub trait Untouched: Copy + Serialize + DeserializeOwned {
    /// The part that often differs and is always sent (nothing, or which weather).
    type Key: Serialize + DeserializeOwned;
    /// The part that changes with it when nobody touches a number (nothing, or the last change of weather).
    type Stamp: Serialize + DeserializeOwned;
    fn key(&self) -> Self::Key;
    fn stamp(&self) -> Self::Stamp;
    /// The struct as it comes, with this key; and with this stamp, if there is one.
    fn untouched(key: Self::Key, stamp: Option<Self::Stamp>) -> Self;
}

impl Untouched for WindTuning {
    type Key = ();
    type Stamp = ();
    fn key(&self) {}
    fn stamp(&self) {}
    fn untouched(_: (), _: Option<()>) -> Self {
        WindTuning::default()
    }
}

impl Untouched for WeatherTuning {
    type Key = WeatherForce;
    type Stamp = WeatherChange;
    fn key(&self) -> WeatherForce {
        self.force
    }
    fn stamp(&self) -> WeatherChange {
        self.change
    }
    fn untouched(force: WeatherForce, change: Option<WeatherChange>) -> Self {
        WeatherTuning {
            force,
            change: change.unwrap_or_default(),
            ..WeatherTuning::default()
        }
    }
}

/// What goes on the wire after the key (its place in this list is the byte in the file header's picture).
#[derive(Serialize, Deserialize)]
enum Rest<T, S> {
    AsItComes,
    Touched(T),
    Picked(S),
}

/// `#[serde(with)]`: write `v` (see the file header).
pub fn serialize<T: Untouched, S: Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
    if s.is_human_readable() {
        return v.serialize(s);
    }
    let bytes = codec::to_bytes(v);
    let rest = if bytes == codec::to_bytes(&T::untouched(v.key(), None)) {
        Rest::AsItComes
    } else if bytes == codec::to_bytes(&T::untouched(v.key(), Some(v.stamp()))) {
        Rest::Picked(v.stamp())
    } else {
        Rest::Touched(*v)
    };
    (v.key(), rest).serialize(s)
}

/// `#[serde(with)]`: read what [`serialize`] wrote.
pub fn deserialize<'de, T: Untouched, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    if d.is_human_readable() {
        return T::deserialize(d);
    }
    let (key, rest) = <(T::Key, Rest<T, T::Stamp>)>::deserialize(d)?;
    Ok(match rest {
        Rest::AsItComes => T::untouched(key, None),
        Rest::Picked(stamp) => T::untouched(key, Some(stamp)),
        Rest::Touched(all) => all,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tuning;
    use sa_sim::wind::{WeatherState, WindThen};

    fn sent(t: &Tuning) -> (usize, Tuning) {
        let bytes = codec::to_bytes(t);
        (bytes.len(), codec::from_bytes(&bytes).unwrap())
    }

    /// Any weather held or not, touched or not, a guest reads exactly what the host has; untouched costs nothing more
    /// than the default does; −0.0 and NaN count as touched. Text always carries every number.
    #[test]
    fn a_guest_reads_exactly_the_hosts_wind() {
        let plain = Tuning::default();
        let (least, _) = sent(&plain);
        for force in [
            WeatherForce::Auto,
            WeatherForce::Calm,
            WeatherForce::Storm,
            WeatherForce::Drizzle,
            WeatherForce::HeavyStorm,
        ] {
            let mut t = plain;
            t.weather.force = force;
            let (bytes, got) = sent(&t);
            assert_eq!((bytes, got.wind, got.weather), (least, t.wind, t.weather));
        }
        for v in [-0.0, f64::NAN, 7.5] {
            let mut t = plain;
            t.weather.calm = v;
            t.wind.strength = v;
            let (bytes, got) = sent(&t);
            assert!(bytes > least + 100);
            assert_eq!(got.weather.calm.to_bits(), v.to_bits());
            assert_eq!(got.wind.strength.to_bits(), v.to_bits());
            assert_eq!(got.weather.storm, 160.0);
        }
        let text = ron::to_string(&plain).unwrap();
        assert!(text.contains("roof_reach:256.0") && text.contains("heavy_gusts:0.45"));
        let back: Tuning = ron::from_str(&text).unwrap();
        assert_eq!((back.wind, back.weather), (plain.wind, plain.weather));
    }

    /// Picking a weather, all most people ever do, sends when and what blew then and none of the numbers.
    #[test]
    fn a_picked_weather_costs_a_guest_little() {
        let plain = Tuning::default();
        let (least, _) = sent(&plain);
        let mut t = plain;
        t.weather.force = WeatherForce::HeavyStorm;
        t.weather.change = WeatherChange {
            at_tick: 123_456,
            from: Some(WindThen {
                base_px_s: -87.5,
                state: WeatherState::Drizzle,
                rain: 0.33,
                dark: 0.3,
                ..WindThen::default()
            }),
            held_since: Some(100_000),
            not_calm: true,
            not_heavy: false,
            skipped_at: Some(125_000),
        };
        let (bytes, got) = sent(&t);
        assert_eq!(got.weather, t.weather);
        assert!(bytes - least <= 60, "{} bytes more", bytes - least);
        t.weather.heavy_rain = 2.0;
        let (more, got) = sent(&t);
        assert_eq!(got.weather, t.weather);
        assert!(more > bytes + 100, "a touched number sends them all");
    }

    /// The defaults two PCs must share. If this fails, a default (or the structs' shape) changed: raise
    /// `PROTOCOL_VERSION`, then write the new number here.
    #[test]
    fn the_untouched_bytes_are_pinned() {
        let mut bytes = codec::to_bytes(&WindTuning::default());
        bytes.extend(codec::to_bytes(&WeatherTuning::default()));
        let hash = (bytes.iter()).fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
            (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
        });
        assert_eq!(hash, 0xe13e_7c66_2ee6_bda8, "new hash {hash:#018x}");
    }
}
