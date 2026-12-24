//! # The wind: one field the whole world shares (Spike 1 M4, slice 1)
//!
//! **What it's for.** Wind is a *formula*, not something stored: ask it "how hard does it blow at this spot on this
//! tick?" and it answers from the planet's seed, the clock and a few settings. So the server and every player's window
//! work out the very same wind by themselves, and it costs no network traffic at all. Everything that will ever feel
//! wind (falling pieces, players, splashes, sand, waves, grass, sails, windmills) asks this ONE sampler.
//!
//! ```text
//!   seed + tick + settings ──► weather.rs: calm / breezy / windy / storm now, blended across a change
//!                                   │ base speed (px/s, + = blowing right), gust layers
//!                                   ▼
//!   place (x, y) ───────────► field.rs:  sources  +  base × height × gust × shelter   ──► WindSample
//!                                   ▲                                  ▲
//!   sources.rs: a list of local winds (fans later; scripts now)        │
//!   shelter.rs: "what is solid just above here, or upwind?" ───────────┘  (roofs, hills and walls block the wind)
//! ```
//!
//! **This is the field only.** The server's `wind/` folder does the pushing: bodies, players in the air and flying pixels
//! since slice 2; waves and sand come in slice 3. Grass (slice 4) is drawn by each window.
//!
//! **The same bits on every PC.** Only + − × ÷, `floor`, comparisons and the world generator's own noise
//! ([`sa_world::noise`]) are used here: no `sin`, `cos` or `exp`, whose last bit can differ between machines. The clock
//! is the tick number, a whole number every player already has.
//!
//! Prior art (ideas only, nothing copied): Ghost of Tsushima's two scrolling gust layers and one wind for everything;
//! Veloren's weather from noise of place and time with a list of local overrides (GPL-3.0); Terraria's and Starbound's
//! easing between states instead of jumping.

pub mod field;
pub mod shelter;
pub mod sources;
pub mod weather;

pub use field::{FieldRules, WindField, WindSample};
pub use shelter::{ShelterMap, ShelterReach};
pub use sources::WindSource;
pub use weather::{GustLayer, WeatherChange, WeatherNow, WeatherRules, WeatherState, WindThen};

/// Ticks in a second (the game's fixed clock).
pub const TICKS_PER_S: f64 = 60.0;

/// An S-shaped blend from 0 to 1 (0 and 1 outside), so a change starts and ends gently. Only + − ×.
pub(crate) fn smooth01(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
