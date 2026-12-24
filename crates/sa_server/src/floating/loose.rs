//! # Loose pieces a scenario drops in at the start (Spike 1 M3, C0; plan G-0024)
//!
//! **What it's for.** The floating test bench (`scenarios/float-lab.ron`, later the harbour) needs blocks that start
//! as falling pieces rather than as ground: a planks block that should float, a stone block that should sink. A
//! scenario lists them in its `pieces` field; the front end (`sa_client` `session/ships.rs`) asks the server for each
//! one here, after the scenario's ships, before the first tick (so the nothing-made-or-lost check counts them from
//! the start, like a ship's pixels).
//!
//! ```text
//!   scenario.pieces (material, rectangle) ──► Server::add_loose_piece ──► a one-material picture ──► Crumble::add_body
//!        (BodyKind::Debris: it falls, lands, and settles back into pixels once it rests on solid ground)
//!   the piece's id is remembered (`FloatingState::loose`), so a script can name "the scenario's piece number n"
//! ```

use crate::piece::Bitmap;
use crate::{BodyKind, Server};
use sa_world::{Behaviour, Material};

impl Server {
    /// Make a loose block of `material`, `w` × `h` px with its top-left at world pixel `top_left`, as a falling piece
    /// (debris: it settles back into pixels once it rests on solid ground), and remember it as the scenario's next
    /// loose piece. Returns its piece id. Only a solid material can be a piece: air, water, sand and gravel are
    /// refused (the error says why), as is an empty rectangle.
    pub fn add_loose_piece(
        &mut self,
        material: Material,
        top_left: (i64, i64),
        w: i64,
        h: i64,
    ) -> Result<u32, String> {
        if w <= 0 || h <= 0 {
            return Err(format!("a loose piece needs a size, not {w} × {h} px"));
        }
        let solid = material != Material::Air
            && self.materials.get(material).behaviour == Behaviour::Static;
        if !solid {
            return Err(format!(
                "'{}' can't be a loose piece: only solid materials fall as pieces",
                material.name()
            ));
        }
        let mut bitmap = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                bitmap.set(x, y, material as u8);
            }
        }
        let id = self.crumble.add_body(
            bitmap,
            top_left,
            BodyKind::Debris,
            &self.materials,
            &self.tuning,
            &self.world,
        );
        self.floating.loose.push(id);
        Ok(id)
    }

    /// Plan G-0045 slice 2: make a loose body DRAWN in ship letters (`layout`, see `ship/layout.rs`: `W` planks, `K`
    /// stone, `H` hull, `.` empty, or a built-in name such as `"RAFT"`) with its picture's top-left at world pixel
    /// `top_left`, as a falling piece (debris), and remember it as the scenario's next loose piece. It isn't a ship:
    /// whether it has rooms is decided by its shape (`floating/body_rooms.rs`). A seat (S) or thruster (T) is refused
    /// (those make a ship); a doorway (D) or crate spot (C) is just an empty cell. Returns its piece id.
    pub fn add_loose_layout(
        &mut self,
        layout: &[String],
        top_left: (i64, i64),
    ) -> Result<u32, String> {
        let shape = crate::ship::read_layout(layout)?;
        if layout.is_empty() || shape.has_seat || shape.has_thruster {
            return Err(
                "a drawn loose piece can't have a seat (S) or thruster (T): make it a ship".into(),
            );
        }
        if shape.bitmap.count() == 0 {
            return Err("a drawn loose piece needs at least one solid block".into());
        }
        let id = self.crumble.add_body(
            shape.bitmap,
            top_left,
            BodyKind::Debris,
            &self.materials,
            &self.tuning,
            &self.world,
        );
        self.floating.loose.push(id);
        Ok(id)
    }

    /// The scenario's loose pieces' ids, in the order the scenario listed them (one that has since settled back into
    /// pixels keeps its place in the list but is no longer a piece).
    pub fn loose_pieces(&self) -> &[u32] {
        &self.floating.loose
    }

    /// Fix run 16 (E-0079): the scenario's loose-piece list for a save (section `loose`; empty, and so not written,
    /// when the scenario dropped none). WHY save it: before this, a loaded world had no list, so the flight log called
    /// a raft "debris" and the test bench's `ship: 100+` tools found nothing (only the harness put it back, through a
    /// `set_loose_pieces` that this section replaced).
    pub(crate) fn loose_to_save(&self) -> sa_save::LooseSection {
        sa_save::LooseSection {
            pieces: self.floating.loose.clone(),
        }
    }

    /// Fix run 16 (E-0079): put back the scenario's loose-piece list from a save. A save from before the `loose`
    /// section has none (an empty list, as every load gave before).
    pub(crate) fn loose_from_save(&mut self, save: &sa_save::LooseSection) {
        self.floating.loose = save.pieces.clone();
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use sa_world::{Material, World, WorldSize};

    /// A loose block becomes a piece of exactly its pixels (counted by the nothing-made-or-lost check from the first
    /// tick), it's remembered in order, and liquids or empty sizes are refused.
    #[test]
    fn a_loose_piece_is_a_piece_of_its_material() {
        let w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        let mut s = Server::new(w);
        let id = s
            .add_loose_piece(Material::Crate, (40, 20), 16, 16)
            .unwrap();
        let p = &s.crumble.pieces()[&id];
        assert_eq!(p.bitmap.count(), 256);
        assert_eq!((p.pose.x, p.pose.y), (48.0, 28.0), "the picture's middle");
        assert_eq!(s.loose_pieces(), &[id]);
        assert!(s.add_loose_piece(Material::Water, (0, 0), 8, 8).is_err());
        assert!(s.add_loose_piece(Material::Stone, (0, 0), 0, 8).is_err());
        s.tick();
        assert!(
            s.conservation().mismatches.is_empty(),
            "counted from the start"
        );
    }

    /// Fix run 16 (E-0079): a save keeps the scenario's loose-piece list, in its order, and a load puts it back
    /// (before, a loaded server had an empty list and only the test harness handed it back). A save from before the
    /// `loose` section (its list emptied here) loads with an empty list, as before.
    #[test]
    fn a_save_keeps_the_scenarios_loose_piece_list() {
        let base = crate::tests::flat_world();
        let mut s = Server::new(base.clone());
        let a = s
            .add_loose_piece(Material::Crate, (40, 20), 16, 16)
            .unwrap();
        let b = s.add_loose_piece(Material::Stone, (200, 20), 8, 8).unwrap();
        s.tick();
        let file = s.snapshot(false);
        let bytes = file.to_bytes().unwrap();
        let (read, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let mats = sa_world::MaterialTable::builtin();
        let (loaded, _) = Server::restore(base.clone(), mats.clone(), &read).unwrap();
        assert_eq!(
            loaded.loose_pieces(),
            &[a, b],
            "the list came back, in order"
        );
        let mut old = read;
        old.loose = Default::default(); // a save written before the section
        let (loaded, _) = Server::restore(base, mats, &old).unwrap();
        assert!(loaded.loose_pieces().is_empty());
    }
}
