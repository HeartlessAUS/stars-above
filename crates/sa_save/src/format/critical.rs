//! # Critical sections, and saving over a save we only partly read (outside review SV-03, plan review P-08 rule 3)
//!
//! **The problem.** A newer build may add a section (Spike 1's room water, say) or write a newer version of one
//! (`pieces` with buoyancy). An older build skips what it doesn't understand and loads the rest, which is right for
//! a picture or a cache, but wrong for real world data: the older build then saves the world WITHOUT that part, and
//! it's gone for good (ships and crates vanished in the review's test).
//!
//! **The two rules** (inside save format 1, so today's saves and the committed v1 fixture are unaffected):
//! 1. A section whose tag starts with `!` is **critical**: "if you don't understand this, don't load the save".
//!    A build that doesn't know a critical tag, or knows it only at an older version, refuses the whole load (the
//!    save is then kept aside, never deleted: `unloadable.rs`). Write new world-shaping data under a critical tag
//!    (`!rooms`, or `!pieces` for a pieces version older builds must not drop); keep cosmetic or recomputable data
//!    in ordinary, optional sections.
//! 2. A load that **skipped** any section (an unknown one, or a known one at a newer version) reports the skipped
//!    tags ([`super::LoadedSave::skipped`]); the game then refuses to save over that file (`sa_client`'s
//!    `Session::save_paused`), because saving would erase what it skipped.
//!
//! ```text
//!   unknown tag "water"   ──► skipped (warning) ──► loads, but this build won't save over the file
//!   unknown tag "!rooms"  ──► load refused       ──► the save is kept aside as <name>.unloadable-<date>.sav
//! ```
//!
//! Also here: two helpers that make a save look like a newer build wrote it, for tests and tools (the game never
//! calls them).

use super::{RawSection, SaveError, pack, unpack_sections};

/// The first character of a critical section's tag.
pub(super) const CRITICAL_MARK: char = '!';

/// Is this tag a critical section's ("don't load the save without it")?
pub(super) fn is_critical(tag: &str) -> bool {
    tag.starts_with(CRITICAL_MARK)
}

/// A copy of the save `bytes` with one more section (`tag`, `version`, raw `data`) added at the end: what a newer
/// build's extra part looks like to this one. For tests and tools; the game never calls it.
pub fn with_extra_section(
    bytes: &[u8],
    tag: &str,
    version: u16,
    data: Vec<u8>,
) -> Result<Vec<u8>, SaveError> {
    let mut sections = unpack_sections(bytes)?;
    sections.push(RawSection {
        tag: tag.to_string(),
        version,
        data,
    });
    pack(&sections)
}

/// A copy of the save `bytes` with every section tagged `tag` re-labelled as `version` (its bytes unchanged): what
/// a newer build's version of that part looks like to this one. For tests and tools; the game never calls it.
pub fn with_section_version(bytes: &[u8], tag: &str, version: u16) -> Result<Vec<u8>, SaveError> {
    let mut sections = unpack_sections(bytes)?;
    for s in sections.iter_mut().filter(|s| s.tag == tag) {
        s.version = version;
    }
    pack(&sections)
}

/// Which sections the save `bytes` holds, as (tag, version), in file order. For tests and tools (the frozen-sections
/// test checks this game still writes exactly the sections and versions it has fixtures for: outside review SV-09).
pub fn sections_in(bytes: &[u8]) -> Result<Vec<(String, u16)>, SaveError> {
    Ok(unpack_sections(bytes)?
        .into_iter()
        .map(|s| (s.tag, s.version))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::super::SaveFile;
    use super::super::tests::sample;
    use super::*;

    #[test]
    fn an_unknown_critical_section_stops_the_load() {
        let bytes =
            with_extra_section(&sample().to_bytes().unwrap(), "!water", 1, vec![1, 2, 3]).unwrap();
        // (Matched, not unwrap_err: a loaded save's Debug text is megabytes long.)
        let Err(e) = SaveFile::from_bytes(&bytes) else {
            panic!("a save with an unknown critical part loaded");
        };
        assert!(e.from_a_newer_game(), "{e:?}");
        assert!(e.to_string().contains("'!water'"), "{e}");
    }

    #[test]
    fn an_unknown_ordinary_section_loads_but_is_reported_as_skipped() {
        let bytes =
            with_extra_section(&sample().to_bytes().unwrap(), "water", 1, vec![1, 2, 3]).unwrap();
        let loaded = SaveFile::load_bytes(&bytes).unwrap();
        assert_eq!(loaded.file, sample(), "everything else loaded");
        assert_eq!(loaded.skipped, ["water"]);
        assert!(
            loaded.warnings[0].contains("'water'"),
            "{:?}",
            loaded.warnings
        );
    }

    #[test]
    fn a_newer_optional_section_is_reported_as_skipped() {
        // The review's probe: a newer build wrote `pieces` at version 4. It loads without pieces, and says so, so
        // the game can refuse to save the world without them.
        let bytes = with_section_version(&sample().to_bytes().unwrap(), "pieces", 4).unwrap();
        let loaded = SaveFile::load_bytes(&bytes).unwrap();
        assert!(loaded.file.pieces.pieces.is_empty());
        assert_eq!(loaded.skipped, ["pieces"]);
    }

    #[test]
    fn a_normal_save_skips_nothing() {
        let loaded = SaveFile::load_bytes(&sample().to_bytes().unwrap()).unwrap();
        assert!(loaded.skipped.is_empty() && loaded.warnings.is_empty());
        assert!(is_critical("!rooms") && !is_critical("rooms") && !is_critical(""));
    }
}
