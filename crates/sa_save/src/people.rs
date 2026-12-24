//! # Whose player number is whose: section `people` (server groundwork HS-0, row 3)
//!
//! **What it's for.** A player number belongs to one person for as long as the world exists (`sa_net/src/people.rs` has
//! the rules). This section keeps the list over a save: the highest number anyone ever had, and each person's key with
//! their number.
//!
//! **Optional, version 1:** an older build skips it with a warning and hands numbers out its own way. A save from before
//! it loads with an empty list, and numbers that already own something in it go to nobody new. **Written only when
//! used:** a world nobody ever joined has no `people` section, so its save is byte for byte as before.
//!
//! **Worth knowing before you share a save:** the keys in it are how friends are recognised when they join you.

use serde::{Deserialize, Serialize};

/// Section `people` (version 1). `highest` 0 = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PeopleSection {
    /// The highest player number anyone has had.
    pub highest: u32,
    /// Each person's key and number.
    pub known: Vec<(u128, u32)>,
}

impl PeopleSection {
    /// Nobody ever joined (then the save has no `people` section).
    pub fn is_empty(&self) -> bool {
        self.highest == 0 && self.known.is_empty()
    }
}
