//! The F6 **support view** (M4 slice 1, idea I-0053): every block tinted by what holds it up.
//!
//! | Colour | Means |
//! |---|---|
//! | green | a strong block that something holds up |
//! | yellow | held up, but only while half-mined blocks count: with the hold line at `warn_px` (48) instead of `hold_px` (32) it wouldn't be |
//! | red | a strong block nothing holds up: it falls once M4 slice 2 lands |
//! | faint tan | sand or gravel resting on something that holds |
//! | grey dot | a block with some rock but too little to count (fewer than `hold_px` rock pixels) |
//! | nothing | anchors (bedrock and the bottom row), air, water, and sand that isn't resting on anything |
//!
//! This file is engine-free: it works the colours out as a small picture, **one pixel per block**
//! ([`SupportView::rgba`], 1024 × 256 on the Spike 0 planet). The macroquad front end uploads that picture and draws
//! it stretched over the world, and draws the grey dots itself.
//!
//! WHY the client works the answer out for itself: Spike 0 clients hold the whole planet, so the client runs the
//! very same full sweep as the server's reference on its own copy of the world (M7 may switch to a server message).
//! It only does it while F6 is on, at most every [`REFRESH_FRAMES`] frames, and only when chunks or numbers changed.
//! The harness check `ClientSupportMatches` makes sure the two answers agree.

use sa_server::{Support, SupportKind, SupportTuning};
use sa_world::{MaterialTable, World};

/// The view works its answer out again at most this often (frames), and only if something changed.
pub const REFRESH_FRAMES: u32 = 10;

/// What one block looks like in the support view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    /// Not drawn: anchors, empty blocks, water, and sand resting on nothing.
    Clear,
    /// Green: a strong block something holds up.
    Held,
    /// Yellow: held only through half-mined blocks.
    HalfMined,
    /// Red: nothing holds it up.
    Falls,
    /// Faint tan: sand or gravel resting on something that holds.
    Heap,
    /// Grey dot: some rock, too little to count.
    Weak,
}

impl Shade {
    /// The tint (red, green, blue, opacity) the picture uses for this shade. Grey dots aren't in the picture (they're
    /// drawn as dots), so `Weak` is see-through here; [`Shade::dot_colour`] has their colour. WHY green is the
    /// faintest: nearly the whole planet is held, so a strong green would hide the world; red must stand out.
    pub fn colour(self) -> [u8; 4] {
        match self {
            Shade::Clear | Shade::Weak => [0, 0, 0, 0],
            Shade::Held => [70, 220, 90, 55],
            Shade::HalfMined => [250, 215, 40, 150],
            Shade::Falls => [240, 40, 40, 190],
            Shade::Heap => [225, 190, 120, 60],
        }
    }

    /// The colour of the grey dot on a weak block.
    pub fn dot_colour() -> [u8; 4] {
        [200, 200, 200, 150]
    }
}

/// How many blocks show each colour (for the legend line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShadeCounts {
    pub held: usize,
    pub half_mined: usize,
    pub falls: usize,
    pub heap: usize,
}

/// The support view's state: its own [`Support`] (worked out from the client's copy of the world), the colours, and
/// when it last looked.
#[derive(Default)]
pub struct SupportView {
    support: Option<Support>,
    /// Grounded flags with the hold line at `warn_px` (for yellow).
    strict: Vec<bool>,
    shades: Vec<Shade>,
    rgba: Vec<u8>,
    counts: ShadeCounts,
    /// The session's world generation the support was built for (a new world starts again).
    generation: u32,
    /// The yellow line the colours were made with.
    warn_px: u32,
    frames_since: u32,
    /// Goes up whenever the colours change, so the front end knows to upload the picture again.
    pub version: u32,
}

impl SupportView {
    /// An empty view (works everything out on its first [`SupportView::refresh`]).
    pub fn new() -> SupportView {
        SupportView::default()
    }

    /// Call every frame while F6 is on. Works the answer out again when it's due (a new world at once; otherwise
    /// every [`REFRESH_FRAMES`] frames, and only if chunks or numbers changed). Returns true when the colours changed.
    pub fn refresh(
        &mut self,
        world: &World,
        table: &MaterialTable,
        tuning: &SupportTuning,
        generation: u32,
    ) -> bool {
        self.frames_since = self.frames_since.saturating_add(1);
        let new_world = self.support.is_none() || generation != self.generation;
        if !new_world && self.frames_since < REFRESH_FRAMES {
            return false;
        }
        self.frames_since = 0;
        let changed = match self.support.as_mut() {
            Some(s) if !new_world => {
                s.refresh_full(world, table, tuning) || tuning.warn_px != self.warn_px
            }
            _ => {
                self.support = Some(Support::new(world, table, tuning));
                self.generation = generation;
                true
            }
        };
        if changed {
            self.recolour(tuning.warn_px);
        }
        changed
    }

    /// Like [`SupportView::refresh`], but due now whatever the frame count. Agent mode uses it just before a
    /// screenshot, so the picture shows this very tick.
    pub fn refresh_now(
        &mut self,
        world: &World,
        table: &MaterialTable,
        tuning: &SupportTuning,
        generation: u32,
    ) -> bool {
        self.frames_since = REFRESH_FRAMES;
        self.refresh(world, table, tuning, generation)
    }

    /// Work every block's shade and the picture out from the support answer.
    fn recolour(&mut self, warn_px: u32) {
        let Some(s) = &self.support else {
            return;
        };
        self.warn_px = warn_px;
        // WHY only above the hold line: a yellow line at or below it would mark nothing (or everything).
        self.strict = if warn_px > s.tuning().hold_px {
            s.grounded_with_hold(warn_px)
        } else {
            s.grounded().to_vec()
        };
        let (wb, _) = s.size_blocks();
        let mut counts = ShadeCounts::default();
        self.shades = (0..s.kinds().len())
            .map(|i| {
                let (bx, by) = ((i as i64) % wb, (i as i64) / wb);
                let shade = shade_of(s, &self.strict, bx, by);
                match shade {
                    Shade::Held => counts.held += 1,
                    Shade::HalfMined => counts.half_mined += 1,
                    Shade::Falls => counts.falls += 1,
                    Shade::Heap => counts.heap += 1,
                    Shade::Clear | Shade::Weak => {}
                }
                shade
            })
            .collect();
        self.rgba = self.shades.iter().flat_map(|sh| sh.colour()).collect();
        self.counts = counts;
        self.version = self.version.wrapping_add(1);
    }

    /// The shade of block (bx, by) (bx wraps). Clear before the first refresh or outside the world.
    pub fn shade(&self, bx: i64, by: i64) -> Shade {
        let Some(s) = &self.support else {
            return Shade::Clear;
        };
        let (wb, hb) = s.size_blocks();
        if by < 0 || by >= hb {
            return Shade::Clear;
        }
        self.shades
            .get((by * wb + bx.rem_euclid(wb)) as usize)
            .copied()
            .unwrap_or(Shade::Clear)
    }

    /// The picture: one RGBA pixel per block, row by row from the top-left (width × height in blocks).
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The picture's size: the planet in blocks (0 × 0 before the first refresh).
    pub fn size_blocks(&self) -> (i64, i64) {
        self.support.as_ref().map_or((0, 0), Support::size_blocks)
    }

    /// How many blocks show each colour.
    pub fn counts(&self) -> ShadeCounts {
        self.counts
    }

    /// The support answer the view is showing (None before the first refresh).
    pub fn support(&self) -> Option<&Support> {
        self.support.as_ref()
    }
}

/// The shade of one block, from its kind, its grounded flag and its strict (`warn_px`) grounded flag.
fn shade_of(s: &Support, strict: &[bool], bx: i64, by: i64) -> Shade {
    let i = (by * s.size_blocks().0 + bx) as usize;
    match s.kind(bx, by) {
        SupportKind::Anchor => Shade::Clear,
        SupportKind::Strong if !s.is_grounded(bx, by) => Shade::Falls,
        SupportKind::Strong if strict[i] => Shade::Held,
        SupportKind::Strong => Shade::HalfMined,
        SupportKind::Heap if s.is_grounded(bx, by) => Shade::Heap,
        SupportKind::Heap => Shade::Clear, // sand resting on nothing falls by itself
        SupportKind::Weak if s.rock_px(bx, by) > 0 => Shade::Weak,
        SupportKind::Weak => Shade::Clear,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{Material, WorldSize};

    /// 16 × 16 blocks with a bedrock bottom row, and: a stone tower (x 2) on a 40-pixel block, so it's held only
    /// below the 48 line (yellow); a full tower (x 6); a block hanging in the air (x 10, red); sand resting on the
    /// bedrock (x 12, tan); a 20-pixel stone scrap (x 14, grey dot).
    fn lab() -> World {
        let size = WorldSize {
            chunks_x: 2,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for bx in 0..16 {
            w.fill_block(bx, 15, Material::Bedrock);
        }
        for y in 112..120 {
            for x in 16..21 {
                w.set(x, y, Material::Stone); // 5 x 8 = 40 rock pixels in block (2, 14)
            }
        }
        for by in 11..14 {
            w.fill_block(2, by, Material::Stone);
        }
        for by in 11..15 {
            w.fill_block(6, by, Material::Stone);
        }
        w.fill_block(10, 8, Material::Stone);
        w.fill_block(12, 14, Material::Sand);
        for y in 112..117 {
            for x in 112..116 {
                w.set(x, y, Material::Stone); // 4 x 5 = 20 rock pixels in block (14, 14)
            }
        }
        w
    }

    #[test]
    fn every_kind_of_block_gets_its_colour() {
        let w = lab();
        let mut v = SupportView::new();
        assert!(v.refresh(&w, &MaterialTable::builtin(), &SupportTuning::default(), 1));
        assert_eq!(v.shade(6, 12), Shade::Held);
        assert_eq!(
            v.shade(2, 14),
            Shade::HalfMined,
            "40 rock pixels: held below the 48 line only"
        );
        assert_eq!(
            v.shade(2, 11),
            Shade::HalfMined,
            "and so is everything resting on it"
        );
        assert_eq!(v.shade(10, 8), Shade::Falls);
        assert_eq!(v.shade(12, 14), Shade::Heap);
        assert_eq!(v.shade(14, 14), Shade::Weak);
        assert_eq!(v.shade(6, 15), Shade::Clear, "anchors aren't drawn");
        assert_eq!(v.shade(0, 0), Shade::Clear, "air");
        assert_eq!(v.size_blocks(), (16, 16));
        assert_eq!(v.rgba().len(), 16 * 16 * 4);
        let red = (8 * 16 + 10) * 4;
        assert_eq!(v.rgba()[red..red + 4], Shade::Falls.colour());
        let c = v.counts();
        assert_eq!((c.held, c.half_mined, c.falls, c.heap), (4, 4, 1, 1));
    }

    #[test]
    fn it_looks_again_only_every_ten_frames_and_only_when_something_changed() {
        let mut w = lab();
        let table = MaterialTable::builtin();
        let t = SupportTuning::default();
        let mut v = SupportView::new();
        assert!(v.refresh(&w, &table, &t, 1), "the first frame works it out");
        let version = v.version;
        w.fill_block(6, 14, Material::Air); // dig the full tower's base
        for _ in 0..REFRESH_FRAMES - 1 {
            assert!(!v.refresh(&w, &table, &t, 1), "not due yet");
        }
        assert!(v.refresh(&w, &table, &t, 1), "the 10th frame sees the dig");
        assert_eq!(v.shade(6, 12), Shade::Falls);
        assert_eq!(v.version, version + 1);
        for _ in 0..REFRESH_FRAMES {
            assert!(
                !v.refresh(&w, &table, &t, 1),
                "nothing changed: no new colours"
            );
        }
        let lower = SupportTuning { warn_px: 40, ..t };
        let changed = (0..REFRESH_FRAMES).any(|_| v.refresh(&w, &table, &lower, 1));
        assert!(
            changed && v.shade(2, 14) == Shade::Held,
            "a lower yellow line recolours"
        );
        assert!(
            v.refresh(&w, &table, &lower, 2),
            "a new world starts again at once"
        );
    }
}
