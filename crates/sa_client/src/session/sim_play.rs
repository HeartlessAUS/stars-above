//! # The session's side of the simulation thread (plan G-0037)
//!
//! `sim_thread.rs` is the thread itself; this file is how a [`Session`] uses it.
//!
//! **When the thread runs** ([`Session::set_sim_thread`]): the window's setting `sim.own_thread` is on, and this
//! session plays alone (not hosting, not a guest). The harness never switches it on, so every test script runs the
//! server on its own thread exactly as before ("plain mode"). Hosting brings the server home (the network ends live on
//! the window thread); stopping hosting lets the thread start again.
//!
//! **One tick behind.** The window asks for ticks on the same clock as before (`Session::update`), but draws from the
//! tick BEFORE the newest one it asked for. WHY: drawing blends the last two ticks by how far the clock has got
//! towards the next one. If the newest tick were drawn the moment it arrived (in the middle of some frame), the blend
//! would jump back and forth. One tick behind, the blend is exactly today's, just ~17 ms later; the newest tick has a
//! whole tick's time to finish on the other thread.
//!
//! ```text
//!  frame: clock due? ─► send tick N (input, F5 changes) ─► apply finished ticks up to N-1 ─► draw N-2..N-1 blended
//!  save / load / host / replay event ─► bring_server_home: wait for every tick, apply them all, server comes back
//!  (the next update starts the thread again with it)
//! ```
//!
//! **Never waits in a normal frame.** Only explicit things wait: a save, a load, hosting, a replay's events, the
//! harness's and debug views' big reads (`Session::read`), and the end of an agent run ([`Session::finish_ticks`]).
//! If ticks take longer than real time, at most `sim.max_queued_ticks` wait unapplied; beyond that the clock's time
//! piles up to the old 0.25 s limit and the game runs slower, as it did before (and the gameplay log says so).

use super::sim_thread::{ServerRead, SimThread, TickDone};
use super::{ME, Session, log_notes, recording};
use sa_net::{ClientMsg, PlayerInput};
use sa_server::{Server, TICK_DT};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The window's `sim.*` settings for the simulation thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimThreadOptions {
    /// `sim.own_thread`: tick on a thread of its own (alone only).
    pub on: bool,
    /// `sim.max_queued_ticks`: the most ticks asked for and not yet drawn.
    pub max_queued: usize,
}

impl Default for SimThreadOptions {
    /// Off (plain mode): what the harness and every test use.
    fn default() -> SimThreadOptions {
        SimThreadOptions {
            on: false,
            max_queued: 4,
        }
    }
}

/// What the simulation thread did since the window last asked ([`Session::take_sim_thread_stats`]): for F3, the
/// gameplay log's "fell behind" note, the speed log and bug reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimThreadStats {
    /// The thread is running now.
    pub on: bool,
    /// Ticks applied to our copy.
    pub ticks: u64,
    /// The last applied tick's time on the simulation thread, and the slowest since last asked (µs).
    pub last_tick_us: u64,
    pub max_tick_us: u64,
    /// Making the window's copy of the server's numbers after the last tick (µs): the thread's own cost.
    pub last_view_us: u64,
    /// Ticks asked for and not drawn yet (1 is normal: we draw one tick behind), and the most since last asked.
    pub behind: u64,
    pub most_behind: u64,
    /// Times a due tick had to wait because `sim.max_queued_ticks` were already waiting (the world fell behind).
    pub held_back: u64,
}

/// The session's simulation-thread state (see the file header). All empty in plain mode.
#[derive(Default)]
pub(super) struct SimSide {
    /// The thread, while it runs (then the session's `server` is None: the thread owns it).
    thread: Option<Box<SimThread>>,
    /// The server's numbers after the last tick applied to our copy (thread mode only).
    pub(super) view: Option<Box<super::sim_thread::ServerView>>,
    /// Finished ticks not applied yet (oldest first).
    ready: VecDeque<TickDone>,
    /// The server's tick count once every tick sent so far has run.
    sent: u64,
    opts: SimThreadOptions,
    stats: SimThreadStats,
    /// Check hashes of the ticks applied since the last [`Session::take_applied_checks`] (tick, hash): a replay in
    /// thread mode compares them, since it can't read the server right after each tick.
    applied_checks: Vec<(u64, u32)>,
    /// Collider debug drawing in thread mode: the physics terrain's solid blocks, asked for one region at a time and
    /// kept until the next tick (see [`Session::physics_solid_block`]).
    solid: RefCell<SolidCache>,
}

/// See [`SimSide::solid`]: the tick the regions are from, and each region's solid blocks.
#[derive(Default)]
struct SolidCache {
    tick: u64,
    regions: BTreeMap<(i64, i64), BTreeSet<(i64, i64)>>,
}

/// The side (blocks) of one region the collider drawing asks for at once.
const SOLID_REGION: i64 = 128;

/// The most applied check hashes kept for a replay (it takes them after every tick; this only guards a forgetful
/// caller).
const KEEP_CHECKS: usize = 1024;

impl Session {
    /// Use the simulation thread or not (the window's `sim.*` settings; see the file header). Switching it off brings
    /// the server home at once; switching it on starts the thread at the next update (only when playing alone).
    pub fn set_sim_thread(&mut self, opts: SimThreadOptions) {
        self.sim.opts = opts;
        if !opts.on {
            self.bring_server_home();
        }
    }

    /// Is the world ticking on the simulation thread right now?
    pub fn sim_thread_on(&self) -> bool {
        self.sim.thread.is_some()
    }

    /// The simulation thread's numbers since the last call (the window asks once a second), then starts counting
    /// again. `on`, `last_*` and `behind` describe now.
    pub fn take_sim_thread_stats(&mut self) -> SimThreadStats {
        let now = self.sim_thread_stats();
        let s = &mut self.sim.stats;
        s.ticks = 0;
        s.max_tick_us = 0;
        s.most_behind = s.behind;
        s.held_back = 0;
        now
    }

    /// The simulation thread's numbers (see [`SimThreadStats`]) without resetting them.
    pub fn sim_thread_stats(&self) -> SimThreadStats {
        SimThreadStats {
            on: self.sim_thread_on(),
            ..self.sim.stats
        }
    }

    /// F3's and the bug report's line about the simulation thread, e.g. "Sim thread: on | tick 8.1 ms (slowest 10.9,
    /// view 0.2) | 1 behind (most 2) | held back 0".
    pub fn sim_thread_line(&self) -> String {
        let s = self.sim_thread_stats();
        if !s.on {
            let why = if !self.sim.opts.on {
                "off (sim.own_thread): ticks run in the window's frames"
            } else if self.guest.is_some() {
                "not used by a guest (the host ticks)"
            } else if self.host.is_some() {
                "off while hosting (ticks run in the window's frames)"
            } else {
                "starting"
            };
            return format!("Sim thread: {why}");
        }
        let ms = |us: u64| us as f64 / 1000.0;
        format!(
            "Sim thread: on | tick {:.1} ms (slowest {:.1}, view {:.2}) | {} behind (most {}) | held back {}",
            ms(s.last_tick_us),
            ms(s.max_tick_us),
            ms(s.last_view_us),
            s.behind,
            s.most_behind,
            s.held_back
        )
    }

    /// Is there a server here or on the simulation thread (Solo or Host)? False for a guest.
    pub(super) fn has_server(&self) -> bool {
        self.server.is_some() || self.sim.thread.is_some()
    }

    /// Start the simulation thread if it's wanted and allowed now (see the file header). True if it runs.
    pub(super) fn sim_running(&mut self) -> bool {
        if self.sim.thread.is_some() {
            return true;
        }
        if !self.sim.opts.on || self.host.is_some() || self.guest.is_some() {
            return false;
        }
        let Some(server) = self.server.take() else {
            return false;
        };
        let (thread, view) = SimThread::start(server);
        self.sim.sent = view.tick_count();
        self.sim.view = Some(view);
        self.sim.thread = Some(Box::new(thread));
        self.sim.ready.clear();
        self.sim.applied_checks.clear();
        true
    }

    /// Thread mode's part of [`Session::update`]: send every due tick (up to `sim.max_queued_ticks` waiting), then
    /// apply the finished ones, one tick behind. Returns the ticks applied.
    pub(super) fn update_threaded(
        &mut self,
        input: PlayerInput,
        watch: &mut super::TickWatch,
    ) -> u32 {
        let most = self.sim.opts.max_queued.max(1);
        while self.left_over >= TICK_DT {
            if self.unapplied() >= most {
                self.sim.stats.held_back += 1;
                break; // the time waits in `left_over` (capped at 0.25 s, as before)
            }
            self.left_over -= TICK_DT;
            let this_tick = self.latched;
            self.latched = PlayerInput {
                jump: input.jump,
                dig: input.dig,
                place: input.place,
                ..input
            };
            self.send_live_tick(this_tick);
        }
        self.apply_finished(watch, false)
    }

    /// Thread mode's [`Session::step`]: send one tick with `input`, apply what has finished (one behind). It waits only
    /// when `sim.max_queued_ticks` are already waiting (a script stepping faster than the world can tick).
    pub(super) fn step_threaded(&mut self, input: PlayerInput) {
        self.wait_for_room();
        self.send_live_tick(input);
        self.apply_finished(&mut None, false);
        self.prev = self.now; // no blending between ticks when stepping by hand
    }

    /// Thread mode's [`Session::replay_tick`]: send one recorded tick, apply what has finished (one behind).
    pub(super) fn replay_tick_threaded(&mut self, msgs: Vec<ClientMsg>) {
        self.wait_for_room();
        self.send_tick(msgs);
        self.apply_finished(&mut None, false);
        self.prev = self.now;
    }

    /// Stepping by hand (an agent window): wait until fewer than `sim.max_queued_ticks` ticks are unapplied, so a
    /// script can't pile up ticks without end.
    fn wait_for_room(&mut self) {
        let most = self.sim.opts.max_queued.max(1);
        while self.unapplied() >= most {
            let Some(t) = self.sim.thread.as_mut() else {
                return;
            };
            if let Some(d) = t.wait_one() {
                self.sim.ready.push_back(d);
            }
            self.apply_finished(&mut None, false);
            if self.sim.ready.len() >= most {
                return; // can't happen (only the newest is kept back); never loop for ever
            }
        }
    }

    /// Apply the finished ticks that have arrived (one behind), without asking for a new one. An agent window calls
    /// this every frame, so a slow tick shows as soon as it's ready.
    pub fn sim_catch_up(&mut self) {
        self.apply_finished(&mut None, false);
    }

    /// Wait for every tick asked for and apply them all, so our copy is exactly the server's (the end of an agent run
    /// or a replay; tests). The thread keeps running. Plain mode: nothing to do.
    pub fn finish_ticks(&mut self) {
        let Some(t) = self.sim.thread.as_mut() else {
            return;
        };
        let rest = t.wait_all();
        self.sim.ready.extend(rest);
        self.apply_finished(&mut None, true);
    }

    /// The check hashes of the ticks applied since the last call, (tick, hash), oldest first: thread mode only (a
    /// replay compares them with the recording; plain mode reads the server after each tick instead).
    pub fn take_applied_checks(&mut self) -> Vec<(u64, u32)> {
        std::mem::take(&mut self.sim.applied_checks)
    }

    /// The server is needed on this thread (a save, a load, hosting, a replay's event, a materials reload): wait for
    /// every tick asked for, apply them all, and take the server back. The next update starts the thread again.
    /// Plain mode: nothing to do.
    pub(super) fn bring_server_home(&mut self) {
        let Some(mut t) = self.sim.thread.take() else {
            return;
        };
        let rest = t.wait_all();
        self.sim.ready.extend(rest);
        let server = t.bring_home();
        // Applied while `view` is still each tick's own, exactly as `update_threaded` would have.
        while let Some(d) = self.sim.ready.pop_front() {
            self.apply_tick(d, &mut None);
        }
        self.server = Some(server);
        self.sim.view = None;
        self.sim.stats.behind = 0;
        self.sim.solid.borrow_mut().regions.clear();
    }

    /// A new server is about to replace this one (a load): stop the thread and forget its unapplied ticks (they
    /// belong to the world being left).
    pub(super) fn drop_sim(&mut self) {
        self.sim.thread = None; // joins the thread; the old server is dropped there
        self.sim.view = None;
        self.sim.ready.clear();
        self.sim.applied_checks.clear();
        self.sim.stats.behind = 0;
        self.sim.solid.borrow_mut().regions.clear();
    }

    /// Ask the server for something too big to copy every tick (fingerprints, full scans, waits; harness and debug
    /// views). Plain mode reads it at once; thread mode waits for the tick that's running (never in a normal frame).
    /// None for a guest.
    pub(super) fn read<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Server) -> R + Send + 'static,
    ) -> Option<R> {
        if let Some(s) = self.server.as_deref() {
            return Some(f(s));
        }
        self.sim.thread.as_ref().map(|t| t.ask(f))
    }

    /// Thread mode's collider drawing: is block (bx, by) solid in the physics terrain? Asks for the whole region round
    /// it once per tick (a debug view: it waits for the running tick, only while the collider drawing is on).
    pub(super) fn sim_solid_block(&self, bx: i64, by: i64) -> bool {
        let Some(t) = self.sim.thread.as_ref() else {
            return false;
        };
        let tick = self.tick_count();
        let key = (bx.div_euclid(SOLID_REGION), by.div_euclid(SOLID_REGION));
        let mut cache = self.sim.solid.borrow_mut();
        if cache.tick != tick {
            cache.tick = tick;
            cache.regions.clear();
        }
        let blocks = cache.regions.entry(key).or_insert_with(|| {
            let (x0, y0) = (key.0 * SOLID_REGION, key.1 * SOLID_REGION);
            t.ask(move |s| {
                (y0..y0 + SOLID_REGION)
                    .flat_map(|y| (x0..x0 + SOLID_REGION).map(move |x| (x, y)))
                    .filter(|&(x, y)| s.physics_solid_block(x, y))
                    .collect()
            })
        });
        blocks.contains(&(bx, by))
    }

    /// Ticks asked for and not applied to our copy yet.
    fn unapplied(&self) -> usize {
        self.sim.thread.as_ref().map_or(0, |t| t.in_flight()) + self.sim.ready.len()
    }

    /// One live tick: our input joins whatever is waiting for the server (F5 changes, presets), in the same order as
    /// plain mode's `run_tick`, the recorder and the gameplay log see them, and the thread gets them.
    fn send_live_tick(&mut self, input: PlayerInput) {
        self.link.send_to_server(ClientMsg::Input(ME, input));
        let msgs = self.link.drain_for_server();
        recording::on_tick(&mut self.recorder, &msgs); // report key: off (None) unless switched on
        log_notes::from_msgs(&mut self.log_notes, self.sim.sent, &msgs); // report key run 2: F5 changes
        (self.place_watch).note(&mut self.log_notes, self.sim.sent, &msgs); // fix run 10b (E-0061)
        self.send_tick(msgs);
    }

    /// Hand one tick's messages to the thread.
    fn send_tick(&mut self, msgs: Vec<ClientMsg>) {
        if let Some(t) = self.sim.thread.as_mut() {
            t.send_tick(msgs);
            self.sim.sent += 1;
        }
    }

    /// Apply finished ticks in order: all of them (`all`), or all but the newest one asked for (one behind: see the
    /// file header). `watch` looks at the session after each (report key run 2). Returns how many were applied.
    fn apply_finished(&mut self, watch: &mut super::TickWatch, all: bool) -> u32 {
        if let Some(t) = self.sim.thread.as_mut() {
            let arrived = t.finished();
            self.sim.ready.extend(arrived);
        }
        let mut applied = 0;
        while let Some(d) = self.sim.ready.front() {
            let newest = d.view.tick_count() >= self.sim.sent;
            if newest && !all {
                break;
            }
            let Some(d) = self.sim.ready.pop_front() else {
                break;
            };
            self.apply_tick(d, watch);
            applied += 1;
        }
        let behind = self.sim.sent.saturating_sub(self.tick_count());
        let st = &mut self.sim.stats;
        st.behind = behind;
        st.most_behind = st.most_behind.max(behind);
        applied
    }

    /// Apply one finished tick to our copy, exactly as plain mode does after a tick: the other players' blends move
    /// on, the recorder gets the check hash, our copy takes in the server's messages, and `watch` looks.
    fn apply_tick(&mut self, d: TickDone, watch: &mut super::TickWatch) {
        self.others.tick();
        let check = d.view.check_hash();
        let tick = d.view.tick_count();
        self.sim.view = Some(d.view); // the numbers that go with this tick (read while applying it)
        if let Some(r) = self.recorder.as_mut() {
            r.on_check(check); // as `recording::after_tick` (no guests here: hosting runs in plain mode)
        }
        if self.sim.applied_checks.len() < KEEP_CHECKS {
            self.sim.applied_checks.push((tick, check));
        }
        let st = &mut self.sim.stats;
        st.ticks += 1;
        st.last_tick_us = d.tick_us;
        st.max_tick_us = st.max_tick_us.max(d.tick_us);
        st.last_view_us = d.view_us;
        for m in d.msgs {
            self.receive(m);
        }
        if let Some(w) = watch.as_mut() {
            w(self, d.tick_us);
        }
    }
}

#[cfg(test)]
mod tests {
    //! The simulation thread's promise: the same world as plain mode, tick for tick (G-0037 "Done when").
    use super::*;
    use std::path::PathBuf;

    fn start(scenario: &str) -> Session {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (s, problem) = Session::start(dir, scenario);
        assert!(problem.is_none(), "{scenario}: {problem:?}");
        s
    }

    /// A session with the thread on. WHY so many ticks may wait: a test runs its frames as fast as it can, far faster
    /// than real time, so a real-time limit would hold ticks back and the two modes' clocks would part.
    fn threaded(scenario: &str) -> Session {
        let mut s = start(scenario);
        s.set_sim_thread(SimThreadOptions {
            on: true,
            max_queued: 100_000,
        });
        s
    }

    /// Tick `t`'s input: walk, jump now and then, and dig and place under the feet (so the world changes).
    fn input_for(t: u64, s: &Session) -> PlayerInput {
        let me = s.me();
        let feet = (me.x + 5.0, me.y + sa_server::PLAYER_H as f64 + 3.0);
        PlayerInput {
            move_x: if (t / 40).is_multiple_of(2) { 1 } else { -1 },
            jump: t % 50 == 10,
            dig: (60..90).contains(&(t % 120)),
            place: (100..105).contains(&(t % 120)),
            place_material: sa_world::Material::Sand as u8,
            aim_x: feet.0,
            aim_y: feet.1,
            ..Default::default()
        }
    }

    /// Everything both modes must agree on, as text (no timings: those differ from run to run).
    fn digest(s: &Session) -> String {
        let roomed = s.bodies_with_rooms(); // plan G-0045: every roomed body's water (slice 1: the ships)
        let rooms: Vec<Vec<u32>> = roomed.iter().map(|&id| s.room_water(id)).collect();
        let floats: Vec<_> = (s.server_pieces().keys())
            .map(|&id| s.float_info(id))
            .collect();
        let poses: Vec<_> = (s.pieces.values())
            .map(|p| (p.id, p.pose, p.version))
            .collect();
        format!(
            "tick {} | me {:?} | players {:?} | ships {:?} | crates {:?} | loose {:?} | totals {:?} | {:?} | water \
             {} | rooms {rooms:?} | floats {floats:?} | flown {:?} | laps {:?} | particles {} | outlines {:?} | sky \
             {} {} {} | riding {:?} | view {:?} | our pieces {poses:?} | world {:x} | check {:?}",
            s.tick_count(),
            s.me(),
            s.all_players(),
            s.server_ships(),
            s.server_crates(),
            s.loose_pieces(),
            s.material_totals(),
            s.conservation(),
            s.water_balance(),
            s.flown_ship(),
            s.server_laps(),
            s.server_particles(),
            s.piece_outlines(),
            s.sky_chunks_stored(),
            s.orbiting_pieces(),
            s.support_band_rows(),
            s.riding(ME),
            s.player_view(),
            s.world.fingerprint(),
            s.check_hash(),
        )
    }

    /// Play `ticks` ticks of `scenario` in plain mode and with the thread, stepping by hand (as the agent window
    /// does), and compare every tick's check hash and, at the end, everything in [`digest`] and both fingerprints.
    fn same_world_stepping(scenario: &str, ticks: u64) {
        let mut plain = start(scenario);
        let mut thread = threaded(scenario);
        let mut plain_checks = Vec::new();
        for t in 0..ticks {
            let input = input_for(t, &plain);
            plain.step(input);
            plain_checks.push((plain.tick_count(), plain.check_hash().unwrap()));
            thread.step(input);
            assert!(thread.sim_thread_on(), "{scenario}: the thread runs");
        }
        thread.finish_ticks();
        let thread_checks = thread.take_applied_checks();
        assert_eq!(
            thread_checks, plain_checks,
            "{scenario}: every tick's check hash"
        );
        assert_eq!(digest(&thread), digest(&plain), "{scenario}: the end");
        assert_eq!(
            thread.server_full_fingerprint(),
            plain.server_full_fingerprint(),
            "{scenario}: the server's fingerprint"
        );
        assert_eq!(
            thread.server_fingerprint(),
            thread.world.fingerprint(),
            "our copy is the server's"
        );
    }

    #[test]
    fn stepping_with_the_thread_gives_the_same_world_default() {
        same_world_stepping("default", 240);
    }

    #[test]
    fn stepping_with_the_thread_gives_the_same_world_float_boat() {
        same_world_stepping("float-boat", 180);
    }

    #[test]
    fn stepping_with_the_thread_gives_the_same_world_crumbs_heap() {
        same_world_stepping("crumbs-heap", 150);
    }

    /// The game's own path: `update` on the clock (frames of 1/144 s and a few slow ones), with an F5 change on the
    /// way. The thread draws one tick behind, and lands exactly where plain mode does.
    #[test]
    fn updating_on_the_clock_with_the_thread_gives_the_same_world() {
        let mut plain = start("default");
        let mut thread = threaded("default");
        let mut watched = Vec::new();
        for f in 0..400u64 {
            let dt = if f % 37 == 0 { 0.03 } else { 1.0 / 144.0 };
            if f == 100 {
                plain.debug(sa_net::DebugCmd::Gravity(0.5));
                thread.debug(sa_net::DebugCmd::Gravity(0.5));
            }
            let input = input_for(f / 3, &plain);
            plain.update(dt, input);
            thread.update_watched(dt, input, &mut |s, _| watched.push(s.tick_count()));
        }
        thread.finish_ticks();
        assert_eq!(thread.tick_count(), plain.tick_count());
        assert_eq!(digest(&thread), digest(&plain));
        assert_eq!(
            thread.tuning().planet_g,
            0.5,
            "the F5 change reached the thread's server"
        );
        let first = watched[0];
        assert_eq!(
            watched,
            (first..first + watched.len() as u64).collect::<Vec<_>>(),
            "the watch saw every tick but the last few (applied by finish_ticks), in order"
        );
        let notes = thread.take_log_notes();
        assert!(
            notes.iter().any(|n| n.1.contains("Gravity(0.5)")),
            "{notes:?}"
        );
    }

    /// Saving, loading another scenario and switching the setting off all bring the server home and carry on.
    #[test]
    fn saves_loads_and_switching_off_work_with_the_thread() {
        let mut s = threaded("default");
        for _ in 0..30 {
            s.update(1.0 / 60.0, PlayerInput::default());
        }
        assert!(s.sim_thread_on());
        let file = s.save_file(&Default::default()).expect("a save");
        assert!(!s.sim_thread_on(), "the save brought the server home");
        assert_eq!(
            s.server_fingerprint(),
            s.world.fingerprint(),
            "and our copy is exact"
        );
        assert_eq!(file.world.scenario_name, "default");
        s.update(1.0 / 60.0, PlayerInput::default());
        assert!(s.sim_thread_on(), "the next update starts the thread again");
        assert!(s.load_named("float-boat").is_ok());
        for _ in 0..30 {
            s.update(1.0 / 60.0, PlayerInput::default());
        }
        assert!(s.sim_thread_on());
        assert!(
            !s.server_ships().is_empty(),
            "the boat, read from the thread's view"
        );
        s.set_sim_thread(SimThreadOptions::default());
        assert!(!s.sim_thread_on());
        assert_eq!(s.server_fingerprint(), s.world.fingerprint());
    }

    /// A crash on the simulation thread stops the window with a message instead of leaving it waiting for ever.
    #[test]
    fn a_crash_on_the_thread_stops_the_window_instead_of_hanging() {
        let mut s = threaded("default");
        s.update(1.0 / 30.0, PlayerInput::default());
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.read(|_| -> u32 { panic!("a test crash on the simulation thread") })
        }));
        assert!(crashed.is_err(), "the window side panics too");
        drop(s); // and dropping the session doesn't hang on the dead thread
    }

    /// The thread mode's numbers and line for F3 and reports.
    #[test]
    fn the_sim_thread_line_says_what_it_does() {
        let mut s = start("default");
        assert!(s.sim_thread_line().contains("off (sim.own_thread)"));
        s.set_sim_thread(SimThreadOptions {
            on: true,
            max_queued: 4,
        });
        for _ in 0..20 {
            s.update(1.0 / 60.0, PlayerInput::default());
        }
        s.finish_ticks(); // a test's frames are far quicker than ticks: let the four allowed ones land
        let st = s.take_sim_thread_stats();
        assert!(st.on && st.ticks == 4 && st.held_back > 0, "{st:?}");
        assert!(s.sim_thread_line().starts_with("Sim thread: on | tick"));
        assert_eq!(s.take_sim_thread_stats().ticks, 0, "counting starts again");
    }
}
