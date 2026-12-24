//! # Turning thousands of ticks into a few numbers
//!
//! The keeper writes one [`Sample`] per tick; this file sums them up. "p99" is the time 99 of 100 ticks stayed
//! under: it shows the regular slow ticks that an average hides, without being ruled by one unlucky one (that is
//! what "worst" is for).

use crate::keeper::{Kept, Sample, TICK};
use std::time::Duration;

/// What a set of ticks looked like (ms).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub ticks: usize,
    pub avg_ms: f64,
    pub p99_ms: f64,
    pub worst_ms: f64,
    /// The share of ticks that ended after the next one was due.
    pub late_pct: f64,
    /// How much too late ticks ended: 99 of 100 stayed under the first; the second is the worst (0 = in time).
    pub over_p99_ms: f64,
    pub over_worst_ms: f64,
}

/// Sum up `samples`, from any number of planets.
pub fn summary<'a>(samples: impl Iterator<Item = &'a Sample>) -> Summary {
    let (mut work, mut over): (Vec<u32>, Vec<u32>) =
        samples.map(|s| (s.work_us, s.over_us)).unzip();
    let ticks = work.len();
    if ticks == 0 {
        return Summary::default();
    }
    let late = over.iter().filter(|&&o| o > 0).count();
    let total: u64 = work.iter().map(|&w| w as u64).sum();
    work.sort_unstable();
    over.sort_unstable();
    Summary {
        ticks,
        avg_ms: total as f64 / ticks as f64 / 1000.0,
        p99_ms: ms(share_under(&work, 0.99)),
        worst_ms: ms(work[ticks - 1]),
        late_pct: 100.0 * late as f64 / ticks as f64,
        over_p99_ms: ms(share_under(&over, 0.99)),
        over_worst_ms: ms(over[ticks - 1]),
    }
}

/// The value that `share` of the sorted list stays at or under (the nearest entry, never one made up in between).
fn share_under(sorted: &[u32], share: f64) -> u32 {
    let place = (sorted.len() as f64 * share).ceil() as usize;
    sorted[place.clamp(1, sorted.len()) - 1]
}

fn ms(us: u32) -> f64 {
    us as f64 / 1000.0
}

/// How fast a planet's own time ran, in % of real time: 100 = all 60 ticks a second, 50 = the game in slow motion.
pub fn speed_pct<P>(planet: &Kept<P>, run_for: Duration) -> f64 {
    let there = run_for.saturating_sub(planet.joined).as_secs_f64();
    let due = (there / TICK.as_secs_f64()).max(1.0);
    (100.0 * planet.ticks as f64 / due).min(100.0)
}

/// How busy the workers were: work done ÷ the time they had (%).
pub fn workers_busy_pct<P>(planets: &[Kept<P>], workers: usize, run_for: Duration) -> f64 {
    let work_us: u64 = (planets.iter())
        .flat_map(|k| &k.samples)
        .map(|s| s.work_us as u64)
        .sum();
    100.0 * work_us as f64 / (run_for.as_micros() as f64 * workers as f64).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(work_us: u32, over_us: u32) -> Sample {
        Sample {
            work_us,
            over_us,
            ..Sample::default()
        }
    }

    #[test]
    fn a_hundred_ticks_summed_up() {
        // 98 ticks of 1 ms, one of 5 ms, one of 30 ms that ended 13 ms too late.
        let mut list = vec![sample(1000, 0); 98];
        list.push(sample(5000, 0));
        list.push(sample(30_000, 13_000));
        let s = summary(list.iter());
        assert_eq!((s.ticks, s.late_pct), (100, 1.0));
        assert_eq!((s.p99_ms, s.worst_ms), (5.0, 30.0));
        assert_eq!((s.over_p99_ms, s.over_worst_ms), (0.0, 13.0));
        assert!((s.avg_ms - 1.33).abs() < 1e-9);
        assert_eq!(summary([].iter()), Summary::default());
    }

    #[test]
    fn half_the_ticks_is_half_speed() {
        let second = Duration::from_secs(1);
        let mut k = Kept {
            planet: (),
            samples: vec![sample(4000, 0); 30],
            ticks: 30,
            dropped: Duration::ZERO,
            crash: None,
            joined: Duration::ZERO,
        };
        assert!((speed_pct(&k, second) - 50.0).abs() < 0.1);
        k.joined = Duration::from_millis(500); // it was only there for half the run: full speed
        assert!((speed_pct(&k, second) - 100.0).abs() < 0.1);
        // 30 × 4 ms on 2 workers in 1 s = 6%.
        assert!((workers_busy_pct(&[k], 2, second) - 6.0).abs() < 1e-9);
    }
}
