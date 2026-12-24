//! # Dumby's text view: what a tester "sees", in a few lines of plain text
//!
//! **What it's for.** After every action the window answers with this view, so the driver (a random bot or a small
//! local model) knows where it is and what's around: its place and speed, whether it's standing, swimming, riding
//! or stuck, the water and the ships and pieces nearby, the last few gameplay-log events and the last detector
//! warning. It's the model's only window into the game (no screenshot yet), so it's short and in words.
//!
//! Positions are pixels from the scenario's start point (+ x = right, + y = DOWN, the game's own way), the same
//! numbers `walk_to` and `dig_at` take.
//!
//! ```text
//!  tick 5321 | scenario harbour | gravity 0.16 g (Moon) | resets 2 | 88 s
//!  you: x -120 y -8 | on the ground | swimming: no | riding: no | aboard: ship 1 | can board: no
//!  speed: vx 0 vy 0 px/s | inside rock: no | inside a piece: no
//!  water within 64 px: 1234 px; its top from y -10 to y -6 (spread 4 px)
//!  near: ship 1 dx -210 dy +8 tilt 2° (45% under, rooms' water 0 px) | piece 7 dx +40 dy +60 tilt 12° (60% under)
//!  last events: tick 5300: landed at 52 px/s / …
//!  last suspicious: none
//! ```

use super::action::wrap_delta;
use sa_client::flight_log;
use sa_client::session::Session;
use sa_world::Material;

/// How far (px) around the player the water count looks, and how far up and down the water-top scan reaches.
const WATER_RX: i64 = 64;
const WATER_RY: i64 = 96;
/// How deep (px) water must be under a surface pixel to count as a body's top (see `open_surface`).
const BODY_PX: i64 = 16;
/// How far (px) away pieces and ships are listed, and at most how many.
const NEAR_PX: f64 = 400.0;
const NEAR_MAX: usize = 6;

/// What the window adds to what the session knows.
pub struct Extras {
    pub resets: u32,
    pub seconds: f64,
    pub events: Vec<String>,
    pub suspicion: Option<String>,
    pub start: (f64, f64),
}

/// The whole view, one line per fact.
pub fn view(s: &Session, x: &Extras) -> String {
    let f = flight_log::facts(s);
    let me = s.me();
    let (px, py) = s.player_draw_pos();
    let centre = (
        px + sa_server::PLAYER_W as f64 / 2.0,
        py + sa_server::PLAYER_H as f64 / 2.0,
    );
    let width = s.world.size().width_px() as f64;
    let rel = |at: (f64, f64)| (wrap_delta(at.0 - x.start.0, width), at.1 - x.start.1);
    let (rx, ry) = rel(centre);
    let swimming = s.player_view().is_some_and(|v| v.swimming);
    let yes = |b: bool| if b { "yes" } else { "no" };
    let footing = match (me.riding, f.on_ground) {
        (Some(_), _) => "riding",
        (None, true) => "on the ground",
        (None, false) => "in the air",
    };
    let ship = |id: Option<u32>| id.map_or("no".to_string(), |i| format!("ship {i}"));
    let mut lines = vec![
        format!(
            "tick {} | scenario {} | gravity {} | resets {} | {:.0} s",
            s.tick_count(),
            s.scenario_name,
            sa_server::gravity_label(s.tuning().planet_g), // gravity S3 (G-0049): a night's views say the gravity
            x.resets,
            x.seconds
        ),
        format!(
            "you: x {:+.0} y {:+.0} | {footing} | swimming: {} | riding: {} | aboard: {} | can board: {}",
            rx,
            ry,
            yes(swimming),
            ship(me.riding),
            ship(me.aboard.map(|a| a.0)),
            ship(me.can_board),
        ),
        format!(
            "speed: vx {:.0} vy {:.0} px/s | inside rock: {} | inside a piece: {} ({} px deep)",
            f.vx,
            f.vy,
            yes(f.inside_solid),
            yes(inside_piece(&f)),
            f.piece_depth_px
        ),
        water_line(s, centre, x.start.1),
        near_line(s, centre, width, &f),
    ];
    let events = if x.events.is_empty() {
        "none".to_string()
    } else {
        x.events.join(" / ")
    };
    lines.push(format!("last events: {events}"));
    lines.push(format!(
        "last suspicious: {}",
        x.suspicion.as_deref().unwrap_or("none")
    ));
    lines.join("\n")
}

/// "Inside a piece" as the detectors count it: on the planet any overlap; aboard a ship only deeper than 2 px (a
/// loose stone resting against you on a rocking deck overlaps by a pixel; the first proof run's bot reported that).
fn inside_piece(f: &sa_client::detectors::TickFacts) -> bool {
    f.inside_piece && (f.aboard.is_none() || f.piece_depth_px > 2)
}

/// Water pixels within [`WATER_RX`] px, and the highest and lowest water top in those columns (a big spread beside
/// a still sea is the "water went flying" kind of oddity).
fn water_line(s: &Session, centre: (f64, f64), start_y: f64) -> String {
    let (cx, cy) = (centre.0.round() as i64, centre.1.round() as i64);
    let mut count = 0u32;
    let mut tops: Vec<i64> = Vec::new();
    for x in (cx - WATER_RX..=cx + WATER_RX).step_by(2) {
        let mut top = None;
        for y in cy - WATER_RY..=cy + WATER_RY {
            if s.world.get(x, y) == Material::Water {
                // Every 2nd row of every 2nd column within the box: a quarter sample, ×4 below.
                count += ((y - cy).abs() <= WATER_RX && y % 2 == 0) as u32;
                if top.is_none() && open_surface(s, x, y) {
                    top = Some(y);
                }
            }
        }
        tops.extend(top);
    }
    let (Some(lo), Some(hi)) = (tops.iter().min(), tops.iter().max()) else {
        return no_top_words(count * 4);
    };
    let y = |v: i64| v as f64 - start_y;
    format!(
        "water within {WATER_RX} px: about {} px; its top from y {:+.0} to y {:+.0} (spread {} px)",
        count * 4,
        y(*lo),
        y(*hi),
        hi - lo
    )
}

/// The water line when no open water top is in reach: "none" only when there's no water at all.
///
/// WHY (fix run 16, item A): on the harbour's sea floor, 150 px under the surface, the old line said "water within
/// 64 px: none" (the scan found water all round but no TOP within 96 px), while the line above said "swimming: yes".
/// Dumby's model read that as "stuck on a dry seabed" and filed five reports. The game was fine (script
/// `harbour-seabed-swim-up`): it only had to hold `swim up` long enough. Now the line says how much water there is
/// and that its top is out of reach above.
fn no_top_words(water_px: u32) -> String {
    if water_px == 0 {
        format!("water within {WATER_RX} px: none")
    } else {
        format!(
            "water within {WATER_RX} px: about {water_px} px; its top is more than {WATER_RY} px away (deep water)"
        )
    }
}

/// Is (x, y) the open top of a body of water: air above it and at least [`BODY_PX`] px of water under it? WHY: a
/// placed water block falling past (a drop, not a surface) and water under a quay or a hull would make a calm sea
/// look uneven.
fn open_surface(s: &Session, x: i64, y: i64) -> bool {
    s.world.get(x, y - 1) == Material::Air
        && (0..BODY_PX).all(|d| s.world.get(x, y + d) == Material::Water)
}

/// The nearest pieces (ships named as ships), with where they are from you and their tilt.
fn near_line(
    s: &Session,
    centre: (f64, f64),
    width: f64,
    f: &sa_client::detectors::TickFacts,
) -> String {
    let me = s.me();
    let is_ship = |id: u32| {
        f.ships.iter().any(|sh| sh.id == id) || me.riding == Some(id) || me.can_board == Some(id)
    };
    let mut near: Vec<(f64, String)> = s
        .pieces
        .values()
        .filter_map(|p| {
            let dx = wrap_delta(p.pose.x - centre.0, width);
            let dy = p.pose.y - centre.1;
            let d = (dx * dx + dy * dy).sqrt();
            (d <= NEAR_PX).then(|| {
                let kind = if is_ship(p.id) { "ship" } else { "piece" };
                let tilt = p.pose.angle.to_degrees();
                (
                    d,
                    format!(
                        "{kind} {} dx {dx:+.0} dy {dy:+.0} tilt {tilt:.0}°{}",
                        p.id,
                        wet_words(s, p.id)
                    ),
                )
            })
        })
        .collect();
    if near.is_empty() {
        return format!("near (within {NEAR_PX:.0} px): nothing");
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let more = near.len().saturating_sub(NEAR_MAX);
    let mut list: Vec<String> = near.into_iter().take(NEAR_MAX).map(|n| n.1).collect();
    if more > 0 {
        list.push(format!("{more} more"));
    }
    format!("near: {}", list.join(" | "))
}

/// Stage 1b: for a body in the water, how much of it is under water, and for a body with rooms (a boat) the water
/// in its rooms: " (45% under, rooms' water 0 px)". WHY: the first model night reported "boat not flooding" with no
/// way to see the boat's water; now a report can quote the number (and the evidence rule can check it). Empty for a
/// body out of the water.
fn wet_words(s: &Session, id: u32) -> String {
    let Some(info) = s.float_info(id) else {
        return String::new();
    };
    let under = info.submerged_pct();
    if s.bodies_with_rooms().contains(&id) {
        let water: u64 = s.room_water(id).iter().map(|&c| c as u64).sum();
        format!(" ({under:.0}% under, rooms' water {water} px)")
    } else {
        format!(" ({under:.0}% under)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fix run 16 A: deep under water (no top in reach) the line still says there IS water, and its top is far up;
    /// "none" is kept for no water at all. The old line said "none" in both cases, and Dumby's model believed it.
    #[test]
    fn deep_water_with_no_top_in_reach_is_not_called_none() {
        let deep = no_top_words(9000);
        assert!(!deep.contains("none"), "{deep}");
        assert!(
            deep.contains("about 9000 px") && deep.contains("deep water"),
            "{deep}"
        );
        assert_eq!(no_top_words(0), "water within 64 px: none");
        // The bot's uneven-water rule reads "(spread N px)": this line must not look like a spread.
        assert!(!deep.contains("spread"));
    }
}
