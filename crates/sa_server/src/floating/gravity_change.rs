//! # Waking floating bodies when gravity changes (gravity everywhere S1, plan G-0049)
//!
//! **What it's for.** A floating body that has come to rest falls asleep: the physics leaves it out until something
//! wakes it, and the floating step wakes it only when the water beside it moves by a pixel (`floating/buoyancy.rs`).
//! A change of the planet's gravity (the F5 presets, a script's `Gravity`) or of `floating.gravity_model` (real ↔
//! arcade ⚠) doesn't move the water, so before S1 a resting boat slept through it: Hearty's exact try-it, "switch
//! arcade and pick Heavy: it sinks", did nothing at all until something else nudged the boat.
//!
//! ```text
//!   each tick, before the physics: planet g and the gravity model now vs last tick
//!     changed ──► every floating body that is ASLEEP gets `wake` in its plan (awake ones are left exactly as they are)
//! ```
//!
//! WHY only the sleeping ones: waking an awake body restarts its sleep countdown, which would move when it next falls
//! asleep and so change every gravity script's result for no reason. The first tick only remembers the values (a
//! script's `Gravity` step at its start wakes nothing).

use crate::Server;
use crate::physics::FloatPlan;
use sa_net::FloatGravityModel;
use std::collections::BTreeMap;

/// What a gravity change is judged by: the planet's gravity (its exact bits) and the floating gravity model.
pub(crate) type GravityKey = (u64, FloatGravityModel);

impl Server {
    /// The gravity change watch (see the file header): wakes the sleeping floating bodies in `plans` when the planet's
    /// gravity or the floating gravity model changed since last tick. Returns how many it woke.
    pub(crate) fn wake_floaters_on_gravity_change(
        &mut self,
        plans: &mut BTreeMap<u32, FloatPlan>,
    ) -> u64 {
        let now: GravityKey = (
            self.tuning.planet_g.to_bits(),
            self.tuning.floating.gravity_model,
        );
        let was = self.floating.gravity_key.replace(now);
        if !changed(was, now) {
            return 0;
        }
        let Some(physics) = self.crumble.physics() else {
            return 0;
        };
        let mut woken = 0;
        for (id, plan) in plans.iter_mut() {
            let asleep = physics.piece_pose(*id).is_some_and(|(_, asleep)| asleep);
            if asleep && !plan.wake {
                plan.wake = true;
                woken += 1;
            }
        }
        woken
    }
}

/// Did gravity change since last tick? Never on the first tick (nothing to compare with).
fn changed(was: Option<GravityKey>, now: GravityKey) -> bool {
    was.is_some_and(|w| w != now)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change of either the planet's gravity or the model counts; the same values, or the first tick, don't.
    #[test]
    fn a_gravity_change_is_either_number() {
        let earth = (1.0f64.to_bits(), FloatGravityModel::Real);
        let heavy = (2.5f64.to_bits(), FloatGravityModel::Real);
        let arcade = (1.0f64.to_bits(), FloatGravityModel::Arcade);
        assert!(!changed(None, earth), "the first tick only remembers");
        assert!(!changed(Some(earth), earth));
        assert!(changed(Some(earth), heavy));
        assert!(changed(Some(earth), arcade));
    }
}
