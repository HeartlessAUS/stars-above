//! # Wind checks (Spike 1 M4)
//!
//! **What it's for.** What scripts can ask about the wind (`Check` in `lib.rs`), all read from the server:
//!
//! ```text
//!   WindAt(min: 50, max: 290)            how fast the air moves (px/s, any way) at the middle of the player
//!   WindAt(min: 0, max: 0, dy: 40)       … 40 px below that (dx right, dy down)
//!   Weather(Storm)                       this weather has fully blown in (not still changing)
//!   WindLooks(max: 60)                   the most looks at the wind in one tick so far (slice 2: what pushing costs)
//!   WindWoke(min: 1, max: 5)             sleeping bodies the wind woke so far
//!   FlyingSpeedX(min: 20, max: 300)      the flying pixels' average sideways speed now (px/s, right +)
//!   RainFalls(min: 2.9, max: 3)          how hard it rains (a storm = 1)
//!   WeatherTakes(min: 119, max: 121)     how long the change going on now takes (s; 0 = none is)
//! ```

use crate::Check;
use sa_client::session::Session;

/// Is `c` true now? With the line for the log.
pub(crate) fn check(c: &Check, s: &Session) -> (bool, String) {
    match c {
        Check::WindAt { min, max, dx, dy } => {
            let Some(w) = s.wind_from_player(*dx, *dy) else {
                return (false, "WindAt: no server here to ask".into());
            };
            let speed = w.speed();
            (
                (*min..=*max).contains(&speed),
                format!(
                    "WindAt {min}..{max} at ({dx}, {dy}) from the player: {speed:.2} px/s (x {:.1}, y {:.1}; gust x{:.2}, height {:.2}, gets through {:.2})",
                    w.vx, w.vy, w.gust, w.height, w.shelter
                ),
            )
        }
        Check::Weather(state) => {
            let now = s.wind_seen().weather;
            (
                now.state == *state && now.blend >= 1.0,
                format!("Weather({state:?}): {}", s.wind_line()),
            )
        }
        Check::WindLooks { min, max } => {
            let w = s.wind_seen().stats;
            (
                (*min..=*max).contains(&w.samples_max),
                format!(
                    "WindLooks {min}..{max}: {} in the busiest tick so far, {} on this one (bodies pushed {}, players {})",
                    w.samples_max, w.samples, w.bodies, w.players
                ),
            )
        }
        Check::WindWoke { min, max } => {
            let woken = s.wind_seen().stats.woken;
            (
                (*min..=*max).contains(&woken),
                format!(
                    "WindWoke {min}..{max}: the wind woke sleeping bodies {woken} times so far"
                ),
            )
        }
        Check::FlyingSpeedX { min, max } => {
            let speeds = s.flying_speeds_x();
            let n = speeds.len();
            let mean = speeds.iter().sum::<f64>() / n.max(1) as f64;
            (
                n > 0 && (*min..=*max).contains(&mean),
                format!(
                    "FlyingSpeedX {min}..{max}: {mean:.1} px/s sideways on average over {n} flying pixels"
                ),
            )
        }
        Check::RainFalls { min, max } => {
            let rain = s.wind_seen().weather.rain;
            (
                (*min..=*max).contains(&rain),
                format!("RainFalls {min}..{max} (a storm = 1): {rain:.2}"),
            )
        }
        Check::WeatherTakes { min, max } => {
            let now = s.wind_seen().weather;
            let takes = if now.blend < 1.0 {
                now.change_ticks as f64 / 60.0
            } else {
                0.0
            };
            (
                (*min..=*max).contains(&takes),
                format!(
                    "WeatherTakes {min}..{max} s: {takes:.1} s; {}",
                    s.wind_line()
                ),
            )
        }
        _ => unreachable!("not a wind check: {c:?}"),
    }
}
