//! # Spike 1 M2 water settings (plan G-0023)
//!
//! **What it's for.** The water choices milestone M2 adds (Hearty's rule: options for everything, ⚠ on the ones that
//! can surprise). They all decide what the world does, so the game sends them to the server as F5 commands when a
//! world starts (`apps/mq_client/src/water_settings.rs`), and the F5 Water tab can change them live.
//!
//! ```text
//!  water.model               Spike 1 | Spike 0                 ──► DebugCmd::Water(Model)            (server)
//!  water.levelling_speed     off | slow | medium | fast        ──► DebugCmd::Water(Levelling)
//!  water.rescans_per_tick    8–128, default 24                 ──► DebugCmd::Water(RescansPerTick)
//!  water.level_tolerance_px  1–8, default 2                    ──► DebugCmd::Water(LevelTolerancePx)
//!  water.falling_speeds_up   on | off                          ──► DebugCmd::Water(FallingSpeedsUp)
//!  water.fall_top_speed      210–1,200 px/s, default 600       ──► DebugCmd::Water(FallTopSpeed)
//!  water.waves               off | calm | lively               ──► DebugCmd::Water(Waves)              (run 2)
//!  water.currents            on | off                          ──► DebugCmd::Water(Currents)
//!  water.currents_push       off | gently | ⚠ strongly         ──► DebugCmd::Water(CurrentsPush)
//! ```
//!
//! The "side by side" model (plan F2) was cut in run 2 (the plan's cut order). The sea level is not here: it's world
//! generation, so it's a scenario field (`planet.sea_level_px`).

use crate::{SettingDef, Value};

/// The Spike 1 M2 water settings.
pub fn water_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "water.model",
            category: "Water",
            label: "Water rules",
            help: "Spike 1: water finds one level through U-bends and tanks, and falling water speeds up. Spike 0: the old water, pixel by pixel (U-bends never level). Switch to compare.",
            default: Value::Choice("Spike 1".into()),
            range: None,
            choices: &["Spike 1", "Spike 0"],
            risk: None,
        },
        SettingDef {
            key: "water.levelling_speed",
            category: "Water",
            label: "How fast water levels",
            help: "How quickly a body of water moves from its highest surface to its lowest open spot (faster for bigger height differences and stronger gravity). off: only pixel-by-pixel flow, like Spike 0.",
            default: Value::Choice("medium".into()),
            range: None,
            choices: &["off", "slow", "medium", "fast"],
            risk: Some("fast: can look like single pixels popping in and out at the two surfaces."),
        },
        SettingDef {
            key: "water.rescans_per_tick",
            category: "Water",
            label: "Water areas re-checked per tick",
            help: "The most 64 × 64 areas of water whose shape is worked out again in one tick after water moved; the rest wait their turn, oldest first, and their bodies of water wait to level. Higher catches up faster after a big splash.",
            default: Value::Int(24),
            range: Some((8.0, 128.0)),
            choices: &[],
            risk: Some(
                "Higher values: slower frames during big floods (about 45 µs per area measured in M2; 24 ≈ 1 ms).",
            ),
        },
        SettingDef {
            key: "water.level_tolerance_px",
            category: "Water",
            label: "How level is level (px)",
            help: "A body of water counts as level when its surfaces are at most this many pixels apart (a U-bend's two arms, three joined tanks). 1 is flatter but does more work.",
            default: Value::Int(2),
            range: Some((1.0, 8.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "water.falling_speeds_up",
            category: "Water",
            label: "Falling water speeds up",
            help: "on: water that keeps falling falls faster and faster (up to the top speed below), so waterfalls pour. off: every drop falls at the same speed, like Spike 0.",
            default: Value::Choice("on".into()),
            range: None,
            choices: &["on", "off"],
            risk: None,
        },
        SettingDef {
            key: "water.fall_top_speed",
            category: "Water",
            label: "Fastest falling water (px/s)",
            help: "The fastest falling water goes when it speeds up. 210 = Spike 0's speed.",
            default: Value::Int(600),
            range: Some((210.0, 1200.0)),
            choices: &[],
            risk: None,
        },
        // ---- Run 2: waves and currents ----
        SettingDef {
            key: "water.waves",
            category: "Water",
            label: "Surface waves",
            help: "Ripples that run out from a splash and calm down (looks only: the water itself stays level, and nothing else depends on a wave). calm: gone within about 2.5 s. lively: they take 5–6 s to die away. off: a flat surface.",
            default: Value::Choice("calm".into()),
            range: None,
            choices: &["off", "calm", "lively"],
            risk: None,
        },
        SettingDef {
            key: "water.currents",
            category: "Water",
            label: "Currents",
            help: "on: moving water remembers which way it was going: a swimmer leaves a wake that helps someone following, a rush of water keeps going and surges up at a wall. All of it dies away within a second or two. off: no currents (Spike 0's water has none).",
            default: Value::Choice("on".into()),
            range: None,
            choices: &["on", "off"],
            risk: None,
        },
        SettingDef {
            key: "water.currents_push",
            category: "Water",
            label: "Currents carry swimmers",
            help: "How much a current moves a player who is in it. gently: a slow drift with the flow. off: currents never move a player.",
            default: Value::Choice("gently".into()),
            range: None,
            choices: &["off", "gently", "strongly"],
            risk: Some(
                "strongly: a rush of water (a burst dam, a waterfall's pool) can carry you a long way.",
            ),
        },
    ]
}

#[cfg(test)]
mod tests {
    use crate::{Settings, Value, spike0_defs};

    /// Every water setting reads back after a save round trip, and a bad value is refused.
    #[test]
    fn water_settings_round_trip_one_by_one() {
        let changes = [
            ("water.model", Value::Choice("Spike 0".into())),
            ("water.levelling_speed", Value::Choice("fast".into())),
            ("water.rescans_per_tick", Value::Int(48)),
            ("water.level_tolerance_px", Value::Int(1)),
            ("water.falling_speeds_up", Value::Choice("off".into())),
            ("water.fall_top_speed", Value::Int(900)),
            ("water.waves", Value::Choice("lively".into())),
            ("water.currents", Value::Choice("off".into())),
            ("water.currents_push", Value::Choice("strongly".into())),
        ];
        for (key, v) in changes {
            let mut s = Settings::new(spike0_defs());
            s.set(key, v.clone()).unwrap();
            let (back, warnings) = Settings::from_ron(spike0_defs(), &s.to_ron());
            assert!(warnings.is_empty(), "{key}: {warnings:?}");
            assert_eq!(back.get(key), Some(&v), "{key}");
        }
        let mut s = Settings::new(spike0_defs());
        assert!(s.set("water.rescans_per_tick", Value::Int(500)).is_err());
        assert!(
            s.set("water.model", Value::Choice("Spike 9".into()))
                .is_err()
        );
    }
}
