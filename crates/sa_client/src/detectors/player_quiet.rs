//! # Detector #41: another player went quiet (server groundwork HS-0, row 6)
//!
//! **What it's for.** A guest hears about far players less often, and keeps showing them until the server says they
//! left. If the server ever forgot someone, they would stand still on the guest's screen for good and nobody would know
//! why. So: a player shown here of whom nothing came for longer than [`QUIET_TICKS`], while the server's messages do
//! keep coming, is a suspicious event. The slowest rate there is (`net.players_far_every`, at most 60 ticks) is far
//! inside that. Counted in the server's ticks, so a frozen connection alone never fires it.

use super::{Detectors, Suspicion, SuspicionKind, TickFacts, event};

/// Server ticks without a word that are too many: 5 s, five of the longest gaps the settings allow.
const QUIET_TICKS: u64 = 300;

impl Detectors {
    /// #41 (see the file header). Fires once for each time someone goes quiet.
    pub(super) fn player_quiet(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let quiet = |f: &TickFacts| f.quiet_player.filter(|&(_, ticks)| ticks > QUIET_TICKS);
        let before = self.last.as_ref().and_then(quiet).map(|(id, _)| id);
        if let Some((player, ticks)) = quiet(f).filter(|&(id, _)| before != Some(id)) {
            let text =
                format!("nothing of player {player} for {ticks} server ticks, and they never left");
            out.push(event(f, SuspicionKind::PlayerQuiet { player }, text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_gone_quiet_fires_once_and_the_slowest_rate_does_not() {
        let mut d = Detectors::default();
        let mut fired = Vec::new();
        for tick in 0..400 {
            let facts = TickFacts {
                tick,
                quiet_player: Some((3, tick)),
                ..TickFacts::default()
            };
            fired.extend(d.observe(&facts).into_iter().map(|s| (tick, s.kind)));
        }
        let want = SuspicionKind::PlayerQuiet { player: 3 };
        assert_eq!(fired, vec![(QUIET_TICKS + 1, want)]);
    }
}
