//! # A player's collected crumbs, as the wire carries them (background walls part B, plan G-0039 step 11)
//!
//! **What it's for.** Mining drops a crumb for every pixel; when a block's worth of crumbs lies close to a player,
//! they are pulled in and counted in that player's **collected tally** (`sa_server` `collect.rs`). The host keeps
//! every player's tally; a guest is sent its own ([`crate::ServerMsg::Collected`]) whenever it changes, so its F3 line
//! and bug reports show what it has collected.
//!
//! ```text
//!   Tally { rows: [ TallyRow { material: 2 (dirt), blocks: 3, px: 192 }, TallyRow { material: 3 (stone), .. } ] }
//! ```
//!
//! `px` counts every pixel of each material; `blocks` counts each block's worth under the material most of its
//! pixels were (a block's worth of 60 dirt + 4 stone is a dirt block, idea I-0155's default). Spike 5 turns each
//! block's worth into a weakly packed block in the inventory.

use serde::{Deserialize, Serialize};

/// One material's line of a tally.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TallyRow {
    /// The material's byte (flags never set).
    pub material: u8,
    /// Blocks' worth collected under this material's name.
    pub blocks: u32,
    /// Pixels of this material collected (whatever block's worth they came in).
    pub px: u64,
}

/// A player's collected tally: one row per material that has any, in material order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub rows: Vec<TallyRow>,
}

impl Tally {
    /// The row for material `m`, made (in order) if it isn't there yet.
    pub fn row_mut(&mut self, m: u8) -> &mut TallyRow {
        let i = match self.rows.binary_search_by_key(&m, |r| r.material) {
            Ok(i) => i,
            Err(i) => {
                self.rows.insert(
                    i,
                    TallyRow {
                        material: m,
                        ..Default::default()
                    },
                );
                i
            }
        };
        &mut self.rows[i]
    }

    /// Blocks' worth collected under material `m`.
    pub fn blocks_of(&self, m: u8) -> u32 {
        self.rows
            .iter()
            .find(|r| r.material == m)
            .map_or(0, |r| r.blocks)
    }

    /// Pixels of material `m` collected.
    pub fn px_of(&self, m: u8) -> u64 {
        self.rows
            .iter()
            .find(|r| r.material == m)
            .map_or(0, |r| r.px)
    }

    /// Every block's worth collected, all materials.
    pub fn total_blocks(&self) -> u32 {
        self.rows.iter().map(|r| r.blocks).sum()
    }

    /// Nothing collected yet?
    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(|r| r.blocks == 0 && r.px == 0)
    }

    /// In words, with `name` giving each material's name: "dirt 3 blocks (192 px), stone 1 block (64 px)", or
    /// "nothing yet".
    pub fn words(&self, name: impl Fn(u8) -> String) -> String {
        let parts: Vec<String> = (self.rows.iter())
            .filter(|r| r.blocks > 0 || r.px > 0)
            .map(|r| {
                let s = if r.blocks == 1 { "" } else { "s" };
                format!("{} {} block{s} ({} px)", name(r.material), r.blocks, r.px)
            })
            .collect();
        if parts.is_empty() {
            "nothing yet".to_string()
        } else {
            parts.join(", ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_stay_in_material_order_and_add_up() {
        let mut t = Tally::default();
        assert!(t.is_empty());
        t.row_mut(3).px += 4;
        t.row_mut(2).px += 60;
        t.row_mut(2).blocks += 1;
        assert_eq!(
            t.rows.iter().map(|r| r.material).collect::<Vec<_>>(),
            [2, 3]
        );
        assert_eq!((t.blocks_of(2), t.px_of(2), t.px_of(3)), (1, 60, 4));
        assert_eq!(t.total_blocks(), 1);
        let name = |m: u8| if m == 2 { "dirt" } else { "stone" }.to_string();
        assert_eq!(t.words(name), "dirt 1 block (60 px), stone 0 blocks (4 px)");
    }
}
