//! # Saving and loading the server's world (M6, plan G-0018)
//!
//! **What it's for.** [`Server::snapshot`] writes down everything the game needs to carry on exactly where it was;
//! [`Server::restore`] builds a server from that. The session (`sa_client`) adds the scenario and writes the file;
//! the file format itself is crate `sa_save`.
//!
//! ```text
//!  snapshot:  changed chunks (or all) ─┐   planet chunks → `chunks`; sky chunks → `!sky` (Spike 1 bridge K3)
//!             players, pieces, sim ────┼──► SaveFile (minus the scenario, which the session adds)
//!             tuning as RON text ──────┘
//!
//!  restore:   the untouched world, generated again from the scenario ──► lay the saved chunks over it (sky too)
//!             ──► a fresh server on it ──► tuning, tick, sand/water memory, players, pieces (bodies exact)
//!             ──► support counted afresh, physics terrain built from the loaded pixels
//! ```
//!
//! **"Changed since generation"** without any bookkeeping in the tick: every chunk has a change counter that goes
//! up whenever one of its pixels changes (`sa_world::Chunk::version`). The server notes every chunk's counter when it
//! starts ([`Server::new`]); a chunk whose counter has moved since has changed. A chunk that changed and changed back
//! is still saved: correct, just slightly bigger. After a load the notes are the regenerated world's, so the loaded
//! chunks count as changed and the next save keeps them.
//!
//! **Rebuilt, not saved:** what holds each block up (one full count and sweep at load, a few ms), the physics terrain
//! (from the loaded pixels), the pieces' footprints. They follow from the pixels, so saving them would only risk
//! them disagreeing. Held generated sand (Q-0019) is a flag in the pixel bytes, so it's saved and loaded unchanged;
//! the held-sand change list (`held_changes`) is empty between ticks, so there is nothing of it to save.
//!
//! **Flying particles** (M4 slices 3–4) are never saved: [`Server::snapshot`] lands them first (nothing made or lost).
//! What a loaded world does need from slices 3–4 is saved: each piece's body kind (as a "never settles" flag,
//! `crumble/kind.rs`) and rest check (`pieces` version 3) and which crumbs mining made, the only ones that may fade
//! (`sim` version 2). The particle tuning is
//! part of [`Tuning`] (RON with `#[serde(default)]`, so older saves load with the defaults).

use crate::player::Player;
use crate::sky::{ChunkVersions, lay_sky};
use crate::{LOCAL_PLAYER, NewPiece, Server, Tuning, new_piece};
use sa_save::{ChunkSave, SaveFile, SimSection, WorldSection};
use sa_sim::SimState;
use sa_world::{CHUNK, GENERATOR_VERSION, MaterialTable, World};

/// Every chunk's change counter: the planet's in chunk-list order (index cy × chunks_x + cx) and, since the bridge
/// (K2), each stored sky chunk's (`sky.rs`).
pub(crate) fn chunk_versions(world: &World) -> ChunkVersions {
    ChunkVersions::of(world)
}

impl Server {
    /// The chunks whose pixels changed since this world was generated (or, after a load, since the untouched world
    /// was generated again), as (cx, cy), in order: the planet's first (row by row), then the sky's (top row first;
    /// Spike 1 bridge K2, `sky.rs`). The one "changed since the start" list (merge of M6 and M7): a save stores
    /// exactly these, and a guest joining late (M7 `join_player`) is sent exactly these, because it rebuilds
    /// everything else from the scenario. Worked out from each chunk's change counter, so it needs no bookkeeping in
    /// the tick and catches every change, reported to clients or not.
    pub fn changed_chunks(&self) -> Vec<(i64, i64)> {
        let size = self.world.size();
        let cxs = size.chunks_x as i64;
        let mut out: Vec<(i64, i64)> = (0..self.base_versions.planet.len())
            .map(|i| (i as i64 % cxs, i as i64 / cxs))
            .filter(|&(cx, cy)| {
                let i = (cy * cxs + cx) as usize;
                self.world.chunk_version(cx, cy) != self.base_versions.planet[i]
            })
            .collect();
        out.extend(self.sky_chunks_since_start(false));
        out
    }

    /// Everything the game needs to carry on exactly from this moment, ready to write (see the file header). The
    /// `world` section only has the seed and size: the session adds the scenario. `whole_world` = every chunk, not
    /// just the changed ones (setting "Save the whole world").
    ///
    /// Flying pixel particles (M4 slices 3–4) land first, each in its nearest free cell ([`Server::land_all_particles`]):
    /// nothing is made or lost, and a save never has to hold pixels in mid-air. WHY `&mut`: landing changes the live
    /// world too (the chunks they land in go out with the next tick's news), so the game carries on from exactly
    /// what was saved.
    pub fn snapshot(&mut self, whole_world: bool) -> SaveFile {
        self.land_all_particles();
        self.finish_hauls(true); // part B: crumbs flying into a player are banked now (a save holds none in flight)
        let size = self.world.size();
        let chunks: Vec<(i64, i64)> = if whole_world {
            let mut all: Vec<(i64, i64)> = (0..size.chunks_y as i64)
                .flat_map(|cy| (0..size.chunks_x as i64).map(move |cx| (cx, cy)))
                .collect();
            all.extend(self.sky_chunks_since_start(true)); // Spike 1 bridge K3: and every sky chunk that matters
            all
        } else {
            self.changed_chunks()
        };
        // Planet chunks go in `chunks` (rows 0 and down, as since M6); sky chunks in the `!sky` section (K3).
        let (planet, sky): (Vec<_>, Vec<_>) = chunks.into_iter().partition(|&(_, cy)| cy >= 0);
        let sim = self.sim.state();
        SaveFile {
            world: WorldSection {
                seed: self.world.seed(),
                chunks_x: size.chunks_x,
                chunks_y: size.chunks_y,
                whole_world,
                // Untouched ground is generated again at load: which generator made it decides whether it can differ.
                generator_version: GENERATOR_VERSION,
                ..Default::default()
            },
            chunks: planet
                .into_iter()
                .map(|(cx, cy)| ChunkSave {
                    cx: cx as u32,
                    cy: cy as u32,
                    cells: self.world.chunk_cells(cx, cy).to_vec(),
                })
                .collect(),
            players: (self.players.iter())
                .chain(self.ships.rider_players()) // M5: riders are saved like everyone else
                .map(|p| {
                    // Spike 1 M3: a player aboard is saved at their world spot (`aboard` holds the rest).
                    let p = crate::floating::world_copy(p, self.crumble.places());
                    p.to_save(self.inputs.get(&p.id))
                })
                .collect(),
            pieces: self.crumble.to_save(),
            sim: SimSection {
                tick: self.tick,
                awake: sim.awake,
                crumb_chunks: sim.crumb_chunks,
                held_by_player: sim.held_by_player,
                fades: sim.fades,
            },
            tuning_ron: ron::to_string(&self.tuning).unwrap_or_default(),
            info: Default::default(),
            ships: self.ships_to_save(), // M5: which pieces are ships and crates, who rides (`ship/snapshot.rs`)
            sky: self.sky_to_save(&sky), // Spike 1 bridge K3: empty (no `!sky` written) while the sky holds nothing
            aboard: self.aboard_to_save(), // Spike 1 M3: who stands aboard which ship (`floating/aboard_tick.rs`)
            floating: self.floating_to_save(), // Spike 1 M3 F2: rooms and room water (`floating/snapshot.rs`)
            background: self.back_to_save(), // background walls (G-0039): changed back walls (`background.rs`)
            crumbs: self.crumbs_to_save(), // part B: collected tallies and pack waits (`collect.rs`)
            loose: self.loose_to_save(), // fix run 16 (E-0079): the scenario's loose-piece list (`floating/loose.rs`)
            cargo: self.cargo_to_save(), // plan G-0056: grains in bodies' rooms (`floating/cargo_snapshot.rs`)
            room_pull: self.room_pull_to_save(), // ship tests S4: the pull inside them (`floating/room_down.rs`)
            authors: self.crumble.authors_to_save(), // HS-0: who made and touched what (`crumble/authors.rs`)
            people: people_to_save(&self.people),    // HS-0: whose player number is whose
            out_tray: self.out_tray_to_save(), // HS-0: what has left and isn't in a file yet (`space/out_tray.rs`)
        }
    }

    /// A server carrying on from `save`. `base` is the world as generated from the save's scenario (seed and
    /// structures, nothing changed); `materials` are the game's materials. Returns the server and any warnings (the
    /// tuning text couldn't be read, a piece was damaged…). A save for a different planet size or with a damaged
    /// chunk is an error, and nothing is built.
    pub fn restore(
        base: World,
        materials: MaterialTable,
        save: &SaveFile,
    ) -> Result<(Server, Vec<String>), String> {
        Self::restore_with_gravity(base, materials, save, None)
    }

    /// [`Server::restore`], knowing the scenario's gravity (`scenario_g`, already held to the F5 range): if the save's
    /// gravity can't be read, the world gets its scenario's gravity back instead of 1 g (outside review SV-05: a Moon
    /// world came back at 1 g).
    pub fn restore_with_gravity(
        mut base: World,
        materials: MaterialTable,
        save: &SaveFile,
        scenario_g: Option<f64>,
    ) -> Result<(Server, Vec<String>), String> {
        let size = base.size();
        if (save.world.chunks_x, save.world.chunks_y) != (size.chunks_x, size.chunks_y) {
            return Err(format!(
                "the save is for a planet {} × {} chunks, but this game makes {} × {}",
                save.world.chunks_x, save.world.chunks_y, size.chunks_x, size.chunks_y
            ));
        }
        // Note the untouched world's counters BEFORE laying the saved chunks over it, so those count as changed (the
        // next save keeps them, and M7's late joiners are sent them). Likewise its fingerprint: a guest rebuilds the
        // untouched world from the scenario and checks it against this.
        let base_versions = chunk_versions(&base);
        let start_fingerprint = base.fingerprint();
        let back_base = crate::background::BackState::new(&base); // background walls: the base's counters
        lay_chunks(&mut base, &save.chunks)?;
        lay_sky(&mut base, &save.sky)?; // Spike 1 bridge K3 (`sky.rs`)
        crate::background::lay_back(&mut base, &save.background.chunks)?; // background walls (G-0039)
        let mut warnings = Vec::new();
        let (mut tuning, dropped) = read_tuning(&save.tuning_ron, &mut warnings);
        if let Some(g) = scenario_g.filter(|_| dropped.iter().any(|k| k == "planet_g" || k == "*"))
        {
            tuning.planet_g = g; // the scenario's own gravity, not 1 g
        }
        let mut s = Server::new(base);
        s.base_versions = base_versions;
        s.start_fingerprint = start_fingerprint;
        s.set_back_base(back_base); // the loaded back walls count as changed (saved again, sent to late joiners)
        s.lay_ship_backs(&save.background.ships); // ships' mined back walls (background walls, G-0039)
        s.set_materials(materials);
        s.tuning = tuning;
        s.tuning.set_planet(size); // Spike 1 M1: never saved; it always comes from the world
        s.copy_crumb_settings(); // part B: the simulation's copies of the crumb settings (never saved either)
        // Server::new counted support with the built-in materials and default numbers; count again if either differs.
        if *s.materials() != MaterialTable::builtin() || tuning.support != Tuning::default().support
        {
            s.support = (tuning.support.on)
                .then(|| crate::sky::support_for(&s.world, &s.materials, &s.tuning)); // bridge L2: with its band
        }
        s.tick = save.sim.tick;
        s.sim.set_state(&SimState {
            awake: save.sim.awake.clone(),
            crumb_chunks: save.sim.crumb_chunks.clone(),
            held_by_player: save.sim.held_by_player.clone(),
            // Which crumbs mining made (M4 slices 3–4). A save from before them has none: nothing fades after
            // loading, which errs towards keeping pixels (`sa_save` sim version 1).
            fades: save.sim.fades.clone(),
        });
        s.crumbs_from_save(&save.crumbs); // part B: collected tallies and mining crumbs' pack waits (`collect.rs`)
        s.sky_sim_from_save(&save.sky); // Spike 1 bridge L1: the sky's part (`sky.rs`)
        if !s.tuning.held_sand {
            // WHY: with "generated sand is fixed until disturbed" off, nothing in the world is held (switching it off
            // let every held pixel go, and those chunks were saved). Only ground generated again by a NEWER generator
            // than the save's can still hold some: let it go too, as the switch says (Q-0019, `held.rs`).
            s.let_go_all_held();
        }
        s.players = save.players.iter().map(Player::from_save).collect();
        // Every player gets an outbox, as `add_player` gives one (M7): player 0 the local one without a budget. They
        // start with nothing waiting: whoever holds a loaded world's client copies it whole, pieces included (the
        // session does, for player 0), and a guest who joins after the load is caught up by `join_player`.
        for p in &s.players {
            s.clients.add(p.id, p.id == LOCAL_PLAYER);
        }
        let problems = s.crumble.restore(
            &save.pieces,
            &s.world,
            &s.materials,
            &s.tuning,
            &mut s.sim,
            save.sim.tick,
        );
        warnings.extend(problems);
        s.ships_from_save(&save.ships, &mut warnings); // M5: ships, crates, riders back in their seats
        s.find_rooms_after_load(); // plan G-0045 slice 2: every body's rooms by shape, at once (`floating/body_rooms.rs`)
        s.floating_from_save(&save.floating, &mut warnings); // Spike 1 M3 F2: rooms and room water back
        s.cargo_from_save(&save.cargo, &mut warnings); // plan G-0056: grains in rooms (after the rooms)
        s.aboard_from_save(&save.aboard, &mut warnings); // Spike 1 M3: players back aboard their ships
        s.loose_from_save(&save.loose); // fix run 16 (E-0079): the scenario's loose-piece list
        s.room_pull_from_save(&save.room_pull); // ship tests S4: after the rooms, the cargo and the frames
        s.crumble.authors_from_save(&save.authors); // HS-0: after the pieces; an older save: nobody's
        s.people = people_from_save(save); // HS-0: whose player number is whose
        s.out_tray_from_save(&save.out_tray); // HS-0
        let pieces: Vec<NewPiece> = s.crumble.pieces().values().map(new_piece).collect();
        if let Some(local) = s.clients.get_mut(LOCAL_PLAYER) {
            local.already_has_pieces(&pieces, size);
        }
        if save.world.generator_version != GENERATOR_VERSION {
            // WHY (merging M6 with the M4 fixes): a save from an older generator lays its changed chunks over ground
            // this generator made, which can differ (generator 2 writes its sand HELD). Blocks break-off had left
            // dormant would see their surroundings "change" and collapse all over the planet, though nothing
            // happened next to them. The regenerated ground counts as the world as loaded instead.
            s.crumble
                .keep_regenerated_ground_still(&s.world, s.support.as_ref(), &s.tuning);
        }
        Ok((s, warnings))
    }
}

/// HS-0: the list of whose player number is whose, for the save (empty while nobody has ever joined).
fn people_to_save(people: &sa_net::People) -> sa_save::PeopleSection {
    let (highest, known) = people.parts();
    sa_save::PeopleSection {
        highest,
        known: known.collect(),
    }
}

/// HS-0: the list back from a save. Every number that owns something in it counts as used, whatever the list says: a
/// save from before the list has none, and its things must not go to the next stranger.
fn people_from_save(save: &SaveFile) -> sa_net::People {
    let list = &save.people;
    let mut people = sa_net::People::from_parts(list.highest, list.known.iter().copied());
    let players = save.players.iter().map(|p| p.id);
    let collected = save.crumbs.players.iter().map(|c| c.id);
    let placed = save.authors.placed.iter().map(|r| r.who);
    let bodies = (save.authors.bodies.iter())
        .flat_map(|b| b.made_by.into_iter().chain(b.touched.map(|t| t.who)));
    for number in players.chain(collected).chain(placed).chain(bodies) {
        people.used(number);
    }
    people
}

/// Lay the saved chunks over the generated world. A chunk outside the world or of the wrong size means a damaged
/// save: an error, so a half-loaded world is never played.
fn lay_chunks(world: &mut World, chunks: &[ChunkSave]) -> Result<(), String> {
    let size = world.size();
    for c in chunks {
        let inside = c.cx < size.chunks_x && c.cy < size.chunks_y;
        if !inside || c.cells.len() != CHUNK * CHUNK {
            return Err(format!("the save's chunk ({}, {}) is damaged", c.cx, c.cy));
        }
        world.set_chunk_cells(c.cx as i64, c.cy as i64, &c.cells);
    }
    Ok(())
}

/// The saved tuning (RON text), read leniently (Spike 1 bridge T3, outside review SV-05 and GP-07): the whole text
/// the old way first; only if that fails, field by field, so one unreadable number costs only that number (it keeps
/// its default, with a warning). Then every number is brought inside its settings-table range (a NaN becomes the
/// default), one warning per change. Empty text means the defaults. Missing numbers (a save older than them) take
/// their defaults; numbers this game no longer has are ignored. Returns the tuning and the keys that were dropped.
fn read_tuning(text: &str, warnings: &mut Vec<String>) -> (Tuning, Vec<String>) {
    let (tuning, dropped, more) = Tuning::read_lenient(text);
    warnings.extend(more);
    (tuning, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_net::{ClientMsg, DebugCmd, PlayerInput};
    use sa_world::Material;

    /// Save `s`, then load it onto a fresh copy of `base`: the loaded server.
    fn round_trip(s: &mut Server, base: &World) -> Server {
        let bytes = s.snapshot(false).to_bytes().unwrap();
        let (file, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (loaded, warnings) =
            Server::restore(base.clone(), MaterialTable::builtin(), &file).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        loaded
    }

    #[test]
    fn an_untouched_world_saves_no_chunks_and_a_dig_saves_only_its_chunks() {
        let base = flat_world();
        let mut s = Server::new(base.clone());
        s.add_player(0, 100.0, 178.0);
        for _ in 0..30 {
            s.tick();
        }
        assert!(s.snapshot(false).chunks.is_empty(), "nothing changed yet");
        assert_eq!(s.snapshot(true).chunks.len(), 16 * 8, "the whole world");
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                dig: true,
                aim_x: 110.0,
                aim_y: 204.0,
                ..Default::default()
            },
        ));
        for _ in 0..30 {
            s.tick();
        }
        let saved: Vec<(u32, u32)> = s
            .snapshot(false)
            .chunks
            .iter()
            .map(|c| (c.cx, c.cy))
            .collect();
        assert_eq!(saved, vec![(1, 3)], "only the chunk the hole is in");
    }

    #[test]
    fn a_loaded_world_is_the_saved_world_and_carries_on_the_same() {
        // Sand falling and a player mid-jump when saved: the loaded server is identical, and so are the next 120
        // ticks (sand-only worlds have no physics engine state to lose).
        let base = flat_world();
        let mut s = Server::new(base.clone());
        s.handle(ClientMsg::Debug(DebugCmd::Gravity(0.38)));
        s.add_player(0, 100.0, 178.0);
        for _ in 0..30 {
            s.tick();
        }
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                place: true,
                aim_x: 124.0,
                aim_y: 150.0,
                place_material: Material::Sand as u8,
                jump: true,
                ..Default::default()
            },
        ));
        for _ in 0..4 {
            s.tick();
        }
        assert!(s.active_chunk_count() > 0, "sand still falling when saved");
        let loaded = round_trip(&mut s, &base);
        assert_eq!(loaded.fingerprint(), s.fingerprint());
        assert_eq!(loaded.players(), s.players());
        assert_eq!(loaded.tick_count(), s.tick_count());
        assert_eq!(loaded.tuning, s.tuning, "gravity 0.38 came back");
        assert_eq!(loaded.active_chunks(), s.active_chunks());
        assert_eq!(
            loaded.changed_chunks(),
            s.changed_chunks(),
            "the next save keeps them"
        );
        let mut loaded = loaded;
        let input = PlayerInput::default();
        for t in 0..120 {
            s.handle(ClientMsg::Input(0, input));
            loaded.handle(ClientMsg::Input(0, input));
            s.tick();
            loaded.tick();
            assert_eq!(loaded.fingerprint(), s.fingerprint(), "tick {t}");
            assert_eq!(loaded.players(), s.players(), "tick {t}");
        }
    }

    #[test]
    fn a_falling_piece_is_loaded_falling_with_its_speed_and_lands() {
        let mut world = flat_world();
        for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11)] {
            world.fill_block(bx, by, Material::Stone);
        }
        let base = world.clone();
        let mut s = Server::new(world);
        // Merge note (M4 slices 3–4): this test follows the piece itself after it lands, so it must stay a piece and
        // keep every pixel: settling and chips off (saved with the F5 numbers), as the slice 2 scripts do. Settling
        // after a load has its own test below.
        s.tuning.particles.settle = false;
        s.tuning.particles.chip_max_px = 0;
        for _ in 0..20 {
            s.tick(); // breaks off after the grace time and starts to fall
        }
        let p = s.pieces().values().next().expect("a piece").clone();
        assert!(!p.asleep, "still falling when saved");
        let loaded = round_trip(&mut s, &base);
        assert_eq!(loaded.fingerprint(), s.fingerprint(), "pixels and poses");
        assert_eq!(loaded.material_totals(), s.material_totals());
        let a = s.crumble.physics().unwrap().body_save(p.id);
        let b = loaded.crumble.physics().unwrap().body_save(p.id);
        assert_eq!(a, b, "the body exactly as Rapier held it, speed included");
        let mut loaded = loaded;
        let totals = s.material_totals();
        for _ in 0..240 {
            loaded.tick();
        }
        let q = loaded.pieces().values().next().unwrap();
        assert_eq!(q.bounds().3, 200, "landed on the ground at row 200");
        assert_eq!(loaded.material_totals(), totals, "nothing made or lost");
    }

    /// M4 slices 3–4 meet M6: particles in flight when the world is saved land first, each in its nearest free cell,
    /// so the save holds none in mid-air. Nothing is made or lost (every material's total the same before saving,
    /// after saving and after loading), the loaded world is exactly the saved one, and both carry on identically.
    #[test]
    fn particles_in_flight_land_before_a_save_and_nothing_is_made_or_lost() {
        let base = flat_world();
        let mut s = Server::new(base.clone());
        let dust = Material::Stone as u8 | sa_world::LOOSE;
        let water = Material::Water as u8;
        s.pending_spawns.push(crate::particles::Spawn {
            kind: crate::BurstKind::Chip,
            particles: (0..40)
                .map(|i| {
                    let cell = if i % 2 == 0 { dust } else { water };
                    crate::Particle::new(
                        cell,
                        200.5 + i as f64,
                        120.5,
                        40.0 - 2.0 * i as f64,
                        -90.0,
                    )
                })
                .collect(),
        });
        s.tick();
        s.tick();
        assert!(
            s.particles().len() > 30,
            "still flying: {}",
            s.particles().len()
        );
        let totals = s.material_totals();
        let mut loaded = round_trip(&mut s, &base);
        assert!(s.particles().is_empty(), "the save landed them all");
        assert!(loaded.particles().is_empty());
        // Every material but air (index 0): a particle landing takes an air cell, so only air changes.
        assert_eq!(
            s.material_totals()[1..],
            totals[1..],
            "landing made or lost nothing"
        );
        assert_eq!(
            loaded.material_totals()[1..],
            totals[1..],
            "loading made or lost nothing"
        );
        assert_eq!(
            loaded.fingerprint(),
            s.fingerprint(),
            "the landed pixels saved"
        );
        for t in 0..120 {
            s.tick();
            loaded.tick();
            assert_eq!(loaded.fingerprint(), s.fingerprint(), "tick {t}");
        }
        assert_eq!(loaded.material_totals()[1..], totals[1..]);
    }

    /// M4 slices 3–4 meet M6: a landed piece waiting out its rest check is saved with the check's memory and its
    /// "never settles" flag, so after loading the check carries on (it settles within 2 ticks of when it would have,
    /// not `rest_ticks` later) and a kept body never settles.
    #[test]
    fn a_resting_piece_carries_on_its_rest_check_after_loading_and_its_body_kind_is_kept() {
        let mut world = flat_world();
        for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11), (40, 10), (41, 10)] {
            world.fill_block(bx, by, Material::Stone);
        }
        let base = world.clone();
        let mut s = Server::new(world);
        let mut kept = None;
        let mut saved = None;
        for t in 0..400 {
            s.tick();
            if kept.is_none()
                && let Some(&id) = s.pieces().keys().max()
                && s.pieces().len() == 2
            {
                assert!(s.set_body_kind(id, crate::BodyKind::Lost));
                kept = Some(id);
            }
            // Save once both have landed and one is part-way through its rest check.
            if saved.is_none()
                && s.pieces().len() == 2
                && s.crumble.pieces().values().any(|p| p.motion.slow_ticks > 3)
            {
                saved = Some(t);
                break;
            }
        }
        assert!(
            saved.is_some(),
            "both pieces broke off and one came to rest"
        );
        let mut loaded = round_trip(&mut s, &base);
        for (id, p) in s.crumble.pieces() {
            let q = &loaded.crumble.pieces()[id];
            assert_eq!(q.kind(), p.kind(), "piece {id}: body kind");
            assert_eq!(q.motion, p.motion, "piece {id}: speed and rest check");
        }
        let totals = s.material_totals();
        // WHY not tick-by-tick fingerprints: Rapier's contact memory (warm starting) isn't part of a save (M6), so a
        // resting body's pose drifts by ~1e-10 px after loading. What must hold: the rest check carries on from
        // where it was, so the same piece settles within a tick or two of when it would have, and the kept body never
        // settles.
        let (mut settled_at, mut loaded_settled_at) = (None, None);
        for t in 0..200u32 {
            s.tick();
            loaded.tick();
            if settled_at.is_none() && s.pieces().len() == 1 {
                settled_at = Some(t);
            }
            if loaded_settled_at.is_none() && loaded.pieces().len() == 1 {
                loaded_settled_at = Some(t);
            }
        }
        let (a, b) = (
            settled_at.expect("settled"),
            loaded_settled_at.expect("settled after loading"),
        );
        assert!(
            a.abs_diff(b) <= 2,
            "settled on tick {a}, after loading on tick {b}"
        );
        assert!(
            a < 30,
            "the rest check carried on (it didn't start again): tick {a}"
        );
        let kept = kept.unwrap();
        assert!(
            s.pieces().contains_key(&kept) && loaded.pieces().contains_key(&kept),
            "the kept body stays a body"
        );
        assert_eq!(s.pieces().len(), 1, "one settled, the kept body didn't");
        assert_eq!(
            loaded.material_totals()[1..],
            totals[1..],
            "nothing made or lost (air aside: chips take its cells)"
        );
    }

    /// The `sim` section's fading mask (M4 slices 3–4): saved and loaded exactly.
    #[test]
    fn the_crumbs_that_may_fade_are_saved() {
        let base = flat_world();
        let mut s = Server::new(base.clone());
        let mut state = s.sim.state();
        state.fades = vec![(100, 150), (1023 + 1024, 199)]; // x wraps (the flat world is 1,024 px round)
        s.sim.set_state(&state);
        let loaded = round_trip(&mut s, &base);
        assert_eq!(loaded.sim.state().fades, vec![(100, 150), (1023, 199)]);
    }

    #[test]
    fn a_save_for_another_planet_size_or_with_a_broken_chunk_is_refused() {
        let base = flat_world();
        let mut s = Server::new(base.clone());
        let mut file = s.snapshot(false);
        file.world.chunks_x = 99;
        assert!(Server::restore(base.clone(), MaterialTable::builtin(), &file).is_err());
        let mut file = s.snapshot(false);
        file.chunks.push(ChunkSave {
            cx: 1,
            cy: 1,
            cells: vec![1; 10],
        });
        let e = Server::restore(base, MaterialTable::builtin(), &file)
            .err()
            .unwrap();
        assert!(e.contains("damaged"), "{e}");
    }

    #[test]
    fn unreadable_tuning_text_loads_with_defaults_and_a_warning() {
        let base = flat_world();
        let mut file = Server::new(base.clone()).snapshot(false);
        file.tuning_ron = "(planet_g: banana".into();
        let (s, warnings) = Server::restore(base.clone(), MaterialTable::builtin(), &file).unwrap();
        // Spike 1 M1: the planet's shape isn't saved; it comes from the world's size on every load (`set_planet`).
        let mut defaults = Tuning::default();
        defaults.set_planet(base.size());
        assert_eq!(s.tuning, defaults);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        // An old save without a newer number: that number takes its default, the rest are kept.
        file.tuning_ron = "(planet_g: 0.16, run_speed: 150.0)".into();
        let (s, warnings) = Server::restore(base, MaterialTable::builtin(), &file).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.tuning.planet_g, s.tuning.run_speed), (0.16, 150.0));
        assert_eq!(s.tuning.jump_speed, Tuning::default().jump_speed);
    }

    /// Spike 1 bridge T3 (outside review GP-07; fail-first: before the bridge the NaN and the wild numbers loaded as
    /// they were): a saved tuning with NaN gravity, 4 billion pieces and 0 substeps loads finite and in range, with
    /// one warning each.
    #[test]
    fn a_save_with_nan_and_wild_numbers_loads_clamped() {
        let base = flat_world();
        let mut file = Server::new(base.clone()).snapshot(false);
        file.tuning_ron = "(planet_g: NaN, max_pieces: 4000000000, piece_substeps: 0)".into();
        let (s, warnings) = Server::restore(base, MaterialTable::builtin(), &file).unwrap();
        assert!(
            s.tuning.planet_g.is_finite(),
            "gravity {}",
            s.tuning.planet_g
        );
        assert_eq!((s.tuning.max_pieces, s.tuning.piece_substeps), (2000, 1));
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    /// Spike 1 bridge T3 (outside review SV-05; fail-first: before the bridge one unreadable number reset every
    /// number, gravity included): only the unreadable number takes its default; a dropped `planet_g` takes the
    /// scenario's gravity when the caller knows it, not 1 g.
    #[test]
    fn one_unreadable_saved_number_resets_only_itself() {
        let base = flat_world();
        let mut file = Server::new(base.clone()).snapshot(false);
        file.tuning_ron = "(planet_g: 0.16, step_up_px: \"five\", run_speed: 150.0)".into();
        let (s, warnings) = Server::restore(base.clone(), MaterialTable::builtin(), &file).unwrap();
        assert_eq!((s.tuning.planet_g, s.tuning.run_speed), (0.16, 150.0));
        assert_eq!(s.tuning.step_up_px, Tuning::default().step_up_px);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("step_up_px"), "{warnings:?}");
        // The gravity itself unreadable: the scenario's gravity, when the caller knows it, not 1 g.
        file.tuning_ron = "(planet_g: \"low\", run_speed: 150.0)".into();
        let mats = MaterialTable::builtin();
        let (s, _) = Server::restore_with_gravity(base, mats, &file, Some(0.38)).unwrap();
        assert_eq!((s.tuning.planet_g, s.tuning.run_speed), (0.38, 150.0));
    }

    /// Spike 1 bridge T3: the committed save fixtures load to exactly the tuning they loaded to before the bridge
    /// (their text reads whole, and every number is inside its range), with no warnings.
    #[test]
    fn the_committed_fixtures_load_their_tuning_exactly() {
        let dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sa_save/tests/fixtures");
        for name in ["v1-drop-lab.sav", "f1-pieces3-sim2-ships1-ship-pad.sav"] {
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let (file, _) = SaveFile::from_bytes(&bytes).unwrap();
            let before: Tuning = ron::from_str(&file.tuning_ron).unwrap();
            let (now, dropped, warnings) = Tuning::read_lenient(&file.tuning_ron);
            assert_eq!(now, before, "{name}");
            assert!(
                warnings.is_empty() && dropped.is_empty(),
                "{name}: {warnings:?}"
            );
        }
    }
}
