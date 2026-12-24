//! # Enum order is frozen (Spike 1 bridge, plan G-0025 E1–E2; outside review P-09 and NT-13)
//!
//! **What it's for.** postcard (the wire format) writes an enum's variant as its POSITION, and RON (saves, presets,
//! scripts) writes it by NAME. So a variant inserted in the middle, two variants swapped, or one renamed breaks
//! messages between builds, saved tunings, presets and scripts, silently. Until now only a comment ("new variants go
//! at the END") and the merging agent's eye guarded that, and parallel branches had already interleaved variants
//! once. This test makes it a rule a machine checks:
//!
//! ```text
//!   for each enum in LIST:      position p, then 512 zero bytes ──postcard──► decodes? its Debug text's name
//!   compare with enum_order.txt  "DebugCmd 12 Crumbs"  (one committed line per variant)
//!     same name at p      → fine
//!     another name at p   → FAIL "DebugCmd position 12: expected Crumbs, found WaterSpread: only append"
//!     past the file's end → FAIL with the exact lines to append (SA_APPEND_ENUM_ORDER=1 appends them for you)
//!     p fails, p+1 decodes → FAIL "a gap": that variant needs a hand-written sample
//! ```
//!
//! WHY zero bytes find every variant without hand-written samples: zero is a valid encoding of every field type the
//! messages use (0, false, empty text and lists, None, an enum's first variant), so position p followed by zeros
//! decodes exactly when variant p exists. WHY positions AND names rather than a snapshot of every message's bytes
//! (NT-13's wire snapshot): a byte snapshot would also fail on every field change and need regenerating all the time.
//!
//! A second test (E2) reads `src/*.rs` and fails if a `pub enum` is in neither LIST nor EXEMPT, so a new enum can't
//! be forgotten.

use sa_net::*;
use serde::de::DeserializeOwned;
use std::fmt::Debug;
use std::path::PathBuf;

/// The committed table: one line per variant, `<Enum> <position> <Name>`.
fn table_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/enum_order.txt")
}

/// Finds one enum's variants, in order (or says why it couldn't).
type VariantFinder = fn() -> Result<Vec<String>, String>;

/// Every enum whose variants travel on the wire or are named in a save, a preset or a script, with a function that
/// finds its variants. Order here = order in the table file (new enums go at the end).
fn list() -> Vec<(&'static str, VariantFinder)> {
    vec![
        ("ServerMsg", server_msg_variants),
        ("ClientMsg", variants::<ClientMsg>),
        ("DebugCmd", variants::<DebugCmd>),
        ("ParticleCmd", variants::<ParticleCmd>),
        ("ShipCmd", variants::<ShipCmd>),
        ("WaterCmd", variants::<WaterCmd>),
        ("SpaceCmd", variants::<SpaceCmd>),
        ("FloatingCmd", variants::<FloatingCmd>),
        ("PlaceTool", variants::<PlaceTool>),
        ("RemoveTool", variants::<RemoveTool>),
        ("MiningMode", variants::<MiningMode>),
        ("MiningOrder", variants::<MiningOrder>),
        ("ChunkEncoding", variants::<ChunkEncoding>),
        ("JoinMode", variants::<JoinMode>),
        ("GuestSpawn", variants::<GuestSpawn>),
        ("SplashAmount", variants::<SplashAmount>),
        ("ShipControls", variants::<ShipControls>),
        ("PlaceIntoLiquid", variants::<PlaceIntoLiquid>),
        ("FarChunks", variants::<FarChunks>),
        ("WaterModel", variants::<WaterModel>),
        ("LevellingSpeed", variants::<LevellingSpeed>),
        ("WavesPreset", variants::<WavesPreset>),
        ("CurrentPush", variants::<CurrentPush>),
        ("GravityFade", variants::<GravityFade>),
        ("SidewaysPush", variants::<SidewaysPush>),
        ("DragOn", variants::<DragOn>),
        ("ReentryHeat", variants::<ReentryHeat>),
        ("ThrustReference", variants::<ThrustReference>),
        ("ExitRule", variants::<ExitRule>),
        ("LostToSpace", variants::<LostToSpace>),
        ("SubstepsFrom", variants::<SubstepsFrom>),
        ("TestPath", variants::<TestPath>),
        ("FloatingModel", variants::<FloatingModel>),
        ("TuneValue", variants::<TuneValue>), // Spike 1 bridge run 1
        ("AboardFrame", variants::<AboardFrame>), // Spike 1 M3 slice B
        ("JumpOff", variants::<JumpOff>),     // Spike 1 M3 slice B
        ("SkyBlocksHold", variants::<SkyBlocksHold>), // Spike 1 bridge run 3
        ("SkySandGravity", variants::<SkySandGravity>), // Spike 1 bridge run 3
        ("DensityModel", variants::<DensityModel>), // Spike 1 M3 run 3 (slice C)
        ("FlightModel", variants::<FlightModel>), // flight track run 1 (G-0027 A)
        ("SeatExit", variants::<SeatExit>),   // fix run 3 (I-0144)
        ("FloatGravityModel", variants::<FloatGravityModel>), // gravity everywhere S1 (G-0049)
        ("CargoGrain", variants::<CargoGrain>), // room cargo slice 1 (G-0056)
        ("WindCmd", variants::<WindCmd>),     // Spike 1 M4 slice 1
    ]
}

/// `pub enum`s that are never serialised, with the reason (E2's coverage test accepts these).
const EXEMPT: [(&str, &str); 2] = [
    ("RleError", "an error type: never sent or saved"),
    ("Channel", "the name of a lane: never sent or saved"),
];

/// Position `p` as postcard writes an enum's variant (a varint), followed by 512 zero bytes.
fn probe_bytes(p: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut v = p;
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend_from_slice(&[0u8; 512]);
    out
}

/// The variant's name from its Debug text: `Gravity(0.0)` → `Gravity`, `Hello { .. }` → `Hello`.
fn name_of<T: Debug>(v: &T) -> String {
    let text = format!("{v:?}");
    text.split(['(', ' ', '{']).next().unwrap_or("").to_string()
}

/// Decode position p (then zeros) as a `T`: its variant's name, or None if that position isn't a variant.
fn decode_at<T: DeserializeOwned + Debug>(p: u32) -> Option<String> {
    postcard::from_bytes::<T>(&probe_bytes(p))
        .ok()
        .map(|v| name_of(&v))
}

/// Every variant of `T`, in position order. Err names a gap (position p fails, p + 1 decodes).
fn variants<T: DeserializeOwned + Debug>() -> Result<Vec<String>, String> {
    variants_with::<T>(&[])
}

/// Like [`variants`], with hand-written samples (a value's postcard bytes) for variants that can't be decoded from
/// zero bytes. Only `ServerMsg::PieceAdded` needs one today: its pixels are run-length packed, and an empty packing
/// isn't valid.
fn variants_with<T: DeserializeOwned + Debug>(samples: &[Vec<u8>]) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for p in 0u32..1000 {
        let sample = samples
            .iter()
            .filter(|s| s.first() == Some(&(p as u8)) && p < 128)
            .find_map(|s| postcard::from_bytes::<T>(s).ok().map(|v| name_of(&v)));
        match decode_at::<T>(p).or(sample) {
            Some(n) => names.push(n),
            None => {
                if decode_at::<T>(p + 1).is_some() {
                    return Err(format!(
                        "position {p} doesn't decode from zero bytes but {} does: that variant needs a hand-written \
                         sample in enum_order.rs",
                        p + 1
                    ));
                }
                return Ok(names);
            }
        }
    }
    Err("more than 1,000 variants?".into())
}

/// `ServerMsg`'s variants, with a sample for `PieceAdded` (a one-pixel piece).
fn server_msg_variants() -> Result<Vec<String>, String> {
    let piece = ServerMsg::PieceAdded {
        id: 1,
        w: 1,
        h: 1,
        cells: vec![3],
        origin: (0, 0),
        pose: PiecePose::default(),
    };
    variants_with::<ServerMsg>(&[codec::to_bytes(&piece)])
}

/// The table file's lines as (enum, position, name).
fn parse_table(text: &str) -> Vec<(String, u32, String)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(
                f.len(),
                3,
                "a table line is `<Enum> <position> <Name>`: {l}"
            );
            (
                f[0].to_string(),
                f[1].parse().expect("a position"),
                f[2].to_string(),
            )
        })
        .collect()
}

/// What one check found: lines that must be appended, and errors (a reorder, a rename, a removal, a gap).
#[derive(Debug, Default)]
struct Found {
    append: Vec<String>,
    errors: Vec<String>,
}

/// Compare the variants found in the code (`found`: enum → its names in order) with the table text.
fn check(table: &str, found: &[(&str, Result<Vec<String>, String>)]) -> Found {
    let rows = parse_table(table);
    let mut out = Found::default();
    for (enum_name, names) in found {
        let names = match names {
            Ok(n) => n,
            Err(e) => {
                out.errors.push(format!("{enum_name}: {e}"));
                continue;
            }
        };
        let committed: Vec<&(String, u32, String)> =
            rows.iter().filter(|r| r.0 == *enum_name).collect();
        for (i, r) in committed.iter().enumerate() {
            assert_eq!(
                r.1 as usize, i,
                "{enum_name}'s table lines must be in position order"
            );
        }
        for (p, name) in names.iter().enumerate() {
            match committed.get(p) {
                Some(r) if r.2 == *name => {}
                Some(r) => out.errors.push(format!(
                    "{enum_name} position {p}: expected {}, found {name}: only append (never insert, reorder or \
                     rename a variant)",
                    r.2
                )),
                None => out.append.push(format!("{enum_name} {p} {name}")),
            }
        }
        for r in committed.iter().skip(names.len()) {
            out.errors.push(format!(
                "{enum_name} position {}: {} is in the table but not in the code: a variant was removed",
                r.1, r.2
            ));
        }
    }
    out
}

/// Every enum in LIST, decoded.
fn found_now() -> Vec<(&'static str, Result<Vec<String>, String>)> {
    list().into_iter().map(|(n, f)| (n, f())).collect()
}

/// E1: the code's variants match the committed table; new variants (past its end) are listed to append.
#[test]
fn enum_order_matches_the_committed_table() {
    let path = table_path();
    let table = std::fs::read_to_string(&path).unwrap_or_default();
    let found = check(&table, &found_now());
    assert!(found.errors.is_empty(), "{}", found.errors.join("\n"));
    if found.append.is_empty() {
        return;
    }
    if std::env::var("SA_APPEND_ENUM_ORDER").as_deref() == Ok("1") {
        // Append only: existing lines are never rewritten.
        let mut text = table;
        if text.is_empty() {
            text.push_str(
                "# Frozen enum order (Spike 1 bridge E1): `<Enum> <position> <Name>`, one line per variant.\n\
                 # postcard sends a variant as its position, RON names it: never insert, reorder, rename or remove;\n\
                 # only append (SA_APPEND_ENUM_ORDER=1 cargo test -p sa_net --test enum_order appends new ones).\n",
            );
        }
        for l in &found.append {
            text.push_str(l);
            text.push('\n');
        }
        std::fs::write(&path, text).unwrap();
        return;
    }
    panic!(
        "new variants: append these lines to {} (or run with SA_APPEND_ENUM_ORDER=1):\n{}",
        path.display(),
        found.append.join("\n")
    );
}

/// E1: a doctored table with two DebugCmd lines' names swapped fails, naming both.
#[test]
fn a_swapped_pair_fails_naming_both() {
    let table = std::fs::read_to_string(table_path()).expect("the committed table");
    let (a, b) = ("DebugCmd 12 FallPx", "DebugCmd 13 WaterSpread");
    assert!(table.contains(a) && table.contains(b), "the lines to swap");
    let doctored = table
        .replace(a, "SWAP_A")
        .replace(b, "DebugCmd 13 FallPx")
        .replace("SWAP_A", "DebugCmd 12 WaterSpread");
    let found = check(&doctored, &found_now());
    let all = found.errors.join("\n");
    assert!(all.contains("expected WaterSpread, found FallPx"), "{all}");
    assert!(all.contains("expected FallPx, found WaterSpread"), "{all}");
}

/// E1: a variant missing from the code (a removed line) and a gap both fail; a table that stops early asks to append.
#[test]
fn a_removed_variant_fails_and_new_ones_are_listed_to_append() {
    let table = std::fs::read_to_string(table_path()).expect("the committed table");
    let extra = format!("{table}GuestSpawn 2 Nowhere\n");
    let found = check(&extra, &found_now());
    assert!(
        found.errors.iter().any(|e| e.contains("Nowhere")),
        "{:?}",
        found.errors
    );
    let short: String = table
        .lines()
        .filter(|l| !l.starts_with("JoinMode 1 "))
        .map(|l| format!("{l}\n"))
        .collect();
    let found = check(&short, &found_now());
    assert_eq!(found.append, vec!["JoinMode 1 StreamAll".to_string()]);
}

/// E2: every `pub enum` in `src/*.rs` is in LIST or EXEMPT, so a new one can't be forgotten.
#[test]
fn every_pub_enum_in_the_crate_is_covered() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let listed: Vec<&str> = list().iter().map(|(n, _)| *n).collect();
    let mut missing = Vec::new();
    let mut count = 0;
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix("pub enum ") else {
                continue;
            };
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            count += 1;
            if !listed.contains(&name.as_str()) && !EXEMPT.iter().any(|(e, _)| *e == name) {
                missing.push(format!("{name} ({})", path.display()));
            }
        }
    }
    assert!(
        count > 30,
        "found only {count} pub enums: is the scan reading src/?"
    );
    assert!(
        missing.is_empty(),
        "add these to enum_order.rs's list() (or to EXEMPT with a reason): {missing:?}"
    );
}
