//! # Saving and loading inside a test script (M6, plan G-0018)
//!
//! Steps `Save("name")` and `Load("name")`, and the checks `SameAsSaved`, `SaveChunks` and `SaveBytes`. They use the
//! game's own [`Session::save`] and [`Session::load_save`], so a script tests exactly what the game does when you
//! quit and start again.
//!
//! **Where the saves go:** a folder of their own under `target/agent/harness-saves/` (never the game's `saves/`), one
//! per running script, so scripts running side by side (as `cargo test` does) never share a file. Each `Save("x")`
//! writes into its own subfolder `x/` (a world has one save, so the name picks the folder), and `Load("x")` reads the
//! world named in `x/last.txt`. Every file is deleted, one at a time, when the script ends.
//!
//! **`SameAsSaved`** compares the world after a `Load` with the moment of the matching `Save`: the server's world and
//! pieces (fingerprint: every pixel, every piece's pixels and exact pose), our copy of the world, every player's
//! position and speed, every material's total, and the tick. Since the bridge (K1, K3) both world fingerprints hash
//! the sky's chunks too, so a sky that didn't come back exactly fails it.

use sa_client::session::{SaveOptions, SaveReport, Session};
use sa_net::PlayerState;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The time every script's saves say they were made (seconds since 1970; 15 January 2027). WHY not the PC's clock
/// (fix run 20): the time is packed with the rest of the save, and a different time now and then packs a byte shorter
/// or longer, so the same script reported 5,525 bytes once and 5,524 eleven times. With a fixed time a script's
/// saves are the same file every run, and a tight `SaveBytes` check can't fail by luck.
pub const SCRIPT_SAVE_TIME: u64 = 1_800_000_000;

/// Counts the scripts run in this process, so each gets its own saves folder.
static RUNS: AtomicU64 = AtomicU64::new(0);

/// The world at the moment of a `Save`, for `SameAsSaved`.
#[derive(Clone, Debug)]
struct SavedMoment {
    name: String,
    tick: u64,
    /// The server's world AND pieces; our copy of the world.
    full: u64,
    client: u64,
    players: Vec<PlayerState>,
    totals: [u64; 64],
    /// Plan G-0045 slice 5: every body with rooms (ships, rafts, chunks) and its water room by room, in id order, for
    /// `RoomWaterAsSaved`. WHY beside the material totals: a total can stay right while water moved between rooms
    /// or between bodies; this list can't.
    rooms: Vec<(u32, Vec<u32>)>,
    /// Plan G-0045 slice 5: the scenario's loose-piece list at the save. Fix run 16 (E-0079): the save holds it now;
    /// `SameAsSaved` checks the loaded list equals this one.
    loose: Vec<u32>,
}

/// Every body with rooms on the built-in server and its water per room (index = room id − 1), in id order.
fn room_water_now(s: &Session) -> Vec<(u32, Vec<u32>)> {
    (s.bodies_with_rooms().into_iter())
        .map(|id| (id, s.room_water(id)))
        .collect()
}

/// One script's saves: its folder, what it saved, and the last save's report.
pub(crate) struct Saves {
    dir: PathBuf,
    /// Subfolders written (deleted at the end).
    used: Vec<String>,
    moments: Vec<SavedMoment>,
    /// The last `Save` (or `Load`) by name, for `SameAsSaved`.
    loaded: Option<String>,
    pub(crate) last: Option<SaveReport>,
    /// One line per save and load, with its size and time (the report shows them).
    pub(crate) lines: Vec<String>,
}

impl Saves {
    /// A fresh saves folder for one script run (made when the first save is written).
    pub(crate) fn new() -> Saves {
        let n = RUNS.fetch_add(1, Ordering::Relaxed);
        Saves {
            dir: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/agent/harness-saves")
                .join(format!("{}-{n}", std::process::id())),
            used: Vec::new(),
            moments: Vec::new(),
            loaded: None,
            last: None,
            lines: Vec::new(),
        }
    }

    /// The subfolder for save `name` (a plain word, like a world name).
    fn folder(&self, name: &str) -> Result<PathBuf, String> {
        if sa_save::valid_name(name) {
            Ok(self.dir.join(name))
        } else {
            Err(format!(
                "'{name}' isn't a valid save name (use letters, digits, - and _)"
            ))
        }
    }

    /// `Save("name")`: save the session's world, remember this moment. Returns a line for the log. Flying particles
    /// land first (M4 slices 3–4), so the moment remembered is the world just after they landed.
    pub(crate) fn save(&mut self, s: &mut Session, name: &str) -> Result<String, String> {
        let folder = self.folder(name)?;
        let opts = SaveOptions {
            game_build: "harness".into(),
            saved_at: Some(SCRIPT_SAVE_TIME),
            ..SaveOptions::default()
        };
        let report = s.save(&folder, &opts)?;
        if !self.used.iter().any(|u| u == name) {
            self.used.push(name.to_string());
        }
        self.moments.retain(|m| m.name != name);
        self.moments.push(SavedMoment {
            name: name.to_string(),
            tick: s.tick_count(),
            full: s.server_full_fingerprint(),
            client: s.world.fingerprint(),
            players: s.server_players(),
            totals: s.material_totals(),
            rooms: room_water_now(s),
            loose: s.loose_pieces(),
        });
        let line = format!(
            "tick {}: saved '{name}' (world '{}'): {} bytes, {} chunks, {} pieces, {:.1} ms",
            s.tick_count(),
            report.name,
            report.bytes,
            report.chunks,
            report.pieces,
            report.ms
        );
        self.lines.push(line.clone());
        self.last = Some(report);
        Ok(line)
    }

    /// `Load("name")`: load what `Save("name")` wrote. Returns a line for the log.
    pub(crate) fn load(&mut self, s: &mut Session, name: &str) -> Result<String, String> {
        let folder = self.folder(name)?;
        let world = sa_save::read_last(&folder).ok_or(format!("nothing was saved as '{name}'"))?;
        let report = s.load_save(&folder, &world)?;
        // Fix run 16 (E-0079): the save itself now holds the scenario's loose-piece list (section `loose`), so the
        // harness no longer hands it back here (plan G-0045 slice 5 did, while the save forgot it). `SameAsSaved`
        // checks the loaded list against the one remembered at the matching `Save`.
        self.loaded = Some(name.to_string());
        let mut line = format!(
            "tick {}: loaded '{name}' (world '{world}'): {} bytes, {} chunks, {} pieces, {:.1} ms",
            s.tick_count(),
            report.bytes,
            report.chunks,
            report.pieces,
            report.ms
        );
        if !report.warnings.is_empty() {
            line.push_str(&format!(" (warnings: {})", report.warnings.join("; ")));
        }
        self.lines.push(line.clone());
        Ok(line)
    }

    /// `SameAsSaved`: is the session exactly as it was when the save it last loaded was made?
    pub(crate) fn same_as_saved(&self, s: &Session) -> (bool, String) {
        let Some(name) = &self.loaded else {
            return (false, "SameAsSaved: nothing has been loaded yet".into());
        };
        let Some(m) = self.moments.iter().find(|m| &m.name == name) else {
            return (false, format!("SameAsSaved: '{name}' was never saved"));
        };
        let mut wrong = Vec::new();
        if s.server_full_fingerprint() != m.full {
            wrong.push("world + pieces fingerprint".to_string());
        }
        if s.world.fingerprint() != m.client {
            wrong.push("our copy of the world".to_string());
        }
        if s.server_players() != m.players {
            wrong.push(format!(
                "players {:?} (saved {:?})",
                s.server_players(),
                m.players
            ));
        }
        if s.material_totals() != m.totals {
            wrong.push("material totals".to_string());
        }
        if s.tick_count() != m.tick {
            wrong.push(format!("tick {} (saved {})", s.tick_count(), m.tick));
        }
        // Fix run 16 (E-0079): the scenario's loose-piece list came back from the save itself (section `loose`).
        if s.loose_pieces() != m.loose {
            wrong.push(format!(
                "the scenario's loose pieces {:?} (saved {:?})",
                s.loose_pieces(),
                m.loose
            ));
        }
        let ok = wrong.is_empty();
        let what = if ok {
            format!(
                "SameAsSaved '{name}': pixels, pieces, players, material totals and tick ({}) exactly as saved",
                m.tick
            )
        } else {
            format!("SameAsSaved '{name}': different: {}", wrong.join(", "))
        };
        (ok, what)
    }

    /// Plan G-0045 slice 5, `RoomWaterAsSaved`: after a `Load`, every body with rooms (ships AND bodies with rooms by
    /// shape: a raft mid-flood) has exactly the water it had at the matching `Save`, room by room, and no body gained
    /// or lost its rooms. Fails if nothing was loaded, or if no body had room water at the save (nothing to prove).
    pub(crate) fn room_water_as_saved(&self, s: &Session) -> (bool, String) {
        let Some(m) =
            (self.loaded.as_ref()).and_then(|n| self.moments.iter().find(|m| &m.name == n))
        else {
            return (
                false,
                "RoomWaterAsSaved: nothing saved and loaded yet".into(),
            );
        };
        let now = room_water_now(s);
        let saved_px: u32 = m.rooms.iter().flat_map(|(_, r)| r.iter()).sum();
        let ok = now == m.rooms && saved_px > 0;
        let text = if now == m.rooms {
            format!(
                "RoomWaterAsSaved '{}': {} bodies with rooms, {saved_px} water px, every room exactly as saved{}",
                m.name,
                now.len(),
                if saved_px > 0 {
                    ""
                } else {
                    " (but no room held water: nothing proved)"
                }
            )
        } else {
            format!(
                "RoomWaterAsSaved '{}': different: now {now:?}, saved {:?}",
                m.name, m.rooms
            )
        };
        (ok, text)
    }
}

impl Saves {
    /// Delete everything this script saved, one file at a time, then the empty folders.
    pub(crate) fn delete_all(&mut self) {
        for name in self.used.drain(..) {
            let folder = self.dir.join(name);
            remove_files_in(&folder);
            let _ = std::fs::remove_dir(&folder);
        }
        // Spike 1 M1 run 2: the script's driftmail (files only, then the empty folder; never anything recursive).
        let outbox = self.outbox();
        remove_files_in(&outbox);
        let _ = std::fs::remove_dir(&outbox);
        let _ = std::fs::remove_dir(&self.dir);
    }

    /// Spike 1 M1 run 2 (driftmail): this script's `outbox/` (inside its own saves folder, never the game's).
    pub(crate) fn outbox(&self) -> PathBuf {
        self.dir.join("outbox")
    }

    /// The driftmail files written so far in this script's outbox.
    pub(crate) fn outbox_files(&self) -> usize {
        std::fs::read_dir(self.outbox()).map_or(0, |d| {
            d.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "ron"))
                .count()
        })
    }
}

impl Drop for Saves {
    /// Delete everything this script saved (see [`Saves::delete_all`]).
    fn drop(&mut self) {
        self.delete_all();
    }
}

/// Delete the files (not folders) directly inside `dir`.
fn remove_files_in(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.path().is_file() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Runner, Step, load, start_session};
    use std::collections::BTreeSet;

    /// Play `save-load-ship` up to its first `Save` (a ship in flight, its crate loose) and give back the save file.
    fn saved_mid_flight() -> Vec<u8> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut script = load(&root.join("scripts"), "save-load-ship").unwrap();
        let save = (script.steps.iter()).position(|s| matches!(s, Step::Save(_)));
        script.steps.truncate(save.unwrap() + 1);
        let mut s = start_session(&script, &root.join("scenarios")).unwrap();
        let mut runner = Runner::new(script);
        runner.run_to_end(&mut s);
        let world = &runner.saves.last.as_ref().expect("the script saved").name;
        sa_save::read_save(&runner.saves.folder("flying").unwrap(), world).unwrap()
    }

    /// Fix run 20, the cause: of one and the same world, saved at 3,000 different times, a few files are a byte
    /// longer. Before packing they are all the same length; LZ4's output depends on which bytes happen to repeat, and
    /// the time is in there. (Measured: 6,161 bytes, and 6,162 at 6 of the 3,000 times.)
    #[test]
    fn the_time_in_a_save_changes_its_packed_size() {
        let mut file = sa_save::SaveFile::from_bytes(&saved_mid_flight())
            .unwrap()
            .0;
        let (mut packed, mut unpacked) = (BTreeSet::new(), BTreeSet::new());
        for hour in 0..3_000 {
            file.info.saved_unix_s = 1_797_900_000 + hour * 3_600;
            let bytes = file.to_bytes().unwrap();
            packed.insert(bytes.len());
            unpacked.insert(bytes[20..24].to_vec()); // the header's "length before packing"
        }
        assert_eq!(unpacked.len(), 1, "the same length before packing");
        assert!(packed.len() > 1, "always {packed:?} bytes: not the cause");
    }

    /// Fix run 20, the cure: a script's saves hold the harness's fixed time, so two runs write the same file, byte for
    /// byte, whenever they run.
    #[test]
    fn a_script_writes_the_same_save_file_every_time() {
        let (one, two) = (saved_mid_flight(), saved_mid_flight());
        assert!(one == two, "two runs, two different files");
        let file = sa_save::SaveFile::from_bytes(&one).unwrap().0;
        assert_eq!(file.info.saved_unix_s, SCRIPT_SAVE_TIME);
    }
}
