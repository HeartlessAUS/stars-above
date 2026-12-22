//! # Driftmail: what flies off into space is posted, not lost (Spike 1 M1 run 2; Hearty's I-0104, option 1)
//!
//! **What it's for.** A piece nobody rides that climbs past the lost-above line (`space.lost_above_px`, 20,000 px up
//! by default) has left the planet for good. Run 1 froze it there. Hearty chose **driftmail**: it's written as one
//! small text file into an `outbox/` folder next to `saves/`, then taken out of the world, so one day it can turn up
//! somewhere else (another world, someone else's game) as a derelict, a meteor or a crate. Reading those files back in
//! is LATER work; this file only writes them.
//!
//! ```text
//!   crumble.rs: a piece with no rider crosses the lost-above line ──► frozen there, counted (lost_above)
//!   this file, the same tick (space_after_physics), with space.lost_to_space = driftmail:
//!     its pixels by MATERIAL NAME, its size, this world's name, the game time and the date, its last velocity
//!        ──► outbox/<world>-t<tick>-p<piece>.ron        (written to a .tmp first, then renamed: never half a file)
//!        ──► written? take the piece out of the world, and write "exported" in the conservation ledger
//!            failed (no folder set, disk full)? it stays frozen at the line, nothing lost, never tried again
//!   space.lost_to_space = keep frozen: nothing here (run 1's rule)
//! ```
//!
//! WHY material NAMES, not bytes: the bytes are this build's numbering, which may change; a name still means the same
//! thing to a later version or another game. WHY the ledger line: nothing may vanish uncounted (P3); the every-tick
//! check then reads "the world lost N stone pixels, and N stone pixels were exported", which adds up.
//!
//! **Files:** this writes only inside the folder it's given ([`Server::set_driftmail`]); the game gives `outbox/`
//! next to `saves/`, the harness a folder under `target/agent/harness-saves/`, tests a temp folder. It never deletes.

use crate::Server;
use crate::crumble::Piece;
use sa_world::{FIXED, ID_MASK, LOOSE, Material};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Where driftmail goes and which world it comes from (set by whoever owns the folders: the game, the harness).
#[derive(Clone, Debug, PartialEq)]
pub struct DriftmailOut {
    /// The outbox folder (made if it isn't there).
    pub dir: PathBuf,
    /// This world's name (its save name or scenario), written into each file as where it came from.
    pub origin: String,
}

/// One driftmail file (see the file header), as RON. Version 1.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Driftmail {
    /// The file format's version (1).
    pub version: u32,
    /// The world it left (its save name or scenario).
    pub origin: String,
    /// When it left: the world's game tick and that in seconds, and the real date (UTC, YYYY-MM-DD) and Unix time.
    pub game_tick: u64,
    pub game_seconds: f64,
    pub date: String,
    pub unix_seconds: u64,
    /// Its size in pixels (width, height) and how many pixels aren't empty.
    pub size: (i64, i64),
    pub pixels: u64,
    /// How it was moving when it crossed the line: px/s (x right, y DOWN) and its spin (radians/s, clockwise).
    pub velocity: (f64, f64),
    pub spin: f64,
    /// What each letter in `rows` means: a material name, with "+loose" / "+fixed" for flagged pixels. '.' = empty.
    pub legend: Vec<(char, String)>,
    /// The picture, one string per row, one letter per pixel (see `legend`).
    pub rows: Vec<String>,
}

/// The letters a legend hands out, in order ('.' is always empty).
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// A pixel byte's name for driftmail: its material's name, plus "+loose" / "+fixed" for flagged pixels.
pub fn pixel_name(cell: u8) -> String {
    let mut name = Material::from_u8(cell & ID_MASK).name().to_string();
    if cell & LOOSE != 0 {
        name.push_str("+loose");
    }
    if cell & FIXED != 0 {
        name.push_str("+fixed");
    }
    name
}

/// Turn piece `p` into driftmail (see [`Driftmail`]). `when` = (game tick, Unix seconds now).
pub fn mail_of(p: &Piece, origin: &str, when: (u64, u64)) -> Driftmail {
    let mut legend: Vec<(u8, char)> = Vec::new();
    let mut rows = Vec::with_capacity(p.bitmap.h as usize);
    let mut letters = LETTERS.chars();
    for y in 0..p.bitmap.h {
        let mut row = String::with_capacity(p.bitmap.w as usize);
        for x in 0..p.bitmap.w {
            let cell = p.bitmap.get(x, y);
            if cell == 0 {
                row.push('.');
                continue;
            }
            let letter = match legend.iter().find(|(c, _)| *c == cell) {
                Some(&(_, l)) => l,
                None => {
                    let l = letters.next().unwrap_or('?'); // 62 different bytes in one piece: never in practice
                    legend.push((cell, l));
                    l
                }
            };
            row.push(letter);
        }
        rows.push(row);
    }
    Driftmail {
        version: 1,
        origin: origin.to_string(),
        game_tick: when.0,
        game_seconds: when.0 as f64 * crate::TICK_DT,
        date: utc_date(when.1),
        unix_seconds: when.1,
        size: (p.bitmap.w, p.bitmap.h),
        pixels: p.bitmap.count() as u64,
        velocity: (p.motion.vx, p.motion.vy),
        spin: p.motion.spin,
        legend: legend
            .into_iter()
            .map(|(c, l)| (l, pixel_name(c)))
            .collect(),
        rows,
    }
}

/// Write `mail` into `dir` as `<origin>-t<tick>-p<id>.ron` (a .tmp first, then renamed). Returns the file's path.
pub fn write_mail(dir: &Path, mail: &Driftmail, id: u32) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = format!("{}-t{}-p{id}.ron", safe_name(&mail.origin), mail.game_tick);
    let path = dir.join(name);
    let tmp = path.with_extension("ron.tmp");
    let pretty = ron::ser::PrettyConfig::new().depth_limit(2);
    let body = ron::ser::to_string_pretty(mail, pretty).map_err(std::io::Error::other)?;
    let text = format!(
        "// Driftmail from Stars Above (Spike 1 M1; I-0104): a piece that flew past the lost-above line.\n{body}\n"
    );
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// A world name as a file name: letters, digits, - and _ kept, anything else becomes -.
fn safe_name(s: &str) -> String {
    let n: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if n.is_empty() { "world".into() } else { n }
}

/// The UTC date (YYYY-MM-DD) of a Unix time (seconds). WHY by hand: no date crate (no new crates); this is the usual
/// days-to-civil-date sum (Howard Hinnant's, public domain), exact for every date after 1970.
pub fn utc_date(unix_seconds: u64) -> String {
    let z = (unix_seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Seconds since 1970 now (0 if the clock is before it).
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Server {
    /// Where driftmail goes for this world (`dir`) and the world's name (`origin`); None = nowhere (pieces past the
    /// line then stay frozen there). The game sets `outbox/` next to `saves/`; the harness its own folder.
    pub fn set_driftmail(&mut self, out: Option<DriftmailOut>) {
        self.space.driftmail = out;
    }

    /// Where driftmail goes now (None: nowhere set).
    pub fn driftmail(&self) -> Option<&DriftmailOut> {
        self.space.driftmail.as_ref()
    }

    /// After the physics step (from `space_after_physics`): with `space.lost_to_space` = driftmail, every piece
    /// frozen at the lost-above line is written to the outbox and taken out of the world (see the file header).
    pub(crate) fn send_driftmail(&mut self) {
        if self.tuning.space.lost_to_space != sa_net::LostToSpace::Driftmail {
            return;
        }
        let line = self.tuning.lost_above_y();
        let lost: Vec<u32> = (self.crumble.pieces().values())
            .filter(|p| p.is_frozen() && p.pose.y <= line + 1.0)
            .filter(|p| !self.space.driftmail_failed.contains(&p.id))
            .map(|p| p.id)
            .collect();
        for id in lost {
            self.export_piece(id);
        }
    }

    /// Write piece `id` as driftmail and, if that worked, take it out of the world with a ledger line.
    fn export_piece(&mut self, id: u32) {
        let Some(out) = self.space.driftmail.clone() else {
            self.keep_frozen(id, "no outbox folder is set");
            return;
        };
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let mail = mail_of(piece, &out.origin, (self.tick, unix_now()));
        if let Err(e) = write_mail(&out.dir, &mail, id) {
            self.keep_frozen(id, &format!("couldn't write {}: {e}", out.dir.display()));
            return;
        }
        let Some(gone) = self.crumble.take_piece(id) else {
            return;
        };
        self.ships_forget_piece(id); // a ship or crate that left: no longer a ship
        for y in 0..gone.bitmap.h {
            for x in 0..gone.bitmap.w {
                let cell = gone.bitmap.get(x, y);
                if cell != 0 {
                    self.conservation.exported.add(cell, -1);
                }
            }
        }
        self.space.stats.exported += 1;
        self.space.stats.exported_px += gone.bitmap.count() as u64;
        self.space.stats.exported_at_tick = self.tick;
    }

    /// Driftmail couldn't be written for piece `id`: it stays frozen at the line (counted, said once, never retried).
    fn keep_frozen(&mut self, id: u32, why: &str) {
        if self.space.stats.driftmail_kept == 0 {
            eprintln!("driftmail: piece {id} stays frozen at the lost-above line: {why}");
        }
        self.space.driftmail_failed.insert(id);
        self.space.stats.driftmail_kept += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The date sum against known days (UTC).
    #[test]
    fn utc_dates_are_right() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(951_782_400), "2000-02-29");
        assert_eq!(utc_date(1_798_000_000), "2026-12-23");
        assert_eq!(utc_date(1_798_000_000 + 86_400 * 9), "2027-01-01");
    }

    /// Pixel names carry the flags, and file names keep only safe letters.
    #[test]
    fn names_carry_flags_and_files_stay_safe() {
        let stone = Material::Stone as u8;
        assert_eq!(pixel_name(stone), "stone");
        assert_eq!(pixel_name(stone | LOOSE), "stone+loose");
        assert_eq!(pixel_name(stone | FIXED), "stone+fixed");
        assert_eq!(safe_name("orbit-lab"), "orbit-lab");
        assert_eq!(safe_name("../x y"), "---x-y");
        assert_eq!(safe_name(""), "world");
    }
}
