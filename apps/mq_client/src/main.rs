//! # Stars Above — the front end (macroquad), Spike 1
//!
//! macroquad was chosen after trying the same demo in Bevy and measuring both (decision D-0016; the physics
//! choice, Rapier, came first). Everything that isn't drawing, input or sound lives in the engine-free crates
//! (`crates/`): the world, the server, the camera maths. So this app stays small.
//!
//! How macroquad works, in one paragraph: it's a small library with one plain loop. Each frame you read input,
//! update your variables and draw, top to bottom, then `next_frame().await`. Files:
//! - `main.rs` (this file): the loop: input → the session (which runs the built-in server) → camera → drawing.
//! - `input.rs`: key bindings (they're settings, so any key can be changed).
//! - `world_view.rs`: drawing the planet, the player and the dig/place cursor.
//! - `lab_view.rs`: the physics lab (Tab).
//! - `agent.rs`: agent mode (`--agent --script <name>`): a test script plays the game in its own window.
//! - `world_saves.rs` (M6): closing the window saves the world; `run.cmd` continues it (`--new` starts fresh,
//!   `--load <world>` picks a save); the F5 World tab and the status line.
//! - `net_window.rs` (M7): playing together on this PC: `--host`, `--join`, `--settings`, the window's title, the F5
//!   Network tab with "Open a second window", and a guest's "Joining… %" / "The host has left".
//! - `particle_view.rs` (M4 slices 3–4): the flying pixel particles (a guest draws the frames its host sends it).
//! - `space_settings.rs` (Spike 1 M1 run 2): the space settings sent to the server, the camera zooming out as you
//!   climb in a ship, and the F3 flight line.
//! - `planet_view.rs` and `flight_hud.rs` (Spike 1 M1 run 3, slice D): the sky above the world, the edge-of-space
//!   line and the placeholder planet below you in orbit; the path line, the heat gauge and glow, the flight numbers.
//! - `sky_view.rs` (Spike 1 bridge K7): the sky's stored chunks (a platform up there), a small picture each.
//! - `look_view.rs` (visual bench, G-0028): the Look settings (where moving things sit, how they turn, how the camera
//!   moves), the F7 preset key and the pixel styles' turned pictures; the maths is `sa_client` `look.rs`.
//! - `report.rs`, `report_box.rs`, `report_crash.rs` (report key run 2, G-0026): F9 "What happened?" and bug reports,
//!   auto-reports when a detector fires, the recorder in the game, crash reports.
//! - `scenario_menu_view.rs` (scenario menu, G-0029): F1 opens a menu of every scenario by category, with search,
//!   favourites (number keys 1-9) and recent; its rules are `sa_client` `scenario_menu.rs`.
//!
//! Default keys (all changeable): A/D run, Space or W jump, left mouse dig, right mouse place, Q/E pick the block,
//! F4 free camera, mouse wheel or +/- zoom, F3 overlay, F5 debug panel, F6 support view (M4: what holds each block
//! up), F7 look presets (visual bench), F9 report a bug, F1 scenario menu (with F3 on, number keys load your
//! favourites and 0 opens the menu), Tab physics lab, Esc quit (the world saves first).
//!
//! Dev tools: the F3 overlay's first line is the **build stamp** (`build 5014735, built 12 min ago`, I-0055), and a
//! line at the bottom says when newer code has been committed (restart `run.cmd` to get it). Saving
//! `data/materials.ron` changes the running game within a second (**live reload**, I-0054); a broken file shows a
//! red line and keeps the old values. Both are settings (Debug category).

mod agent;
mod agent_window; // fix run 10b (I-0070): agent windows open behind your work
mod debug_panel;
mod dev_settings; // report key (G-0026): the Developer settings for the recorder, the gameplay log, the detectors
mod dumby; // Dumby (bench/dumby): the sandboxed tester's command channel, action menu and text view
mod flight_hud; // Spike 1 M1 run 3 (D3-D4): the path line, heat gauge and glow, flight numbers
mod font_cache; // fix run 8 (E-0040): every letter in the font's atlas before the first frame
mod frame_pacing_view; // fix run 4 (G-0034, E-0014): the even game clock, the frame cap, the F3 frames line
mod gravity_flag; // gravity everywhere S3 (G-0049): `--gravity <g>` keeps a window (Dumby's) at that gravity
mod groundwork; // Spike 1 M0: F3 zone/picture lines, the "nothing made or lost" warning
mod input;
mod lab_view;
mod look_view; // visual bench (G-0028): the Look settings, the F7 preset key, the pixel styles' turned pictures
mod net_window;
mod particle_view;
mod planet_view; // Spike 1 M1 run 3 (D1-D2): the sky above the world, the edge-of-space line, the placeholder planet
mod report; // report key run 2 (G-0026 step 4): F9 "What happened?", auto-reports, the recorder in the game
mod report_box; // report key run 2: the "What happened?" box and the report messages
mod report_crash; // report key run 2: the PC's clock for report names, and the crash report
mod report_shot; // fix run 5: the report's screenshot, smaller and without a panic on a failed write
mod scenario_menu_view; // scenario menu (G-0029): F1, search, categories, favourites on the number keys
mod seed_world; // Spike 1 bridge (T5): your settings that seed a new world, one loop over the settings table
mod ship_view;
mod sim_view; // G-0037: the world's own thread: its settings, F3 line and "fell behind" log note
mod sky_view; // Spike 1 bridge K7: the sky's stored chunks, a small picture each
mod space_settings; // Spike 1 M1 run 2: the flying camera, the F3 flight line
mod speed_log;
mod texture_pool; // fix run 12 (E-0048/E-0055): spare textures for pictures remade often
mod water_settings; // Spike 1 M2: the F3 water line
mod water_view; // Spike 1 M2 run 2: surface waves drawn (crests and troughs)
mod world_saves;
mod world_view;

use lab_view::LabView;
use macroquad::miniquad::conf::Platform;
use macroquad::prelude::*;
use sa_client::build_info::{BuildStamp, age_text};
use sa_client::camera::{ViewCamera, WheelSteps, follow_target, wheel_per_notch};
use sa_client::look::ground_first::{Layer, MOVING_LAYERS};
use sa_client::session::{Session, scenario_dir};
use sa_client::support_view::SupportView;
use sa_client::view::SPACE_RGB;
use sa_net::PlayerInput;
use sa_server::{PLACEABLE, PLAYER_H, PLAYER_W};
use sa_settings::{Settings, Value, spike0_defs};
use sa_world::BLOCK_PX;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use world_view::{
    PieceLayer, Screen, SupportLayer, WorldView, draw_active_chunks, draw_colliders, draw_cursor,
    draw_others, draw_player, draw_support_legend,
};

/// Window setup. macroquad reads this before opening the window, so settings are loaded here too.
fn window_conf() -> Conf {
    let (settings, _) = Settings::load(spike0_defs(), &agent::settings_path());
    if agent::agent_mode() {
        agent_window::remember_foreground(); // fix run 10b (I-0070): whose keyboard to hand back
    }
    Conf {
        // Says the role too (M7): "Stars Above: host", "Stars Above: guest (P1)" (net_window.rs).
        window_title: net_window::window_title(agent::agent_mode()),
        window_width: 1280,
        window_height: 720,
        // V-sync setting: Some(0) = draw as fast as possible (benchmarks), Some(1) = wait for the screen. Fix run 4
        // (E-0014): asked for explicitly; miniquad's None meant 1 on Windows anyway (`unwrap_or(1)`), but other
        // platforms read None as "leave the driver's default". A driver may still ignore the request (an NVIDIA
        // "Vertical sync: Off" override does): `display.max_fps` is the game's own cap for that (frame_pacing_view.rs).
        platform: Platform {
            swap_interval: if settings.bool("display.vsync") {
                Some(1)
            } else {
                Some(0)
            },
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Everything the loop keeps between frames.
struct Game {
    settings: Settings,
    settings_path: PathBuf,
    session: Session,
    view: WorldView,
    cam: ViewCamera,
    /// Flight track (G-0027 B.4): the mouse wheel's leftover part-notches (a touchpad's small deltas add up).
    wheel: WheelSteps,
    seen_generation: u32,
    /// Free camera (look around) instead of following the player.
    free_camera: bool,
    /// Fix run 10c: when the view (zoom, free camera) last went into the recording and the gameplay log.
    view_watch: sa_client::view_events::ViewWatch,
    /// Index into `PLACEABLE`.
    material: usize,
    last_mouse: Option<Vec2>,
    fps_smoothed: f32,
    lab: Option<LabView>,
    /// The F5 debug panel is open.
    debug_open: bool,
    /// Which F5 tab is showing (kept here, so the panel opens where you left it).
    debug_tab: u32,
    /// The F6 support view is on (M4 slice 1): every block tinted by what holds it up.
    support_on: bool,
    /// The F6 view's colours (worked out from our copy of the world) and their picture on the graphics card.
    support_view: SupportView,
    support_layer: SupportLayer,
    /// Falling pieces' pictures (M4 slice 2).
    pieces: PieceLayer,
    /// What the place and dig buttons do (F5 "Tools" tab: Block or Pour, Dig or Vacuum).
    tools: debug_panel::Tools,
    /// The scenario menu (G-0029): F1, and the number keys (favourites, or the old 9-per-page list). See
    /// scenario_menu_view.rs.
    menu: scenario_menu_view::MenuView,
    /// Agent mode: a test script plays instead of the keyboard (see agent.rs).
    agent: Option<agent::AgentRun>,
    /// Which build this is, and whether newer code has been committed since (I-0055).
    stamp: BuildStamp,
    /// Saving (M6): autosave on quit, the F5 World tab, the status line. See world_saves.rs.
    saves: world_saves::WorldSaves,
    /// Playing together (M7): hosting, the second window, the F5 Network tab. See net_window.rs.
    net: net_window::NetWindow,
    /// Spike 1 M0: the "nothing made or lost" check. See groundwork.rs.
    groundwork: groundwork::Groundwork,
    /// Spike 1 bridge (T5): your settings that seed a new world, sent once per world. See seed_world.rs.
    seed: seed_world::SeedWorld,
    /// Visual bench (G-0028): the F7 look presets and their banner. See look_view.rs.
    look_keys: look_view::LookKeys,
    /// Report key run 2 (G-0026): F9, auto-reports, the recorder and the gameplay log. See report.rs.
    report: report::ReportKey,
    /// Fix run 4 (G-0034, E-0014): the even game clock, the frame cap and the frame numbers. See frame_pacing_view.rs.
    pacing: frame_pacing_view::Pacing,
    /// G-0037: the once-a-second look at the world's own thread (its "fell behind" note). See sim_view.rs.
    sim_watch: sim_view::SimWatch,
    /// Fix run 10b (I-0070): an agent window keeps itself behind your windows. See agent_window.rs.
    agent_window: agent_window::AgentWindow,
}

#[macroquad::main(window_conf)]
async fn main() {
    let settings_path = agent::settings_path();
    let (settings, warnings) = Settings::load(spike0_defs(), &settings_path);
    for w in &warnings {
        eprintln!("settings: {w}");
    }
    agent_window::early(&settings, agent::agent_mode()); // fix run 10b (I-0070): agent windows go behind at once
    let project_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // The build stamp: the commit build.rs stamped in, and this program file's date. Printed so run.cmd's window
    // shows it too.
    let stamp = BuildStamp::for_this_program(
        env!("SA_BUILD_COMMIT"),
        env!("SA_BUILD_STAMPED_AT"),
        &project_root,
    )
    .with_worktree(env!("SA_BUILD_WORKTREE"), env!("SA_BUILD_BRANCH")); // fix run 12 (E-0069)
    println!("Stars Above: {}", stamp.line(SystemTime::now()));
    // Closing the window asks first (is_quit_requested below), so the world can be saved before quitting (M6).
    prevent_quit();
    // Fix run 8 (E-0040): no letter is new to the font during play (status lines drew blank letters).
    font_cache::warm_default_font();
    let mut saves = world_saves::WorldSaves::new(&stamp.commit);
    // M7: `--host` / `--join` (net_window.rs). A guest joins instead of starting a world of its own.
    let launch = net_window::Launch::from_args(&settings);
    let (mut session, agent) = if agent::agent_mode() && !dumby::on() {
        match agent::AgentRun::start(&project_root, &launch, &settings) {
            Ok((run, session)) => (session, Some(run)),
            Err(e) => {
                eprintln!("agent mode: {e}");
                std::process::exit(2);
            }
        }
    } else {
        let dir = scenario_dir(&project_root.join("scenarios"));
        match launch {
            net_window::Launch::Join(addr) => (net_window::join_or_exit(dir, addr), None),
            _ => (saves.start_session(dir, &settings), None),
        }
    };
    // Report key run 2 (G-0026): right after the load, so the recorder starts at the load's tick (report.rs).
    let report = report::ReportKey::new(
        &settings,
        &settings_path,
        &project_root,
        &stamp,
        &mut session,
        agent.is_some(),
    );
    let mut net = net_window::NetWindow::new(&settings, agent.is_some());
    net.begin(&mut session, &launch, &settings);
    // The loading line for the physics terrain (M4 slice 2): built once, at load, for the whole planet.
    println!(
        "physics terrain built in {:.0} ms",
        session.crumble_stats().physics.build_ms
    );
    // The physics lab: opened with Tab, or straight away with `--lab N` (1-9).
    let lab = std::env::args().position(|a| a == "--lab").map(|i| {
        let n: usize = std::env::args()
            .nth(i + 1)
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let mut l = LabView::new();
        l.select(n.max(1) - 1);
        l
    });
    for w in &session.material_warnings {
        eprintln!("{w}");
    }
    let mut bench = physbench::lab::BenchRecorder::from_args("macroquad");
    let menu = scenario_menu_view::MenuView::new(&session, &settings);
    let mut g = Game {
        settings,
        settings_path,
        session,
        view: WorldView::default(),
        cam: ViewCamera::new(0.0, 0.0, 3.0),
        wheel: WheelSteps::default(),
        seen_generation: u32::MAX,
        free_camera: false,
        view_watch: Default::default(),
        material: 0,
        last_mouse: None,
        fps_smoothed: 60.0,
        lab,
        debug_open: debug_panel::tab_from_args().is_some(), // fix run 7: `--panel <tab>` (agent shots)
        debug_tab: debug_panel::tab_from_args().unwrap_or(0),
        support_on: false,
        support_view: SupportView::new(),
        support_layer: SupportLayer::default(),
        pieces: PieceLayer::default(),
        tools: debug_panel::Tools::default(),
        menu,
        agent,
        stamp,
        saves,
        net,
        groundwork: groundwork::Groundwork::default(),
        seed: seed_world::SeedWorld::default(),
        look_keys: look_view::LookKeys::default(),
        report,
        pacing: frame_pacing_view::Pacing::default(),
        sim_watch: sim_view::SimWatch::default(),
        agent_window: agent_window::AgentWindow::default(),
    };

    loop {
        // Quitting (Esc or the window's close button) saves the world first, if "Save when you quit" is on. If that
        // save fails, the window stays open and says why; a second press quits without saving (Hearty's choice
        // Q-0023, outside review SV-02). (Merge note: the save needs `&mut Session`, since slices 3–4 (a save lands
        // flying particles first), and skips a guest (M7: its world is the host's).)
        // Report key run 2: while "What happened?" is open, Esc cancels the box (report.rs), not the game. Scenario
        // menu (G-0029): while it's open, Esc closes the menu instead. The window's close button still quits.
        let esc = is_key_pressed(KeyCode::Escape) && !g.report.typing() && !g.menu.is_open();
        if (esc || is_quit_requested()) && g.saves.ready_to_quit(&mut g.session, &g.settings) {
            break;
        }
        if !g.report.typing() && !g.menu.is_open() {
            global_keys(&mut g); // typing (a report or the menu's search) mustn't load scenarios
        }
        if let Some(l) = g.lab.as_mut() {
            run_lab(l, &g.settings, &mut g.last_mouse, &mut g.fps_smoothed);
            if let Some(b) = bench.as_mut()
                && b.frame(get_frame_time() as f64, &mut l.lab)
            {
                break; // benchmark mode finished
            }
        } else {
            play_frame(&mut g);
        }
        // Agent mode: take any screenshot of the frame just drawn; quit when the script is done.
        if let Some(code) = g
            .agent
            .as_mut()
            .and_then(|a| a.after_draw(&g.session, g.view.queue.stats))
        {
            g.session.leave_game(); // M7: tell the other window at once (exit skips the end of main)
            std::process::exit(code);
        }
        // Fix run 4 (E-0014): the game's own frame cap (`display.max_fps`, 0 = none), just before the frame is shown.
        g.pacing.wait_for_cap(&g.settings);
        // Fix run 12 (E-0048): make any textures the pictures will need next, now that the frame is drawn
        // (`texture_pool.rs`: making one mid-frame made the frame late).
        g.pieces.end_frame();
        // Fix run 10b (I-0070): stay behind your windows. Any `--agent` window (scripts, replays, Dumby's
        // `--agent --dumby`), not only one running a script.
        g.agent_window.frame(&g.settings, agent::agent_mode());
        next_frame().await;
    }
    // (The quit save happened in the loop above, before `break`. The only other way out of the loop is the physics
    // benchmark finishing, and benchmark runs never save.)
    // M7: a guest says goodbye to its host; a host tells its guests "the host has left". After the save, so the
    // host's own copy is saved before its guests are told.
    g.session.leave_game();
}

/// Keys that work everywhere: F3 overlay, Tab lab, number keys (scenario or lab scene).
fn global_keys(g: &mut Game) {
    if is_key_pressed(KeyCode::F3) {
        let show = !g.settings.bool("debug.show_overlay");
        let _ = g.settings.set("debug.show_overlay", Value::Bool(show));
        let _ = g.settings.save(&g.settings_path);
    }
    if is_key_pressed(KeyCode::Tab) {
        g.lab = if g.lab.is_some() {
            None
        } else {
            Some(LabView::new())
        };
    }
    if g.settings.bool("debug.show_overlay") {
        let digits = [
            KeyCode::Key1,
            KeyCode::Key2,
            KeyCode::Key3,
            KeyCode::Key4,
            KeyCode::Key5,
            KeyCode::Key6,
            KeyCode::Key7,
            KeyCode::Key8,
            KeyCode::Key9,
        ];
        if let Some(i) = digits.iter().position(|k| is_key_pressed(*k)) {
            if let Some(l) = g.lab.as_mut() {
                l.select(i);
            } else {
                // Scenario menu (G-0029): a favourite, or in "pages" mode the old page's scenario. Leaving this world
                // saves it first, like quitting (M6).
                scenario_menu_view::number_key(g, i + 1);
            }
        }
        // 0: opens the scenario menu (in "pages" mode: the next page of scenarios, wrapping back to the first).
        if g.lab.is_none() && is_key_pressed(KeyCode::Key0) {
            scenario_menu_view::zero_key(g);
        }
    }
}

/// One frame on the planet: input → server ticks → camera → drawing.
fn play_frame(g: &mut Game) {
    // Scenario menu (G-0029): its key, keys and clicks first. While it's open, no key or click reaches the game.
    // Not while a report is being typed (merge of report key run 2): F1 then stays the box's, not the menu's.
    let menu_open = !g.report.typing() && scenario_menu_view::frame(g);
    // G-0037: the world ticks on its own thread while `sim.own_thread` is on (read every frame, so F5 switches it at
    // once; the session starts the thread at its next update, or brings the server home when switched off).
    let sim_opts = sim_view::options(&g.settings, g.agent.is_some());
    g.session.set_sim_thread(sim_opts);
    // Fix run 4 (E-0014): the game clock moves by an even step (`display.smooth_frames`), not each frame's own time,
    // so a slow frame followed by a quick one doesn't make moving things jump (frame_pacing_view.rs).
    let dt = g.pacing.game_dt(get_frame_time() as f64, &g.settings);
    let ticks_before = g.session.tick_count();
    let mut agent_ticks = None;
    let width = g.session.world.size().width_px() as f64;
    let s = &g.settings;

    // A new world (or a loaded save): put the camera on the player.
    if camera_to_new_world(&mut g.cam, &mut g.seen_generation, &g.session) {
        // A loaded save brings back the block and tools the player had chosen (M6).
        world_saves::take_choices(&mut g.saves, &mut g.material, &mut g.tools);
    }
    g.saves.tick(dt, &mut g.session, s);
    // A new world gets your settings that seed it (place into water, the zone, water.*, space.*) as F5 changes
    // (Spike 1 bridge T5: one loop over the settings table, `seed_world.rs`).
    (g.seed).frame(&g.settings, &mut g.session, g.agent.is_some());
    gravity_flag::frame(&mut g.session); // gravity everywhere S3 (G-0049): `--gravity <g>` on every new world
    // Report key run 2: F9, and the box's typing (report.rs); never while the scenario menu is open (merge).
    if !menu_open {
        g.report.keys(&g.settings);
    }
    let typing = g.report.typing();
    if !menu_open && !typing {
        game_keys(g); // F7, F4, F5, F6, Q/E: off while the menu is open or a report is being typed
    }
    let s = &g.settings;
    // Clicks on the debug panel are for the panel, not for digging or building.
    let over_panel = debug_panel::mouse_over(g.debug_open);

    // What the player is doing (the free camera leaves the character standing still).
    // In agent mode the mouse sits in the middle of the window, so the camera doesn't lean anywhere.
    let mouse = if g.agent.is_some() {
        vec2(screen_width() / 2.0, screen_height() / 2.0)
    } else {
        Vec2::from(mouse_position())
    };
    let aim = Screen::new(&g.cam, width).world_at(mouse.x, mouse.y);
    let place_roles = input::place_key_roles(s, input::active(s, "keys.place") && !over_panel);
    // (The scenario menu's and the report box's keys and clicks are their own: the character stands still.)
    let input = if g.free_camera || menu_open || typing {
        PlayerInput {
            aim_x: aim.0,
            aim_y: aim.1,
            ..Default::default()
        }
    } else {
        PlayerInput {
            move_x: input::down(s, "keys.right") as i8 - input::down(s, "keys.left") as i8,
            // "held or pressed this frame": a press and release inside one frame still counts.
            jump: input::active(s, "keys.jump") || input::active(s, "keys.jump_alt"),
            aim_x: aim.0,
            aim_y: aim.1,
            dig: input::active(s, "keys.dig") && !over_panel,
            // Background walls (G-0039): the place key places a block, mines or builds the back wall
            // (setting `edit.right_click`); the back-wall jobs are place tools.
            place: place_roles.0 || place_roles.1 || place_roles.2,
            place_material: PLACEABLE[g.material] as u8,
            place_tool: match place_roles {
                (_, true, _) => sa_net::PlaceTool::MineBack,
                (_, _, true) => sa_net::PlaceTool::PlaceBack,
                _ => g.tools.place,
            },
            remove_tool: g.tools.remove,
            ..ship_view::ship_input(s) // M5: E in/out, W thrust, A/D tilt, keys or mouse
        }
    };
    let input = dumby::drive(g, input); // Dumby (bench/dumby): its keys instead of the keyboard's, with --dumby only
    // Fix run 12 (item C): in a `--dumby` window the drawn cursor and the camera's lean follow Dumby's aim, not the
    // real mouse (looks only: the aim sent to the server is Dumby's either way).
    let (mouse, aim) = if dumby::on() {
        let screen = Screen::new(&g.cam, width);
        let ((x, y), aim) = dumby::pointer(&input, |wx, wy| screen.at(wx, wy));
        (vec2(x, y), aim)
    } else {
        (mouse, aim)
    };
    let s = &g.settings;
    // Agent mode: the script plays one tick per frame instead of the keyboard and the clock.
    let (aim, material, tools) = match g.agent.as_mut() {
        Some(a) => {
            agent_ticks = Some(a.advance(&mut g.session, dt));
            // A script's Load happens inside the tick: snap the camera now, so this frame's screenshot shows it.
            camera_to_new_world(&mut g.cam, &mut g.seen_generation, &g.session);
            let i = a.input(&g.session);
            // The script decides whether the F6 view and the collider drawing are on.
            g.support_on = a.view().support_view;
            g.tools.show_colliders = a.view().colliders;
            // Show the script's chosen block in the "Block:" line too.
            if let Some(k) = PLACEABLE.iter().position(|b| *b as u8 == i.place_material) {
                g.material = k;
            }
            let tools = debug_panel::Tools {
                place: i.place_tool,
                remove: i.remove_tool,
                show_colliders: g.tools.show_colliders,
            };
            (
                (i.aim_x, i.aim_y),
                sa_world::Material::from_u8(i.place_material),
                tools,
            )
        }
        None => {
            // Report key run 2: ticks through report.rs, so the detectors and the gameplay log see each one; the
            // world stands still while you type a report alone (`dev.report_pause`). Scenario menu (G-0029):
            // playing alone with `menu.pause_game` on, the world also waits while you choose.
            if !g.report.holds_world(s, &g.session) && !g.menu.paused() {
                g.report.update(&mut g.session, dt, input);
            }
            // Live reload of data/materials.ron (I-0054). Not in agent mode: scripts must give the same result
            // every run.
            if s.bool("debug.reload_data")
                && g.session.watch_data_files(dt)
                && let Some(st) = &g.session.data_status
            {
                eprintln!("{}", st.text);
            }
            (aim, PLACEABLE[g.material], g.tools)
        }
    };
    if s.bool("debug.update_hint") {
        g.stamp.poll(dt); // reads .git once a minute
    }
    // The world's size again: a guest's world only arrives with the host's Welcome, during this frame's ticks (M7;
    // until then it's one tile), and zooming must be limited by the real planet's width, not the placeholder's.
    let width = g.session.world.size().width_px() as f64;
    let height = g.session.world.size().height_px() as f64;

    // Camera: zoom always; then either free movement or following the player.
    // Flight track (G-0027 B): wheel deltas add up into whole notches (a quick flick is several steps); the zoom
    // glides to its step (`camera.zoom_smoothing`); riding, the wheel rides on top of "zoom out as you climb".
    let (sw, sh) = (screen_width(), screen_height());
    let mut steps = g
        .wheel
        .add(mouse_wheel().1 as f64, wheel_per_notch(cfg!(windows)));
    steps += is_key_pressed(KeyCode::Equal) as i32 + is_key_pressed(KeyCode::KpAdd) as i32;
    steps -= is_key_pressed(KeyCode::Minus) as i32 + is_key_pressed(KeyCode::KpSubtract) as i32;
    if let Some(a) = g.agent.as_mut() {
        steps = a.take_zoom(); // agent mode: the script's `Zoom(n)` notches, never the real wheel
    }
    if typing || menu_open {
        // report key run 2: typing "-" in a report mustn't zoom; the wheel scrolls the scenario menu, and + / - are
        // typed into its search box
        steps = 0;
    }
    let mouse_off = ((mouse.x - sw / 2.0) as f64, (mouse.y - sh / 2.0) as f64);
    let (px, py) = g.session.player_draw_pos();
    let centre = (px + PLAYER_W as f64 / 2.0, py + PLAYER_H as f64 / 2.0);
    let limit = space_settings::zoom_limit(&g.session, s, centre, sw, width);
    let smoothing = s.float("camera.zoom_smoothing");
    // WHY a fixed step in agent mode: one tick per frame there, so the glide (and `DrawnZoom`) repeats exactly.
    let zoom_dt = if g.agent.is_some() {
        sa_server::TICK_DT
    } else {
        dt
    };
    // Fix run 10c: a replay in an agent window shows the view it recorded (zoom, free camera; `view_events.rs`).
    if let Some(v) = g.agent.as_mut().and_then(|a| a.take_replay_view()) {
        g.free_camera = v.apply(&mut g.cam);
    }
    if g.free_camera {
        g.cam.no_height(limit);
        g.cam.wheel(steps, limit);
        g.cam.ease(zoom_dt, smoothing, Some(mouse_off)); // the spot under the pointer stays still as it glides
        let axis = |neg: [KeyCode; 2], pos: [KeyCode; 2]| {
            (pos.iter().any(|k| is_key_down(*k)) as i32
                - neg.iter().any(|k| is_key_down(*k)) as i32) as f64
        };
        let dx = axis([KeyCode::A, KeyCode::Left], [KeyCode::D, KeyCode::Right]);
        let dy = axis([KeyCode::W, KeyCode::Up], [KeyCode::S, KeyCode::Down]);
        let boost = if is_key_down(KeyCode::LeftShift) {
            3.0
        } else {
            1.0
        };
        let step =
            s.int("camera.pan_speed") as f64 * boost * dt * (!(menu_open || typing) as i32 as f64);
        g.cam.pan_screen(dx * step, dy * step);
        if (is_mouse_button_down(MouseButton::Right) || is_mouse_button_down(MouseButton::Middle))
            && !menu_open
            && let Some(before) = g.last_mouse
        {
            let moved = mouse - before;
            g.cam.pan_screen(-moved.x as f64, -moved.y as f64);
        }
    } else {
        // Spike 1 M1 run 2 (C7) + flight track (B.3): riding, the height rule zooms out as you climb and the wheel's
        // offset rides on top (`camera.rs`, `camera/zoom.rs`, `space_settings.rs`).
        space_settings::follow_height(&mut g.cam, &g.session, s, centre, (sw, sh), width, limit);
        g.cam.wheel(steps, limit);
        g.cam.ease(zoom_dt, smoothing, None);
        // The lean toward the pointer uses the DRAWN zoom, so it glides with the zoom. Checked for the new zooms: the
        // lean is at most `camera.look_ahead` of the pointer's distance from the centre ON SCREEN at every zoom
        // (`follow_target`), so it never swings further out at ¼× than at 1×.
        let target = follow_target(
            centre,
            mouse_off,
            g.cam.zoom(),
            s.float("camera.look_ahead"),
        );
        g.cam.glide_to(target, width, dt, 12.0);
    }
    if let Some(a) = g.agent.as_mut() {
        a.set_drawn_zoom(g.cam.zoom()); // flight track (G-0027 B): for the script's `DrawnZoom` checks
    }
    g.last_mouse = Some(mouse);
    // Spike 1 M1 run 2 (C7): no top limit but the lost-above line (Spike 0: 256 px above the world).
    g.cam
        .clamp_y_between(g.session.tuning().lost_above_y(), height + 256.0);
    // Fix run 10c: a changed view (zoom, free camera) goes into the recording and the gameplay log, so a window-cost
    // report replays at the zoom it was made at (`view_events.rs`; how far the free camera moves first: a setting).
    let view = sa_client::view_events::ViewEvent::of(&g.cam, g.free_camera);
    let move_px = s.int("dev.recorder_view_px") as f64;
    if let Some(v) = (g.view_watch).changed(view, g.session.generation, move_px) {
        g.session.note_view(v);
    }

    // Draw.
    clear_background(Color::from_rgba(
        SPACE_RGB[0],
        SPACE_RGB[1],
        SPACE_RGB[2],
        255,
    ));
    // Spike 1 M0 (D1): at most `graphics.chunk_pictures_per_frame` chunk pictures rebuilt, nearest the camera first.
    // Fix run 4 (E-0014): a frame that ran a world tick leaves most of them to the frames between ticks
    // (`display.spread_pictures`): the tick plus a full budget of pictures made the sea's tick frames late.
    let ticks =
        agent_ticks.unwrap_or_else(|| g.session.tick_count().saturating_sub(ticks_before) as u32);
    let full = g
        .settings
        .int("graphics.chunk_pictures_per_frame")
        .clamp(4, 256) as usize;
    let budget = g.pacing.picture_budget(full, ticks > 0, &g.settings);
    let cam_at = (g.cam.wrapped_x(width), g.cam.y);
    g.view.back_shade = g.settings.float("look.background_shade"); // background walls (G-0039): F5 → Look
    let synced = std::time::Instant::now(); // fix run 7 (E-0039): the window's parts, for the agent's speed CSV
    g.view.sync(&mut g.session, budget, cam_at);
    let sync_time = synced.elapsed();
    // Visual bench (G-0028): the look (F5 → Look, F7) decides where moving things sit and how they turn.
    let screen = Screen::with_look(&g.cam, width, look_view::look_from(&g.settings));
    // Spike 1 M1 run 3 (D1): the sky above the world's top edge and the edge-of-space line, behind the world.
    planet_view::draw_sky_above(&screen, &g.session);
    planet_view::draw_edge_line(&screen, &g.session, &g.settings);
    let drawn = std::time::Instant::now();
    g.view.draw(&screen);
    if let Some(a) = g.agent.as_mut() {
        a.window_parts(sync_time, drawn.elapsed());
    }
    if g.support_on {
        draw_support(g, &screen);
    }
    // Spike 1 M1 run 3 (D2, D3): the placeholder planet over the flat strip when you're high, then the path line.
    planet_view::draw_planet(&screen, &g.session, &g.settings);
    // Spike 1 bridge K7: the sky's stored chunks (platforms, wreckage), after the planet so they show from orbit.
    g.view.sky.draw(&screen);
    flight_hud::draw_path(&screen, &g.session, &g.settings);
    // The moving things, in the order `MOVING_LAYERS` gives (fix run 4, E-0012: splash drops and waves first, so
    // pieces, ships and players cover them; `sa_client` `look/ground_first.rs`).
    for layer in MOVING_LAYERS {
        let t = std::time::Instant::now(); // fix run 10b (E-0048): each layer's time, for the agent's speed CSV
        draw_layer(g, &screen, layer);
        speed_log::note_part(
            speed_log::Part::of_layer(layer),
            t.elapsed().as_micros() as u64,
        );
    }
    mark(g, speed_log::Mark::LayersDrawn); // fix run 7 (E-0039)
    if g.tools.show_colliders {
        draw_colliders(&screen, &g.session);
    }
    if g.settings.bool("debug.show_overlay") {
        draw_active_chunks(&screen, &g.session);
    }
    if !g.free_camera {
        draw_cursor(&screen, &g.session, aim, material, tools);
    }
    draw_overlay(g, width);
    ship_view::draw_hint(&g.session, &g.settings); // M5: "E: get in", or the flying keys
    flight_hud::draw_hud(&g.session, &g.settings); // Spike 1 M1 run 3 (D4): heat gauge, flight numbers
    flight_hud::draw_driftmail_notice(&g.session); // fix run 7 (E-0033): "sent off as driftmail" for 3 s
    g.saves.draw_status();
    g.look_keys.draw_banner(); // visual bench: the look preset's name for 2 s after F7
    net_window::draw_banner(&g.session); // M7: a guest's "Joining… 63%" or "The host has left"
    g.net.frame(&g.session);
    mark(g, speed_log::Mark::OverlayDrawn); // fix run 7 (E-0039)
    if g.support_on {
        draw_support_legend(&g.support_view, g.session.tuning().support.on);
    }
    // Report key run 2: F9's picture (before the box), reports due this frame, then the box and messages (report.rs).
    // Fix run 4 (E-0014): with the last 10 s of frame numbers, so a stutter report shows the stutter.
    let extra = vec![
        format!("zoom: {:.2}", g.cam.zoom()),
        look_view::f3_line(&g.settings, 0),
        g.pacing.report_line(&g.settings),
        g.session.sim_thread_line(), // G-0037: the world thread's tick times, apart from the window's frame times
    ];
    let agent_view = g.agent.as_ref().map(|a| a.report_view());
    (g.report).after_draw(&mut g.session, &g.settings, extra, agent_view);
    mark(g, speed_log::Mark::Reported); // fix run 7 (E-0039)
    // Fix run 4: this frame's numbers (`ticks` from above: the agent's count, else the server's tick counter's step);
    // an "uneven frames" sentence goes into the gameplay log (`dev.uneven_frames_ms`).
    if let Some(text) = g.pacing.frame_done(ticks, &g.settings) {
        g.report.note(g.session.tick_count(), text);
    }
    // Fix run 5: once a second, that second's frame numbers go to the uneven-frames detector (a stutter that lasts
    // `dev.uneven_frames_report_s` seconds makes an auto-report).
    if let Some(second) = g.pacing.take_second() {
        g.report
            .frame_second(g.session.tick_count(), &second, &g.settings);
    }
    // G-0037: once a second, a gameplay-log sentence if the world's own thread fell behind (`dev.sim_behind_ticks`).
    if let Some(text) = (g.sim_watch).frame(get_frame_time() as f64, &mut g.session, &g.settings) {
        g.report.note(g.session.tick_count(), text);
    }
    // Scenario menu (G-0029): over everything else; the F5 panel stays shut while it's open (its clicks would land on
    // both).
    scenario_menu_view::draw(g);
    if g.debug_open && !menu_open {
        let world = g.saves.info(&g.session, &g.settings);
        let tab = &mut g.debug_tab;
        let look_before = look_view::window_state(&g.settings);
        let action = debug_panel::show(
            &mut g.session,
            &mut g.tools,
            tab,
            &world,
            &mut g.net,
            &mut g.settings,
        );
        // Visual bench: the Look tab changes window settings; keep them like any other window setting (fix run 4:
        // the frame-pacing rows too).
        if look_view::window_state(&g.settings) != look_before {
            let _ = g.settings.save(&g.settings_path);
        }
        if let Some(a) = action {
            g.saves
                .act(a, &mut g.session, &mut g.settings, &g.settings_path);
        }
    }
}

/// One layer of moving things (see `MOVING_LAYERS` in `sa_client` `look/ground_first.rs` for the order).
fn draw_layer(g: &mut Game, screen: &Screen, layer: Layer) {
    match layer {
        Layer::Particles => particle_view::draw_particles(screen, &g.session), // flying pixels (M4 slices 3–4)
        Layer::Waves => water_view::draw_waves(screen, &g.session), // Spike 1 M2: surface waves (looks only)
        Layer::Pieces => {
            // Pieces after the F6 tint: they're not in the grid, so the support colours don't belong on them.
            // Fix run 12 (E-0048/E-0055): the same pictures for less window time (both on by default).
            g.pieces.quick_pockets = g.settings.bool("graphics.quick_pockets");
            g.pieces.reuse_pictures = g.settings.bool("graphics.reuse_piece_pictures");
            g.pieces.turned.reuse_textures = g.pieces.reuse_pictures;
            g.pieces
                .sync(&g.session, look_view::gaps_filled(&g.settings));
            g.pieces.turned.threads = g.settings.int("graphics.turn_threads").max(1) as usize; // fix run 10b
            // Fix run 10c (E-0048/E-0055): turns off the window's thread; an agent window's screenshot frame turns its
            // pictures itself, so every picture it saves shows the finished turns (exactly as with the setting off).
            let shot = g.agent.as_ref().is_some_and(|a| a.shot_pending());
            g.pieces.turned.async_turns = g.settings.bool("graphics.turn_async") && !shot;
            g.pieces.draw(screen, &g.session);
        }
        Layer::ShipParts => ship_view::draw_ships(screen, &g.session), // M5: seats and thruster flames
        Layer::Glow => flight_hud::draw_glow(screen, &g.session), // Spike 1 M1 run 3 (D4): a hot ship glows
        Layer::Others => draw_others(screen, &g.session), // M7: everyone else, another colour, their tag
        Layer::Player => draw_player(screen, &g.session),
    }
}

/// The game's toggle keys on the planet (not while the scenario menu is open: G-0029). F7 look presets, F4 free camera,
/// F5 debug panel, F6 support view, Q/E block choice.
fn game_keys(g: &mut Game) {
    // Visual bench (G-0028): F7 cycles the look presets (saved like any window setting).
    (g.look_keys).frame(&mut g.settings, &g.settings_path);
    let s = &g.settings;
    if input::pressed(s, "keys.free_camera") {
        g.free_camera = !g.free_camera;
    }
    if input::pressed(s, "keys.debug_panel") {
        g.debug_open = !g.debug_open;
    }
    if input::pressed(s, "keys.support_view") {
        g.support_on = !g.support_on;
    }
    // E also gets in and out of ships (M5): next to a seat, or riding, it doesn't change the block.
    if input::pressed(s, "keys.next_material") && !ship_view::e_is_for_ship(s, &g.session) {
        g.material = (g.material + 1) % PLACEABLE.len();
    }
    if input::pressed(s, "keys.prev_material") {
        g.material = (g.material + PLACEABLE.len() - 1) % PLACEABLE.len();
    }
}

/// If the session has a new world (a scenario started, a save loaded), put the camera on the player at the
/// scenario's zoom. Returns true if it did.
fn camera_to_new_world(cam: &mut ViewCamera, seen: &mut u32, session: &Session) -> bool {
    if *seen == session.generation {
        return false;
    }
    let (px, py) = session.player_draw_pos();
    let (x, y) = (px + PLAYER_W as f64 / 2.0, py + PLAYER_H as f64 / 2.0);
    // Fix run 4: an agent window may ask for its own zoom (`--zoom`, to look at a report as closely as Hearty did).
    let zoom = agent::zoom_from_args().unwrap_or(session.scenario.zoom as f64);
    *cam = ViewCamera::new(x, y, zoom);
    *seen = session.generation;
    true
}

/// The F6 support view (M4 slice 1): bring its colours up to date (every 10 frames at most, and only when chunks or
/// numbers changed; in agent mode at once before a screenshot), then tint the world. Nothing is drawn while F5
/// "crumble" is off.
fn draw_support(g: &mut Game, screen: &Screen) {
    let tuning = g.session.tuning().support;
    if !tuning.on {
        return;
    }
    let s = &g.session;
    if g.agent.as_ref().is_some_and(|a| a.shot_pending()) {
        g.support_view
            .refresh_now(&s.world, &s.materials, &tuning, s.generation);
    } else {
        g.support_view
            .refresh(&s.world, &s.materials, &tuning, s.generation);
    }
    g.support_layer.sync(&g.support_view);
    g.support_layer.draw(screen, &g.support_view);
}

/// Fix run 7 (E-0039): an agent window notes that this frame reached milestone `m` (the speed CSV's `mark_*`
/// columns: where the window's work goes). Nothing in a player's window.
fn mark(g: &mut Game, m: speed_log::Mark) {
    if let Some(a) = g.agent.as_mut() {
        a.mark(m);
    }
}

/// The F3 overlay; and, always: the selected block, a broken materials file, and the "newer build" hint.
fn draw_overlay(g: &mut Game, width: f64) {
    let s = &g.settings;
    let block = PLACEABLE[g.material];
    let mut y = screen_height() - 16.0;
    draw_text(
        format!(
            "Block: {} ({}/{})",
            block.name(),
            input::label(s, "keys.prev_material"),
            input::label(s, "keys.next_material")
        ),
        16.0,
        y,
        22.0,
        WHITE,
    );
    // Lines that matter even with the overlay hidden, stacked above the block line, each on a dark strip so it
    // reads over any ground colour.
    let mut warn = |text: String, colour: Color| {
        y -= 26.0;
        let w = measure_text(&text, None, 22, 1.0).width;
        draw_rectangle(
            10.0,
            y - 19.0,
            w + 12.0,
            25.0,
            Color::new(0.0, 0.0, 0.0, 0.7),
        );
        draw_text(text, 16.0, y, 22.0, colour);
    };
    if let Some(st) = g.session.data_status.as_ref().filter(|st| !st.ok) {
        warn(
            format!("Data: {}", st.text),
            Color::new(1.0, 0.45, 0.45, 1.0),
        );
    }
    // Spike 1 M0: with `debug.conservation_check` on, a red line if anything was made or lost by mistake.
    if let Some(text) = g.groundwork.conservation_warning(s, &g.session) {
        warn(text, groundwork::WARNING);
    }
    if s.bool("debug.update_hint")
        && let Some(newer) = g.stamp.newer()
    {
        warn(
            format!(
                "Newer code is ready ({newer}; this is {}). Close the game and start run.cmd again to get it.",
                g.stamp.commit
            ),
            YELLOW,
        );
    }

    g.fps_smoothed = g.fps_smoothed * 0.95 + (1.0 / get_frame_time().max(1e-6)) * 0.05;
    if !s.bool("debug.show_overlay") {
        return;
    }
    // Fix run 4 (E-0014): frames counted over the last second. The old number (an average of 1 / each frame's time)
    // read 379 fps in Hearty's report on a 144 Hz screen: a few very quick frames after a slow one blow it up.
    let fps = g.pacing.fps().unwrap_or(g.fps_smoothed as f64);
    let me = g.session.me();
    let size = g.session.world.size();
    let data_line = match &g.session.data_status {
        Some(st) => format!(
            "Data: {} ({})",
            st.text,
            age_text(st.at.elapsed().as_secs())
        ),
        None => format!(
            "Data: materials.ron {} (F5 > Sand & water > reload)",
            if s.bool("debug.reload_data") {
                "reloads when saved"
            } else {
                "live reload off"
            }
        ),
    };
    let (sim_a, sim_b) = sim_lines(&g.session);
    let mut lines = vec![
        format!(
            "Stars Above - Spike 1 | {}",
            g.stamp.line(SystemTime::now())
        ),
        format!(
            "{:.0} fps ({:.1} ms) | server tick {}",
            fps,
            1000.0 / fps.max(1e-6),
            g.session.tick_count()
        ),
        g.pacing.f3_line(s), // fix run 4: the frame-time spread and ticks a frame
        format!(
            "Scenario: {} - {} (seed {})",
            g.session.scenario_name, g.session.scenario.title, g.session.scenario.seed
        ),
        format!(
            "Player: block x {} of {}, y {} | {} | laps: {} | zoom {:.2} (to {})",
            (me.x / BLOCK_PX as f64).floor(),
            size.width_blocks(),
            (me.y / BLOCK_PX as f64).floor(),
            footing_text(&me),
            g.cam.laps(width),
            g.cam.zoom(), // flight track (G-0027 B): the drawn zoom glides; "to" = the step it's heading for
            g.cam.target_zoom()
        ),
        format!(
            "Run: {}/{} | jump: {} or {} | dig: {} | {}: {} (F5 > Look)",
            input::label(s, "keys.left"),
            input::label(s, "keys.right"),
            input::label(s, "keys.jump"),
            input::label(s, "keys.jump_alt"),
            input::label(s, "keys.dig"),
            s.choice("edit.right_click"), // background walls (G-0039): what the place key does now
            input::label(s, "keys.place")
        ),
        format!(
            "Camera: {} ({} to switch) | zoom: wheel or + / -",
            if g.free_camera {
                "free (WASD / right-drag)"
            } else {
                "following you"
            },
            input::label(s, "keys.free_camera")
        ),
    ];
    // Scenario menu (G-0029): "Scenario menu: F1 | favourites on 1-9…" (or the old page and its list in pages mode).
    lines.extend(scenario_menu_view::f3_lines(g));
    lines.extend([
        format!(
            "Gravity: {} here | step-up: {} px | mining: {:?}, {:?} | {}: debug panel",
            gravity_at_me(g), // gravity everywhere (S0): "0.16 g (Moon)", from the one source at the player
            g.session.tuning().step_up_px,
            g.session.tuning().mining_mode,
            g.session.tuning().mining_order,
            input::label(s, "keys.debug_panel")
        ),
        sim_a,
        sim_b,
        g.session.sim_thread_line(), // G-0037: "Sim thread: on | tick 8.1 ms (slowest …) | 1 behind …"
    ]);
    // Spike 1 M0: the simulation zone and the picture budget.
    lines.extend(g.groundwork.f3_lines(&g.session, g.view.queue.stats));
    lines.push(water_settings::f3_line(&g.session)); // Spike 1 M2
    lines.extend(space_settings::f3_line(&g.session)); // Spike 1 M1 run 2: riding, the flight numbers
    lines.push(g.session.sky_f3_line()); // Spike 1 bridge run 3 (L5): the sky's numbers
    // Background walls (G-0039): what is behind the cursor, the totals, and what right click does.
    let (mx, my) = mouse_position();
    let cursor = Screen::new(&g.cam, width).world_at(mx, my);
    lines.push(format!(
        "{} | right click: {}",
        g.session.background_f3_line(cursor),
        s.choice("edit.right_click")
    ));
    lines.push(g.session.crumbs_f3_line()); // background walls part B: collected and dropped crumbs
    lines.extend(g.session.piece_budget_f3_line()); // M3 run 5b (finding 3): pieces and the permanent budget
    lines.push(look_view::f3_line(s, g.pieces.turned.built_this_frame)); // visual bench (G-0028)
    lines.push(g.report.f3_line(&g.session, s)); // report key run 2: "Report: F9 · recorder 12 min, 1.4 MB · 0 …"
    lines.extend([
        data_line,
        format!(
            "Tab: physics lab | F3: hide this | {}: support view | Esc: quit",
            input::label(s, "keys.support_view")
        ),
    ]);
    // M7: what the link to each player costs, in bytes per second (above the last line).
    let at = lines.len() - 1;
    lines.splice(at..at, g.session.net_lines());
    // The box grows to fit the longest line (scenario names vary in length). At least 600 px so it doesn't twitch as
    // numbers change; it used to be at least 800, which ran under the F5 panel (V-0006).
    let widest = lines
        .iter()
        .map(|l| measure_text(l, None, 20, 1.0).width)
        .fold(0.0_f32, f32::max);
    draw_rectangle(
        10.0,
        8.0,
        widest.max(600.0) + 20.0,
        12.0 + 20.0 * lines.len() as f32,
        Color::new(0.0, 0.0, 0.0, 0.55),
    );
    for (i, line) in lines.iter().enumerate() {
        draw_text(line, 16.0, 28.0 + 20.0 * i as f32, 20.0, WHITE);
    }
}

/// Gravity everywhere (S0): F3's gravity, at the player (a rider's state is at the seat), from the one source:
/// "0.16 g (Moon)", or "0.73 g" between the F5 presets.
fn gravity_at_me(g: &Game) -> String {
    let me = g.session.me();
    g.session.tuning().gravity_here(me.x, me.y).label()
}

/// F3's "where are your feet" word. A rider's own box is out of the world (its `on_ground` is false), so without the
/// first arm F3 said "in the air" for the whole flight, even parked on the pad (found after M5, 17 Dec).
fn footing_text(me: &sa_net::PlayerState) -> &'static str {
    match (me.riding, me.on_ground) {
        (Some(_), _) => "riding a ship",
        (None, true) => "on the ground",
        (None, false) => "in the air",
    }
}

/// The overlay's two sand-simulation lines: paused or speed first (so it's never the part hidden), then active
/// chunks (outlined in yellow) and time per tick; then pixels moved and crumbs. Two lines because one ran under the
/// F5 panel (V-0006).
fn sim_lines(session: &Session) -> (String, String) {
    let st = session.sim_stats();
    let t = session.tuning();
    let state = if t.sim_paused {
        "PAUSED".to_string()
    } else {
        format!("speed {}", t.sim_speed)
    };
    (
        format!(
            "Sand/water: {state} | {} active chunks (yellow) | {} µs per tick",
            st.active_chunks, st.step_us
        ),
        format!(
            "  {} px moved | crumbs in {} chunks",
            st.moved_px, st.crumb_chunks
        ),
    )
}

/// One frame of the physics lab: input, physics, drawing, overlay.
fn run_lab(
    l: &mut LabView,
    settings: &Settings,
    last_mouse: &mut Option<Vec2>,
    fps_smoothed: &mut f32,
) {
    if is_key_pressed(KeyCode::R) {
        let i = l.lab.current;
        l.select(i);
    }
    let mouse = Vec2::from(mouse_position());
    if is_mouse_button_pressed(MouseButton::Left) {
        let (x, y) = l.to_metres(mouse.x, mouse.y);
        l.lab.explode(x, y, 4.0);
    }
    // Camera: the same shared maths as the planet view (keys, right-drag, wheel).
    let axis = |neg: [KeyCode; 2], pos: [KeyCode; 2]| {
        (pos.iter().any(|k| is_key_down(*k)) as i32 - neg.iter().any(|k| is_key_down(*k)) as i32)
            as f64
    };
    let dx = axis([KeyCode::A, KeyCode::Left], [KeyCode::D, KeyCode::Right]);
    let dy = axis([KeyCode::W, KeyCode::Up], [KeyCode::S, KeyCode::Down]);
    let boost = if is_key_down(KeyCode::LeftShift) {
        3.0
    } else {
        1.0
    };
    let step = settings.int("camera.pan_speed") as f64 * boost * get_frame_time() as f64;
    l.cam.pan_screen(dx * step, dy * step);
    if (is_mouse_button_down(MouseButton::Right) || is_mouse_button_down(MouseButton::Middle))
        && let Some(before) = *last_mouse
    {
        let moved = mouse - before;
        l.cam.pan_screen(-moved.x as f64, -moved.y as f64);
    }
    *last_mouse = Some(mouse);
    let wheel = mouse_wheel().1;
    let mut steps = wheel.signum() as i32 * (wheel != 0.0) as i32;
    steps += is_key_pressed(KeyCode::Equal) as i32 - is_key_pressed(KeyCode::Minus) as i32;
    let (sw, sh) = (screen_width(), screen_height());
    l.cam.zoom_steps(
        steps,
        0,
        Some(((mouse.x - sw / 2.0) as f64, (mouse.y - sh / 2.0) as f64)),
    );

    clear_background(Color::from_rgba(
        SPACE_RGB[0],
        SPACE_RGB[1],
        SPACE_RGB[2],
        255,
    ));
    l.update_and_draw(get_frame_time());

    *fps_smoothed = *fps_smoothed * 0.95 + (1.0 / get_frame_time().max(1e-6)) * 0.05;
    if settings.bool("debug.show_overlay") {
        let names: Vec<String> = l
            .lab
            .scenes
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{} {}", i + 1, s.name))
            .collect();
        let lines = [
            "PHYSICS LAB (Rapier)".to_string(),
            format!(
                "{:.0} fps ({:.1} ms per frame) | physics {:.2} ms per step",
                fps_smoothed,
                1000.0 / *fps_smoothed,
                l.lab.physics_ms()
            ),
            format!(
                "{} - {:.1} s - {} bodies, {:.0}% asleep",
                l.lab.scene_name(),
                l.lab.time(),
                l.lab.body_count(),
                l.lab.asleep_pct()
            ),
            l.lab.scene_about().chars().take(110).collect(),
            format!("Scenes: {}", names[..5].join("  ")),
            format!("        {}", names[5..].join("  ")),
            "Left-click: explosion | R: restart | Tab: back to the planet | F3: hide | Esc: quit"
                .to_string(),
        ];
        draw_rectangle(
            10.0,
            8.0,
            900.0,
            12.0 + 20.0 * lines.len() as f32,
            Color::new(0.0, 0.0, 0.0, 0.55),
        );
        for (i, line) in lines.iter().enumerate() {
            draw_text(line, 16.0, 28.0 + 20.0 * i as f32, 20.0, WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::footing_text;
    use sa_net::PlayerState;

    /// F3's footing word: riding wins over everything (a rider's own box is never "on the ground").
    #[test]
    fn footing_text_says_riding_while_in_a_ship() {
        let walking = PlayerState {
            on_ground: true,
            ..Default::default()
        };
        assert_eq!(footing_text(&walking), "on the ground");
        let jumping = PlayerState::default();
        assert_eq!(footing_text(&jumping), "in the air");
        let riding = PlayerState {
            riding: Some(7),
            ..Default::default()
        };
        assert_eq!(footing_text(&riding), "riding a ship");
    }
}
