//! Wind and weather settings (Spike 1 M4; `wind/tuning.rs`), on the F5 **Wind** tab (`apps/mq_client`
//! `debug_panel/wind_tab.rs`). Slice 1: the weather, and the shape of the wind; slice 2: what it pushes.
//! Labels stay ≤ 33 characters, counting the ` (!)` of a risky row.

use super::{TuningRow, choice_row};
use crate::wind::{Storms, WeatherForce, WindModel, WindPlayerModel, WindPlayers, WindPushes};

/// Said by every state's wind speed.
const FAST: &str = "above 300: stronger than the game is tuned for";

/// The rows, in the order they appear.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        choice_row!("wind.model", WindModel, wind.model)
            .label("wind")
            .help("Off: no wind anywhere, exactly the game before wind (for comparing). On: the weather below blows."),
        choice_row!("weather.force", WeatherForce, weather.force)
            .label("weather")
            .help("Auto: worked out from the planet's seed and the clock, never straight from calm to a heavy storm or back. Pick one to hold it. It blows in over a time that depends on how big the change is."),
        choice_row!("weather.storms", Storms, weather.storms)
            .label("storms in auto weather (!)")
            .help("How often automatic weather is a storm: never, 8 slots in 100, or 20 in 100. Some of them are heavy ones: see below.")
            .risk("often: storms come and go a lot"),
        TuningRow::float("weather.slot_s", 60.0, 3600.0, |t| &mut t.weather.slot_s)
            .label("each weather lasts (s)")
            .help("How long automatic weather keeps one kind before the next is drawn, its change included. 300 = five minutes. No change ever takes longer than this."),
        TuningRow::float("weather.change_s", 0.0, 300.0, |t| &mut t.weather.change_s)
            .label("one step of change takes (s) (!)")
            .help("How long a small change takes, such as windy to storm. Bigger ones take longer: at 45, a storm needs 2 minutes to calm down and a heavy storm 2 and a half.")
            .risk("0: the wind jumps"),
        TuningRow::float("weather.calm", 0.0, 600.0, |t| &mut t.weather.calm)
            .label("calm wind (px/s) (!)")
            .help("How hard it blows when calm. 0 = not at all, exactly as with wind off.")
            .risk(FAST),
        TuningRow::float("weather.breezy", 0.0, 600.0, |t| &mut t.weather.breezy)
            .label("breezy wind (px/s) (!)")
            .help("How hard it blows when breezy, up at the full-wind height below. You run at 100 px/s.")
            .risk(FAST),
        TuningRow::float("weather.windy", 0.0, 600.0, |t| &mut t.weather.windy)
            .label("windy wind (px/s) (!)")
            .help("How hard it blows when windy, up at the full-wind height below. You run at 100 px/s.")
            .risk(FAST),
        TuningRow::float("weather.storm", 0.0, 600.0, |t| &mut t.weather.storm)
            .label("storm wind (px/s) (!)")
            .help("How hard it blows in a storm, up at the full-wind height below. You run at 100 px/s.")
            .risk(FAST),
        TuningRow::float("weather.calm_gusts", 0.0, 1.0, |t| &mut t.weather.calm_gusts)
            .label("calm gusts (0-1)")
            .help("How much calm weather gusts, if you gave it any wind. 0 = steady, 1 = from nothing to double."),
        TuningRow::float("weather.breezy_gusts", 0.0, 1.0, |t| &mut t.weather.breezy_gusts)
            .label("breezy gusts (0-1)")
            .help("How much breezy weather gusts: 0.2 = up to 20% stronger or weaker as gusts roll past."),
        TuningRow::float("weather.windy_gusts", 0.0, 1.0, |t| &mut t.weather.windy_gusts)
            .label("windy gusts (0-1)")
            .help("How much windy weather gusts: 0.35 = up to 35% stronger or weaker as gusts roll past."),
        TuningRow::float("weather.storm_gusts", 0.0, 1.0, |t| &mut t.weather.storm_gusts)
            .label("storm gusts (0-1)")
            .help("How much a storm gusts: 0.4 = up to 40% stronger or weaker as gusts roll past."),
        // Slice 4b: heavy storms and drizzle.
        TuningRow::float("weather.heavy", 0.0, 600.0, |t| &mut t.weather.heavy)
            .label("heavy storm wind (px/s) (!)")
            .help("How hard it blows in a heavy storm, up at the full-wind height below. You run at 100 px/s.")
            .risk(FAST),
        TuningRow::float("weather.heavy_gusts", 0.0, 1.0, |t| &mut t.weather.heavy_gusts)
            .label("heavy storm gusts (0-1)")
            .help("How much a heavy storm gusts: 0.45 = up to 45% stronger or weaker as gusts roll past."),
        TuningRow::float("weather.drizzle_least", 0.0, 600.0, |t| &mut t.weather.drizzle_least)
            .label("drizzle wind, least (px/s) (!)")
            .help("Every drizzle rolls its own wind between this and the next number, usually near this one. Make them the same for the same wind every time.")
            .risk(FAST),
        TuningRow::float("weather.drizzle_most", 0.0, 600.0, |t| &mut t.weather.drizzle_most)
            .label("drizzle wind, most (px/s) (!)")
            .help("The hardest a drizzle can blow. One drizzle in five gets above two thirds of the way here.")
            .risk(FAST),
        TuningRow::float("weather.drizzle_gusts", 0.0, 1.0, |t| &mut t.weather.drizzle_gusts)
            .label("drizzle gusts (0-1)")
            .help("How much a drizzle's wind gusts: 0.2 = up to 20% stronger or weaker as gusts roll past."),
        TuningRow::float("weather.drizzle_rain", 0.0, 5.0, |t| &mut t.weather.drizzle_rain)
            .label("drizzle's rain (1 = a storm's)")
            .help("How much rain a drizzle has: 0.33 = a third of an ordinary storm's, 0 = none. Rain is only a picture."),
        TuningRow::float("weather.storm_rain", 0.0, 5.0, |t| &mut t.weather.storm_rain)
            .label("storm's rain (1 = normal)")
            .help("How much rain a storm has. Above 1 it comes down in long, fast drops too. Rain is only a picture."),
        TuningRow::float("weather.heavy_rain", 0.0, 5.0, |t| &mut t.weather.heavy_rain)
            .label("heavy storm rain (1 = a storm's)")
            .help("How much rain a heavy storm has: 3 = three times an ordinary storm's. Rain is only a picture."),
        TuningRow::float("weather.drizzle_dark", 0.0, 1.5, |t| &mut t.weather.drizzle_dark)
            .label("drizzle's dark sky (0-1.5)")
            .help("How grey the sky gets in a drizzle: 0 = clear, 1 = as dark as in a storm."),
        TuningRow::float("weather.storm_dark", 0.0, 1.5, |t| &mut t.weather.storm_dark)
            .label("storm's dark sky (0-1.5)")
            .help("How dark the sky gets in a storm: 0 = clear, 1 = normal, 1.5 = the darkest."),
        TuningRow::float("weather.heavy_dark", 0.0, 1.5, |t| &mut t.weather.heavy_dark)
            .label("heavy storm's dark sky (0-1.5)")
            .help("How dark the sky gets in a heavy storm: 1 = as in a storm, 1.5 = the darkest."),
        TuningRow::float("weather.heavy_share", 0.0, 1.0, |t| &mut t.weather.heavy_share)
            .label("heavy ones among storms (0-1)")
            .help("How many of automatic weather's storms are heavy ones: 0.25 = one in four, 0 = none."),
        TuningRow::float("weather.drizzle_share", 0.0, 1.0, |t| &mut t.weather.drizzle_share)
            .label("drizzle in auto weather (0-1)")
            .help("How much of automatic weather's time without a storm it drizzles: 0.13 = about one slot in eight."),
        TuningRow::float("wind.strength", 0.0, 3.0, |t| &mut t.wind.strength)
            .label("wind strength (x) (!)")
            .help("Makes every weather's wind stronger or weaker: 0.5 = half, 2 = double, 0 = none.")
            .risk("above 2: storms blow at over 400 px/s"),
        TuningRow::float("wind.ground_share", 0.0, 1.0, |t| &mut t.wind.ground_share)
            .label("wind at the ground (0-1)")
            .help("How much of the wind blows down at the planet's average ground: 0.6 = 60% of what it is higher up."),
        TuningRow::float("wind.full_height", 0.0, 4000.0, |t| &mut t.wind.full_height)
            .label("full wind from height (px)")
            .help("How high above the average ground the wind reaches its full speed. 0 = full wind all the way down."),
        TuningRow::float("wind.gust_big", 64.0, 4096.0, |t| &mut t.wind.gust_big)
            .label("big gusts' size (px)")
            .help("How wide the big gusts are as they roll across the land with the wind. A block is 8 px."),
        TuningRow::float("wind.gust_small", 16.0, 512.0, |t| &mut t.wind.gust_small)
            .label("small gusts' size (px)")
            .help("How wide the small gusts riding on the big ones are."),
        TuningRow::switch("wind.shelter", |t| &mut t.wind.shelter)
            .label("hills and walls shelter")
            .help("On: no wind under a roof or right behind a wall or hill. Off: it blows the same indoors and out."),
        TuningRow::float("wind.shelter_reach", 16.0, 256.0, |t| &mut t.wind.shelter_reach)
            .label("shelter reaches (px)")
            .help("How far downwind of a tall wall or hill you are still sheltered, less and less with distance. A low one shelters only 8 px for each pixel it stands above you."),
        TuningRow::float("wind.roof_reach", 16.0, 1024.0, |t| &mut t.wind.roof_reach)
            .label("a roof counts up to (px)")
            .help("How far above you a roof (or the top of a wall) may be and still keep the wind off. A platform higher up than this leaves the ground below it windy. 256 = 32 blocks."),
        // Slice 2: what it pushes.
        choice_row!("wind.pushes", WindPushes, wind.pushes)
            .label("wind pushes")
            .help("Which bodies the wind pushes. Every body: loose pieces, rafts, crates, boats and ships. A full ship is blown about like an empty one for now."),
        TuningRow::float("wind.body_push", 0.0, 3.0, |t| &mut t.wind.body_push)
            .label("push on bodies (x) (!)")
            .help("How hard the wind pushes bodies: 1 = as hard as the air that slows a falling ship.")
            .risk("high: crates, rafts and boats blow away"),
        TuningRow::float("wind.wake_accel", 20.0, 900.0, |t| &mut t.wind.wake_accel)
            .label("push that wakes a body (!)")
            .help("Something resting on the ground is only looked at again when the wind would push it this hard (px/s²). A block slides at about 630.")
            .risk("low: loose pieces keep waking in a storm, which slows the game"),
        TuningRow::float("wind.wake_afloat", 0.1, 20.0, |t| &mut t.wind.wake_afloat)
            .label("drift that wakes a boat (px/s)")
            .help("Something floating at rest wakes when the wind would make it drift at least this fast."),
        choice_row!("wind.players", WindPlayers, wind.players)
            .label("wind moves players (!)")
            .help("Walking and in the air: a heavy storm slows you walking into it and carries your jumps; standing still you stay put. Always: it carries you on foot too. Not in water, in a seat, under a roof or in a cabin. An ordinary storm is too weak: see 'too weak to move you below'.")
            .risk("always: you slide while standing still"),
        choice_row!("wind.player_model", WindPlayerModel, wind.player_model)
            .label("how it moves players (!)")
            .help("Steer: with no keys you drift, and you can always fight it. Drift: it carries you on top of your own speed. Force: a real push that builds up.")
            .risk("force: a storm can fling you"),
        TuningRow::float("wind.player_share", 0.0, 1.0, |t| &mut t.wind.player_share)
            .label("players get (0-1) (!)")
            .help("How much of the wind's speed you get with steer and drift: 0.5 = half.")
            .risk("1: no jumping against a storm"),
        TuningRow::float("wind.particles", 0.0, 10.0, |t| &mut t.wind.particles)
            .label("flying pixels follow it (/s)")
            .help("How quickly splashes, chips and crumbs in the air take on the wind's speed. 0 = not at all. Spray off a hull has its own air drag instead."),
        // Slice 2b: wind on foot.
        TuningRow::float("wind.player_from", 0.0, 600.0, |t| &mut t.wind.player_from)
            .label("too weak to move you below (!)")
            .help("Weather whose steady wind (px/s, gusts not counted) is this or less does nothing to players. A storm is 160, a heavy storm 200. Local winds, such as a fan's, always count.")
            .risk("low: every breeze pushes your jumps about"),
        TuningRow::float("wind.player_full", 0.0, 600.0, |t| &mut t.wind.player_full)
            .label("full hold on you from (px/s)")
            .help("From this steady wind on you feel all of it; between the number above and this one it takes hold bit by bit, so a change of weather never jolts you."),
        TuningRow::float("wind.walk_against", 0.0, 1.0, |t| &mut t.wind.walk_against)
            .label("slower into the wind (0-1) (!)")
            .help("How much slower you walk into a heavy storm: 0.25 = a quarter, 0 = not at all. Gusts and stronger wind slow you more; you always keep a tenth of your speed.")
            .risk("high: you hardly get anywhere against a heavy storm"),
        TuningRow::float("wind.walk_with", 0.0, 1.0, |t| &mut t.wind.walk_with)
            .label("faster with the wind (0-1)")
            .help("How much faster you walk with a heavy storm at your back: 0.05 = a twentieth, 0 = not at all. Gusts and stronger wind help more."),
    ]
}
