//! # The settings table: every world setting in one place (Spike 1 bridge, plan G-0025 T1–T3)
//!
//! **What it's for.** Every world setting (each number, switch and choice the F5 panel changes, about 143) is ONE
//! row here: its key, the F5 tab it sits on, its label, help text, a ⚠ warning where it can surprise, its range or
//! choices, the field it lives in, the old command that set it, what changing it must do straight away, and the
//! `settings.ron` key that seeds it when a world starts. The F5 panel, `DebugCmd::Set`, the old commands, saves,
//! presets and the tunings a guest receives all go through these rows, so they all enforce the same range.
//! Hearty's rule "options for everything" (categorised, with defaults and help text, risky ones labelled) is this
//! file's shape.
//!
//! ```text
//!   F5 widget ──DebugCmd::Set(key, value)──┐
//!   script Debug(Gravity(0.38)) ──from_legacy (legacy.rs)──► Tuning::set_key ──► clamp by the row ──► the field
//!   save / preset / SetTuning / ServerMsg::Tuning ──read_lenient (lenient.rs) + sanitized()──┘
//!   Server::change_tuning ──effects_of_change──► let held sand go / rebuild the terrain / wake water
//! ```
//!
//! **A setting's key is its path in `Tuning`'s RON** (`planet_g`, `sim.fall_px`, `space.air_drag`), so saves,
//! presets, scripts and `Set` all name it the same way. The defaults stay in the tuning structs' `Default` impls: a
//! row reads its default from `Tuning::default()`.
//!
//! **Adding a setting = 2 edits:** a field with its default in its tuning struct, and one row in the tab's file under
//! `tuning_table/` (rows with no hand-placed F5 widget appear under "More" at the bottom of their tab by themselves).
//!
//! **No value changes (T0).** Every range here is exactly the clamp the old `apply` functions had; the golden test
//! (`tests/tuning_golden.rs`) checks every old command at its edges against the results recorded before this table
//! existed. The one deliberate difference: a float that isn't a number (NaN, ±infinity) now becomes the setting's
//! default instead of passing straight through (outside review GP-07: a NaN made the host resend the tuning every
//! tick).

use crate::tuning::Tuning;
use sa_net::{Choices, TuneValue};
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

mod legacy;
mod lenient;
// The rows, one file per F5 tab.
mod bodies; // plan G-0045 (one kind of body): rows at the end of the Floating tab
mod cargo; // plan G-0056 (room cargo): rows after the bodies rows, on the Floating tab
mod crumble;
mod crumbs;
mod floating; // Spike 1 M3: the F5 Floating tab (its own tab since M3 run 6a, F1; on the Water tab before)
mod groundwork;
mod in_sand;
mod mining;
mod movement;
mod network;
mod particles;
mod sand_water;
mod ship;
mod space;
mod tools;
mod water;
mod wind; // Spike 1 M4: the F5 Wind tab

pub use legacy::from_legacy;
pub use lenient::split_struct;

/// The F5 panel's tabs, in order (the panel draws its tab bar from this list; every row names one of them).
/// Append only: a tab's place is its number in the panel. M3 run 6a (F1) appended **Floating**, M4 slice 1 **Wind**.
pub const F5_TABS: [&str; 16] = [
    "Movement",
    "Mining",
    "Sand & water",
    "In sand",
    "Crumbs",
    "Tools",
    "Crumble",
    "World",
    "Particles",
    "Network",
    "Ship",
    "Groundwork",
    "Water",
    "Space",
    "Floating",
    "Wind",
];

/// What a setting holds and which values are allowed.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A number with a fraction, from `min` to `max` (both allowed).
    Float { min: f64, max: f64 },
    /// A whole number, from `min` to `max` (both allowed).
    Int { min: i64, max: i64 },
    /// A switch.
    Bool,
    /// One of a list: each option's RON name (what `Set` and saves use) and its F5 words, in menu order.
    Choice {
        names: Vec<String>,
        labels: Vec<&'static str>,
    },
}

/// Where a row's value lives in [`Tuning`]: one accessor that gives both reading and writing (`Tuning` is `Copy`,
/// so reading works on a copy). Choices go through their option's index in the row's list.
#[derive(Clone, Copy)]
pub enum Field {
    F64(fn(&mut Tuning) -> &mut f64),
    I64(fn(&mut Tuning) -> &mut i64),
    U32(fn(&mut Tuning) -> &mut u32),
    U64(fn(&mut Tuning) -> &mut u64),
    Usize(fn(&mut Tuning) -> &mut usize),
    Bool(fn(&mut Tuning) -> &mut bool),
    /// `get` = the option's index in the row's list; `set` stores option `i` (and, for `water.waves`, its numbers).
    Choice {
        get: fn(&Tuning) -> usize,
        set: fn(&mut Tuning, usize),
    },
}

/// What a change to a setting must do straight away, besides storing it (the server does it: `Server::change_tuning`).
/// Ordered: when one change needs several (a preset), they run in this order, as before the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum After {
    /// Nothing more.
    Nothing,
    /// "Generated sand is fixed" switched off: let every held pixel go now (Q-0019).
    LetGoHeldSand,
    /// The support hold line changed: the physics terrain counts blocks against it, so rebuild it.
    RebuildTerrain,
    /// "Push water" changed: wake the water round every player (V-0007, finding 8).
    WakeWaterRoundPlayers,
}

/// One world setting (see the file header).
#[derive(Clone)]
pub struct TuningRow {
    /// Its path in `Tuning`'s RON, e.g. `"space.air_drag"`.
    pub key: &'static str,
    /// The F5 tab it sits on (one of [`F5_TABS`]).
    pub tab: &'static str,
    /// The words beside its F5 widget (kept under ~40 characters; "(!)" marks a risky one).
    pub label: &'static str,
    /// One or two plain sentences: what it does (shown at the foot of F5 for the setting under the mouse).
    pub help: &'static str,
    /// Why it can surprise (⚠), if it can.
    pub risk: Option<&'static str>,
    /// What it holds and which values are allowed.
    pub kind: Kind,
    /// Where it lives.
    pub field: Field,
    /// The old command that sets it, e.g. `"Gravity"` or `"Space(AirDrag)"` (scripts still use these names).
    pub legacy: &'static str,
    /// What a change must do straight away.
    pub after: After,
    /// The `settings.ron` key that seeds it when a world starts, if any (your settings, `sa_settings`).
    pub yours: Option<&'static str>,
}

impl TuningRow {
    /// A row with everything but its key, kind and field left blank (the builder methods below fill the rest).
    fn new(key: &'static str, kind: Kind, field: Field) -> TuningRow {
        TuningRow {
            key,
            tab: "",
            label: "",
            help: "",
            risk: None,
            kind,
            field,
            legacy: "",
            after: After::Nothing,
            yours: None,
        }
    }

    /// A float setting, `min` to `max`.
    pub(crate) fn float(
        key: &'static str,
        min: f64,
        max: f64,
        f: fn(&mut Tuning) -> &mut f64,
    ) -> Self {
        Self::new(key, Kind::Float { min, max }, Field::F64(f))
    }

    /// A whole-number setting stored as `i64`.
    pub(crate) fn int(
        key: &'static str,
        min: i64,
        max: i64,
        f: fn(&mut Tuning) -> &mut i64,
    ) -> Self {
        Self::new(key, Kind::Int { min, max }, Field::I64(f))
    }

    /// A whole-number setting stored as `u32`.
    pub(crate) fn uint(
        key: &'static str,
        min: i64,
        max: i64,
        f: fn(&mut Tuning) -> &mut u32,
    ) -> Self {
        Self::new(key, Kind::Int { min, max }, Field::U32(f))
    }

    /// A whole-number setting stored as `u64`.
    pub(crate) fn u64(
        key: &'static str,
        min: i64,
        max: i64,
        f: fn(&mut Tuning) -> &mut u64,
    ) -> Self {
        Self::new(key, Kind::Int { min, max }, Field::U64(f))
    }

    /// A whole-number setting stored as `usize`.
    pub(crate) fn usize(
        key: &'static str,
        min: i64,
        max: i64,
        f: fn(&mut Tuning) -> &mut usize,
    ) -> Self {
        Self::new(key, Kind::Int { min, max }, Field::Usize(f))
    }

    /// A switch.
    pub(crate) fn switch(key: &'static str, f: fn(&mut Tuning) -> &mut bool) -> Self {
        Self::new(key, Kind::Bool, Field::Bool(f))
    }

    /// A choice of `C`'s options (use the [`choice_row!`] macro, which writes `get` and `set` for a field path).
    pub(crate) fn choice<C: Choices>(
        key: &'static str,
        get: fn(&Tuning) -> usize,
        set: fn(&mut Tuning, usize),
    ) -> Self {
        let kind = Kind::Choice {
            names: C::CHOICES.iter().map(|c| c.ron_name()).collect(),
            labels: C::CHOICES.iter().map(|c| c.label()).collect(),
        };
        Self::new(key, kind, Field::Choice { get, set })
    }

    pub(crate) fn label(mut self, label: &'static str) -> Self {
        self.label = label;
        self
    }

    pub(crate) fn help(mut self, help: &'static str) -> Self {
        self.help = help;
        self
    }

    pub(crate) fn risk(mut self, risk: &'static str) -> Self {
        self.risk = Some(risk);
        self
    }

    pub(crate) fn legacy(mut self, name: &'static str) -> Self {
        self.legacy = name;
        self
    }

    pub(crate) fn after(mut self, after: After) -> Self {
        self.after = after;
        self
    }

    pub(crate) fn yours(mut self, key: &'static str) -> Self {
        self.yours = Some(key);
        self
    }

    /// This row's value in `t`.
    pub fn get(&self, t: &Tuning) -> TuneValue {
        let mut c = *t;
        match self.field {
            Field::F64(f) => TuneValue::Float(*f(&mut c)),
            Field::I64(f) => TuneValue::Int(*f(&mut c)),
            Field::U32(f) => TuneValue::Int(*f(&mut c) as i64),
            Field::U64(f) => TuneValue::Int(i64::try_from(*f(&mut c)).unwrap_or(i64::MAX)),
            Field::Usize(f) => TuneValue::Int(i64::try_from(*f(&mut c)).unwrap_or(i64::MAX)),
            Field::Bool(f) => TuneValue::Bool(*f(&mut c)),
            Field::Choice { get, .. } => TuneValue::Choice(self.choice_name(get(t))),
        }
    }

    /// This row's default (its value in `Tuning::default()`).
    pub fn default_value(&self) -> TuneValue {
        self.get(&Tuning::default())
    }

    /// The RON name of option `i` (the first option if `i` is out of the list).
    fn choice_name(&self, i: usize) -> String {
        match &self.kind {
            Kind::Choice { names, .. } => {
                names.get(i).or(names.first()).cloned().unwrap_or_default()
            }
            _ => String::new(),
        }
    }

    /// Store `value` into `t`, clamped to this row's range: a float that isn't a number becomes the default; a
    /// wrong kind or an unknown option is refused with the reason (nothing changes then).
    pub fn set(&self, t: &mut Tuning, value: TuneValue) -> Result<(), String> {
        match (&self.kind, value) {
            (Kind::Float { min, max }, TuneValue::Float(v)) => self.store_float(t, v, *min, *max),
            // A whole number is fine for a float setting (a script may write `Float(2)` as `Int(2)`).
            (Kind::Float { min, max }, TuneValue::Int(v)) => {
                self.store_float(t, v as f64, *min, *max)
            }
            (Kind::Int { min, max }, TuneValue::Int(v)) => {
                self.store_int(t, v.clamp(*min, *max) as i128)
            }
            (Kind::Bool, TuneValue::Bool(b)) => {
                if let Field::Bool(f) = self.field {
                    *f(t) = b;
                }
            }
            (Kind::Choice { names, .. }, TuneValue::Choice(name)) => {
                let Some(i) = names.iter().position(|n| *n == name) else {
                    return Err(format!(
                        "{}: no option '{name}' (options: {})",
                        self.key,
                        names.join(", ")
                    ));
                };
                if let Field::Choice { set, .. } = self.field {
                    set(t, i);
                }
            }
            (kind, v) => {
                return Err(format!(
                    "{}: {v:?} is the wrong kind of value ({kind:?})",
                    self.key
                ));
            }
        }
        Ok(())
    }

    /// Store a float, clamped; NaN or ±infinity → this row's default (GP-07).
    fn store_float(&self, t: &mut Tuning, v: f64, min: f64, max: f64) {
        let v = if v.is_finite() {
            v.clamp(min, max)
        } else {
            match self.default_value() {
                TuneValue::Float(d) => d,
                _ => min,
            }
        };
        if let Field::F64(f) = self.field {
            *f(t) = v;
        }
    }

    /// Store a whole number that is already inside this row's range (i128 so no field size can overflow).
    fn store_int(&self, t: &mut Tuning, v: i128) {
        match self.field {
            Field::I64(f) => *f(t) = v as i64,
            Field::U32(f) => *f(t) = v as u32,
            Field::U64(f) => *f(t) = v as u64,
            Field::Usize(f) => *f(t) = v as usize,
            _ => {}
        }
    }

    /// Bring this row's value in `t` inside its range (a float that isn't a number → the default). Returns a warning
    /// if it changed anything.
    fn sanitize(&self, t: &mut Tuning) -> Option<String> {
        match (&self.kind, self.get(t)) {
            (Kind::Float { min, max }, TuneValue::Float(v)) => {
                let before = v;
                self.store_float(t, v, *min, *max);
                let TuneValue::Float(now) = self.get(t) else {
                    return None;
                };
                (now.to_bits() != before.to_bits())
                    .then(|| format!("{} was {before}, outside {min}–{max}: now {now}", self.key))
            }
            (Kind::Int { min, max }, _) => {
                let before = self.read_wide(t);
                let now = before.clamp(*min as i128, *max as i128);
                (now != before).then(|| {
                    self.store_int(t, now);
                    format!("{} was {before}, outside {min}–{max}: now {now}", self.key)
                })
            }
            _ => None,
        }
    }

    /// A whole-number row's value, wide enough for every field size (a `u64` above `i64::MAX` stays positive).
    fn read_wide(&self, t: &Tuning) -> i128 {
        let mut c = *t;
        match self.field {
            Field::I64(f) => *f(&mut c) as i128,
            Field::U32(f) => *f(&mut c) as i128,
            Field::U64(f) => *f(&mut c) as i128,
            Field::Usize(f) => *f(&mut c) as i128,
            _ => 0,
        }
    }
}

/// A choice row for the field at `path` (e.g. `choice_row!("space.drag_on", DragOn, space.drag_on)`): reads and
/// stores the option by its index in `<Type as Choices>::CHOICES`.
macro_rules! choice_row {
    ($key:expr, $ty:ty, $($path:tt)+) => {
        $crate::tuning_table::TuningRow::choice::<$ty>(
            $key,
            |t| {
                <$ty as sa_net::Choices>::CHOICES
                    .iter()
                    .position(|c| *c == t.$($path)+)
                    .unwrap_or(0)
            },
            |t, i| t.$($path)+ = <$ty as sa_net::Choices>::CHOICES[i],
        )
    };
}
pub(crate) use choice_row;

/// The whole table, built once: the rows in tab order, and an index by key.
struct Table {
    rows: Vec<TuningRow>,
    by_key: HashMap<&'static str, usize>,
}

/// One tab's file of rows (`tuning_table/<tab>.rs`'s `rows()`).
type RowMaker = fn() -> Vec<TuningRow>;

/// The table (built the first time it's asked for).
fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let tabs: [(&'static str, RowMaker); 17] = [
            ("Movement", movement::rows),
            ("Mining", mining::rows),
            ("Sand & water", sand_water::rows),
            ("In sand", in_sand::rows),
            ("Crumbs", crumbs::rows),
            ("Tools", tools::rows),
            ("Crumble", crumble::rows),
            ("Particles", particles::rows),
            ("Network", network::rows),
            ("Ship", ship::rows),
            ("Groundwork", groundwork::rows),
            ("Water", water::rows),
            ("Space", space::rows),
            ("Floating", floating::rows), // M3 run 6a (F1): moved off the Water tab
            ("Floating", bodies::rows),   // plan G-0045: after the floating rows, on the same tab
            ("Floating", cargo::rows),    // plan G-0056: room cargo, after the bodies rows
            ("Wind", wind::rows),         // Spike 1 M4 slice 1
        ];
        let mut rows = Vec::new();
        for (tab, make) in tabs {
            rows.extend(make().into_iter().map(|r| TuningRow { tab, ..r }));
        }
        let by_key = rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect();
        Table { rows, by_key }
    })
}

/// Every row, in F5 tab order.
pub fn rows() -> &'static [TuningRow] {
    &table().rows
}

/// The row for `key`, if there is one.
pub fn row(key: &str) -> Option<&'static TuningRow> {
    table().by_key.get(key).map(|&i| &table().rows[i])
}

/// The effects a change from `before` to `after` needs (each once, in [`After`]'s order).
pub fn effects_of_change(before: &Tuning, after: &Tuning) -> BTreeSet<After> {
    rows()
        .iter()
        .filter(|r| r.after != After::Nothing && r.get(before) != r.get(after))
        .map(|r| r.after)
        .collect()
}

impl Tuning {
    /// One setting's value by its key (None for an unknown key).
    pub fn get_key(&self, key: &str) -> Option<TuneValue> {
        row(key).map(|r| r.get(self))
    }

    /// Set one setting by its key, clamped to its row's range (see [`TuningRow::set`]). Returns what the change must
    /// do straight away (the server does it in `change_tuning`, which compares before and after).
    pub fn set_key(&mut self, key: &str, value: TuneValue) -> Result<After, String> {
        let r = row(key).ok_or_else(|| format!("no setting '{key}'"))?;
        r.set(self, value)?;
        Ok(r.after)
    }

    /// This tuning with every setting inside its row's range (floats that aren't numbers → their default), and one
    /// warning per setting that changed. Used on everything that arrives from outside the F5 panel: saves, presets,
    /// a guest's `SetTuning`, the host's `ServerMsg::Tuning` (SV-05, GP-07).
    pub fn sanitized(mut self) -> (Tuning, Vec<String>) {
        let warnings = rows()
            .iter()
            .filter_map(|r| r.sanitize(&mut self))
            .collect();
        (self, warnings)
    }

    /// Read a tuning from RON text, one field at a time if the whole text can't be read (see `lenient.rs`), then
    /// [`Tuning::sanitized`]. Returns the tuning, the keys that couldn't be read (they keep their defaults), and every
    /// warning (dropped fields and clamped values).
    pub fn read_lenient(text: &str) -> (Tuning, Vec<String>, Vec<String>) {
        let (mut t, dropped, mut warnings) = lenient::read(text);
        t.weather.bring_up_to_date(text); // Spike 1 M4 slice 4b: an untouched storm of 200 px/s is 160 now
        let (t, clamped) = t.sanitized();
        warnings.extend(clamped);
        (t, dropped, warnings)
    }
}

#[cfg(test)]
mod tests;
