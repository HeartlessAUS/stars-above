//! # What the players do: nine activities, each a scenario and a scripted player
//!
//! An idle planet is cheap and proves nothing, so each planet in the bench has players who really do something. An
//! [`Activity`] says which scenario the planet starts from and what its players do there; a [`Bot`] is one such
//! player. Every tick it looks at where it is and decides which buttons to hold, like a person at the keyboard would.
//!
//! **The same every time:** a bot decides from its own tick count and the player's state, never from the clock or a
//! random number, so a planet ends exactly the same however busy the PC is and whichever threads ticked it.
//!
//! **Proof that they aren't idle:** [`Deeds`] counts how far players moved, how long they flew, and so on, and
//! [`Activity::idle_reason`] turns "hardly did anything" into a loud line in the report.

use sa_net::{
    CargoGrain, DebugCmd, FloatingCmd, PlayerId, PlayerInput, PlayerState, RemoveTool, ShipControls,
};
use sa_server::{PLAYER_H, PLAYER_W};

/// Ticks in one second.
pub const SECOND: u64 = 60;

/// One round of a walking and digging player's timetable, in seconds. Measured for less than this, a player may not
/// have dug at all, so shorter runs aren't checked for idle players.
pub const ROUND_S: u64 = 5;

/// What the players of one planet do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Activity {
    /// Standing still on the ordinary planet: what a planet costs just for being awake.
    Stand,
    /// Walking over the ordinary planet, digging holes and through hills.
    WalkDig,
    /// The harbour: two boats afloat, and a player running from the quay over the boat and back.
    Harbour,
    /// Flying the tiny ship, crate aboard, round the planet at a steady height.
    Fly,
    /// Swimming to and fro in the sea.
    Sea,
    /// Walking to and fro on a boat with 1,200 px of sand in its holds.
    RoomCargo,
    /// Walking and digging in a storm (the difference from `WalkDig` is what the weather costs).
    Storm,
    /// The biggest collapse there is: everything loose on the support-lab planet breaks off at once.
    Collapse,
    /// 49,152 px of sand drop from the sky at once.
    Sandstorm,
}

impl Activity {
    /// Every activity, in the order reports list them.
    pub const ALL: [Activity; 9] = [
        Activity::Stand,
        Activity::WalkDig,
        Activity::Harbour,
        Activity::Fly,
        Activity::Sea,
        Activity::RoomCargo,
        Activity::Storm,
        Activity::Collapse,
        Activity::Sandstorm,
    ];

    /// The word used in `--mix` and in reports.
    pub fn name(self) -> &'static str {
        match self {
            Activity::Stand => "stand",
            Activity::WalkDig => "walk-dig",
            Activity::Harbour => "harbour",
            Activity::Fly => "fly",
            Activity::Sea => "sea",
            Activity::RoomCargo => "room-cargo",
            Activity::Storm => "storm",
            Activity::Collapse => "collapse",
            Activity::Sandstorm => "sandstorm",
        }
    }

    /// The activity with this name.
    pub fn from_name(name: &str) -> Option<Activity> {
        Activity::ALL.into_iter().find(|a| a.name() == name)
    }

    /// The scenario (`scenarios/<name>.ron`) its planet starts from.
    pub fn scenario(self) -> &'static str {
        match self {
            Activity::Stand | Activity::WalkDig => "default",
            Activity::Harbour => "harbour",
            Activity::Fly => "ship-pad",
            Activity::Sea => "sea",
            Activity::RoomCargo => "cargo-lab",
            Activity::Storm => "storm-hill",
            Activity::Collapse => "support-lab",
            Activity::Sandstorm => "sandstorm",
        }
    }

    /// Is it one big event at the start? Then it's measured from its first tick, never warmed up first (the event
    /// would be over). Its average depends on how long the run is; its worst tick doesn't.
    pub fn is_event(self) -> bool {
        matches!(self, Activity::Collapse | Activity::Sandstorm)
    }

    /// Does it count as an ordinary planet (tick budget 0.5 ms) or a busy one (3 ms, worst 8 ms)?
    pub fn is_ordinary(self) -> bool {
        matches!(
            self,
            Activity::Stand | Activity::WalkDig | Activity::Fly | Activity::Sea
        )
    }

    /// A command for the planet itself on tick `t` of its life (only the room cargo has any).
    pub(crate) fn command(self, t: u64) -> Vec<DebugCmd> {
        if self != Activity::RoomCargo {
            return Vec::new();
        }
        let fill = |room| {
            DebugCmd::Floating(FloatingCmd::FillCargo {
                ship: 0,
                room,
                grain: CargoGrain::Sand,
                px: 600,
            })
        };
        // The boat has dropped into its basin and lies still: sand into both holds. After that the player walking its
        // deck keeps the sand awake (whenever a player aboard moves, the grains may have somewhere new to go).
        if t == CARGO_FILLED_AT {
            vec![fill(2), fill(3)]
        } else {
            Vec::new()
        }
    }

    /// Why this planet's players did too little for its numbers to count, if they did (`d` = over the measured time).
    pub fn idle_reason(self, d: &Deeds) -> Option<String> {
        let seconds = d.ticks as f64 / SECOND as f64;
        let player_s = seconds * d.players.max(1) as f64;
        let walked = d.path_px / player_s; // px a second, each player
        let too_little = |what: &str, got: f64, want: f64| {
            (got < want).then(|| format!("{what}: {got:.1}, expected at least {want}"))
        };
        match self {
            Activity::Stand => None,
            Activity::WalkDig | Activity::Storm => too_little("px walked a second", walked, 15.0)
                .or_else(|| too_little("px dug a second", d.dug_px as f64 / player_s, 5.0))
                .or_else(|| {
                    let calm = self == Activity::Storm && d.wind_px_s < 60.0;
                    calm.then(|| format!("no storm: wind {:.0} px/s", d.wind_px_s))
                }),
            Activity::Harbour => too_little("px walked a second", walked, 20.0)
                .or_else(|| too_little("bodies afloat", d.bodies as f64, 2.0)),
            Activity::Fly => {
                let riding = 100.0 * d.riding_ticks as f64 / d.ticks.max(1) as f64;
                too_little("% of the time in the ship", riding, 50.0)
                    .or_else(|| too_little("px flown a second", walked, 20.0))
                    .or_else(|| too_little("px climbed", d.climb_px, 100.0))
            }
            Activity::Sea => too_little("px swum a second", walked, 15.0),
            Activity::RoomCargo => {
                let steps = 100.0 * d.cargo_steps as f64 / d.ticks.max(1) as f64;
                too_little("% of ticks the cargo moved in", steps, 20.0)
            }
            Activity::Collapse => too_little("pieces broken off", d.broken_off as f64, 1.0),
            Activity::Sandstorm => {
                too_little("chunks of sand moving, on average", d.chunks_avg, 2.0)
            }
        }
    }
}

/// When the room cargo's sand goes in (5 s into the planet's life).
const CARGO_FILLED_AT: u64 = 5 * SECOND;

impl Deeds {
    /// In words, for the report: only what happened, a second and a player where that makes sense.
    pub fn words(&self) -> String {
        let seconds = self.ticks.max(1) as f64 / SECOND as f64;
        let player_s = seconds * self.players.max(1) as f64;
        let share = |ticks: u64| 100.0 * ticks as f64 / self.ticks.max(1) as f64;
        let all = [
            (self.path_px / player_s, "px moved a second"),
            (self.dug_px as f64 / player_s, "px dug a second"),
            (share(self.riding_ticks), "% of the time flying"),
            (self.climb_px, "px at the highest"),
            (share(self.cargo_steps), "% of ticks cargo moved"),
            (self.cargo_px as f64, "px of cargo"),
            (self.broken_off as f64, "pieces broken off"),
            (self.bodies as f64, "bodies"),
            (self.chunks_avg, "chunks simulated"),
            (self.crumb_chunks as f64, "chunks holding crumbs"),
            (self.wind_px_s, "px/s of wind"),
        ];
        let said: Vec<String> = (all.iter())
            .filter(|(n, _)| *n >= 0.5)
            .map(|(n, what)| format!("{n:.0} {what}"))
            .collect();
        said.join(", ")
    }
}

/// What the players and the planet really did while they were measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Deeds {
    pub ticks: u64,
    pub players: usize,
    /// How far all players moved, added up (px).
    pub path_px: f64,
    /// Ticks player 1 spent in a ship's seat, and how far it rose above where it started (px).
    pub riding_ticks: u64,
    pub climb_px: f64,
    pub dug_px: u64,
    pub broken_off: u64,
    pub cargo_steps: u64,
    /// Grains lying in ships' rooms at the end.
    pub cargo_px: u64,
    /// The average number of chunks the sand and water simulation worked on.
    pub chunks_avg: f64,
    /// Chunks with crumbs lying in them at the end (the server looks through each of them twice a second).
    pub crumb_chunks: usize,
    /// Bodies (boats, ships, falling pieces) at the end, and the wind 500 px above player 1 at the end.
    pub bodies: usize,
    pub wind_px_s: f64,
}

/// One scripted player.
#[derive(Clone, Debug)]
pub struct Bot {
    pub id: PlayerId,
    activity: Activity,
    /// Where it appeared (the middle of its box), world pixels.
    home: (f64, f64),
    /// The planet's width: x wraps round.
    width: f64,
    /// Walking left (−1) or right (+1) now.
    dir: i8,
    /// Shifts its timetable, so players on one planet (and planets of one kind) don't all dig on the same tick.
    offset: u64,
    /// Where it was a tick ago, and for how many ticks it has wanted to walk and hardly moved.
    last: Option<(f64, f64)>,
    stuck: u32,
    /// How far it has moved in all, and its highest point above home (px).
    pub path_px: f64,
    pub highest_px: f64,
}

impl Bot {
    /// Player `id`, whose box's middle starts at `home`. `number` makes it a little different from the others.
    pub fn new(id: PlayerId, activity: Activity, home: (f64, f64), width: f64, number: u64) -> Bot {
        Bot {
            id,
            activity,
            home,
            width,
            dir: if number.is_multiple_of(2) { 1 } else { -1 },
            offset: number * 37 % (10 * SECOND),
            last: None,
            stuck: 0,
            path_px: 0.0,
            highest_px: 0.0,
        }
    }

    /// The buttons to hold on tick `t` of the planet's life, seeing the player as `me`.
    pub fn decide(&mut self, t: u64, me: &PlayerState) -> PlayerInput {
        let at = middle(me);
        let (vx, vy) = self.last.map_or((0.0, 0.0), |l| {
            (self.short_way(l.0, at.0) * 60.0, (at.1 - l.1) * 60.0)
        });
        self.last = Some(at);
        self.path_px += (vx / 60.0).hypot(vy / 60.0);
        self.highest_px = self.highest_px.max(self.home.1 - at.1);
        let t = t + self.offset;
        match self.activity {
            Activity::Stand => PlayerInput::default(),
            Activity::WalkDig | Activity::Storm => self.walk_and_dig(t, at, vx),
            // Out over the quay, through the boat's cabin to its bow, and back to the beach.
            Activity::Harbour => self.walk_between(at, vx, -250.0, -10.0, false),
            Activity::Fly => self.fly(t, me, at, (vx, vy)),
            // Off the beach and out to sea, jump held to swim.
            Activity::Sea => self.walk_between(at, vx, -500.0, -120.0, true),
            // From the quay onto the loaded boat, through its cabin to the far deck, and back.
            Activity::RoomCargo => self.walk_between(at, vx, 50.0, 165.0, false),
            Activity::Collapse | Activity::Sandstorm => {
                self.walk_between(at, vx, -100.0, 40.0, false)
            }
        }
    }

    /// From `from` to `to`, the short way round the planet (px, right is +).
    fn short_way(&self, from: f64, to: f64) -> f64 {
        let d = (to - from).rem_euclid(self.width);
        if d > self.width / 2.0 {
            d - self.width
        } else {
            d
        }
    }

    /// Hold the walking key for `dir`; a player who gets nowhere jumps, and one still stuck digs straight ahead.
    fn walk(&mut self, at: (f64, f64), vx: f64) -> PlayerInput {
        self.stuck = if vx.abs() < 6.0 { self.stuck + 1 } else { 0 };
        let mut input = PlayerInput {
            move_x: self.dir,
            // Stuck for a moment: hold jump for half a second, let go for a sixth, again.
            jump: self.stuck > 6 && self.stuck % 40 < 30,
            ..PlayerInput::default()
        };
        if self.stuck > 60 {
            // A wall too high to jump: mine through it, sweeping the pick from head to foot.
            let height = (self.stuck / 10 % 5) as f64 * 5.0 - 10.0;
            self.dig_at(&mut input, at, (self.dir as f64 * 11.0, height));
        }
        input
    }

    fn dig_at(&self, input: &mut PlayerInput, at: (f64, f64), from_middle: (f64, f64)) {
        input.dig = true;
        input.remove_tool = RemoveTool::Dig;
        (input.aim_x, input.aim_y) = (at.0 + from_middle.0, at.1 + from_middle.1);
    }

    /// Five seconds: walk 2 s, dig ahead 1 s, walk 1 s, dig underfoot 1 s. Turns round every 30 s.
    fn walk_and_dig(&mut self, t: u64, at: (f64, f64), vx: f64) -> PlayerInput {
        if t.is_multiple_of(30 * SECOND) {
            self.dir = -self.dir;
        }
        match t % (ROUND_S * SECOND) / SECOND {
            2 => {
                let mut input = PlayerInput::default();
                self.dig_at(&mut input, at, (self.dir as f64 * 12.0, 8.0));
                input
            }
            4 => {
                let mut input = PlayerInput::default();
                self.dig_at(&mut input, at, (0.0, 16.0));
                input
            }
            _ => self.walk(at, vx),
        }
    }

    /// Between two places, measured in px right of home; `swim` holds jump all the time.
    fn walk_between(
        &mut self,
        at: (f64, f64),
        vx: f64,
        left: f64,
        right: f64,
        swim: bool,
    ) -> PlayerInput {
        let x = self.short_way(self.home.0, at.0);
        if x <= left {
            self.dir = 1;
        } else if x >= right {
            self.dir = -1;
        }
        let mut input = self.walk(at, vx);
        input.jump |= swim;
        input
    }

    /// Walk to the ship, get in, climb to 450 px and fly on at a steady speed, leaning a little into it.
    fn fly(
        &mut self,
        t: u64,
        me: &PlayerState,
        at: (f64, f64),
        (vx, vy): (f64, f64),
    ) -> PlayerInput {
        if me.riding.is_none() {
            self.dir = 1; // the ship stands to the right
            let mut input = self.walk(at, vx);
            input.jump = false; // the hull is a wall: stop beside it
            input.dig = false;
            if me.can_board.is_some() {
                // The server acts on the press, not on holding: press on every other tick.
                input.interact = t.is_multiple_of(2);
                input.move_x = 0;
            }
            return input;
        }
        let wanted_vx = 150.0;
        let height = self.home.1 - at.1;
        let wanted_climb = ((450.0 - height) * 0.8).clamp(-120.0, 220.0);
        // Lean towards the wanted speed, at most 20° from straight up.
        let lean = ((wanted_vx - vx) * 0.15).clamp(-20.0, 20.0_f64);
        let (sin, cos) = lean_direction(lean);
        PlayerInput {
            aim_x: at.0 + sin * 400.0,
            aim_y: at.1 - cos * 400.0,
            thrust: -vy < wanted_climb,
            ship_controls: ShipControls::Mouse,
            ..PlayerInput::default()
        }
    }
}

/// The middle of a player's box.
fn middle(p: &PlayerState) -> (f64, f64) {
    (p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64 / 2.0)
}

/// Sine and cosine of a small lean, near enough for pointing a mouse. WHY not `f64::sin`: its last digit may differ
/// between kinds of PC, and then the same planet would end differently on each.
fn lean_direction(degrees: f64) -> (f64, f64) {
    let a = degrees * 0.017_453_292_519_943_295;
    (a - a * a * a / 6.0, 1.0 - a * a / 2.0)
}

/// The ordinary mix: what 20 players on 20 planets might be doing. Planets take these in turn, so any number of
/// planets gets a fair share; the first five already hold something light, something afloat and a ship.
pub const MIXED: [Activity; 20] = [
    Activity::WalkDig,
    Activity::Stand,
    Activity::Harbour,
    Activity::Fly,
    Activity::WalkDig,
    Activity::Sea,
    Activity::Storm,
    Activity::WalkDig,
    Activity::Stand,
    Activity::RoomCargo,
    Activity::WalkDig,
    Activity::Fly,
    Activity::Collapse,
    Activity::Stand,
    Activity::WalkDig,
    Activity::Harbour,
    Activity::Sandstorm,
    Activity::Sea,
    Activity::WalkDig,
    Activity::Stand,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_read_back() {
        for a in Activity::ALL {
            assert_eq!(Activity::from_name(a.name()), Some(a));
            assert!(MIXED.contains(&a), "{} is missing from the mix", a.name());
        }
        assert_eq!(Activity::from_name("dancing"), None);
    }

    #[test]
    fn an_idle_planet_is_called_idle() {
        let nothing = Deeds {
            ticks: 600,
            players: 1,
            ..Deeds::default()
        };
        for a in Activity::ALL {
            assert_eq!(
                a.idle_reason(&nothing).is_none(),
                a == Activity::Stand,
                "{}",
                a.name()
            );
        }
    }

    #[test]
    fn a_bot_measures_the_short_way_round() {
        let bot = Bot::new(1, Activity::Stand, (0.0, 0.0), 1000.0, 0);
        assert_eq!(bot.short_way(990.0, 10.0), 20.0);
        assert_eq!(bot.short_way(10.0, 990.0), -20.0);
    }
}
