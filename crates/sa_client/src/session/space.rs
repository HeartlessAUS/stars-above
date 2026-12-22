//! # Space numbers in a session (Spike 1 M1, plan G-0022)
//!
//! **What it's for.** The bridge between the front end and the server's space numbers (`sa_server` `space/`): the
//! flown ship's laps and the planet's ring, read by the harness's space checks (`sa_harness` `space_checks.rs`) and
//! the F5 Space tab; run 2 (slice C) adds ships' re-entry heat (a guest's from `ShipHeat`), the space counters, where
//! driftmail goes, and presets (a whole tuning at once).
//!
//! ```text
//!  harness / F5 Space tab ──► server_laps, flown_ship, ring, space_stats ──► the built-in server
//!  glow / gauge / F3      ──► ship_heat(id) ──► host: the server's heat · guest: the last ShipHeat
//!  the game, every frame  ──► post_driftmail_to(outbox/) ──► the server (only when the folder or world changed)
//!  F5 "Load preset"       ──► use_tuning(preset) ──► ClientMsg::SetTuning (host: its server; a guest: the host)
//! ```
//!
//! A child of `session.rs`, so the hook there stays one line.

use super::ServerRead;
use super::Session;
use sa_net::ClientMsg;
use sa_server::space::{DriftmailOut, Lap, Ring, SpaceStats};
use sa_server::{Server, Tuning};
use std::path::Path;

impl Session {
    /// The flown ship's finished laps since it was last put somewhere, on the built-in server. A guest: none.
    pub fn server_laps(&self) -> Vec<Lap> {
        self.srv().map(|s| s.laps().to_vec()).unwrap_or_default()
    }

    /// The ship the space actions and the lap count are about (the one someone rides, else the first). A guest: none.
    pub fn flown_ship(&self) -> Option<u32> {
        self.srv().and_then(ServerRead::flown_ship)
    }

    /// The planet's ring (its shape and gravity) from the tuning this session uses: heights, orbit maths.
    pub fn ring(&self) -> Ring {
        self.tuning().ring()
    }

    /// Run 2: the space counters (exits refused above the edge of space, driftmail sent, ticks at top speed, the flown
    /// ship's heat). A guest: all 0 (the host's F3 numbers carry what a guest sees).
    pub fn space_stats(&self) -> SpaceStats {
        self.srv().map(ServerRead::space_stats).unwrap_or_default()
    }

    /// Run 2 (C5): ship `id`'s re-entry heat, 0 (cold) – 1. The host reads its server; a guest the last `ShipHeat`
    /// (in 255ths). WHY a guest doesn't work it out itself: heat is the server's (P-05 rule 1: what the client shows
    /// but never computes, it is sent).
    pub fn ship_heat(&self, id: u32) -> f64 {
        if let Some(s) = self.srv() {
            return s.ship_heat(id);
        }
        let byte = (self.guest.as_ref()).and_then(|g| g.heat.get(&id).copied());
        byte.map_or(0.0, |b| b as f64 / 255.0)
    }

    /// Run 2 (driftmail, I-0104): pieces that fly past the lost-above line are written into `dir` (the game:
    /// `outbox/` next to `saves/`; None: nowhere, they stay frozen at the line). Cheap to call every frame: the server
    /// only changes when the folder or this world's name did (a new or loaded world gets it on the next frame).
    pub fn post_driftmail_to(&mut self, dir: Option<&Path>) {
        let origin = self.world_name();
        if !self.has_server() {
            return; // a guest: the host posts its world's driftmail
        }
        let want = dir.map(|d| DriftmailOut {
            dir: d.to_path_buf(),
            origin,
        });
        // G-0037: compared with the last tick's copy, so a normal frame never waits for the simulation thread; only a
        // change brings the server home to set it.
        if self.srv().and_then(|s| s.driftmail()) != want.as_ref() {
            self.bring_server_home();
            let Some(server) = self.server.as_mut() else {
                return;
            };
            server.set_driftmail(want);
            self.rec_event(crate::recorder::RecEvent::Driftmail(dir.is_some())); // report key
        }
    }

    /// Run 2 (C9, presets): use these feel numbers from now on (the planet's shape stays this world's). The host's
    /// server takes them straight away; a guest's go to the host (used only if it lets guests change F5).
    pub fn use_tuning(&mut self, t: &Tuning) {
        let msg = ClientMsg::SetTuning {
            data: sa_net::codec::to_bytes(t),
        };
        match self.guest.as_mut() {
            Some(g) => g.join.send(&msg),
            None => self.link.send_to_server(msg),
        }
    }

    /// Run 2 (C9): load preset `name` from `presets/` (next to `scenarios/`) and use it (the F5 "Load preset" button,
    /// the harness's `Preset("…")` step). A missing or unreadable preset changes nothing and says why. Spike 1 bridge
    /// (T3): returns the warnings for numbers that were reset or held to their range (usually none).
    pub fn load_preset(&mut self, name: &str) -> Result<Vec<String>, String> {
        let (t, warnings) =
            crate::presets::load(&crate::presets::presets_dir(&self.scenario_dir), name)?;
        self.use_tuning(&t);
        Ok(warnings)
    }

    /// Run 2 (C9): the presets in `presets/`, by name (for the F5 list).
    pub fn preset_names(&self) -> Vec<String> {
        crate::presets::list(&crate::presets::presets_dir(&self.scenario_dir))
    }

    /// Run 2 (C9): when a scenario starts, its `preset` (if it names one) goes straight into the new server. Returns
    /// the problem, if any (the defaults stay).
    pub(super) fn use_scenario_preset(
        &self,
        server: &mut Server,
        scenario: &sa_scenarios::Scenario,
    ) -> Option<String> {
        let name = scenario.preset.as_deref()?;
        match crate::presets::load(&crate::presets::presets_dir(&self.scenario_dir), name) {
            Ok((t, warnings)) => {
                server.handle(ClientMsg::SetTuning {
                    data: sa_net::codec::to_bytes(&t),
                });
                // Spike 1 bridge (T3): numbers reset or held to their range are reported, but the preset is used.
                (!warnings.is_empty()).then(|| format!("preset '{name}': {}", warnings.join("; ")))
            }
            Err(e) => Some(format!("preset '{name}': {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// C9: a scenario's `preset` applies when its world starts (and the scenario's own gravity still wins); a missing
    /// preset is reported and the defaults stay.
    #[test]
    fn a_scenarios_preset_applies_at_start() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, "orbit-lab");
        let mut sc = s.scenario.clone();
        sc.preset = Some("thick-air".into());
        sc.gravity = 0.5;
        let problems = s.load("orbit-lab".into(), sc.clone());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s.tuning().space.air_drag, 2.0);
        assert_eq!(s.tuning().planet_g, 0.5, "the scenario's gravity wins");
        sc.preset = Some("no-such-preset".into());
        let problems = s.load("orbit-lab".into(), sc);
        assert!(
            problems.iter().any(|p| p.contains("no-such-preset")),
            "{problems:?}"
        );
        assert_eq!(s.tuning().space.air_drag, 1.0, "the defaults stay");
    }
}
