//! # "One kind of body" settings (plan G-0045, idea I-0154; slice 1)
//!
//! **What it's for.** Hearty asked why ships and falling pieces are different systems. They already share one
//! physics body; what differs is what a body may DO beyond falling: have rooms that hold air and flood, be walked
//! aboard in its own frame, be dug into. Today only things made as ships may. Plan G-0045 moves each of those
//! decisions to "what the body is" (does it enclose space? is it big enough?), one setting at a time. These are those
//! settings; `crumble/caps.rs` is the one place that reads them.
//!
//! ```text
//!   bodies.model ──today──► every rule below reads "ships only" (the old answers, for comparing; nothing is changed)
//!        └──by shape──► bodies.rooms / bodies.aboard / bodies.dig as chosen ──► crumble/caps.rs BodyCaps::decide
//! ```
//!
//! **Slice 1 changed nothing:** every choice still gave today's answer ("made as a ship"); the settings existed so
//! their bytes in saves and on the wire were settled once, and so `--body-model today` could be proven to give main's
//! exact fingerprints. Slice 2 made rooms by shape (and wet settling) live; slice 3 made walking aboard any big body
//! live and appended `aboard_max_tilt_deg`; slice 4 makes digging any body live and appends `dig_crumbs` (what a dug
//! pixel becomes).
//!
//! Saved with the world as part of `Tuning` (appended last before the unsaved `planet`), so `#[serde(default)]`: an
//! older save loads with these defaults.

/// I-0161 run 2 S2: its settings cost a guest's join nothing while nobody touched them.
pub mod on_the_wire;

use sa_net::Choices;
use serde::{Deserialize, Serialize};

/// Which rules decide what a body may do (setting `bodies.model`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyModel {
    /// What a body is decides (its shape and size; the choices below). In slice 1 this still gives today's answers.
    #[default]
    ByShape,
    /// ⚠ Exactly as before plan G-0045: only things made as ships get rooms, walking aboard and digging. Overrides the
    /// choices below without changing them, so switching back restores them.
    Today,
}

/// Which bodies have rooms that hold air and can flood (setting `bodies.rooms`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomsRule {
    /// Any body that encloses a pocket big enough (slice 2 adds the shape test; until then: ships only).
    #[default]
    AnyEnclosed,
    /// Only things made as ships (as before).
    ShipsOnly,
}

/// Which bodies you walk on in their own frame (setting `bodies.aboard`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AboardRule {
    /// Any body at least `min_size_blocks` each way, moving or not (slice 3).
    #[default]
    BigBodies,
    /// Only things made as ships (as before).
    ShipsOnly,
}

/// Which bodies you can dig into (setting `bodies.dig`; `floating.ships_diggable` stays the master on/off).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DigRule {
    /// Every body that isn't Lost (slice 4): ships, rafts, crates, falling and floating chunks.
    #[default]
    EveryBody,
    /// Only things made as ships (as before).
    ShipsOnly,
}

/// What a resting body holding room water does (setting `bodies.wet_settle`; slice 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WetSettle {
    /// It settles into blocks and its water is written into the world where it was (nothing lost).
    #[default]
    WithWater,
    /// ⚠ It stays a body while it holds water (a sunk wreck never settles and keeps a piece slot).
    StayBody,
}

impl Choices for BodyModel {
    const CHOICES: &'static [Self] = &[BodyModel::ByShape, BodyModel::Today];
    fn label(self) -> &'static str {
        match self {
            BodyModel::ByShape => "by shape",
            BodyModel::Today => "today (ships only)",
        }
    }
}

impl Choices for RoomsRule {
    const CHOICES: &'static [Self] = &[RoomsRule::AnyEnclosed, RoomsRule::ShipsOnly];
    fn label(self) -> &'static str {
        match self {
            RoomsRule::AnyEnclosed => "any enclosed body",
            RoomsRule::ShipsOnly => "ships only",
        }
    }
}

impl Choices for AboardRule {
    const CHOICES: &'static [Self] = &[AboardRule::BigBodies, AboardRule::ShipsOnly];
    fn label(self) -> &'static str {
        match self {
            AboardRule::BigBodies => "big bodies",
            AboardRule::ShipsOnly => "ships only",
        }
    }
}

impl Choices for DigRule {
    const CHOICES: &'static [Self] = &[DigRule::EveryBody, DigRule::ShipsOnly];
    fn label(self) -> &'static str {
        match self {
            DigRule::EveryBody => "every body",
            DigRule::ShipsOnly => "ships only",
        }
    }
}

impl Choices for WetSettle {
    const CHOICES: &'static [Self] = &[WetSettle::WithWater, WetSettle::StayBody];
    fn label(self) -> &'static str {
        match self {
            WetSettle::WithWater => "settle with its water",
            WetSettle::StayBody => "stay a body while wet",
        }
    }
}

/// The "one kind of body" settings (see the file header). Every number's range is in its row
/// (`tuning_table/bodies.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodiesTuning {
    /// By shape (default) or ⚠ today (ships only, exactly as before).
    pub model: BodyModel,
    /// Which bodies have rooms.
    pub rooms: RoomsRule,
    /// Which bodies you walk aboard in their own frame.
    pub aboard: AboardRule,
    /// Which bodies you can dig into.
    pub dig: DigRule,
    /// The smallest body (blocks each way) that can have rooms or be walked aboard (default 2; 1 to 8).
    pub min_size_blocks: u32,
    /// A pocket smaller than this (px) isn't a room (default 64 = one block; 16 to 512).
    pub room_min_px: u32,
    /// Bodies whose picture (w × h, px) is bigger than this don't get rooms found; ships made from layouts always do
    /// (default 12,000; 2,000 to 65,536). WHY: finding rooms in a 256 × 256 px body took 13 ms (plan G-0045).
    pub rooms_max_area_px: u32,
    /// How many new bodies get their rooms found each tick (default 1; 1 to 8); the rest wait their turn.
    pub room_builds_per_tick: u32,
    /// What a resting body holding room water does.
    pub wet_settle: WetSettle,
    /// Slice 3: a player aboard a body that isn't a ship falls off (is handed back to the planet) once that body turns
    /// more than this many degrees from level, and can't walk aboard it until it turns back (default 90: past
    /// standing on a wall; 10 to 180, 180 = never). WHY: a tumbling rock carried a player round with it, pressed them
    /// into the ground and the lost-aboard safety net put them back far away. Ships keep you aboard at any angle.
    pub aboard_max_tilt_deg: f64,
    /// Slice 4 (appended): what a pixel dug out of a body (a ship, a raft, a chunk) becomes: a crumb, as the ground's
    /// do (default), or ⚠ gone, as before.
    pub dig_crumbs: DigCrumbs,
    // ---- I-0161 run 2, slice S1 (plan G-0058, "grains give way"; appended): how moving bodies meet loose sand,
    //      gravel and crumbs. Read by `physics/plough.rs` (which blocks a body may move into) and `crumble/plough.rs`
    //      (paying for and flinging what it meets). ----
    /// Plough (default): a fast body dents and flings loose grains, and grains never hold a body down; ⚠ today: loose
    /// grains are solid ground to every body (as before S1).
    pub grains: GrainsRule,
    /// Faster than this (px/s) a body dents loose grains and flings them; slower, they are ground (default 300, the
    /// splash speed: a fall of about 6 blocks; 0 to 2,000). × √g with `plough_follows_gravity`.
    pub plough_speed: f64,
    /// The plough speed × √g, as the splash speed (a body dropped from the same height hits √g as fast). Default on.
    pub plough_follows_gravity: bool,
    /// ⚠ On: grains resting on a body may hold it down (today's pin). Off (default): the pin rule switches the loose
    /// blocks resting on a body's top off for physics at any speed.
    pub grains_pin: bool,
    /// How much speed each met grain takes from the body that meets it: 1 (default) = carried along at the body's
    /// speed (no bounce), 2 = a full bounce, ⚠ 0 = ploughing is free (momentum made). 0 to 2.
    pub meet_carry: f64,
    /// Share of met grains thrown as particles (default 1 = all); the rest are pushed aside as before, still paid
    /// for. 0 to 1.
    pub fling_share: f64,
    /// The most grains one body flings in one tick (default 512; 16 to 4,096); over it they are pushed aside, still
    /// paid for.
    pub plough_max_px: u32,
    /// A body already ploughing keeps ploughing until it is slower than this share of the plough speed (default
    /// 0.25; 0 to 1). WHY: with one hard line a ship slowed to 299 px/s by its own ploughing (or by the floor it slides
    /// on) met the rest of the heap as a wall and stopped dead; sand doesn't harden as a body slows. ⚠ 1 = that hard
    /// line.
    pub plough_keep_share: f64,
    /// ...but only for this many ticks after it was last faster than the plough speed (default 20; 1 to 600). WHY
    /// (main agent's review): sand gives way to momentum, not to a steady push; without it boats that dropped onto
    /// the harbour's seabed burrowed into it for 47 ticks at 140-230 px/s. ⚠ High: a slowly sinking body burrows.
    pub plough_keep_ticks: u32,
    /// ...and only while it hasn't turned by more than this angle (degrees) since last tick (default 45; 0 to 180):
    /// a body that bounces or is knocked aside meets grains as ground again; a path curving under gravity turns a
    /// little each tick and keeps ploughing. ⚠ 180 = any turn at all.
    pub plough_keep_turn_deg: f64,
    /// ...and past those ticks, only while it is still being slowed: it lost at least this much speed (px/s) since
    /// last tick (default 1; 0 to 100). A ram through a long heap is still paying for grains; a steady sinker isn't.
    /// ⚠ 0: a body at a steady speed keeps ploughing past the window.
    pub plough_keep_slowing: f64,
    /// On (default): each group of pieces that can touch each other this tick takes its own number of physics
    /// substeps, so something falling fast far away can never change how things near you move
    /// (`physics/apart.rs`). ⚠ Off: the fastest piece that can hit something sets one number for the whole planet, as
    /// before.
    pub fast_step_apart: bool,
    // ---- I-0161 run 2, slice S2 (plan G-0058, "knock it loose"; appended): a fast body breaks small settled debris
    //      free again (`crumble/knock.rs`), and two bodies meeting fast bounce off each other (`physics/bounce.rs`). ----
    /// On (default): a body faster than `knock_speed` knocks small settled debris in its way loose again. ⚠ Off: what
    /// has settled is ground for good (as before S2: a settled pebble stops a ship dead).
    pub knock_loose: bool,
    /// Slower than this (px/s), a body meets settled debris as ground (default 120, a fall of one block; 0 to 2,000).
    /// × √g with `plough_follows_gravity`. ⚠ 0: anything that touches it shoves it loose.
    pub knock_speed: f64,
    /// The biggest settled piece that is remembered, in blocks (default 16; 1 to 64); bigger ones are landscape for good.
    pub knock_max_blocks: u32,
    /// How many settled pieces are remembered (default 256; 0 to 4,096); the oldest are forgotten first.
    pub knock_memory: u32,
    /// ⚠ On: a body coming down on settled debris (steeper than 45°) breaks it loose too. Off (default): it only presses
    /// it into the floor, so it stays ground.
    pub knock_from_above: bool,
    /// The share of their closing speed two bodies leave each other with (default 0.5; 0 = dead, as before S2; 1 = all
    /// of it). The ground never bounces.
    pub bounce: f64,
    /// Only bodies closing faster than this (px/s) bounce (default 120; 0 to 2,000), so nothing at rest rattles.
    /// × √g with `plough_follows_gravity`. ⚠ 0: a plain bounce, resting stacks and crates in holds twitch.
    pub bounce_speed: f64,
    /// Spike 1 M4 slice 2b: a body with a closed room (one no hole opens to the outside, with air in it) never settles
    /// into blocks by itself: a raft washed ashore stays a raft (default true). Off: it settles like any debris.
    pub rooms_stay_body: bool,
}

/// I-0161 run 2 S1: how moving bodies meet loose grains (setting `bodies.grains`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrainsRule {
    /// A body faster than the plough speed dents loose grains and flings them like an impact, paying for every grain
    /// with its own momentum; grains resting on a body never hold it down (the pin rule).
    #[default]
    Plough,
    /// ⚠ As before S1: loose grains count as solid ground for every body (a heap stops a ship dead, a pile pins it).
    Today,
}

impl Choices for GrainsRule {
    const CHOICES: &'static [Self] = &[GrainsRule::Plough, GrainsRule::Today];
    fn label(self) -> &'static str {
        match self {
            GrainsRule::Plough => "plough",
            GrainsRule::Today => "today (solid)",
        }
    }
}

impl Default for BodiesTuning {
    fn default() -> Self {
        BodiesTuning {
            model: BodyModel::ByShape,
            rooms: RoomsRule::AnyEnclosed,
            aboard: AboardRule::BigBodies,
            dig: DigRule::EveryBody,
            min_size_blocks: 2,
            room_min_px: 64,
            rooms_max_area_px: 12_000,
            room_builds_per_tick: 1,
            wet_settle: WetSettle::WithWater,
            aboard_max_tilt_deg: 90.0,
            dig_crumbs: DigCrumbs::AsTheGround,
            grains: GrainsRule::Plough,
            plough_speed: 300.0,
            plough_follows_gravity: true,
            grains_pin: false,
            meet_carry: 1.0,
            fling_share: 1.0,
            plough_max_px: 512,
            plough_keep_share: 0.25,
            plough_keep_ticks: 20,
            plough_keep_turn_deg: 45.0,
            plough_keep_slowing: 1.0,
            fast_step_apart: true,
            knock_loose: true,
            knock_speed: 120.0,
            knock_max_blocks: 16,
            knock_memory: 256,
            knock_from_above: false,
            bounce: 0.5,
            bounce_speed: 120.0,
            rooms_stay_body: true,
        }
    }
}

impl BodiesTuning {
    /// I-0161 run 2 S1: does the plough rule run (fast bodies dent and fling grains)?
    pub fn ploughs(&self) -> bool {
        self.grains == GrainsRule::Plough
    }

    /// I-0161 run 2 S1: does the pin rule run (grains resting on a body never hold it down)? Only with the plough
    /// rule on and `grains_pin` off.
    pub fn pin_rule(&self) -> bool {
        self.ploughs() && !self.grains_pin
    }
}

impl BodiesTuning {
    /// The rules in force: as chosen, or (`model` = today) "ships only" for each, without changing the choices
    /// themselves (so switching back to "by shape" restores them; the `floating.model` pattern).
    pub fn in_force(&self) -> BodiesTuning {
        match self.model {
            BodyModel::ByShape => *self,
            BodyModel::Today => BodiesTuning {
                rooms: RoomsRule::ShipsOnly,
                aboard: AboardRule::ShipsOnly,
                dig: DigRule::ShipsOnly,
                // WHY "stay a body": before G-0045 only ships held room water, and ships never settle.
                wet_settle: WetSettle::StayBody,
                // Slice 4: before G-0045 a dug hull pixel left through the ledger (no crumb, no rumble).
                dig_crumbs: DigCrumbs::Gone,
                rooms_stay_body: false, // slice 2b: nor did anything but a ship stay a body
                ..*self
            },
        }
    }
}

/// Slice 4: what a pixel dug out of a body becomes (setting `bodies.dig_crumbs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DigCrumbs {
    /// As digging the ground: it drops a loose crumb where it was cut (it falls, packs, is collected), and the crumbs
    /// near you rumble while you dig. Only while `mining.drops_crumbs` is on, as for the ground.
    #[default]
    AsTheGround,
    /// ⚠ As before slice 4: the pixel is simply gone (it leaves through the ledger as a tool's), and nothing rumbles.
    Gone,
}

impl Choices for DigCrumbs {
    const CHOICES: &'static [Self] = &[DigCrumbs::AsTheGround, DigCrumbs::Gone];
    fn label(self) -> &'static str {
        match self {
            DigCrumbs::AsTheGround => "crumbs, as the ground",
            DigCrumbs::Gone => "gone (as before)",
        }
    }
}
