//! # The recorder: everything needed to play a session again, tick for tick (report key, plan G-0026 step 1)
//!
//! **What it's for.** When something odd happens in real play (N-0031: the player falls through a boat's floor), an
//! agent needs to see it again. The recorder keeps, from the moment the world was loaded:
//! - the **start point** ([`Start`]): the scenario (its text) or the save file's bytes the session began from, plus
//!   the materials table and the few numbers a fresh load inherits;
//! - **every message that reached the server**, tick by tick ([`Recorder::on_tick`]): the player's input and any F5
//!   change, in the order the server handled them. Inputs are saved **only as changes**: a tick whose messages equal
//!   the tick before costs nothing (a run of them is one number), and a tick that only moved the aim stores the aim;
//! - **events** ([`RecEvent`]): the few things that change the server WITHOUT a message (landing every particle, a
//!   save, a materials reload, where driftmail goes). They happen between ticks and are replayed at the same place;
//! - **check hashes**: after every tick a 32-bit hash of the players, the pieces' poses and every material's total
//!   ([`check_hash`]). A replay compares its own after every tick, so it names the FIRST tick that differs;
//! - the **end check**: the server's full fingerprint (world + pieces) when the recording was taken.
//!
//! ```text
//!  load / load_save ──► Start ──┐
//!  every tick: messages ────────┼──► Recorder (bytes in memory) ──► Recording::to_bytes() ──► recording.rec
//!  between ticks: events ───────┤
//!  after each tick: hash ───────┘
//!  replay.rs: Start ──► a fresh session ──► the same events and messages ──► the same hashes, tick for tick
//! ```
//!
//! **Off unless switched on** (`Session::set_recorder`), so the game and every harness script run exactly as before.
//! The recorder only ever reads; it never changes what the server does.
//!
//! **Why replay starts from the session's own start, never from an end save.** Loading a save doesn't continue
//! bit-identically with the run that made it (Rapier's contact memory isn't saved; measured in step 0's
//! `sa_harness/tests/replay_probe.rs`: ships diverge within 60 ticks), but two loads of the same save do play on
//! identically. So both the original run and its replay begin with a fresh load of the same thing.
//!
//! **Format.** [`Recording::to_bytes`] writes `SA-REC` + a version + the recording as postcard (the same compact
//! format the network messages use, `sa_net::codec`). Entries are packed one after another, each with a short length
//! in front, so a long recording is one flat block of bytes in memory, not thousands of small allocations.
//! A recording only replays exactly on the same build (commit, profile, PC); the hashes show where a different
//! build drifts.

use crate::view_events::ViewEvent; // fix run 10c
use sa_net::{ClientMsg, PlayerState, codec};
use sa_server::Server;
use serde::{Deserialize, Serialize};

/// The first bytes of a recording file.
pub const REC_MAGIC: &[u8; 8] = b"SA-REC\0\0";
/// The recording format's version (goes up when the format changes; an older reader refuses a newer file).
pub const REC_VERSION: u32 = 1;

/// Where a recording begins: what the session loaded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StartPoint {
    /// A fresh world from a scenario: its name and its whole text (RON), exactly as the session had it.
    Scenario { name: String, scenario_ron: String },
    /// A loaded save: the world's name and the save file's bytes as they were read.
    Save {
        name: String,
        #[serde(with = "codec::bytes")]
        bytes: Vec<u8>,
    },
}

/// The start point plus what a fresh load inherits from the session around it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub point: StartPoint,
    /// `data/materials.ron` as the session had it (RON text): a later edit of the file can't change a replay.
    pub materials_ron: String,
    /// The previous server's feel numbers (postcard bytes of `sa_server::Tuning`): a new world keeps their network
    /// part (`Session::install_server`), so the replay's session starts with the same.
    #[serde(with = "codec::bytes")]
    pub prior_tuning: Vec<u8>,
    /// The scenario's F5 preset as it was read at the start (postcard bytes of the Tuning), if it names one. A replay
    /// reads `presets/` again and warns if the preset has changed since.
    pub preset: Option<Vec<u8>>,
    /// The server's tick right after the load (0 for a fresh scenario, the save's tick for a save).
    pub tick: u64,
}

/// Something that changed the server WITHOUT a message, between two ticks. Replayed at the same place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RecEvent {
    /// Every flying particle landed at once (`Session::land_all_particles`, the harness's `LandParticles`).
    LandParticles,
    /// A save was made (`Session::save_file`): it lands every flying particle and sends the news at once.
    Saved,
    /// `data/materials.ron` was reloaded: the new table (RON text) and, if how things move changed, the rectangle
    /// that was woken (x0, y0, x1, y1).
    MaterialsReloaded {
        ron: String,
        wake: Option<(i64, i64, i64, i64)>,
    },
    /// Driftmail was pointed at a folder (true) or at nowhere (false) (`Session::post_driftmail_to`). WHY it
    /// matters: with a folder, a piece crossing the lost-above line leaves the world; without, it stays frozen.
    Driftmail(bool),
    /// Fix run 10c: the window's view changed (zoom, free camera; `view_events.rs`). Never reaches the server: a
    /// replay hands it to the window (an agent window applies it), so window-cost reports replay at the same zoom.
    /// Appended last, so the kinds above keep their bytes and older recordings read exactly as before.
    View(ViewEvent),
}

/// One entry in the packed stream (see the file header). Appended variants only, never reordered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Entry {
    /// One tick's messages, in the order the server handled them.
    Tick(Vec<ClientMsg>),
    /// This many ticks whose messages equalled the tick before (standing still, holding a key).
    Same(u32),
    /// One tick whose only message was the tick before's input with only the aim moved (the mouse, or an aim that
    /// follows the player): the new aim.
    Aim(f64, f64),
    /// Something that happened before the next tick.
    Event(RecEvent),
}

/// What the recording found when it was taken: the server's tick and its full fingerprint (world + pieces).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndCheck {
    pub tick: u64,
    pub fingerprint: u64,
}

/// A finished recording: everything a replay needs (see the file header).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    pub start: Start,
    /// The packed entries (see [`Entry`]): a length, then the entry's postcard bytes, one after another.
    #[serde(with = "codec::bytes")]
    entries: Vec<u8>,
    /// Ticks recorded.
    pub ticks: u64,
    /// One check hash per recorded tick, 4 bytes each, low byte first.
    #[serde(with = "codec::bytes")]
    checks: Vec<u8>,
    /// The end check (None until the recording is taken).
    pub end: Option<EndCheck>,
    /// Guests were connected (M7) while recording: their joins and inputs aren't recorded, so it can't replay
    /// exactly (plan G-0026 open question 5: no replay with guests in v1; the log still works).
    pub guests: bool,
    /// The tick the recorder stopped at because it reached its length limit (`dev.recorder_max_minutes`): the
    /// replay ends there.
    pub stopped_at: Option<u64>,
    /// Which build made it (filled in by the front end; empty in tests). A replay on another build is approximate.
    pub build: String,
}

/// How the recorder behaves (the Developer settings, plan G-0026).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecorderSettings {
    /// The most ticks it records (`dev.recorder_max_minutes` × 3,600). After that, replay stops; the log carries on.
    pub max_ticks: u64,
}

impl Default for RecorderSettings {
    /// 120 minutes, the plan's default for `dev.recorder_max_minutes`.
    fn default() -> Self {
        RecorderSettings {
            max_ticks: 120 * 60 * 60,
        }
    }
}

/// The live recorder, held by the session while it's switched on.
#[derive(Clone, Debug)]
pub struct Recorder {
    rec: Recording,
    settings: RecorderSettings,
    /// The last tick's messages (for `Same` and `Aim`), and how many ticks in a row equalled them, not yet written.
    last: Option<Vec<ClientMsg>>,
    same_run: u32,
}

impl Recorder {
    /// A new, empty recording that begins at `start`.
    pub fn new(start: Start, settings: RecorderSettings) -> Recorder {
        Recorder {
            rec: Recording {
                start,
                entries: Vec::new(),
                ticks: 0,
                checks: Vec::new(),
                end: None,
                guests: false,
                stopped_at: None,
                build: String::new(),
            },
            settings,
            last: None,
            same_run: 0,
        }
    }

    /// Is it still recording (not stopped at its length limit)?
    pub fn recording(&self) -> bool {
        self.rec.stopped_at.is_none()
    }

    /// The settings it was started with.
    pub fn settings(&self) -> RecorderSettings {
        self.settings
    }

    /// One tick's messages, just before the server handles them. Stores only what changed since the tick before.
    pub fn on_tick(&mut self, msgs: &[ClientMsg]) {
        if !self.recording() {
            return;
        }
        if self.rec.ticks >= self.settings.max_ticks {
            self.rec.stopped_at = Some(self.rec.start.tick + self.rec.ticks);
            return;
        }
        self.rec.ticks += 1;
        if self.last.as_deref() == Some(msgs) {
            self.same_run += 1;
            return;
        }
        self.flush_same();
        let entry = match (self.last.as_deref(), msgs) {
            (Some([ClientMsg::Input(a, before)]), [ClientMsg::Input(b, now)])
                if a == b && only_aim_moved(before, now) =>
            {
                Entry::Aim(now.aim_x, now.aim_y)
            }
            _ => Entry::Tick(msgs.to_vec()),
        };
        self.push(&entry);
        self.last = Some(msgs.to_vec());
    }

    /// Something that changed the server without a message (see [`RecEvent`]), before the next tick.
    pub fn on_event(&mut self, e: RecEvent) {
        if !self.recording() {
            return;
        }
        self.flush_same();
        self.push(&Entry::Event(e));
    }

    /// The check hash after the tick just recorded ([`check_hash`]).
    pub fn on_check(&mut self, hash: u32) {
        if self.recording() && self.rec.checks.len() < (self.rec.ticks as usize) * 4 {
            self.rec.checks.extend_from_slice(&hash.to_le_bytes());
        }
    }

    /// Guests are connected: this recording can't replay exactly (see [`Recording::guests`]).
    pub fn note_guests(&mut self) {
        self.rec.guests = true;
    }

    /// Ticks recorded so far and the bytes they take in memory.
    pub fn size(&self) -> (u64, usize) {
        (
            self.rec.ticks,
            self.rec.entries.len() + self.rec.checks.len(),
        )
    }

    /// A finished copy of the recording so far, with `end` as its end check. Recording carries on.
    pub fn finish(&self, end: Option<EndCheck>) -> Recording {
        let mut copy = self.clone();
        copy.flush_same();
        copy.rec.end = end;
        copy.rec
    }

    /// Write out a waiting run of identical ticks.
    fn flush_same(&mut self) {
        if self.same_run > 0 {
            let n = std::mem::take(&mut self.same_run);
            self.push(&Entry::Same(n));
        }
    }

    /// Append one entry: its length (a varint), then its bytes.
    fn push(&mut self, e: &Entry) {
        let bytes = codec::to_bytes(e);
        write_varint(&mut self.rec.entries, bytes.len() as u64);
        self.rec.entries.extend_from_slice(&bytes);
    }
}

/// Did only the aim change between two inputs (every other field equal)?
fn only_aim_moved(before: &sa_net::PlayerInput, now: &sa_net::PlayerInput) -> bool {
    let same_aim = sa_net::PlayerInput {
        aim_x: before.aim_x,
        aim_y: before.aim_y,
        ..*now
    };
    same_aim == *before
}

/// Write `n` as a varint (7 bits a byte, low first; the top bit says "more follows").
fn write_varint(out: &mut Vec<u8>, mut n: u64) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Read a varint at `*pos`, moving `pos` past it. None if the bytes end first.
fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        n |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

/// One step of a replay: an event to apply, or one tick's messages.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplayItem {
    Event(RecEvent),
    Tick(Vec<ClientMsg>),
}

/// Reads a recording's entries back in order ([`Recording::cursor`]). It holds its own copy of the packed bytes, so
/// a replay can keep it beside the recording.
#[derive(Clone, Debug)]
pub struct Cursor {
    entries: Vec<u8>,
    pos: usize,
    last: Vec<ClientMsg>,
    same_left: u32,
}

impl Iterator for Cursor {
    type Item = Result<ReplayItem, String>;

    /// The next event or tick; an error if the bytes are damaged (and nothing after it: a damaged stream stops).
    fn next(&mut self) -> Option<Self::Item> {
        if self.same_left > 0 {
            self.same_left -= 1;
            return Some(Ok(ReplayItem::Tick(self.last.clone())));
        }
        if self.pos >= self.entries.len() {
            return None;
        }
        let item = self.read_entry();
        if item.is_err() {
            self.pos = self.entries.len();
        }
        Some(item)
    }
}

impl Cursor {
    /// Read the entry at the cursor and turn it into a replay item.
    fn read_entry(&mut self) -> Result<ReplayItem, String> {
        let damaged = || "the recording is damaged (an entry runs past the end)".to_string();
        let len = read_varint(&self.entries, &mut self.pos).ok_or_else(damaged)? as usize;
        let end = self
            .pos
            .checked_add(len)
            .filter(|&e| e <= self.entries.len());
        let end = end.ok_or_else(damaged)?;
        let entry: Entry = codec::from_bytes(&self.entries[self.pos..end])
            .map_err(|e| format!("the recording is damaged: {e}"))?;
        self.pos = end;
        Ok(match entry {
            Entry::Event(e) => ReplayItem::Event(e),
            Entry::Tick(msgs) => {
                self.last = msgs.clone();
                ReplayItem::Tick(msgs)
            }
            Entry::Same(n) if n > 0 => {
                self.same_left = n - 1;
                ReplayItem::Tick(self.last.clone())
            }
            Entry::Same(_) => return Err("the recording is damaged (an empty run)".into()),
            Entry::Aim(x, y) => {
                let Some(ClientMsg::Input(id, input)) = self.last.first().cloned() else {
                    return Err("the recording is damaged (an aim with no input before it)".into());
                };
                let moved = sa_net::PlayerInput {
                    aim_x: x,
                    aim_y: y,
                    ..input
                };
                self.last = vec![ClientMsg::Input(id, moved)];
                ReplayItem::Tick(self.last.clone())
            }
        })
    }
}

impl Recording {
    /// The entries in order: events and one item per tick.
    pub fn cursor(&self) -> Cursor {
        Cursor {
            entries: self.entries.clone(),
            pos: 0,
            last: Vec::new(),
            same_left: 0,
        }
    }

    /// The check hash recorded after tick number `i` (0 = the first recorded tick), if there is one.
    pub fn check(&self, i: u64) -> Option<u32> {
        let at = (i as usize).checked_mul(4)?;
        let b = self.checks.get(at..at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// How many ticks have a check hash.
    pub fn checks(&self) -> u64 {
        (self.checks.len() / 4) as u64
    }

    /// The bytes of the packed entries and of the check hashes (for size reports).
    pub fn packed_sizes(&self) -> (usize, usize) {
        (self.entries.len(), self.checks.len())
    }

    /// The whole recording as a file's bytes: magic, version, then postcard.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = REC_MAGIC.to_vec();
        out.extend_from_slice(&REC_VERSION.to_le_bytes());
        out.extend_from_slice(&codec::to_bytes(self));
        out
    }

    /// A recording file's bytes back. An error says why in a sentence (not a recording, a newer format, damaged).
    pub fn from_bytes(bytes: &[u8]) -> Result<Recording, String> {
        let head = REC_MAGIC.len();
        if bytes.len() < head + 4 || &bytes[..head] != REC_MAGIC {
            return Err("not a Stars Above recording (it doesn't start with SA-REC)".into());
        }
        let version = u32::from_le_bytes([
            bytes[head],
            bytes[head + 1],
            bytes[head + 2],
            bytes[head + 3],
        ]);
        if version != REC_VERSION {
            return Err(format!(
                "recording format {version}; this build reads format {REC_VERSION}"
            ));
        }
        codec::from_bytes(&bytes[head + 4..]).map_err(|e| format!("the recording is damaged: {e}"))
    }

    /// Write the change made to one tick's input on purpose (tests only: a "missed hook" a replay must catch).
    /// Rebuilds the entries with tick `tick`'s first message replaced by `msg`.
    #[doc(hidden)]
    pub fn with_tick_replaced(&self, tick: u64, msg: ClientMsg) -> Recording {
        let mut r = Recorder::new(
            self.start.clone(),
            RecorderSettings {
                max_ticks: u64::MAX,
            },
        );
        let mut i = 0;
        for item in self.cursor().flatten() {
            match item {
                ReplayItem::Event(e) => r.on_event(e),
                ReplayItem::Tick(mut msgs) => {
                    if i == tick && !msgs.is_empty() {
                        msgs[0] = msg.clone();
                    }
                    r.on_tick(&msgs);
                    i += 1;
                }
            }
        }
        let mut out = r.finish(self.end);
        out.checks = self.checks.clone();
        out.guests = self.guests;
        out.stopped_at = self.stopped_at;
        out.build = self.build.clone();
        out
    }
}

/// The check hash after a tick: FNV-1a over the tick, every player's whole state, every piece's id, pose and sleep,
/// and every material's total, folded to 32 bits. Cheap (no pixels): those three cover where things are and that
/// nothing was made or lost; the full fingerprint (every pixel) is taken once, at the end.
pub fn check_hash(server: &Server) -> u32 {
    let mut h = Fnv::default();
    h.u64(server.tick_count());
    let players: Vec<PlayerState> = server.players();
    h.bytes(&codec::to_bytes(&players));
    for p in server.pieces().values() {
        h.u64(p.id as u64);
        h.u64(p.pose.x.to_bits());
        h.u64(p.pose.y.to_bits());
        h.u64(p.pose.angle.to_bits());
        h.u64(p.asleep as u64);
    }
    for t in server.material_totals() {
        h.u64(t);
    }
    (h.0 ^ (h.0 >> 32)) as u32
}

/// FNV-1a, 64 bits: a simple hash that gives the same answer on every PC and every Rust version (std's hasher
/// promises neither).
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= x as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{DebugCmd, PlayerInput};

    fn start() -> Start {
        Start {
            point: StartPoint::Scenario {
                name: "default".into(),
                scenario_ron: "()".into(),
            },
            materials_ron: String::new(),
            prior_tuning: Vec::new(),
            preset: None,
            tick: 0,
        }
    }

    fn input(move_x: i8, aim: (f64, f64)) -> ClientMsg {
        ClientMsg::Input(
            0,
            PlayerInput {
                move_x,
                aim_x: aim.0,
                aim_y: aim.1,
                ..Default::default()
            },
        )
    }

    /// Ticks and events come back in exactly the order they were recorded, with runs of equal ticks and aim-only
    /// changes expanded again, through the file's bytes.
    #[test]
    fn entries_come_back_in_order_through_the_bytes() {
        let mut r = Recorder::new(start(), RecorderSettings::default());
        let mut want = Vec::new();
        let tick = |r: &mut Recorder, want: &mut Vec<ReplayItem>, msgs: Vec<ClientMsg>| {
            r.on_tick(&msgs);
            r.on_check(want.len() as u32);
            want.push(ReplayItem::Tick(msgs));
        };
        let w = &mut want;
        tick(
            &mut r,
            w,
            vec![
                input(0, (1.0, 2.0)),
                ClientMsg::Debug(DebugCmd::BreakOffAtLoad(false)),
            ],
        );
        for _ in 0..50 {
            tick(&mut r, w, vec![input(1, (1.0, 2.0))]);
        }
        tick(&mut r, w, vec![input(1, (5.5, -3.25))]); // only the aim moved
        r.on_event(RecEvent::LandParticles);
        w.push(ReplayItem::Event(RecEvent::LandParticles));
        tick(&mut r, w, vec![input(1, (5.5, -3.25))]);
        tick(&mut r, w, vec![input(-1, (5.5, -3.25))]);
        let rec = Recording::from_bytes(&r.finish(None).to_bytes()).unwrap();
        let got: Vec<ReplayItem> = rec.cursor().map(Result::unwrap).collect();
        assert_eq!(got, want);
        assert_eq!(rec.ticks, 54);
        // Each tick's made-up hash was the item count before it (the event counts too): the last tick's is 54.
        assert_eq!(
            (rec.checks(), rec.check(0), rec.check(53)),
            (54, Some(0), Some(54))
        );
    }

    /// Standing still for a minute costs a few bytes, not a minute of inputs.
    #[test]
    fn a_still_minute_is_tiny() {
        let mut r = Recorder::new(start(), RecorderSettings::default());
        for _ in 0..3600 {
            r.on_tick(&[input(0, (10.0, 10.0))]);
        }
        let (entries, _) = r.finish(None).packed_sizes();
        assert!(entries < 64, "{entries} bytes");
    }

    /// After its length limit the recorder stops (and says where); a replay then ends there.
    #[test]
    fn the_recorder_stops_at_its_limit() {
        let mut r = Recorder::new(start(), RecorderSettings { max_ticks: 10 });
        for i in 0..15 {
            r.on_tick(&[input(0, (i as f64, 0.0))]);
            r.on_check(i);
        }
        let rec = r.finish(None);
        assert_eq!(
            (rec.ticks, rec.checks(), rec.stopped_at),
            (10, 10, Some(10))
        );
        assert_eq!(rec.cursor().count(), 10);
    }

    /// Anything that isn't a recording, a newer format, or cut-off bytes is refused with a sentence, never a panic.
    #[test]
    fn bad_files_are_refused_with_a_reason() {
        assert!(
            Recording::from_bytes(b"hello")
                .unwrap_err()
                .contains("not a Stars Above")
        );
        let mut r = Recorder::new(start(), RecorderSettings::default());
        r.on_tick(&[input(1, (0.0, 0.0))]);
        let mut bytes = r.finish(None).to_bytes();
        bytes[8] = 99;
        assert!(
            Recording::from_bytes(&bytes)
                .unwrap_err()
                .contains("format 99")
        );
        let good = r.finish(None).to_bytes();
        assert!(Recording::from_bytes(&good[..good.len() - 3]).is_err());
        assert!(read_varint(&[0x80, 0x80], &mut 0).is_none());
    }

    /// Fix run 10c: the view event was appended, so the older event kinds keep exactly their bytes (a recording made
    /// before it reads exactly as before), and a view event comes back from a recording in its place between ticks.
    #[test]
    fn view_events_are_appended_and_come_back_in_order() {
        assert_eq!(codec::to_bytes(&RecEvent::LandParticles), [0]);
        assert_eq!(codec::to_bytes(&RecEvent::Saved), [1]);
        assert_eq!(codec::to_bytes(&RecEvent::Driftmail(true)), [3, 1]);
        let view = ViewEvent {
            zoom: 2.0,
            offset: 1,
            free: false,
            at: (10.0, -20.0),
        };
        assert_eq!(codec::to_bytes(&RecEvent::View(view))[0], 4);
        let mut r = Recorder::new(start(), RecorderSettings::default());
        r.on_event(RecEvent::View(view));
        r.on_tick(&[input(0, (0.0, 0.0))]);
        r.on_tick(&[input(0, (0.0, 0.0))]);
        r.on_event(RecEvent::View(ViewEvent { zoom: 4.0, ..view }));
        r.on_tick(&[input(0, (0.0, 0.0))]);
        let rec = Recording::from_bytes(&r.finish(None).to_bytes()).unwrap();
        let got: Vec<ReplayItem> = rec.cursor().map(Result::unwrap).collect();
        let tick = ReplayItem::Tick(vec![input(0, (0.0, 0.0))]);
        assert_eq!(
            got,
            [
                ReplayItem::Event(RecEvent::View(view)),
                tick.clone(),
                tick.clone(),
                ReplayItem::Event(RecEvent::View(ViewEvent { zoom: 4.0, ..view })),
                tick
            ]
        );
        assert_eq!(rec.ticks, 3);
    }
}
