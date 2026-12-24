//! # Wind and weather settings (Spike 1 M4, slice 1)
//!
//! **What it's for.** The numbers behind the F5 **Wind** tab, and the one place they are turned into what the wind
//! formula (`sa_sim::wind`) needs. The host's server and a guest's window both call the functions at the bottom with
//! the same settings, seed and tick, so they get the same wind to the last bit without a message about it.
//!
//! ```text
//!   WeatherTuning (force, slots, each state's speed) ─┐
//!   WindTuning (on/off, strength, height, gusts, …) ──┼─► Tuning::weather_rules / field_rules ──► sa_sim::wind
//!   Tuning.planet (the average ground line) ──────────┘
//! ```
//!
//! Slice 1 brought the settings that change the wind itself, slice 2 what it pushes (`wind.pushes`, `wind.players`, …).
//! Waves and lifted sand come with the slice that makes them, so no row on the tab does nothing.
//!
//! Saved with the world as part of `Tuning`. An older save has neither struct and gets the defaults: wind on, weather
//! from the seed. One from between slices 1 and 4b has a storm of 200 px/s: [`WeatherTuning::bring_up_to_date`].

use crate::Tuning;
use crate::tuning_table::split_struct;
use sa_net::Choices;
use sa_sim::wind::{
    FieldRules, ShelterReach, TICKS_PER_S, WeatherChange, WeatherNow, WeatherRules, WeatherState,
};
use sa_world::WorldSize;
use serde::{Deserialize, Serialize};

/// Is there any wind at all (setting `wind.model`)?
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindModel {
    /// The weather blows (default).
    #[default]
    On,
    /// No wind anywhere, local sources included: exactly the game before M4.
    Off,
}

impl Choices for WindModel {
    const CHOICES: &'static [Self] = &[WindModel::On, WindModel::Off];
    fn label(self) -> &'static str {
        match self {
            WindModel::On => "on",
            WindModel::Off => "off",
        }
    }
}

/// Which weather it is (setting `weather.force`; a scenario's `weather:` line sets the same thing). **Append only:** its
/// place here is its number in messages. The menu's order is `CHOICES` below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherForce {
    /// From the planet's seed and the clock (default).
    #[default]
    Auto,
    /// One weather, held until it is changed again.
    Calm,
    Breezy,
    Windy,
    Storm,
    // Slice 4b:
    Drizzle,
    HeavyStorm,
}

impl WeatherForce {
    /// The weather it holds (None = the seed decides).
    pub fn held(self) -> Option<WeatherState> {
        match self {
            WeatherForce::Auto => None,
            WeatherForce::Calm => Some(WeatherState::Calm),
            WeatherForce::Breezy => Some(WeatherState::Breezy),
            WeatherForce::Windy => Some(WeatherState::Windy),
            WeatherForce::Storm => Some(WeatherState::Storm),
            WeatherForce::Drizzle => Some(WeatherState::Drizzle),
            WeatherForce::HeavyStorm => Some(WeatherState::HeavyStorm),
        }
    }
}

impl Choices for WeatherForce {
    /// Auto, then every weather in the order of `WeatherState::MENU` (a test checks that).
    const CHOICES: &'static [Self] = &[
        WeatherForce::Auto,
        WeatherForce::Calm,
        WeatherForce::Breezy,
        WeatherForce::Windy,
        WeatherForce::Drizzle,
        WeatherForce::Storm,
        WeatherForce::HeavyStorm,
    ];
    fn label(self) -> &'static str {
        match self.held() {
            None => "auto",
            Some(state) => state.name(),
        }
    }
}

/// How often automatic weather is a storm (setting `weather.storms`; `weather.heavy_share` of them are heavy ones).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Storms {
    Off,
    /// 8 slots in 100 (default).
    #[default]
    Rare,
    /// ⚠ 20 in 100.
    Often,
}

impl Storms {
    /// The share of slots that are storms (0 to 1).
    pub fn share(self) -> f64 {
        match self {
            Storms::Off => 0.0,
            Storms::Rare => 0.08,
            Storms::Often => 0.2,
        }
    }
}

impl Choices for Storms {
    const CHOICES: &'static [Self] = &[Storms::Off, Storms::Rare, Storms::Often];
    fn label(self) -> &'static str {
        match self {
            Storms::Off => "off",
            Storms::Rare => "rare (8%)",
            Storms::Often => "often (20%)",
        }
    }
}

/// Which bodies the wind pushes (setting `wind.pushes`; `wind/bodies.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindPushes {
    /// Loose pieces, rafts, crates, boats and ships (default).
    #[default]
    EveryBody,
    /// Not what broke off the ground.
    ShipsAndCrates,
    Nothing,
}

impl Choices for WindPushes {
    const CHOICES: &'static [Self] = &[
        WindPushes::EveryBody,
        WindPushes::ShipsAndCrates,
        WindPushes::Nothing,
    ];
    fn label(self) -> &'static str {
        match self {
            WindPushes::EveryBody => "every body",
            WindPushes::ShipsAndCrates => "ships and crates",
            WindPushes::Nothing => "nothing",
        }
    }
}

/// When the wind moves players (setting `wind.players`; `wind/players.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindPlayers {
    Never,
    /// It carries you while you jump or fall, and makes walking slower or faster (slice 2b); standing still you stay
    /// put (default). WHY the name: before slice 2b it was only in the air, and saves hold the name.
    #[default]
    InTheAir,
    /// ⚠ It carries you standing and walking too.
    Always,
}

impl Choices for WindPlayers {
    const CHOICES: &'static [Self] = &[
        WindPlayers::Never,
        WindPlayers::InTheAir,
        WindPlayers::Always,
    ];
    fn label(self) -> &'static str {
        match self {
            WindPlayers::Never => "never",
            WindPlayers::InTheAir => "walking and in the air",
            WindPlayers::Always => "always",
        }
    }
}

/// How the wind moves players (setting `wind.player_model`; each explained in `wind/players.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindPlayerModel {
    /// It shifts the speed your keys ease you toward (default).
    #[default]
    Steer,
    /// It carries you; your own speed stays as it was.
    Drift,
    /// ⚠ A real push, as on a block.
    Force,
}

impl Choices for WindPlayerModel {
    const CHOICES: &'static [Self] = &[
        WindPlayerModel::Steer,
        WindPlayerModel::Drift,
        WindPlayerModel::Force,
    ];
    fn label(self) -> &'static str {
        match self {
            WindPlayerModel::Steer => "steer",
            WindPlayerModel::Drift => "drift",
            WindPlayerModel::Force => "force",
        }
    }
}

/// The wind's own settings (`wind.*`; ranges in `tuning_table/wind.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindTuning {
    pub model: WindModel,
    /// Multiplies every weather's wind (default 1; 0 to 3).
    pub strength: f64,
    /// Hills, walls and roofs block the wind (default on).
    pub shelter: bool,
    /// The furthest anything shelters downwind of it (px, default 96).
    pub shelter_reach: f64,
    /// How far up a roof (or a wall's top) may be and still shelter (px, default 256): a platform in orbit doesn't.
    pub roof_reach: f64,
    /// The wind at the ground compared with higher up (0 to 1, default 0.6), and how high it blows fully (px, 400).
    pub ground_share: f64,
    pub full_height: f64,
    /// The size of the big and the small gusts rolling across the land (px, default 512 and 96).
    pub gust_big: f64,
    pub gust_small: f64,
    /// Slice 2: which bodies it pushes, and how hard (× the air's own push, default 1; 0 to 3).
    pub pushes: WindPushes,
    pub body_push: f64,
    /// A sleeping body on the ground wakes when the wind would push it this hard (px/s², default 135, × gravity); one
    /// afloat when the wind would make it drift this fast (px/s, default 1).
    pub wake_accel: f64,
    pub wake_afloat: f64,
    /// When and how it moves players, and the share of its speed they get (0 to 1, default 0.5).
    pub players: WindPlayers,
    pub player_model: WindPlayerModel,
    pub player_share: f64,
    /// How quickly flying pixels take on its speed (the share of the difference a second, default 2).
    pub particles: f64,
    // ---- Slice 2b: wind on foot ----
    /// A steady weather wind up to `player_from` (px/s, default 170: above a storm's 160) does nothing to a player; it
    /// takes hold bit by bit up to `player_full` (default 200, a heavy storm's). Local winds always count.
    pub player_from: f64,
    pub player_full: f64,
    /// How much slower you walk into a heavy storm (0 to 1, default 0.25) and how much faster with it (default 0.05).
    pub walk_against: f64,
    pub walk_with: f64,
}

impl WindTuning {
    /// Slice 2b: how much of a steady weather wind of `steady` px/s (either way) reaches players: 0 up to `player_from`,
    /// 1 from `player_full` on, a straight line between. WHY the steady wind and not the gusts: a storm's gusts pass
    /// 200 px/s, and a wind that takes hold only in gusts would feel like stumbling.
    pub fn hold_on_players(&self, steady: f64) -> f64 {
        let (steady, from) = (steady.abs(), self.player_from);
        let ease = self.player_full - from;
        if steady <= from {
            0.0
        } else if ease <= 0.0 {
            1.0
        } else {
            ((steady - from) / ease).min(1.0)
        }
    }
}

impl Default for WindTuning {
    fn default() -> Self {
        WindTuning {
            model: WindModel::On,
            strength: 1.0,
            shelter: true,
            shelter_reach: 96.0,
            roof_reach: 256.0,
            ground_share: 0.6,
            full_height: 400.0,
            gust_big: 512.0,
            gust_small: 96.0,
            pushes: WindPushes::EveryBody,
            body_push: 1.0,
            wake_accel: 135.0,
            wake_afloat: 1.0,
            players: WindPlayers::InTheAir,
            player_model: WindPlayerModel::Steer,
            player_share: 0.5,
            particles: 2.0,
            player_from: 170.0,
            player_full: 200.0,
            walk_against: 0.25,
            walk_with: 0.05,
        }
    }
}

/// The weather's settings (`weather.*`; ranges in `tuning_table/wind.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherTuning {
    pub force: WeatherForce,
    pub storms: Storms,
    /// How long each weather lasts, and how long one step of change takes (seconds, default 300 and 45). A step is
    /// windy to storm; bigger changes take longer (`sa_sim` `wind/weather.rs`, `length_of`).
    pub slot_s: f64,
    pub change_s: f64,
    /// Each weather's wind where it blows fully (px/s, default 0, 40, 100, 160; running is 100).
    pub calm: f64,
    pub breezy: f64,
    pub windy: f64,
    pub storm: f64,
    /// How much each weather gusts (0 to 1, default 0, 0.2, 0.35, 0.4).
    pub calm_gusts: f64,
    pub breezy_gusts: f64,
    pub windy_gusts: f64,
    pub storm_gusts: f64,
    // ---- Slice 4b: heavy storms and drizzle ----
    /// A heavy storm's wind and gusts (default 200 px/s and 0.45: what a storm had before slice 4b).
    pub heavy: f64,
    pub heavy_gusts: f64,
    /// A drizzle rolls its wind each time, somewhere between these two (px/s, default 10 and 150), usually near the
    /// least; and how much it gusts (default 0.2).
    pub drizzle_least: f64,
    pub drizzle_most: f64,
    pub drizzle_gusts: f64,
    /// How hard it rains in each (a storm = 1; default 0.33, 1, 3). Looks only, but a change's length counts it too, so
    /// it is the world's setting and not each window's.
    pub drizzle_rain: f64,
    pub storm_rain: f64,
    pub heavy_rain: f64,
    /// How dark the sky gets in each (a storm = 1; default 0.3, 1, 1.2). Looks only. WHY not darker: from about 1.28 on
    /// the whole sky is one flat colour, and it looks like night.
    pub drizzle_dark: f64,
    pub storm_dark: f64,
    pub heavy_dark: f64,
    /// In automatic weather: how many of the storms are heavy ones, and how many of the slots without a storm drizzle
    /// (0 to 1, default 0.25 and 0.13).
    pub heavy_share: f64,
    pub drizzle_share: f64,
    /// Not a setting (no F5 row): when a person last changed the weather and what was blowing then, so the change
    /// eases in from it, on every window and after a load. Written only by the server (`wind.rs`).
    pub change: WeatherChange,
}

impl Default for WeatherTuning {
    fn default() -> Self {
        WeatherTuning {
            force: WeatherForce::Auto,
            storms: Storms::Rare,
            slot_s: 300.0,
            change_s: 45.0,
            calm: 0.0,
            breezy: 40.0,
            windy: 100.0,
            storm: 160.0,
            calm_gusts: 0.0,
            breezy_gusts: 0.2,
            windy_gusts: 0.35,
            storm_gusts: 0.4,
            heavy: 200.0,
            heavy_gusts: 0.45,
            drizzle_least: 10.0,
            drizzle_most: 150.0,
            drizzle_gusts: 0.2,
            drizzle_rain: 0.33,
            storm_rain: 1.0,
            heavy_rain: 3.0,
            drizzle_dark: 0.3,
            storm_dark: 1.0,
            heavy_dark: 1.2,
            heavy_share: 0.25,
            drizzle_share: 0.13,
            change: WeatherChange::default(),
        }
    }
}

/// What a storm was before slice 4b: its wind (px/s) and its gusts.
const OLD_STORM: (f64, f64) = (200.0, 0.45);

impl WeatherTuning {
    /// Start a world in this weather, at once (no easing in): a scenario's `weather:` line.
    pub fn start_with(&mut self, force: WeatherForce) {
        self.force = force;
        self.change = WeatherChange::default();
    }

    /// Bring the weather numbers of an older save or preset up to date. `tuning_text` is the text they were read from.
    ///
    /// WHY: every save holds every number, so one from before slice 4b says "a storm blows at 200" even if nobody ever
    /// touched that. Its storms should be today's (160). A number somebody did change by hand stays theirs. Old = the
    /// text has a weather with no heavy storm in it: a save made since always has one, so a storm set to 200 today
    /// stays 200.
    pub fn bring_up_to_date(&mut self, tuning_text: &str) {
        if !text_has_old_weather(tuning_text) {
            return;
        }
        let today = WeatherTuning::default();
        if self.storm == OLD_STORM.0 {
            self.storm = today.storm;
        }
        if self.storm_gusts == OLD_STORM.1 {
            self.storm_gusts = today.storm_gusts;
        }
    }
}

/// Does this tuning text have weather numbers from before heavy storms?
fn text_has_old_weather(tuning_text: &str) -> bool {
    let entry = |text: &str, name: &str| {
        let all = split_struct(text)?;
        all.into_iter().find(|(n, _)| n == name).map(|(_, v)| v)
    };
    entry(tuning_text, "weather")
        .is_some_and(|w| entry(&w, "storm").is_some() && entry(&w, "heavy").is_none())
}

impl Tuning {
    /// What the weather timeline needs (`sa_sim::wind::weather`), with the wind's strength counted in. The lists are in
    /// the order of `WeatherState::ALL`: calm, breezy, windy, storm, drizzle, heavy storm.
    pub fn weather_rules(&self) -> WeatherRules {
        let w = &self.weather;
        let ticks = |s: f64| (s * TICKS_PER_S).round().max(0.0) as u64;
        let speeds = [w.calm, w.breezy, w.windy, w.storm, w.drizzle_least, w.heavy];
        WeatherRules {
            held: w.force.held(),
            speeds_px_s: speeds.map(|v| v * self.wind.strength),
            drizzle_most_px_s: w.drizzle_most * self.wind.strength,
            gusts: [
                w.calm_gusts,
                w.breezy_gusts,
                w.windy_gusts,
                w.storm_gusts,
                w.drizzle_gusts,
                w.heavy_gusts,
            ],
            rain: [0.0, 0.0, 0.0, w.storm_rain, w.drizzle_rain, w.heavy_rain],
            dark: [0.0, 0.0, 0.0, w.storm_dark, w.drizzle_dark, w.heavy_dark],
            storm_share: w.storms.share(),
            heavy_share: w.heavy_share,
            drizzle_share: w.drizzle_share,
            slot_ticks: ticks(w.slot_s).max(1),
            change_ticks: ticks(w.change_s),
            change: w.change,
        }
    }

    /// The weather on `tick` of the planet with this seed: the same on every PC with these settings. A later tick is a
    /// forecast (as long as nobody touches the weather).
    pub fn weather_at(&self, seed: u64, tick: u64) -> WeatherNow {
        match self.wind.model {
            WindModel::On => self.weather_rules().at(seed, tick),
            WindModel::Off => WeatherNow::NONE,
        }
    }

    /// What the wind field needs for the planet with this seed and size (`sa_sim::wind::field`).
    pub fn field_rules(&self, seed: u64, size: WorldSize) -> FieldRules {
        let w = &self.wind;
        FieldRules {
            seed,
            width_px: size.width_px() as f64,
            ground_y_px: self.planet.ground_y_px,
            ground_share: w.ground_share,
            full_height_px: w.full_height,
            gust_big_px: w.gust_big,
            gust_small_px: w.gust_small,
            shelter: ShelterReach {
                wall_px: w.shelter_reach,
                roof_px: w.roof_reach,
            },
        }
    }
}
