//! # Whose position goes to whom, and how often (server groundwork HS-0, row 6)
//!
//! **What it's for.** Every guest used to be sent everyone's position, every tick. With 20 players on one planet that
//! was most of what each of them got (at least 45 of 63 KB a second), for people on the far side of the world too. Now
//! each guest hears about others by how much it matters to them:
//!
//! ```text
//!   yourself ..................................... every tick
//!   the nearest few, close by .................... every tick                       (net.players_near_most)
//!   more people close by ......................... every net.players_crowd_every ticks
//!   further away than net.near_radius chunks ..... every net.players_far_every ticks
//! ```
//!
//! "Close by" is the same distance as for chunks and pieces, the short way round the planet. The ones that aren't due
//! are spread over the ticks by their number, so they never all go at once.
//!
//! **A player missing from a message has not left.** The guest keeps showing them, gliding towards the last place it
//! heard of (`sa_client/src/session/net_play.rs`), until `PlayerLeft` says they are gone. A message that gets lost costs
//! one step of that player's rate, nothing more.
//!
//! The player on the server's own PC gets everyone every tick, as before, unless F5 "budget my own view" is on. Setting
//! `net.all_players_every_tick` brings the old way back for guests too.
//!
//! **Cost:** one sort of the players for each guest and tick, so it grows with players × players: nothing at 20.

use super::{chunk_distance, player_chunk};
use crate::tuning::NetTuning;
use sa_net::{PlayerId, PlayerState};
use sa_world::WorldSize;
use std::collections::BTreeMap;

/// One guest's memory of what it was told about the others.
#[derive(Clone, Debug, Default)]
pub(super) struct PlayerNews {
    /// The tick each player's position last went.
    sent: BTreeMap<PlayerId, u64>,
}

impl PlayerNews {
    /// The positions that go to player `me` this tick, in `players`' order (see the file header).
    pub fn due(
        &self,
        me: PlayerId,
        players: &[PlayerState],
        tick: u64,
        t: &NetTuning,
        size: WorldSize,
    ) -> Vec<PlayerState> {
        let Some(own) = players.iter().find(|p| p.id == me) else {
            return players.to_vec(); // nobody to measure from yet
        };
        if t.all_players_every_tick {
            return players.to_vec();
        }
        let gaps = gaps(own, players, t, size);
        (players.iter().zip(gaps))
            .filter(|(p, gap)| match self.sent.get(&p.id) {
                None => true,
                Some(&last) => {
                    (tick + p.id as u64).is_multiple_of(*gap) || tick.saturating_sub(last) >= *gap
                }
            })
            .map(|(p, _)| *p)
            .collect()
    }

    /// These positions went at `tick`; players who aren't in the world any more (`here`) are forgotten.
    pub fn went(&mut self, went: &[PlayerState], here: &[PlayerState], tick: u64) {
        self.sent.retain(|id, _| here.iter().any(|p| p.id == *id));
        self.sent.extend(went.iter().map(|p| (p.id, tick)));
    }
}

/// How many ticks between two positions of each player, for the one who is `own` (in `players`' order).
fn gaps(own: &PlayerState, players: &[PlayerState], t: &NetTuning, size: WorldSize) -> Vec<u64> {
    let width = size.width_px() as f64;
    let from = player_chunk(own, size);
    let mut near: Vec<(f64, PlayerId, usize)> = Vec::new();
    let mut gaps = vec![t.players_far_every.max(1) as u64; players.len()];
    for (i, p) in players.iter().enumerate() {
        if p.id == own.id {
            gaps[i] = 1;
        } else if chunk_distance(Some(from), Some(player_chunk(p, size)), size)
            <= t.near_radius as i64
        {
            let dx = sa_world::shortest_dx(own.x, p.x, width);
            near.push((dx.hypot(p.y - own.y), p.id, i));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (rank, &(_, _, i)) in near.iter().enumerate() {
        gaps[i] = if rank < t.players_near_most as usize {
            1
        } else {
            t.players_crowd_every.max(1) as u64
        };
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: WorldSize = WorldSize {
        chunks_x: 64,
        chunks_y: 16,
    };

    fn at(id: PlayerId, x: f64) -> PlayerState {
        PlayerState {
            id,
            x,
            y: 200.0,
            ..PlayerState::default()
        }
    }

    /// How often each player's position goes to player 1 in 60 ticks.
    fn times(players: &[PlayerState], t: &NetTuning) -> BTreeMap<PlayerId, usize> {
        let mut news = PlayerNews::default();
        let mut count = BTreeMap::new();
        for tick in 100..160 {
            let due = news.due(1, players, tick, t, SIZE);
            news.went(&due, players, tick);
            due.iter()
                .for_each(|p| *count.entry(p.id).or_insert(0) += 1);
        }
        count
    }

    #[test]
    fn near_ones_every_tick_far_ones_now_and_then_and_the_seam_is_near() {
        let t = NetTuning::default();
        let world = SIZE.width_px() as f64;
        let players = [
            at(1, 10.0),
            at(2, 300.0),
            at(3, world - 50.0),
            at(4, 2000.0),
        ];
        let n = times(&players, &t);
        assert_eq!((n[&1], n[&2], n[&3]), (60, 60, 60), "{n:?}");
        let far = 60 / t.players_far_every as usize;
        assert!((far..=far + 1).contains(&n[&4]), "{n:?}");
        let all = NetTuning {
            all_players_every_tick: true,
            ..t
        };
        assert_eq!(times(&players, &all)[&4], 60, "the old way is a choice");
    }

    #[test]
    fn in_a_crowd_the_nearest_few_go_every_tick_and_the_rest_take_turns() {
        let t = NetTuning::default();
        let players: Vec<PlayerState> = (1..=20).map(|id| at(id, 20.0 * id as f64)).collect();
        let n = times(&players, &t);
        let every_tick = n.values().filter(|&&c| c == 60).count();
        assert_eq!(every_tick, 1 + t.players_near_most as usize);
        assert_eq!(n.len(), 20, "everyone is heard of");
        assert!(n[&20] >= 60 / t.players_crowd_every as usize, "{n:?}");
        // They take turns: no tick has all of the rest at once, after the first.
        let mut news = PlayerNews::default();
        news.went(&players, &players, 100);
        for tick in 101..130 {
            let due = news.due(1, &players, tick, &t, SIZE);
            news.went(&due, &players, tick);
            assert!(due.len() < 15, "tick {tick}: {}", due.len());
        }
    }

    #[test]
    fn a_newcomer_goes_at_once_and_a_message_that_did_not_go_is_due_again() {
        let t = NetTuning::default();
        let (me, far) = (at(1, 10.0), at(7, 2000.0));
        let mut news = PlayerNews::default();
        assert_eq!(news.due(1, &[me, far], 100, &t, SIZE).len(), 2);
        assert_eq!(
            news.due(1, &[me, far], 101, &t, SIZE).len(),
            2,
            "the link was full"
        );
        news.went(&[me, far], &[me, far], 101);
        assert_eq!(news.due(1, &[me, far], 102, &t, SIZE).len(), 1);
        // Gone and back: a newcomer again.
        news.went(&[me], &[me], 103);
        assert_eq!(news.due(1, &[me, far], 104, &t, SIZE).len(), 2);
    }
}
