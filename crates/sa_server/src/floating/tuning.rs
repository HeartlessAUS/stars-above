//! # The floating settings (Spike 1 M3, plan G-0024 A5)
//!
//! **What it's for.** Every world setting M3 adds lives here, in ONE struct inside the server's [`Tuning`]
//! (`tuning.floating`), so it is saved with the world, sent to guests with the rest of the tuning, and changed live
//! by one command (`DebugCmd::Floating(FloatingCmd)`), as M1's Space tab and M2's Water tab do. Since the bridge
//! (G-0025) the settings table holds its range, help text and F5 label (row `floating.model`).
//!
//! ```text
//!  script / (slice F) F5 Floating tab / settings ──DebugCmd::Floating(cmd) or Set──► Tuning::apply
//!      a setting (Model)  ──► the settings table (its row is in `tuning_table/water.rs`) ──► tuning.floating.*
//!      an action (TestPath, PutOnDeck) ──► Server::floating_action (`floating.rs`), not stored here
//! ```
//!
//! **Slice A: one setting, and it changes nothing yet.** `model` = Spike 1 (default) · ⚠ Spike 0. Slices B–E read
//! it: with Spike 0 every M3 rule is off. The harness flag `--floating-model spike0` sets it before every script.
//! Since the bridge (G-0025), a new floating setting is a field here plus a row in the settings table.
//!
//! **Slice B: walking aboard** ([`AboardTuning`], `tuning.floating.aboard`): which frame a player on a ship is
//! simulated in, how much of the ship's motion they feel (A-0018 #9: half), how a jolt is spread, what they keep of
//! the ship's speed when they leave, what they weigh on it, and the handover margins. Rows: `tuning_table/floating.rs`
//! (on the Water tab's "More" until slice F's Floating tab).
//!
//! **Slice C: density and buoyancy** (the fields below `aboard`): how a piece's mass comes from its materials, whether
//! water holds things up, how strongly it slows them, and whether a floating piece may settle into blocks.

use sa_net::{AboardFrame, DensityModel, FloatGravityModel, FloatingModel, JumpOff, SeatExit};

/// M3's world settings. Saved with the world as part of [`Tuning`], so `#[serde(default)]` like it: a save from
/// before M3 loads with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FloatingTuning {
    /// Which rules floating things follow: Spike 1 (default) or ⚠ Spike 0 (everything M3 adds is off).
    pub model: FloatingModel,
    /// Slice B: walking aboard a ship (see [`AboardTuning`]).
    pub aboard: AboardTuning,
    /// Slice C (C1, GP-06): a piece's mass from every material's own density (default) or ⚠ one average (Spike 0).
    pub density_model: DensityModel,
    /// Slice C (C3): water holds things up (on, default); off = things sink through water as before M3.
    pub buoyancy: bool,
    /// Slice C (C3): how strongly water slows a piece moving or turning in it, × the calibrated rate (1.0 default,
    /// 0–5): a 2 × 2 planks block dropped into still water stops bobbing within 3 s at 1.0.
    pub water_drag: f64,
    /// Slice C (C4): ⚠ may a piece floating on water settle back into blocks (false, default: only on solid ground)?
    /// On: floating pieces freeze into the water as blocks once they rest.
    pub settle_afloat: bool,
    /// Slice D (D3): does the water in a ship's rooms weigh on it (on, default)? Off: it's still counted, but the ship
    /// doesn't list or sink from it.
    pub room_water_weight: bool,
    /// Slice D (D3): how long room water takes to run across a tilting room, seconds (0.3 default, 0–2): the lag of
    /// the water's "down" behind the ship's roll.
    pub slosh_lag_s: f64,
    /// Run 4 (D4): how fast water comes in or goes out through a ship's openings, × the calibrated rate (1.0
    /// default, 0–5). 0 = holes never leak.
    pub leak_speed: f64,
    /// Run 4 (D4): the calibrated rate itself: water pixels a tick through ONE opening pixel with 1 px of water
    /// standing over it, at 1 g (the flow grows with the square root of the head, like water from a tank's hole).
    /// Calibrated so the test boat's bow hold (1,344 px) fills in about 20 s through a one-block hole about 16 px
    /// under the water. Change `leak_speed` rather than this.
    pub leak_k: f64,
    /// Run 4 (D4): ⚠ the most water pixels a room may gain or lose in one tick (32 default, 4–256): higher = faster
    /// floods through big holes, and more bytes to guests.
    pub leak_cap: i64,
    /// Run 4 (wrap-up finding 2): may a debris piece resting on a ship or crate settle into world blocks (off,
    /// default)? On = before run 4: it settled, its blocks hung over a body that isn't ground and fell as rubble.
    pub settle_on_ships: bool,
    /// Run 5a (E0): can players dig holes in ships' hulls by aiming at them and mining, like a block (on, default)?
    /// Off: digging at a ship digs the world behind it, as before run 5 (nothing: a ship's pixels aren't the world's).
    pub ships_diggable: bool,
    /// Run 5a (E0): how often a dig into a ship takes its pixels out, ticks (6 default, 1–30). The digging speed is
    /// the same whatever this is (the budget builds up in between); WHY not every tick: each cut rebuilds the ship's
    /// collider and sends guests its whole picture, so 10 cuts a second keeps both cheap.
    pub dig_every_ticks: i64,
    /// Run 5a (E2, A-0018 #10): ⚠ can a ship sink (on, default)? Off: a holed ship still floods and lists, but water
    /// never holds it more than `unsinkable_max_pct` under (its buoyancy is raised when it has to be; Q-0027).
    pub ships_can_sink: bool,
    /// Run 5a (E2): with sinking off, the most of a ship (percent of its hull and rooms) that may go under water (90
    /// default, 50–100).
    pub unsinkable_max_pct: f64,
    /// Run 5a (design gap 8(3)): below this felt pull (in g, 0.1 default, 0–1), a ship's room water keeps the last
    /// "down" it had instead of following the ship's own (free fall, a tumbling wreck): WHY: with almost no weight
    /// there is no down for the water to find, and following the hull's roll would spin it round with the hull.
    pub room_water_min_g: f64,
    /// Run 6a (E-0026): falling water that lands within this many px of a floating body moving slower than
    /// `own_splash_speed` makes no wave kick (0–64; 0 default = every landing kicks, as before run 6a; 16 lets the
    /// harbour fall asleep). WHY: a resting boat's sub-pixel bob pushes whole water pixels onto its deck, they run off
    /// its ends and land beside it, and their kicks rocked it again for ever (`floating/own_splash.rs`). WHY off by
    /// default: measured, at 16 the float-boat falls asleep 1.4° off level and seven older scripts change.
    pub own_splash_px: i64,
    /// Run 6a (E-0026): below this speed (px/s, its fastest point; 30 default, 0–600) a floating body's own splash is
    /// quiet; a body dropping in faster still makes ripples.
    pub own_splash_speed: f64,
    /// Fix run 8 (E-0041): water a floating body's outline newly covers goes out beside the body (sideways, or down
    /// through it and up beside it), never up through it onto its deck (`crumble/beside.rs`). Off = before fix run 8:
    /// the nearest free spot, which for water under the middle of a wide hull was its deck.
    pub water_out_beside: bool,
    /// Background walls part B (G-0039 step 12): each mined back-wall pixel of a ship's room is an opening; this
    /// scales the flow through each one (1 = like an opening in the hull). WHY below 1: a hull hole lets water in
    /// only along its inner edge (one row of opening pixels), but EVERY pixel of a back-wall hole is an opening, so at
    /// 1 a back-wall hole floods several times faster than a hull hole the same size. The default was measured so a
    /// back-wall hole floods about as fast as a hull hole the same size (`bg-boat-back-hole-floods`, `hole-floods`).
    pub back_hole_rate: f64,
    /// Fix run 9 (E-0047/E-0051): with `water_out_beside`, the most px above the surface of the water a body floats in
    /// that its pushed-aside water may go (0–64; default 3). WHY: the search climbed any column of water already
    /// standing above the sea and put more on top, so a small plank built itself a tower (`crumble/beside.rs`). Below
    /// 0 (−1) = no limit, exactly fix run 8. WHY 3 (measured): 1 and 2 also stop the towers, but the sea beside a
    /// sinking hull then rises so evenly that `sinks` no longer sinks within 60 s and `ship-exit-on-water`'s cabin
    /// stays dry; 3 keeps both, and the towers stay gone.
    pub beside_max_rise_px: i64,
    /// Fix run 9 (E-0029, E-0056): a hole dug into a ship from outside stays outside: its pixels join no room (the
    /// room opens onto the hole). Off = they join the room they reach, as before: the room then reaches out into the
    /// open air, drawn in the dark room colour where the hull was (a jagged shape above a dug cabin).
    pub dug_holes_stay_outside: bool,
    /// Fix run 10a (E-0058): on sloping water (the surface beside a body higher on one side) the water's push turns a
    /// body at most this wide (px, its outline's width; 0–4096, 0 = off) as if it pushed square to the surface, not
    /// straight up (`physics/float.rs` `slope_point`). Off = before fix run 10a: straight up at the middle of what's
    /// under, which on a lasting slope turned a small block the same way at every angle, so it spun for ever like a
    /// windmill. WHY only small bodies (default 48, a 2 × 2 block at any angle is 23 px): a long hull reads the slope
    /// across its whole length, where a pixel of difference between its two readings is noise (the water in the gap at
    /// a quay), and it rights itself strongly anyway; measured, the rule on the moored harbour boat tilts it 2.2°.
    pub slope_buoyancy_px: i64,
    /// Fix run 10a (E-0059): a ship's room with no walls left (no hull beside or above it, only its floor; doorways
    /// aren't walls) and no water in it stops being a room when a dig leaves it so (`floating/dig.rs`). Off = before
    /// fix run 10a: rooms stay for ever, so a cabin with its roof dug away still drew its dark room on the deck.
    pub wall_less_rooms_go: bool,
    /// Fix run 11 (E-0070, E-0071): the "floating piece keeps turning" watch (`FloatingStats::spin_turns`, detector
    /// #13) counts a piece's turning only once no player has touched it for this long (s; 0 = count every turn, as
    /// fix run 10a built it). WHY: Hearty jumping on and swimming against the small planks block rolled it a whole
    /// turn in a couple of seconds, a fair tumble the detector reported as a windmill. Watching only: nothing moves
    /// differently.
    pub spin_watch_hands_off_s: f64,
    /// Gravity everywhere S1 (G-0049): how floating feels gravity. Real (default): the water's push and weight both
    /// grow with gravity, so things float at the same level on every planet and only the timing changes. ⚠ Arcade:
    /// the water pushes as if at 1 g, so heavy planets sink boats and light ones lift them high (Hearty's reports
    /// expected that; it isn't real physics). See [`FloatingTuning::push_factor`].
    pub gravity_model: FloatGravityModel,
    /// Gravity everywhere S1: water drag on floating bodies × √g (on, default), so a boat's bob dies away in the same
    /// number of bobs on every planet. Off = before S1: the drag tuned at 1 g everywhere, which on the Moon is so
    /// strong that a dropped boat sinks in and stops dead with no bob (measured, plan G-0049's audit). Fix run 14
    /// (E-0076): the same switch scales the speed under which a floating body may fall asleep (`FloatPlan::sleep_scale`).
    pub drag_follows_gravity: bool,
    /// Gravity everywhere S1: the room water's slosh lag (`slosh_lag_s`) × 1/√g (on, default): water in a hold runs
    /// across slower on light planets and faster on heavy ones. Off = before S1: 0.3 s everywhere.
    pub slosh_follows_gravity: bool,
    /// Gravity everywhere S1 (detector #15): how long (s; 2 default, 0.5–30) a floating body must have been still
    /// before the "floats at the wrong depth" watch compares its depth with its weight (`floating/depth_watch.rs`).
    /// Watching only: nothing moves differently.
    pub depth_watch_still_s: f64,
    /// Fix run 16 (E-0088): loose powder (sand, crumbs) right under a floating body holds it up (so it may settle
    /// into blocks) only if the powder rests on rock, the ground or another piece within this many px (0–256; default
    /// 32; a heap deeper than this counts as ground). ⚠ 0 = any powder holds it up, as before fix run 16: then a crumb
    /// floating on the water under a dug raft makes the raft "rest", and it settles in deep water and falls apart
    /// into rubble (Hearty's "exploded into stable sand").
    pub powder_ground_px: i64,
    /// Fix run 17 (E-0093, E-0094; `floating/pour.rs`): how fast water FALLS through a ship's opening, px a tick per
    /// opening pixel (0–1; default 1: as fast as the water reaches it): into a room through an opening facing up
    /// (water poured on a hatch), and out of one facing down with air outside (an open floor in flight, an
    /// upside-down open hold). ⚠ 0 = it only leaks at `leak_speed`, as before fix run 17.
    pub pour_rate: f64,
    /// Fix run 17: how far (degrees, 0–90; default 60) from straight down (or straight up) an opening may face along
    /// the room water's down and still pour. Beyond it (a level ship's side doorway) flooding's leak levels it.
    pub pour_max_angle_deg: f64,
    /// Fix run 17 (E-0096; `floating/room_space.rs`): room water fills only the room pixels no loose body covers (on,
    /// default), so a hold with a crate in it holds less and the water rises round the crate. ⚠ Off = before fix run
    /// 17: the water is laid out over the whole room, overlapping the bodies.
    pub room_water_fits_bodies: bool,
    /// Fix run 17 (E-0096): a loose body in a ship's room water is held up by it like sea water (a crate floats, stone
    /// sinks), and the ship carries the same push (on, default). Off = before fix run 17: bodies feel no room water.
    pub room_water_floats_bodies: bool,
    /// Fix run 17 (E-0095; `ship/crates.rs`): the crate safety net puts a crate back in its hold only when it left
    /// through the HULL (thrown through a wall); a crate falling out through an opening is let go (on, default).
    /// ⚠ Off = before fix run 17: any crate whose middle leaves the ship is put back, so none can fall out of a hole.
    pub crate_net_hull_only: bool,
    /// Fix run 17 (E-0097; `floating/waterline.rs`): does FALLING water beside a body (a stream, a column it flies
    /// through) hold it up and drag it like a body of water? Off (default): a body only floats in water that isn't
    /// falling, so a ship crossing a falling column keeps its speed. ⚠ On = before fix run 17: a thin falling column
    /// read as deep water beside the ship and took over half its speed.
    pub falling_water_lifts: bool,
    /// Ship tests S4 (`floating/room_down.rs`): the share (0–1; default 1) of a body's own acceleration that the water
    /// and the grains in its rooms feel: under thrust they are pressed to the floor whichever way up the ship is, and
    /// a hard stop throws them forward. ⚠ 0 = before S4: they lie along the planet's pull and the hull's roll only.
    pub room_water_feels_thrust: f64,
    /// Ship tests S4: accelerations under this (g, 0–2; default 0.2, × the gravity there) don't move room water, so
    /// a bobbing boat's water lies as before; they count in full from twice this. ⚠ 0 = every bob reshapes it.
    pub room_water_feel_min_g: f64,
    /// Ship tests S4 (`floating/pour.rs`): room water standing a pixel or more over an opening goes out through it
    /// whichever way it faces, if there's air outside: water over the lip (on, default). ⚠ Off = before S4: only an
    /// opening facing down pours, the others leak slowly.
    pub spill_covered: bool,
    /// I-0161 run 2 S3 (`crate::meet`): how water slows a body faster than `meet_speed`. Mass met (default): the plain
    /// drag stops growing there and the body pays for every water pixel it hits by its mass, so a stone block ploughs
    /// on through water that stops a planks block. ⚠ Today: by the share of it under water only, as before S3.
    pub water_meet: crate::meet::WaterMeet,
    /// I-0161 run 2 S3: the speed (px/s; 0 to 2,000, default 120) from which a body pays for the water it meets; up to
    /// it, floating, bobbing and drifting are exactly as before. × √g with `drag_follows_gravity`. ⚠ Under 60 the bob
    /// of a floating boat reaches it.
    pub meet_speed: f64,
}

impl Default for FloatingTuning {
    fn default() -> Self {
        FloatingTuning {
            model: FloatingModel::Spike1,
            aboard: AboardTuning::default(),
            density_model: DensityModel::PerMaterial,
            buoyancy: true,
            water_drag: 1.0,
            settle_afloat: false,
            room_water_weight: true,
            slosh_lag_s: 0.3,
            leak_speed: 1.0,
            leak_k: LEAK_K,
            leak_cap: 32,
            settle_on_ships: false,
            ships_diggable: true,
            dig_every_ticks: 6,
            ships_can_sink: true,
            unsinkable_max_pct: 90.0,
            room_water_min_g: 0.1,
            own_splash_px: 0,
            own_splash_speed: 30.0,
            water_out_beside: true,
            back_hole_rate: BACK_HOLE_RATE,
            beside_max_rise_px: 3,
            dug_holes_stay_outside: true,
            slope_buoyancy_px: 48,
            wall_less_rooms_go: true,
            spin_watch_hands_off_s: 2.0,
            gravity_model: FloatGravityModel::Real,
            drag_follows_gravity: true,
            slosh_follows_gravity: true,
            depth_watch_still_s: 2.0,
            powder_ground_px: 32,
            pour_rate: 1.0,
            pour_max_angle_deg: 60.0,
            room_water_fits_bodies: true,
            room_water_floats_bodies: true,
            crate_net_hull_only: true,
            falling_water_lifts: false,
            room_water_feels_thrust: 1.0,
            room_water_feel_min_g: 0.2,
            spill_covered: true,
            water_meet: crate::meet::WaterMeet::MassMet, // I-0161 run 2 S3
            meet_speed: 120.0,
        }
    }
}

/// Background walls part B: the default for `floating.back_hole_rate` (see the field). MEASURED (harbour boat, bow
/// hold, ship block row 6, headless): a 64 px back-wall hole at 1.0 let in 416 px in its first second (full, 1,344,
/// within 5 s); a 64 px hull hole in the same hold's outer wall let in 54 px in 1 s and 271 in 5 s; at 0.125 the
/// back-wall hole let in 54 and 276. (A hull hole opens along its inner edge, 8 px of 64; a back-wall hole everywhere.)
pub const BACK_HOLE_RATE: f64 = 0.125;

/// Run 4 (D4): the default for `floating.leak_k` (see the field), measured with `hole-floods`.
pub const LEAK_K: f64 = 0.03;

impl FloatingTuning {
    /// Is the Spike 1 floating model on (every M3 rule may run)?
    fn spike1(&self) -> bool {
        self.model == FloatingModel::Spike1
    }

    /// C1: is a piece's mass worked out per material (Spike 1 and the setting both say so)?
    pub fn per_material(&self) -> bool {
        self.spike1() && self.density_model == DensityModel::PerMaterial
    }

    /// C3: does water push up on pieces (Spike 1 and the setting both say so)?
    pub fn buoyancy_on(&self) -> bool {
        self.spike1() && self.buoyancy
    }

    /// D2: are ships' rooms kept (in the pieces' mask, holding room water)? Spike 1's floating.
    pub fn rooms_on(&self) -> bool {
        self.spike1()
    }

    /// Run 5a (E0): can a player's dig cut a ship's hull (Spike 1 and the setting both say so)?
    pub fn ships_dig_on(&self) -> bool {
        self.spike1() && self.ships_diggable
    }

    /// Gravity everywhere S1 (G-0049): what the water's push on a floating body is multiplied by on a planet of
    /// `planet_g` (in g). Real model: exactly 1 (the push is the live pull × the water pushed aside, like weight, so
    /// the float level stays the same everywhere). ⚠ Arcade: 1 / planet_g, so the push is the one Earth's gravity
    /// would give while weight still grows with g: at 2.5 g a boat needs 2.5× the water under it and sinks. Exactly
    /// 1.0 at 1 g either way, so Earth's fingerprints don't move. WHY a floor on planet_g: at 0 g there is no pull at
    /// all (the push is 0 × this), and the floor keeps the factor finite so 0 × it stays 0, never NaN.
    pub fn push_factor(&self, planet_g: f64) -> f64 {
        match self.gravity_model {
            FloatGravityModel::Real => 1.0,
            FloatGravityModel::Arcade => 1.0 / planet_g.max(crate::gravity_here::TIMING_MIN_G),
        }
    }

    /// Gravity everywhere S1: what the water drag on a floating body is multiplied by here: √g with
    /// `drag_follows_gravity` on (the default) and the real model, else exactly 1 (before S1). WHY √g: a bob's
    /// speed grows with √g, so drag × √g damps it away in the same number of bobs on every planet. WHY 1 with
    /// arcade: the water then pushes as at 1 g, so its bob is Earth's and so is the drag that calms it.
    pub fn drag_factor(&self, here: &crate::gravity_here::GravityHere) -> f64 {
        let on = self.drag_follows_gravity && self.gravity_model == FloatGravityModel::Real;
        here.scale_when(&crate::gravity_here::FLOAT_DRAG, on)
    }

    /// Gravity everywhere S1: the room water's slosh lag here, seconds: `slosh_lag_s` × 1/√g with
    /// `slosh_follows_gravity` on (the default), else `slosh_lag_s` (before S1). Exactly `slosh_lag_s` at 1 g.
    pub fn slosh_lag_here(&self, here: &crate::gravity_here::GravityHere) -> f64 {
        self.slosh_lag_s
            * here.scale_when(&crate::gravity_here::SLOSH_LAG, self.slosh_follows_gravity)
    }

    /// Ship tests S4: the share (0–1) of a body's acceleration its room water and cargo feel; 0 with Spike 0's floating.
    pub fn thrust_share(&self) -> f64 {
        match self.spike1() && self.room_water_feels_thrust > 0.0 {
            true => self.room_water_feels_thrust.min(1.0),
            false => 0.0,
        }
    }

    /// Ship tests S4: the acceleration (g) under which room water and cargo feel no push here: × gravity, as a boat bobs
    /// as many times harder.
    pub fn feel_min_here(&self, here: &crate::gravity_here::GravityHere) -> f64 {
        self.room_water_feel_min_g.max(0.0) * here.scale(&crate::gravity_here::ROOM_FEEL_MIN)
    }
}

/// Walking aboard a ship (Spike 1 M3 slice B, plan G-0024 B2–B3). Every number here has a row in the settings table.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AboardTuning {
    /// Where a player standing on a ship is simulated: the ship's own frame (default) or ⚠ the world (Spike 0: the
    /// ship slides out from under you).
    pub frame: AboardFrame,
    /// How much of the ship's motion a player aboard feels, 0–100% (A-0018 #9: 50). 0 = the ship is a little world
    /// with its own "down"; 100 = exact (a roll pulls you along the deck, speeding up throws you back) ⚠.
    pub feel: f64,
    /// How long (s) a change of the ship's speed is spread over before you feel it (0 = at once ⚠). WHY: a ship can
    /// change speed in one tick (a scripted path, a hard landing: 300 px/s in 1/60 s is 20 g), which no footing
    /// could hold; spread over 0.25 s it's a push the feet's grip (1,800 px/s²) holds, and the whole change of speed
    /// still arrives (jump off and you fly on at the right speed).
    pub feel_smoothing_s: f64,
    /// What you keep of the ship's speed when you leave it: keep it (default), only its upward part, or nothing.
    pub jump_off: JumpOff,
    /// How heavy a player is on what they stand on: × 3.44 kg (their box full of water). 0 = weightless.
    pub player_weight: f64,
    /// How far (px) above a ship's top a jump still counts as aboard.
    pub air_reach_px: i64,
    /// How far (px) past a ship's side you step before you're back in the world (the handover's hysteresis).
    pub leave_margin_px: i64,
    /// Fix run 3 (E-0013): above the edge of space, the share (0–1) of `player_weight` a player aboard presses on
    /// their ship's deck: 0 = they can't turn a ship in space at all, 1 = as on water. Default 0.05 (Hearty: "about
    /// 5% of today's tilt"). On water and on the ground the full weight stays.
    pub player_weight_space: f64,
    /// Fix run 3 (I-0144): where E out of a seat puts you (`ship/exit_aboard.rs`): aboard if the seat's room opens
    /// outside (default, fix run 1), always aboard ⚠ (a walled-in cockpit traps you), or always beside the ship.
    pub exit_mode: SeatExit,
    /// Run 4 (E-0018): does a player aboard a ship push the world's water out of their body's space, as on the planet
    /// (on, default)? Off = before run 4: water poured onto a deck fills your box and you can swim up a pour.
    pub push_water: bool,
    /// Run 5a (E-0022): does a player standing on a deck sit exactly on its pixel grid (on, default)? Off = before
    /// run 5a: standing in shallow room water your feet could rest up to a pixel into the deck.
    pub snap_to_deck: bool,
    /// Fix run 7 (E-0032): how close (px) a player in the world must get to one of a ship's rooms through an
    /// opening (a dug hole, a doorway, a broken hull), from any side, to come aboard (`player/aboard.rs`
    /// `at_room_opening`). 0 = off (before fix run 7: you could only get aboard by standing on the hull or being
    /// wholly inside the outline, so a ship couldn't be entered from below or by swimming in at a doorway).
    pub enter_reach_px: i64,
    /// Fix run 7 (E-0037): the most px a tick a player aboard is lifted out of the world's ground (crumbs, sand) a
    /// settling ship has carried their body into (`player/aboard.rs` `ShipTerrain::unstick_px`). 256 = at once, as
    /// before fix run 7 (Hearty: "crumbs under water teleports you up").
    pub unstick_px: i64,
    /// Fix run 7 (E-0030): how far (px) round the seat getting out may look for room, level with the seat or above
    /// it and to the sides, when the usual spots beside the ship are blocked (`ship.rs` `nearest_exit_near_seat`).
    /// Nothing free that close: you stay seated and the HUD says there's no room. 0 = off (before fix run 7).
    pub exit_search_px: i64,
    /// Fix run 11 (E-0072): a player aboard is lifted out of the WORLD's ground (a hillside a sunk ship lies on)
    /// along the world's up (on, default), not the ship's own up (off: before fix run 11). On a boat lying at 57° the
    /// ship's up runs along inside the hill, so the old lift carried Hearty 3 px a tick through the ground for ever.
    pub unstick_world_up: bool,
    /// Fix run 11 (E-0072): when a player has left a ship's outline but their spot in the world is blocked, how far
    /// (px) round it to look for the nearest free spot to step off onto. 0 = off (before fix run 11: stay aboard).
    pub leave_search_px: i64,
    /// Fix run 11 (E-0072): a player aboard this far (px) outside their ship's picture with no free spot in reach is
    /// put back on the planet anyway, where the ground pushes them out straight up (logged). 0 = off: kept aboard
    /// for ever, as before fix run 11 (detector #8 "lost aboard" at 64 px).
    pub lost_px: i64,
    /// Fix run 11 (the 43 px pillar in E-0072's session): a player aboard pushes the world's water out of the same
    /// box the world sees them in, standing on their feet (on, default). Off: run 4's box round their middle, which
    /// on a tilted ship sits a few px to one side; water flowed into that strip and was pushed up over and over.
    pub push_world_box: bool,
    /// Fix run 11 (F): the test bench's `PutOnDeck` puts the player on whichever side of the ship faces up in the
    /// world (on, default: the keel of a capsized boat); off, always on the ship's own roof (under a capsized hull).
    pub deck_world_up: bool,
    /// Fix run 15 (E-0084): crumbs a bobbing ship carries into a player aboard, above their feet (on their head,
    /// against their body), are pushed out of the box, up their column or beside it (on, default:
    /// `floating/aboard_crumbs.rs`). Off = before fix run 15: the unstick lifted you up through them, a whole body
    /// height, to stand on top of the crumbs that had rested on your head.
    pub push_crumbs: bool,
    /// Fix run 15 (E-0084): crumbs at most this far (px) above the feet stay where they are and lift you (you stand on
    /// them, a 1-2 px layer as on the ground); higher ones are pushed out. 22 (the body's height) = all lift you.
    pub crumbs_lift_px: i64,
    /// Fix run 15 (E-0084): how far (px) a crumb may be pushed out of a player's box, up its column or sideways.
    /// Nowhere that close: it stays and lifts you, as before.
    pub crumb_push_px: i64,
    /// Fix run 15 (E-0084): the lift out of the world's ground (crumbs, sand) stops short of the ship's own hull, so
    /// it never pushes your head into a cabin roof (on, default). Off = before fix run 15: lifted 3 px into the roof,
    /// the next tick's lift out of the hull threw you up through it at once (29 px in Hearty's recording).
    pub unstick_not_into_hull: bool,
    /// Fix run 15 (E-0087/E-0091 follow-up, the crumbs-under-water replay): the crumb push also moves the world's
    /// sand and gravel (on, default): a ship carrying you sideways into a sand heap pushes the heap's grains out of
    /// your body instead of the unstick lifting you up through it, 3 px a tick. Off = crumbs only.
    pub push_sand: bool,
    /// Fix run 15 (pillar-over-sunk-ship, E-0065's inputs): under water there's no air to push crumbs into, so a
    /// heap on a swimmer's head stayed put when they came aboard a sunk ship and the unstick lifted them up through it
    /// (9.5 px, detector #16). On (default): a pushed crumb may swap with a water pixel (the water lands in the box,
    /// which the player's water push empties; nothing made or lost). Off: crumbs go only into air.
    pub push_crumbs_into_water: bool,
    /// I-0161 run 2 S1 finish (the crumbs-under-water replay): when grains landing under your feet lift you, the same
    /// height is cleared over your head first (on, default), so you rise by the grains' height. Off: a heap resting on
    /// your head stopped the lift's first pixel, so it went on to `unstick_px` (3) every time, up into the heap.
    pub lift_headroom: bool,
}

impl Default for AboardTuning {
    fn default() -> Self {
        AboardTuning {
            frame: AboardFrame::Ship,
            feel: 50.0,
            feel_smoothing_s: 0.25,
            jump_off: JumpOff::Keep,
            player_weight: 1.0,
            air_reach_px: 48,
            leave_margin_px: 4,
            player_weight_space: 0.05,
            exit_mode: SeatExit::Auto,
            push_water: true,
            snap_to_deck: true,
            enter_reach_px: 2,
            unstick_px: 3,
            exit_search_px: 32,
            unstick_world_up: true,
            leave_search_px: 16,
            lost_px: 32,
            push_world_box: true,
            deck_world_up: true,
            push_crumbs: true,            // fix run 15 (E-0084)
            crumbs_lift_px: 4, // fix run 15: a crumb layer you stand on, as on the ground
            crumb_push_px: 32, // fix run 15: a small heap on your head is lifted with it
            unstick_not_into_hull: true, // fix run 15 (E-0084)
            push_sand: true,   // fix run 15 (crumbs-under-water, sand as well as crumbs)
            push_crumbs_into_water: true, // fix run 15 (pillar-over-sunk-ship: under water)
            lift_headroom: true, // I-0161 run 2 S1 finish (crumbs-under-water)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::Tuning;
    use sa_net::{DebugCmd, FloatingCmd};

    /// Each floating setting goes in through `Tuning::apply` and reads back (slice A: the one key, `model`, both
    /// ways), and an action leaves the settings alone.
    #[test]
    fn every_floating_setting_round_trips_through_apply() {
        let mut t = Tuning::default();
        assert_eq!(t.floating.model, FloatingModel::Spike1, "the default");
        for m in [FloatingModel::Spike0, FloatingModel::Spike1] {
            t.apply(DebugCmd::Floating(FloatingCmd::Model(m)));
            assert_eq!(t.floating.model, m);
        }
        let before = t.floating;
        t.apply(DebugCmd::Floating(FloatingCmd::PutOnDeck {
            ship: 0,
            u: 1.0,
        }));
        assert_eq!(t.floating, before, "an action isn't a setting");
    }

    /// `Tuning` as RON (how presets and saves keep it) loads with and without the `floating` part: without it (a save
    /// or preset from before M3) it gets the defaults; with slice A's shape (no `aboard`), the model written and
    /// walking aboard's defaults; with all of it, the values written.
    #[test]
    fn tuning_ron_loads_with_and_without_floating() {
        let mut t = Tuning::default();
        t.floating.model = FloatingModel::Spike0;
        t.floating.aboard.feel = 100.0;
        let text = ron::to_string(&t).unwrap();
        let part = ",floating:(model:Spike0,aboard:(frame:Ship,feel:100.0,feel_smoothing_s:0.25,\
                    jump_off:Keep,player_weight:1.0,air_reach_px:48,leave_margin_px:4,player_weight_space:0.05,exit_mode:Auto,\
                    push_water:true,snap_to_deck:true,enter_reach_px:2,unstick_px:3,exit_search_px:32,\
                    unstick_world_up:true,leave_search_px:16,lost_px:32,push_world_box:true,deck_world_up:true,push_crumbs:true,crumbs_lift_px:4,crumb_push_px:32,unstick_not_into_hull:true,push_sand:true,push_crumbs_into_water:true,lift_headroom:true),\
                    density_model:PerMaterial,buoyancy:true,water_drag:1.0,settle_afloat:false,\
                    room_water_weight:true,slosh_lag_s:0.3,leak_speed:1.0,leak_k:0.03,leak_cap:32,settle_on_ships:false,\
                    ships_diggable:true,dig_every_ticks:6,ships_can_sink:true,unsinkable_max_pct:90.0,room_water_min_g:0.1,\
                    own_splash_px:0,own_splash_speed:30.0,water_out_beside:true,back_hole_rate:0.125,beside_max_rise_px:3,dug_holes_stay_outside:true,\
                    slope_buoyancy_px:48,wall_less_rooms_go:true,spin_watch_hands_off_s:2.0,\
                    gravity_model:Real,drag_follows_gravity:true,slosh_follows_gravity:true,depth_watch_still_s:2.0,\
                    powder_ground_px:32,pour_rate:1.0,pour_max_angle_deg:60.0,room_water_fits_bodies:true,\
                    room_water_floats_bodies:true,crate_net_hull_only:true,falling_water_lifts:false,\
                    room_water_feels_thrust:1.0,room_water_feel_min_g:0.2,spill_covered:true,water_meet:MassMet,meet_speed:120.0)";
        assert!(text.contains(part), "{text}");
        let back: Tuning = ron::from_str(&text).unwrap();
        assert_eq!(back.floating, t.floating);
        // Slice B's saves: no slice C or D fields (nor run 4's, run 5a's, run 6a's, fix run 8's or part B's); they get their defaults.
        let slice_b = text.replace(
            ",density_model:PerMaterial,buoyancy:true,water_drag:1.0,settle_afloat:false,\
             room_water_weight:true,slosh_lag_s:0.3,leak_speed:1.0,leak_k:0.03,leak_cap:32,settle_on_ships:false,\
             ships_diggable:true,dig_every_ticks:6,ships_can_sink:true,unsinkable_max_pct:90.0,room_water_min_g:0.1,\
             own_splash_px:0,own_splash_speed:30.0,water_out_beside:true,back_hole_rate:0.125,beside_max_rise_px:3,dug_holes_stay_outside:true,\
             slope_buoyancy_px:48,wall_less_rooms_go:true,spin_watch_hands_off_s:2.0,\
             gravity_model:Real,drag_follows_gravity:true,slosh_follows_gravity:true,depth_watch_still_s:2.0,\
             powder_ground_px:32,pour_rate:1.0,pour_max_angle_deg:60.0,room_water_fits_bodies:true,\
             room_water_floats_bodies:true,crate_net_hull_only:true,falling_water_lifts:false,\
             room_water_feels_thrust:1.0,room_water_feel_min_g:0.2,spill_covered:true,water_meet:MassMet,meet_speed:120.0",
            "",
        );
        let back: Tuning = ron::from_str(&slice_b).unwrap();
        assert_eq!(back.floating, t.floating);
        // Slice A's saves: the model only.
        let slice_a = text.replace(part, ",floating:(model:Spike0)");
        let back: Tuning = ron::from_str(&slice_a).unwrap();
        assert_eq!(back.floating.model, FloatingModel::Spike0);
        assert_eq!(back.floating.aboard, AboardTuning::default());
        // Saves from before M3: nothing.
        let old = text.replace(part, "");
        assert!(
            !old.contains("floating"),
            "the old-save shape has no floating part"
        );
        let back: Tuning = ron::from_str(&old).unwrap();
        assert_eq!(back.floating, FloatingTuning::default());
    }
}
