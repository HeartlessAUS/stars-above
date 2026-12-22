//! # Where the ticks' time went, over a whole run (Spike 1 M3 run 5b)
//!
//! **What it's for.** The PASS line says "tick avg 2,658 µs / max 5,242 µs"; that tells you a run was slow, not
//! why. Every tick the runner hands the server's [`TickCost`] (its split by part) to a [`CostLog`]; at the end
//! [`CostLog::text`] makes a small table: the whole tick's p50 / p99 / max, then each part's average, p99 and max,
//! biggest first. `--replay` prints it after the line; `--cost` prints it after every script's line.
//!
//! Times are wall-clock and vary from run to run (another build on the same PC inflates them), so nothing gates on
//! them: they only explain. The PASS line itself is unchanged.

use sa_server::{SimStats, TICK_PARTS, TickCost, TickPart};

/// Every tick's split in a run, and the simulation's work counts beside it.
#[derive(Default)]
pub struct CostLog {
    ticks: Vec<TickCost>,
    /// Per tick: chunks the pixel simulation stepped, and rows of still water it skipped (`sa_sim` still rows).
    sim_work: Vec<(usize, usize)>,
}

impl CostLog {
    /// Note one tick's split and the simulation's numbers for it.
    pub fn push(&mut self, cost: TickCost, sim: &SimStats) {
        self.ticks.push(cost);
        self.sim_work.push((sim.active_chunks, sim.still_rows));
    }

    /// The table (see the file header), or "" for a run with no ticks. One line per row, no trailing newline.
    pub fn text(&self) -> String {
        if self.ticks.is_empty() {
            return String::new();
        }
        let whole: Vec<u32> = self.ticks.iter().map(|c| c.total_us).collect();
        let mut lines = vec![format!(
            "COST server tick ({} ticks): p50 {} µs, p99 {} µs, max {} µs, avg {:.0} µs",
            whole.len(),
            pct(&whole, 50.0),
            pct(&whole, 99.0),
            whole.iter().max().copied().unwrap_or(0),
            avg(&whole)
        )];
        let mut rows: Vec<(TickPart, f64, u32, u32)> = TickPart::ALL
            .iter()
            .map(|&p| {
                let v: Vec<u32> = self.ticks.iter().map(|c| c.of(p)).collect();
                (
                    p,
                    avg(&v),
                    pct(&v, 99.0),
                    v.iter().max().copied().unwrap_or(0),
                )
            })
            .collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (p, a, p99, max) in rows {
            lines.push(format!(
                "    {:<13} avg {:>6.0} µs  p99 {:>6} µs  max {:>6} µs",
                p.name(),
                a,
                p99,
                max
            ));
        }
        let n = self.sim_work.len().max(1) as f64;
        let chunks: usize = self.sim_work.iter().map(|w| w.0).sum();
        let rows: usize = self.sim_work.iter().map(|w| w.1).sum();
        lines.push(format!(
            "    (sim: {:.1} chunks stepped a tick, {:.0} rows of still water skipped a tick)",
            chunks as f64 / n,
            rows as f64 / n
        ));
        lines.join("\n")
    }

    /// How many parts each tick is split into (for tests).
    pub fn parts() -> usize {
        TICK_PARTS
    }
}

/// The average of a list (0 for an empty one).
fn avg(v: &[u32]) -> f64 {
    v.iter().map(|&x| x as f64).sum::<f64>() / v.len().max(1) as f64
}

/// The `p`th percentile of a list (nearest rank; 0 for an empty one).
fn pct(v: &[u32], p: f64) -> u32 {
    if v.is_empty() {
        return 0;
    }
    let mut s = v.to_vec();
    s.sort_unstable();
    let rank = ((p / 100.0) * s.len() as f64).ceil() as usize;
    s[rank.clamp(1, s.len()) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nearest-rank percentiles: p50 of 1..=10 is 5, p99 is 10.
    #[test]
    fn percentiles_use_the_nearest_rank() {
        let v: Vec<u32> = (1..=10).collect();
        assert_eq!(pct(&v, 50.0), 5);
        assert_eq!(pct(&v, 99.0), 10);
        assert_eq!(pct(&[], 50.0), 0);
    }

    /// The table names the biggest part first and has one row per part.
    #[test]
    fn the_table_lists_every_part_biggest_first() {
        let mut log = CostLog::default();
        let mut c = TickCost::default();
        c.us[TickPart::Water as usize] = 900;
        c.us[TickPart::Sim as usize] = 100;
        c.total_us = 1000;
        log.push(c, &SimStats::default());
        let t = log.text();
        assert_eq!(t.lines().count(), 2 + CostLog::parts());
        assert!(t.lines().nth(1).unwrap().trim_start().starts_with("water"));
        assert!(CostLog::default().text().is_empty());
    }
}
