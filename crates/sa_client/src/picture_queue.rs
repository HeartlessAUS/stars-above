//! # The picture-rebuild budget (Spike 1 M0, part D1; idea I-0074)
//!
//! **What it's for.** Every chunk whose pixels changed needs its picture rebuilt (64 × 64 colours worked out, then
//! uploaded to the graphics card). Before Spike 1 every changed chunk was rebuilt the same frame, so a big sand fall
//! (the first second of `sandstorm`: 49,152 px falling at once) spent about 3.9 ms a frame on pictures alone. Now at
//! most `budget` pictures are rebuilt a frame (setting `graphics.chunk_pictures_per_frame`); the rest wait their
//! turn, in this order:
//!
//! ```text
//!   1. chunks that have waited `starve_frames` frames or more, oldest first   (no chunk waits for ever)
//!   2. then the rest, nearest the camera first (wrapped x), ties by position   (what you look at stays live)
//! ```
//!
//! A chunk that changes again while it waits keeps its place (and its age): it's rebuilt once, from the newest
//! pixels. Nothing is lost: the world itself is always up to date; only its picture lags (⚠ with a low budget, far
//! chunks can lag a moment behind). Pure logic, no graphics, so it's tested here; `apps/mq_client/src/world_view.rs`
//! does the drawing.

use std::collections::BTreeMap;

/// How a waiting chunk sorts: (not starved, then age or distance, then row, then column). Smallest goes first.
type SortKey = (bool, u64, i64, i64);

/// Changed chunks waiting for their picture to be rebuilt, and how long each has waited.
#[derive(Clone, Debug, Default)]
pub struct PictureQueue {
    /// By chunk (cx, cy): frames waited so far.
    waiting: BTreeMap<(i64, i64), u32>,
    /// What the last [`PictureQueue::take`] did (F3 and the `SPEED` line show it).
    pub stats: PictureStats,
}

/// What the last frame's rebuild did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PictureStats {
    /// Pictures rebuilt this frame.
    pub rebuilt: usize,
    /// Pictures still waiting after this frame.
    pub waiting: usize,
    /// The longest any chunk still waiting has waited (frames).
    pub oldest_wait: u32,
}

impl PictureQueue {
    /// Note chunks whose pixels changed (a chunk already waiting keeps its age).
    pub fn add(&mut self, chunks: impl IntoIterator<Item = (i64, i64)>) {
        for c in chunks {
            self.waiting.entry(c).or_insert(0);
        }
    }

    /// Forget everything waiting (a whole new set of pictures was just built).
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.stats = PictureStats::default();
    }

    /// This frame's chunks to rebuild: at most `budget`, in the order in the file header. `camera` = the camera's
    /// chunk (cx, cy, as fractions); `chunks_x` = the world's width in chunks (x wraps). Everything not taken
    /// waits one frame longer.
    pub fn take(
        &mut self,
        budget: usize,
        starve_frames: u32,
        camera: (f64, f64),
        chunks_x: i64,
    ) -> Vec<(i64, i64)> {
        let mut order: Vec<(SortKey, (i64, i64))> = (self.waiting.iter())
            .map(|(&(cx, cy), &age)| {
                let starved = age >= starve_frames;
                // Starved chunks first (oldest first), then nearest first. Distances in 1/1000 chunk, whole numbers
                // so the order is exact and the same every run.
                let key2 = if starved {
                    u64::MAX - age as u64
                } else {
                    (distance(camera, (cx, cy), chunks_x) * 1000.0) as u64
                };
                ((!starved, key2, cy, cx), (cx, cy))
            })
            .collect();
        order.sort_unstable();
        let taken: Vec<(i64, i64)> = order.iter().take(budget).map(|&(_, c)| c).collect();
        for c in &taken {
            self.waiting.remove(c);
        }
        for age in self.waiting.values_mut() {
            *age += 1;
        }
        self.stats = PictureStats {
            rebuilt: taken.len(),
            waiting: self.waiting.len(),
            oldest_wait: self.waiting.values().copied().max().unwrap_or(0),
        };
        taken
    }
}

/// How far chunk (cx, cy)'s centre is from the camera's chunk position (wrapped x), in chunks.
fn distance(camera: (f64, f64), (cx, cy): (i64, i64), chunks_x: i64) -> f64 {
    let w = chunks_x as f64;
    let dx = (cx as f64 + 0.5 - camera.0).rem_euclid(w);
    let dx = dx.min(w - dx);
    let dy = cy as f64 + 0.5 - camera.1;
    dx.hypot(dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The budget is never passed, and nearest-first: with the camera at chunk (10, 5), the 3 nearest of 6 changed
    /// chunks go first (one of them across the wrap seam), and the rest wait.
    #[test]
    fn the_budget_is_kept_and_the_nearest_go_first() {
        let mut q = PictureQueue::default();
        q.add([(10, 5), (40, 5), (11, 6), (99, 5), (25, 0), (12, 5)]);
        let first = q.take(3, 30, (10.5, 5.5), 100);
        assert_eq!(first, vec![(10, 5), (11, 6), (12, 5)]);
        assert_eq!(
            q.stats,
            PictureStats {
                rebuilt: 3,
                waiting: 3,
                oldest_wait: 1
            }
        );
        let next = q.take(3, 30, (10.5, 5.5), 100);
        assert_eq!(
            next,
            vec![(99, 5), (25, 0), (40, 5)],
            "x wraps: chunk 99 is 11 away"
        );
        assert_eq!(q.stats.waiting, 0);
    }

    /// No starving: a far chunk next to which near chunks keep changing every frame is still rebuilt once it has
    /// waited `starve_frames`, and a chunk that changes again while it waits keeps its age (rebuilt once).
    #[test]
    fn a_far_chunk_is_never_starved() {
        let mut q = PictureQueue::default();
        q.add([(60, 5)]);
        let mut far_done_at = None;
        for frame in 0..20 {
            q.add([(10, 5), (11, 5), (60, 5)]); // the near pair changes every frame; the far one too
            let taken = q.take(2, 8, (10.5, 5.5), 100);
            assert!(taken.len() <= 2);
            if taken.contains(&(60, 5)) {
                far_done_at = Some(frame);
                break;
            }
        }
        assert_eq!(far_done_at, Some(8), "rebuilt once it had waited 8 frames");
    }

    /// Everything changed at once (a sandstorm): the queue drains at `budget` a frame, every chunk exactly once.
    #[test]
    fn a_burst_drains_at_the_budget_and_every_chunk_once() {
        let mut q = PictureQueue::default();
        let mut all: Vec<(i64, i64)> = (0..10)
            .flat_map(|cy| (0..20).map(move |cx| (cx, cy)))
            .collect();
        q.add(all.clone());
        all.sort();
        let mut seen = Vec::new();
        let mut frames = 0;
        while q.stats.waiting > 0 || frames == 0 {
            let taken = q.take(32, 30, (0.0, 0.0), 20);
            assert!(taken.len() <= 32);
            seen.extend(taken);
            frames += 1;
        }
        seen.sort();
        assert_eq!(seen, all, "every chunk rebuilt exactly once");
        assert_eq!(frames, 7, "200 chunks at 32 a frame");
    }
}
