//! # The out-tray: how something leaves a planet (server groundwork HS-0, row 4)
//!
//! **What it's for.** A planet's tick must come out the same whatever the disk does, and nothing may be lost or doubled
//! if the game stops half way. So leaving takes two steps, done by two different parties:
//!
//! ```text
//!   in the tick:   piece past the lost-above line ──► out of the world, into the TRAY (part of the planet, and saved)
//!   after it:      whoever owns the folder calls Server::post_mail ──► the file is written ──► out of the tray
//!                                                                        └─ the disk says no: it stays, tried again
//! ```
//!
//! **Stopped between the steps?** The save still holds the tray, so the parcel is posted after loading. If its file was
//! already written, the same parcel is found there and nothing is written twice ([`super::driftmail::write_mail`]).
//!
//! **A world with a save on disk waits for the next save** before it posts. WHY: otherwise the file is out there while
//! the save on disk still has the piece in the world; stop now, load that save, and there are two of it. The save writes
//! "it's in the tray" first, then the file goes. A world that has never been saved has nothing to go back to, so its
//! mail goes at once.
//!
//! **What this can't see:** a file taken out of the folder before the next save. Load the old save then, and it is
//! written again. Whoever collects mail for real (the universe layer) must remember what it has taken: a parcel's world,
//! tick and piece number name it for good.
//!
//! The next thing that leaves a planet (a ship to another one) goes through here too, not through a file write in a tick.

use super::driftmail::{Driftmail, unix_now, write_mail};
use crate::Server;
use sa_save::{OutTraySection, ParcelSave};

/// Ticks before trying again after the disk said no: 10 s.
const TRY_AGAIN_TICKS: u64 = 600;

/// One thing on its way out: the piece's number when it left, and what the file will say.
#[derive(Clone, Debug, PartialEq)]
struct Parcel {
    id: u32,
    mail: Driftmail,
    /// A save on disk has this parcel in its tray.
    saved: bool,
}

/// The planet's out-tray (see the file header).
#[derive(Clone, Debug, Default)]
pub(crate) struct OutTray {
    parcels: Vec<Parcel>,
    /// This world has a save on disk to go back to, so parcels wait until one holds them.
    has_save: bool,
    /// The disk said no: not before this tick again.
    try_again_at: u64,
}

impl OutTray {
    /// Put something in the tray (in the tick; touches no disk).
    pub(super) fn put(&mut self, id: u32, mail: Driftmail) {
        self.parcels.push(Parcel {
            id,
            mail,
            saved: false,
        });
    }
}

impl Server {
    /// Write the out-tray's parcels into the driftmail folder. Whoever owns the folder calls this after a tick, never in
    /// one. What can't be written stays in the tray and is tried again 10 s later. Returns how many were written.
    pub fn post_mail(&mut self) -> usize {
        let tray = &mut self.space.out_tray;
        if tray.parcels.is_empty() || self.tick < tray.try_again_at {
            return 0;
        }
        let Some(out) = self.space.driftmail.as_ref() else {
            return 0; // nowhere set (now): it waits
        };
        let (now, has_save) = (unix_now(), tray.has_save);
        let before = tray.parcels.len();
        let mut problem = None;
        tray.parcels.retain(|p| {
            if problem.is_some() || (has_save && !p.saved) {
                return true;
            }
            match write_mail(&out.dir, &p.mail, p.id, now) {
                Ok(_) => false,
                Err(e) => {
                    problem = Some(format!("couldn't write into {}: {e}", out.dir.display()));
                    true
                }
            }
        });
        let stats = &mut self.space.stats;
        if let Some(why) = &problem {
            tray.try_again_at = self.tick + TRY_AGAIN_TICKS;
            if !stats.mail_stuck {
                eprintln!("driftmail: {why}; it waits in the out-tray");
            }
        }
        stats.mail_stuck = problem.is_some();
        stats.mail_waiting = tray.parcels.len() as u64;
        before - tray.parcels.len()
    }

    /// This world, as it is now, is in a save on disk (just written or just loaded): what is in the tray may go, and
    /// what leaves from now on waits for the next save (see the file header).
    pub fn saved_to_disk(&mut self) {
        let tray = &mut self.space.out_tray;
        tray.has_save = true;
        tray.parcels.iter_mut().for_each(|p| p.saved = true);
    }

    /// How many parcels wait in the out-tray.
    pub fn mail_waiting(&self) -> usize {
        self.space.out_tray.parcels.len()
    }

    /// The tray, for a save.
    pub(crate) fn out_tray_to_save(&self) -> OutTraySection {
        let parcels = self.space.out_tray.parcels.iter().map(|p| ParcelSave {
            id: p.id,
            origin: p.mail.origin.clone(),
            tick: p.mail.game_tick,
            size: p.mail.size,
            pixels: p.mail.pixels,
            velocity: p.mail.velocity,
            spin: p.mail.spin,
            legend: p.mail.legend.clone(),
            rows: p.mail.rows.clone(),
        });
        OutTraySection {
            parcels: parcels.collect(),
        }
    }

    /// The tray back from a save.
    pub(crate) fn out_tray_from_save(&mut self, s: &OutTraySection) {
        for p in &s.parcels {
            let mail = Driftmail {
                version: 1,
                origin: p.origin.clone(),
                game_tick: p.tick,
                game_seconds: p.tick as f64 * crate::TICK_DT,
                date: String::new(),
                unix_seconds: 0,
                size: p.size,
                pixels: p.pixels,
                velocity: p.velocity,
                spin: p.spin,
                legend: p.legend.clone(),
                rows: p.rows.clone(),
            };
            self.space.out_tray.put(p.id, mail);
        }
        self.space.stats.mail_waiting = s.parcels.len() as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::DriftmailOut;
    use crate::tests::flat_world;
    use sa_net::{ClientMsg, DebugCmd, SpaceCmd};
    use sa_save::SaveFile;
    use sa_world::MaterialTable;
    use std::path::{Path, PathBuf};

    /// A path of this test's own in the temp folder (nothing there yet).
    fn place(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("sa-out-tray-{name}-{}", std::process::id()))
    }

    fn files(dir: &Path) -> Vec<PathBuf> {
        let Ok(d) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut all: Vec<PathBuf> = d.flatten().map(|e| e.path()).collect();
        all.sort();
        all
    }

    /// Take away what a test wrote: its files by name, then the empty folder.
    fn tidy(dir: &Path) {
        files(dir)
            .iter()
            .for_each(|f| std::fs::remove_file(f).unwrap());
        let _ = std::fs::remove_dir(dir);
    }

    /// A world whose empty ship is about to cross the lost-above line, posting into `dir`.
    fn about_to_leave(dir: &Path) -> Server {
        let mut s = Server::new(flat_world());
        s.set_driftmail(Some(DriftmailOut {
            dir: dir.to_path_buf(),
            origin: "tray test".into(),
        }));
        let plan = crate::ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        s.add_ship(&plan).unwrap();
        s.tick();
        for cmd in [
            SpaceCmd::LostAbove(4000.0),
            SpaceCmd::PlaceShip(3900.0, 0.0, -600.0),
        ] {
            s.handle(ClientMsg::Debug(DebugCmd::Space(cmd)));
        }
        s
    }

    fn play(s: &mut Server, ticks: u32) {
        for _ in 0..ticks {
            s.tick();
            s.post_mail();
        }
    }

    fn save(s: &mut Server) -> SaveFile {
        let bytes = s.snapshot(false).to_bytes().unwrap();
        SaveFile::from_bytes(&bytes).unwrap().0
    }

    fn load(file: &SaveFile, dir: &Path) -> Server {
        let (mut s, w) = Server::restore(flat_world(), MaterialTable::builtin(), file).unwrap();
        assert!(w.is_empty(), "{w:?}");
        s.saved_to_disk();
        s.set_driftmail(Some(DriftmailOut {
            dir: dir.to_path_buf(),
            origin: "tray test".into(),
        }));
        s
    }

    /// The disk says no (the "folder" is a file): the world plays exactly as when it says yes, the piece is in the tray
    /// and not lost, and it goes once the disk is well again.
    #[test]
    fn the_tick_is_the_same_when_the_disk_write_fails() {
        let (good, bad) = (place("good"), place("bad"));
        std::fs::write(&bad, "not a folder").unwrap();
        let (mut a, mut b) = (about_to_leave(&good), about_to_leave(&bad));
        for tick in 0..120 {
            play(&mut a, 1);
            play(&mut b, 1);
            assert_eq!(a.fingerprint(), b.fingerprint(), "tick {tick}");
            assert_eq!(a.pieces().len(), b.pieces().len(), "tick {tick}");
            assert_eq!(a.conservation(), b.conservation(), "tick {tick}");
        }
        assert_eq!((a.mail_waiting(), files(&good).len()), (0, 1));
        assert_eq!(b.mail_waiting(), 1);
        assert!(b.space_stats().mail_stuck);
        std::fs::remove_file(&bad).unwrap();
        play(&mut b, TRY_AGAIN_TICKS as u32);
        assert_eq!((b.mail_waiting(), files(&bad).len()), (0, 1));
        assert!(!b.space_stats().mail_stuck);
        tidy(&good);
        tidy(&bad);
    }

    /// A stop at every place between "it leaves" and "the file is written and forgotten", each followed by loading the
    /// save on disk: always exactly one of it, in the world or in the folder.
    #[test]
    fn nothing_doubles_after_a_stop_between_the_steps() {
        let dir = place("stops");
        let mut s = about_to_leave(&dir);
        let before = save(&mut s); // a save on disk with the ship still in the world
        s.saved_to_disk();
        play(&mut s, 120);
        assert!(s.pieces().is_empty(), "it has left");
        // Stop here: the save on disk still has the ship, so no file may be out there.
        assert_eq!((s.mail_waiting(), files(&dir).len()), (1, 0));
        assert_eq!(load(&before, &dir).pieces().len(), 1);
        // The next save holds the tray. Stop before the file is written: loading posts it.
        let with_tray = save(&mut s);
        let mut again = load(&with_tray, &dir);
        assert!(again.pieces().is_empty());
        play(&mut again, 1);
        assert_eq!((again.mail_waiting(), files(&dir).len()), (0, 1));
        // Stop after the file was written but before any newer save: loading finds it there.
        let mut once_more = load(&with_tray, &dir);
        play(&mut once_more, 1);
        assert_eq!((once_more.mail_waiting(), files(&dir).len()), (0, 1));
        // And without a stop the first game posts the very same parcel: still one.
        s.saved_to_disk();
        play(&mut s, 1);
        assert_eq!((s.mail_waiting(), files(&dir).len()), (0, 1));
        assert!(save(&mut s).out_tray.is_empty());
        tidy(&dir);
    }

    /// Another world's parcel that happens to have the same name gets a file of its own: nothing is overwritten.
    #[test]
    fn a_different_parcel_with_the_same_name_is_kept_too() {
        let dir = place("names");
        let mut s = about_to_leave(&dir);
        play(&mut s, 120);
        let first = files(&dir);
        assert_eq!(first.len(), 1);
        std::fs::write(&first[0], "// something else").unwrap();
        let mut other = about_to_leave(&dir);
        play(&mut other, 120);
        assert_eq!(files(&dir).len(), 2);
        assert_eq!(
            std::fs::read_to_string(&first[0]).unwrap(),
            "// something else"
        );
        tidy(&dir);
    }
}
