//! # Ship pictures turned off the window's thread (fix run 10c, issues E-0048 / E-0055)
//!
//! **What it's for.** With the RotSprite look (`look.rotation` = rotsprite), a bobbing or flooding boat needs a new
//! turned picture on almost every tick. Fix run 10b (`turn_fast.rs`) made each turn faster with exactly the same
//! pixels, but the harbour boat's turns still took 4-14 ms on a busy PC, and the window waited for each one: a whole
//! 144 Hz refresh lost now and then. This file moves the turn onto one helper thread (the **turn worker**), so the
//! window never waits for it:
//!
//! ```text
//!   window frame N:   picture for (piece, angle step, version) missing
//!                     ├─► TurnWorker::submit(job)   (the job holds shared copies of the source pictures)
//!                     └─► draw the piece's newest picture that IS ready (at the piece's current place and angle)
//!   worker thread:    turn(job) ─► the same RotSprite as before (turn_fast.rs, `graphics.turn_threads` threads)
//!   window frame N+1: TurnWorker::poll() ─► the finished picture goes into the cache and is drawn from now on
//! ```
//!
//! **Same pictures.** [`turn`] is the ONE function both ways use: the old wait (`graphics.turn_async` off) calls it
//! on the window's thread, the worker calls it on its own; so a picture is pixel for pixel the same either way, only
//! WHEN it shows can differ (at most a frame or two late). The tests below check both ways give identical pictures.
//!
//! **One job per piece at a time.** A boat that wants a new angle every tick while its last turn is still running
//! would otherwise queue turns it will never show. Each piece (its `group`) has at most one job running and one
//! waiting; a newer wish replaces the waiting one. So the worker always works on the newest picture wanted.
//!
//! **A new world** ([`TurnWorker::next_epoch`]): pictures still turning for the old world come back marked with the
//! old epoch and are thrown away (piece ids start again in every world, so they'd be drawn on the wrong piece).

use super::Turn;
use super::pixel_turn::{self, Sprite};
use super::turn_fast;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Instant;

/// One picture to turn: which cache entry it's for (`key`), which piece (`group`: one job per piece at a time), the
/// source picture and (RotSprite) its 8× copy if already made, the style, the angle and how many threads share it.
#[derive(Clone, Debug)]
pub struct TurnJob<K> {
    pub key: K,
    pub group: u32,
    pub source: Arc<Sprite>,
    pub big: Option<Arc<Sprite>>,
    pub style: Turn,
    pub angle: f64,
    pub threads: usize,
}

/// A turned picture: its job's key and piece, the picture, the 8× copy if this job made it (so the cache keeps it
/// for the next angle), how long the turn took (µs) and the epoch it was asked for in.
#[derive(Clone, Debug)]
pub struct TurnDone<K> {
    pub key: K,
    pub group: u32,
    pub sprite: Sprite,
    pub made_big: Option<Arc<Sprite>>,
    pub us: u64,
    pub epoch: u64,
}

/// Turn `job`'s source picture: RotSprite (making the 8× copy first if the job has none) or nearest-pixel. The
/// window's own thread and the worker both call exactly this (see the file header). `epoch` is copied into the
/// result.
pub fn turn<K: Clone>(job: &TurnJob<K>, epoch: u64) -> TurnDone<K> {
    let started = Instant::now();
    let threads = job.threads.max(1);
    let (sprite, made_big) = match job.style {
        Turn::RotSprite => {
            let (big, made) = match &job.big {
                Some(b) => (b.clone(), None),
                None => {
                    let b = Arc::new(turn_fast::upscale8(&job.source, threads));
                    (b.clone(), Some(b))
                }
            };
            let s =
                turn_fast::rotsprite_from_big(&big, job.source.w, job.source.h, job.angle, threads);
            (s, made)
        }
        _ => (pixel_turn::rotate_nearest(&job.source, job.angle), None),
    };
    TurnDone {
        key: job.key.clone(),
        group: job.group,
        sprite,
        made_big,
        us: started.elapsed().as_micros() as u64,
        epoch,
    }
}

/// The turn worker: one helper thread, started the first time a job comes (see the file header).
pub struct TurnWorker<K> {
    to_worker: Option<Sender<(TurnJob<K>, u64)>>,
    from_worker: Option<Receiver<TurnDone<K>>>,
    /// Per piece: the key of the job running now, and the newest job waiting behind it.
    running: HashMap<u32, K>,
    waiting: HashMap<u32, TurnJob<K>>,
    /// Goes up at every new world; results from an older epoch are dropped.
    epoch: u64,
    /// The worker stopped (its thread is gone): every later turn happens on the window's thread.
    broken: bool,
}

impl<K> Default for TurnWorker<K> {
    fn default() -> Self {
        TurnWorker {
            to_worker: None,
            from_worker: None,
            running: HashMap::new(),
            waiting: HashMap::new(),
            epoch: 0,
            broken: false,
        }
    }
}

impl<K: Clone + PartialEq + Send + 'static> TurnWorker<K> {
    /// Ask for `job`'s picture. Returns false if the worker can't take it (its thread is gone): then the caller turns
    /// it itself. A job whose key is already running or waiting for its piece is not asked for twice.
    pub fn submit(&mut self, job: TurnJob<K>) -> bool {
        if self.broken {
            return false;
        }
        if self.running.get(&job.group) == Some(&job.key) {
            return true;
        }
        if self.running.contains_key(&job.group) {
            self.waiting.insert(job.group, job); // replaces an older wish for the same piece
            return true;
        }
        self.send(job)
    }

    /// Send a job to the thread (starting it the first time).
    fn send(&mut self, job: TurnJob<K>) -> bool {
        let tx = self.to_worker.get_or_insert_with(|| {
            let (tx, rx) = channel::<(TurnJob<K>, u64)>();
            let (done_tx, done_rx) = channel();
            std::thread::Builder::new()
                .name("ship picture turns".into())
                .spawn(move || {
                    while let Ok((job, epoch)) = rx.recv() {
                        if done_tx.send(turn(&job, epoch)).is_err() {
                            break; // the window is gone
                        }
                    }
                })
                .expect("start the picture-turning thread");
            self.from_worker = Some(done_rx);
            tx
        });
        let group = job.group;
        let key = job.key.clone();
        if tx.send((job, self.epoch)).is_err() {
            self.broken = true;
            return false;
        }
        self.running.insert(group, key);
        true
    }

    /// The pictures finished since the last call (only this epoch's), and the next waiting job of each finished
    /// piece sent off. Never waits.
    pub fn poll(&mut self) -> Vec<TurnDone<K>> {
        let mut out = Vec::new();
        while let Some(rx) = self.from_worker.as_ref() {
            match rx.try_recv() {
                Ok(done) => {
                    self.running.remove(&done.group);
                    if let Some(next) = self.waiting.remove(&done.group) {
                        self.send(next);
                    }
                    if done.epoch == self.epoch {
                        out.push(done);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.broken = true; // a turn panicked: from now on the window turns pictures itself
                    self.running.clear();
                    self.waiting.clear();
                    break;
                }
            }
        }
        out
    }

    /// A new world: what is still turning for the old one is thrown away when it comes back.
    pub fn next_epoch(&mut self) {
        self.epoch += 1;
        self.waiting.clear();
    }

    /// The epoch new jobs are asked for in (the window's own turns use it too).
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Is piece `group`'s picture still turning (or waiting to)?
    pub fn busy(&self, group: u32) -> bool {
        self.running.contains_key(&group) || self.waiting.contains_key(&group)
    }

    /// Tests and agent checks: wait (up to `limit`) until nothing is running, collecting what finishes.
    pub fn wait_all(&mut self, limit: std::time::Duration) -> Vec<TurnDone<K>> {
        let until = Instant::now() + limit;
        let mut out = self.poll();
        while (!self.running.is_empty() || !self.waiting.is_empty()) && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_micros(200));
            out.extend(self.poll());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A small grainy test picture (same every run).
    fn grainy(w: usize, h: usize, seed: u64) -> Sprite {
        let mut s = seed | 1;
        let mut out = Sprite::new(w, h);
        for p in out.px.iter_mut() {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            *p = match s % 4 {
                0 => pixel_turn::CLEAR,
                1 => [100, 70, 50, 255],
                2 => [40, 90, 200, 200],
                _ => [200, 180, 60, 255],
            };
        }
        out
    }

    fn job(key: u32, group: u32, src: &Arc<Sprite>, angle: f64, style: Turn) -> TurnJob<u32> {
        TurnJob {
            key,
            group,
            source: src.clone(),
            big: None,
            style,
            angle,
            threads: 2,
        }
    }

    /// The switch on and off give exactly the same pictures: every angle turned on the worker equals the same job
    /// turned on this thread (and the plain reference version), for both pixel styles.
    #[test]
    fn worker_pictures_equal_the_window_threads_exactly() {
        let src = Arc::new(grainy(23, 11, 5));
        let mut w: TurnWorker<u32> = TurnWorker::default();
        for style in [Turn::RotSprite, Turn::PixelLocked] {
            for step in 0..24u32 {
                let angle = step as f64 * std::f64::consts::TAU / 24.0;
                let j = job(step, step, &src, angle, style); // one piece per step: all run
                let here = turn(&j, 0).sprite;
                assert!(w.submit(j));
                let done = w.wait_all(Duration::from_secs(20));
                assert_eq!(done.len(), 1, "{style:?} step {step}");
                assert_eq!(done[0].sprite, here, "{style:?} step {step}");
                if style == Turn::RotSprite {
                    assert_eq!(here, pixel_turn::rotsprite(&src, angle), "step {step}");
                }
            }
        }
    }

    /// A piece that wants a new picture while one is turning keeps only the newest wish: at most one running and one
    /// waiting, and the last one asked for is the last one made.
    #[test]
    fn only_the_newest_wish_per_piece_waits() {
        let src = Arc::new(grainy(40, 30, 9));
        let mut w: TurnWorker<u32> = TurnWorker::default();
        for k in 0..10 {
            assert!(w.submit(job(k, 7, &src, k as f64 * 0.1, Turn::RotSprite)));
        }
        assert!(w.busy(7));
        let done = w.wait_all(Duration::from_secs(20));
        assert!(done.len() <= 2, "{} made", done.len());
        assert_eq!(done.last().map(|d| d.key), Some(9));
        assert!(!w.busy(7));
    }

    /// Pictures asked for before a new world are thrown away when they come back.
    #[test]
    fn a_new_world_drops_old_pictures() {
        let src = Arc::new(grainy(30, 20, 3));
        let mut w: TurnWorker<u32> = TurnWorker::default();
        assert!(w.submit(job(1, 1, &src, 0.3, Turn::RotSprite)));
        w.next_epoch();
        assert!(w.wait_all(Duration::from_secs(20)).is_empty());
        assert!(w.submit(job(2, 1, &src, 0.3, Turn::RotSprite)));
        assert_eq!(w.wait_all(Duration::from_secs(20)).len(), 1);
    }

    /// The 8× copy a RotSprite job makes comes back, and a job given it turns to the same picture.
    #[test]
    fn the_big_copy_is_kept_and_reused() {
        let src = Arc::new(grainy(19, 13, 4));
        let first = turn(&job(1, 1, &src, 0.5, Turn::RotSprite), 0);
        let big = first.made_big.clone().expect("made the 8× copy");
        let mut again = job(1, 1, &src, 0.5, Turn::RotSprite);
        again.big = Some(big);
        let second = turn(&again, 0);
        assert!(second.made_big.is_none());
        assert_eq!(second.sprite, first.sprite);
    }
}
