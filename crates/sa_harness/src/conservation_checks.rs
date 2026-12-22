//! # Nothing made or lost, checked on every tick (Spike 1 M0, part A3; plan G-0020)
//!
//! **What it's for.** The server keeps a ledger of every pixel the tools made or removed (`sa_server`'s
//! `conservation.rs`). This file asks it after EVERY tick of every script whether each material's total, less the
//! ledger, still equals its total at the start, and remembers the first tick where it didn't. Every 120 ticks (and
//! at the end) it also checks the world's running material counts against a slow full scan of every pixel.
//!
//! - Every script gets this for free: a broken total or a bad running count adds a `Conservation` failure at the end
//!   ("scripts always check", P-0016).
//! - Two checks make it explicit in a script: `Check(MaterialTotal)` (every material, every tick so far) and
//!   `Check(WaterTotal)` (water only, for water scripts; Spike 1 M2 builds on it).
//!
//! A guest session has no server, so no ledger: nothing is checked there (the host is).

use sa_client::session::Session;
use sa_world::Material;

/// How often (ticks) the running counts are checked against a full scan of every pixel. WHY not every tick: a scan
/// reads all 16.8 MB of the Spike 0 planet (a few ms in a debug build); 120 keeps every script fast while any bad
/// count still shows up within two seconds of play. In an agent WINDOW the scan runs only at the end
/// ([`Watch::window_mode`]): there a 5–10 ms scan every 2 s showed up as 20 slow frames in the speed log.
const FULL_SCAN_EVERY: u64 = 120;

/// What the watch has seen so far in this script.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// The first tick where some material's total didn't add up, and what was wrong (None = never).
    pub first_break: Option<String>,
    /// The same, for water only.
    pub first_water_break: Option<String>,
    /// The first tick where the running counts differed from a full scan.
    pub first_bad_count: Option<String>,
    /// Ticks checked, full scans done.
    pub ticks_checked: u64,
    pub scans: u64,
    /// Running in an agent window: the full scan only at the end (the cheap every-tick check still runs).
    pub window_mode: bool,
    /// Water's total and its ledger entry at the last check (shown in `WaterTotal`'s line).
    water_now: (u64, i64),
    /// The ledger at the last check (shown in `MaterialTotal`'s line, so a script shows what the tools did).
    ledger_now: Vec<i64>,
    /// Background walls part B: what players collected at the last check (shown in `MaterialTotal`'s line).
    collected_now: Vec<i64>,
}

impl Watch {
    /// Look after one tick (`tick` = the script's tick count).
    pub fn observe(&mut self, s: &Session, tick: u64) {
        let Some(r) = s.conservation() else {
            return;
        };
        self.ticks_checked += 1;
        let w = Material::Water as usize;
        self.water_now = (r.totals[w], r.ledger[w]);
        self.ledger_now = r.ledger.clone();
        self.collected_now = r.collected.clone();
        if self.first_break.is_none() && !r.mismatches.is_empty() {
            self.first_break = Some(format!("tick {tick}: {}", describe(&r.mismatches)));
        }
        let water: Vec<_> = (r.mismatches.iter())
            .filter(|m| m.material == Material::Water)
            .copied()
            .collect();
        if self.first_water_break.is_none() && !water.is_empty() {
            self.first_water_break = Some(format!("tick {tick}: {}", describe(&water)));
        }
        if !self.window_mode && tick.is_multiple_of(FULL_SCAN_EVERY) {
            self.full_scan(s, tick);
        }
    }

    /// Check the running counts against a full scan now.
    pub fn full_scan(&mut self, s: &Session, tick: u64) {
        self.scans += 1;
        if self.first_bad_count.is_none() && !s.counts_match_full_scan() {
            self.first_bad_count = Some(format!(
                "tick {tick}: the world's running material counts differ from a full scan"
            ));
        }
    }

    /// `Check(MaterialTotal)`: every material added up on every tick so far.
    pub fn material_total(&self) -> (bool, String) {
        match &self.first_break {
            None => (
                true,
                format!(
                    "MaterialTotal: every material's total − ledger = its start, on all {} ticks so far (tools: {}{})",
                    self.ticks_checked,
                    ledger_text(&self.ledger_now),
                    collected_text(&self.collected_now)
                ),
            ),
            Some(e) => (false, format!("MaterialTotal: broke at {e}")),
        }
    }

    /// `Check(WaterTotal)`: water added up on every tick so far.
    pub fn water_total(&self) -> (bool, String) {
        let (now, ledger) = self.water_now;
        match &self.first_water_break {
            None => (
                true,
                format!(
                    "WaterTotal: water total − ledger = its start on all {} ticks so far ({now} px now, tools {ledger:+})",
                    self.ticks_checked
                ),
            ),
            Some(e) => (false, format!("WaterTotal: broke at {e}")),
        }
    }

    /// The line every script ends with: None if everything added up and every running count matched its scan.
    pub fn final_problem(&self) -> Option<String> {
        match (&self.first_break, &self.first_bad_count) {
            (None, None) => None,
            (Some(e), _) => Some(format!(
                "Conservation (checked every tick): a total broke at {e}"
            )),
            (None, Some(e)) => Some(format!("Conservation (full scan): {e}")),
        }
    }
}

/// Background walls part B: "; collected: stone -64" (mining crumbs players collected), or "" when none (so every
/// script from before reads as it did).
fn collected_text(collected: &[i64]) -> String {
    if collected.iter().all(|&n| n == 0) {
        return String::new();
    }
    format!("; collected: {}", ledger_text(collected))
}

/// "stone +64, sand +12" (materials the tools changed; air aside), or "none".
fn ledger_text(ledger: &[i64]) -> String {
    let parts: Vec<String> = (1..ledger.len())
        .filter(|&i| ledger[i] != 0)
        .map(|i| format!("{} {:+}", Material::from_u8(i as u8).name(), ledger[i]))
        .collect();
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join(", ")
    }
}

/// "water expected 1536, now 1472; stone …"
fn describe(ms: &[sa_server::Mismatch]) -> String {
    ms.iter()
        .map(|m| {
            format!(
                "{} expected {} (start + tools), now {}",
                m.material.name(),
                m.expected,
                m.actual
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}
