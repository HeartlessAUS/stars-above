//! `bytes`: what one player is sent, joining and playing, counted from the server's real messages.
//!
//! The first player joins a planet nobody has touched; a second one joins after the first has played, and is sent
//! everything that changed since the start. Both live inside the byte budget (`net.budget_bytes_per_s`), so a busy
//! scene shows as news that arrives LATE rather than as more bytes: the "waited" column.
//!
//! **Not counted:** the connection's own packet headers, resent packets and encryption.

use super::{Bench, against, budget};
use crate::activity::{Activity, SECOND};
use crate::planet::{GamePlanet, Spec};
use crate::report::{Table, num, text};
use sa_net::PlayerId;
use sa_server::ClientNetStats;

/// Joining is given at most this long before it is written down as "still not done".
const JOIN_MAX: u64 = 60 * SECOND;

/// Measure each activity in the mix.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    let mut table = Table::new(
        "Bytes to one player (1 KB = 1,000 bytes)",
        format!(
            "Budget: {} KB a second on average. \"Fresh join\" = the first player on an untouched planet; \"late join\" \
             = a second player after the first has played. Each join: KB until everything that waited at that moment had \
             gone, and how long that took. \"Waited\" = the longest any changed piece of the world was held back while \
             playing.",
            budget::PLAYER_KB_S
        ),
        &[
            "activity",
            "fresh join KB",
            "took s",
            "playing KB/s",
            "busiest second KB",
            "verdict",
            "waited s",
            "late join KB",
            "late took s",
            "what it was (KB/s)",
        ],
    );
    let ticks = bench.ticks();
    let kinds: Vec<Activity> = (Activity::ALL.into_iter())
        .filter(|a| bench.o.mix.contains(a))
        .collect();
    for activity in kinds {
        let mut p = GamePlanet::build(Spec::one(activity, 0), &bench.o.scenarios)?;
        let (fresh_kb, fresh_s) = join(&mut p, 1);
        if !activity.is_event() {
            p.run_ticks((bench.o.warmup as u64 * SECOND).saturating_sub(p.life()));
        }
        p.begin_measuring();
        let from = p.net_stats(1).unwrap_or_default();
        let (mut waited, mut busiest) = (0, 0);
        for _ in 0..ticks {
            p.run_ticks(1);
            let now = p.net_stats(1).unwrap_or_default();
            waited = waited.max(now.oldest_wait);
            busiest = busiest.max(now.bytes_per_s);
        }
        let to = p.net_stats(1).unwrap_or_default();
        let seconds = ticks as f64 / SECOND as f64;
        let kb_s = (to.total_bytes - from.total_bytes) as f64 / 1000.0 / seconds;
        if to.total_bytes != p.packed_bytes(1) {
            bench.report.remark(format!(
                "{}: the server counted {} bytes for player 1, the packed messages were {}",
                activity.name(),
                to.total_bytes,
                p.packed_bytes(1)
            ));
        }
        bench.check_not_idle(&p);
        let at = p.player_at(1).ok_or("player 1 is gone")?;
        let late = p.add_player((at.0 + 16.0, at.1));
        let (late_kb, late_s) = join(&mut p, late);
        table.row(vec![
            text(activity.name()),
            num(fresh_kb, 1),
            text(fresh_s),
            num(kb_s, 1),
            num(busiest as f64 / 1000.0, 1),
            text(against(kb_s, budget::PLAYER_KB_S)),
            num(waited as f64 / SECOND as f64, 1),
            num(late_kb, 1),
            text(late_s),
            text(kinds_text(&from, &to, seconds)),
        ]);
    }
    bench.report.table(table);
    Ok(())
}

/// Player `id` has just joined: tick until everything that waited then has gone. KB sent, and the time as text.
fn join(p: &mut GamePlanet, id: PlayerId) -> (f64, String) {
    let mut sent = 0;
    for tick in 1..=JOIN_MAX {
        p.run_ticks(1);
        let now = p.net_stats(id).unwrap_or_default();
        sent = now.total_bytes;
        // Whatever still waits changed after the join: that is playing, not joining.
        if now.oldest_wait + 1 < tick || (now.waiting_chunks == 0 && now.waiting_pieces == 0) {
            return (
                sent as f64 / 1000.0,
                format!("{:.1}", tick as f64 / SECOND as f64),
            );
        }
    }
    let most = JOIN_MAX / SECOND;
    (sent as f64 / 1000.0, format!("over {most}"))
}

/// What the bytes were, biggest first.
fn kinds_text(from: &ClientNetStats, to: &ClientNetStats, seconds: f64) -> String {
    let named = [
        (
            "world",
            (to.whole_bytes + to.delta_bytes) - (from.whole_bytes + from.delta_bytes),
        ),
        ("players", to.players_bytes - from.players_bytes),
        ("bodies moving", to.pose_bytes - from.pose_bytes),
        ("flying grains", to.particle_bytes - from.particle_bytes),
        ("waves", to.wave_bytes - from.wave_bytes),
    ];
    let known: u64 = named.iter().map(|(_, b)| b).sum();
    let rest = (to.total_bytes - from.total_bytes).saturating_sub(known);
    let mut all = named.to_vec();
    all.push(("everything else", rest)); // new bodies, ships' rooms and cargo, the host's numbers…
    all.sort_by_key(|&(_, b)| std::cmp::Reverse(b));
    let shown: Vec<String> = (all.iter())
        .filter(|(_, b)| *b > 0)
        .map(|(what, b)| format!("{what} {:.1}", *b as f64 / 1000.0 / seconds))
        .collect();
    shown.join(", ")
}
