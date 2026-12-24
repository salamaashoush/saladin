//! Saladin client — renders the deterministic sim and feeds player input back
//! as lockstep commands. main.rs stays thin: app/plugin wiring + match
//! lifecycle; everything else lives in focused modules (camera, input,
//! selection, render, environment, fx, minimap, perf, ui).

use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::*;

mod audio;
mod camera;
mod config;
mod dev;
mod devctl_client;
mod environment;
mod fx;
mod input;
mod minimap;
mod perf;
mod render;
mod selection;
mod terrain;
mod ui;

use saladin_protocol::{
    GameId, LockstepDriver, MatchInfo, MemTransport, Player, PlayerCommand, SimPlugin, Transport,
    WorldConfig, scatter_world_nodes, shared_relay,
};
use saladin_sim::{AiDifficulty, Faction, WORLD_SIZE, enemy_faction};

/// The local player's id (1 in single-player; assigned by the relay in MP).
#[derive(Resource, Clone, Copy)]
pub struct LocalPlayer(pub u64);

/// Local intents this frame — routed through the lockstep driver (submitted to
/// the relay), NOT applied directly, so every client stays in sync.
#[derive(Resource, Default)]
pub struct LocalInput(pub Vec<PlayerCommand>);

/// The lockstep driver + its transport (in-memory for single-player, websocket
/// MP). The transport sits behind a Mutex because the ws receiver is Send but
/// not Sync; only the exclusive sim driver ever locks it.
#[derive(Resource)]
pub struct Net {
    pub driver: LockstepDriver,
    pub transport: std::sync::Mutex<Box<dyn Transport + Send>>,
}

/// Bundled UI font — Bevy's embedded default font renders blank on wasm, so
/// all text uses this (embedded: works native+wasm, no asset-path juggling).
#[derive(Resource, Clone)]
pub struct UiFont(pub Handle<Font>);

#[derive(Resource)]
pub struct UiTitleFont(pub Handle<Font>);

#[derive(States, Default, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameState {
    #[default]
    Menu,
    Lobby,
    /// One rendered frame of "building the world" before the heavy
    /// `OnEnter(Playing)` setup blocks — a note instead of a freeze.
    Loading,
    Playing,
    GameOver,
}

/// The connection while we sit in the multiplayer lobby. Moves into `Net` (as
/// the lockstep transport) when the host starts the match.
#[derive(Resource, Default)]
pub struct LobbyConn(pub std::sync::Mutex<Option<saladin_protocol::TcpTransport>>);

#[derive(Resource, Clone)]
pub struct PendingMatch {
    pub seed: u64,
    pub preset: u8,
}

/// Default port for hosted games.
pub const HOST_PORT: u16 = 5000;

#[derive(Resource, Clone)]
pub struct MenuConfig {
    pub opponents: usize,
    pub faction: Faction,
    pub difficulty: AiDifficulty,
    pub seed: u64,
    /// Index into `saladin_sim::MAP_PRESETS` (travels in the seed's top bits).
    pub preset: u8,
    /// Start the next match by restoring the save file instead of a fresh world.
    pub load: bool,
}

impl Default for MenuConfig {
    fn default() -> Self {
        MenuConfig {
            opponents: 1,
            faction: Faction::Ayyubid,
            difficulty: AiDifficulty::Normal,
            seed: 1,
            preset: 0,
            load: false,
        }
    }
}

/// Set by the Save & Quit button; the exclusive save system performs the
/// snapshot between frames.
#[derive(Resource, Default)]
pub struct PendingSave(pub bool);

#[derive(Resource)]
struct LoadedGame(saladin_protocol::save::SaveGame);

/// The single save slot on disk (native only).
#[cfg(not(target_arch = "wasm32"))]
pub fn save_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
            home.join(".local/share")
        });
    base.join("saladin/save1.bin")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_exists() -> bool {
    save_path().exists()
}

#[cfg(target_arch = "wasm32")]
pub fn save_exists() -> bool {
    false
}

#[derive(Resource, Clone, Copy)]
pub struct Multiplayer(pub bool);

/// Everything spawned for one match (terrain, plants) — torn down on exit.
#[derive(Component)]
pub struct MatchScoped;

/// Scatter props by tile so a building can clear the ground it is founded on.
#[derive(Resource, Default)]
pub struct PropGrid(pub std::collections::HashMap<i32, Vec<Entity>>);

fn build_net(_connect: Option<String>) -> (Net, u64, bool) {
    let relay = shared_relay(vec![1]);
    (
        Net {
            driver: LockstepDriver::new(1, 1),
            transport: std::sync::Mutex::new(Box::new(MemTransport::new(relay))),
        },
        1,
        false,
    )
}

pub fn asset_root() -> &'static std::path::Path {
    static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        if let Some(path) = std::env::var_os("SALADIN_ASSETS_DIR") {
            return path.into();
        }
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() && let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets"));
        }
        if let Ok(cwd) = std::env::current_dir() { candidates.push(cwd.join("assets")); }
        candidates.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
        let holds_art = |p: &&std::path::PathBuf| p.join("models").is_dir() || p.join("ground").is_dir();
        candidates
            .iter()
            .find(holds_art)
            .or_else(|| candidates.iter().find(|p| p.join("fonts/FiraSans-Bold.ttf").is_file()))
            .cloned()
            .unwrap_or_else(|| "assets".into())
    }).as_path()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let connect = args.iter().position(|a| a == "connect").and_then(|i| args.get(i + 1)).cloned();
    let (net, local, multiplayer) = build_net(None);
    let user_config = config::load();
    let ui_scale = user_config.ui_scale.clamp(0.75, 1.5);

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_root().to_string_lossy().into_owned(),
                ..default()
            })
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::RenderCreation::Automatic(Box::new(bevy::render::settings::WgpuSettings {
                    memory_hints: render::core::memory::block_sizes(),
                    ..default()
                })),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Saladin".into(),
                    resize_constraints: bevy::window::WindowResizeConstraints {
                        min_width: 960.0,
                        min_height: 640.0,
                        ..default()
                    },
                    canvas: Some("#bevy".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            })
            ,
    )
    .add_plugins(FrameTimeDiagnosticsPlugin::default())
    .insert_resource(bevy::pbr::DefaultOpaqueRendererMethod::deferred())
    .add_plugins(ui::press::PressPlugin)
    .add_plugins(SimPlugin)
    .init_state::<GameState>()
    .insert_resource(user_config)
    .insert_resource(camera::CameraState::default())
    .init_resource::<input::InputMode>()
    .add_plugins(render::SaladinRenderPlugins)
    .add_plugins(ui::title_scene::TitleScenePlugin)
    .insert_resource(net)
    .insert_resource(UiScale(ui_scale))
    .insert_resource(LocalPlayer(local))
    .insert_resource(Multiplayer(multiplayer))
    .insert_resource(Time::<Fixed>::from_hz(20.0))
    .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)))
    .init_resource::<LocalInput>()
    .init_resource::<minimap::BlipMap>()
    .init_resource::<MenuConfig>()
    .init_resource::<PendingSave>()
    .init_resource::<selection::Selection>()
    .init_gizmo_group::<selection::ResourceGizmos>()
    .init_resource::<selection::SelectionInfo>()
    .init_resource::<render::animal_render::AnimalVisuals>()
    .init_resource::<selection::SelectedBuilding>()
    .init_resource::<selection::ControlGroups>()
    .init_resource::<selection::FormationPick>()
    .init_resource::<input::MarchQueue>()
    .init_resource::<input::DragState>()
    .init_resource::<input::WallDrag>()
    .init_resource::<input::DemolishDrag>()
    .init_resource::<input::LastClick>()
    .init_resource::<input::GhostRot>()
    .init_resource::<input::PlaceHint>()
    .init_resource::<ui::hud::HudRects>()
    .init_resource::<camera::DragPan>()
    .init_resource::<PropGrid>()
    .init_resource::<render::sync::RenderMap>()
    .init_resource::<render::sync::OccupiedTiles>()
    .init_resource::<ui::actions::BuildTab>()
    .init_resource::<ui::hud::Toasts>()
    .init_resource::<ui::menu::MenuDigest>()
    .init_resource::<ui::menu::MenuScreen>()
    .init_resource::<ui::menu::MpForm>()
    .init_resource::<ui::menu::MenuError>()
    .init_resource::<ui::menu::LobbyMode>()
    .init_resource::<ui::text_input::CursorBlink>()
    .init_resource::<ui::preview::PreviewCache>()
    .init_resource::<perf::PerfVisible>()
    .add_systems(
        Startup,
        (perf::setup_perf, input::spawn_drag_box, ui::widgets::prewarm_font_atlas, minimap::init_blip_assets),
    )
    .add_systems(
        Update,
        (
            ui::text_input::focus_text_inputs,
            ui::text_input::type_into_inputs,
            ui::text_input::render_text_inputs,
            ui::menu::feedback,
            ui::menu::scroll,
        )
            .chain(),
    )
    .init_resource::<LobbyConn>()
    // lobby (multiplayer pre-match)
    .add_systems(OnEnter(GameState::Lobby), ui::menu::setup_lobby)
    .add_systems(OnExit(GameState::Lobby), ui::menu::cleanup_lobby)
    .add_systems(
        Update,
        (lobby_poll, ui::menu::update_lobby, ui::menu::lobby_actions).run_if(in_state(GameState::Lobby)),
    )
    // loading interstitial
    .add_systems(OnEnter(GameState::Loading), ui::pause::setup_loading)
    .add_systems(OnTransition { exited: GameState::Loading, entered: GameState::Menu }, ui::pause::cleanup_loading)
    .add_systems(Update, ui::pause::tick_loading.run_if(in_state(GameState::Loading)))
    // menu
    .add_systems(OnEnter(GameState::Menu), ui::menu::setup_menu)
    .add_systems(OnExit(GameState::Menu), ui::menu::cleanup_menu)
    .add_systems(
        Update,
        (
            ui::menu::sync_mp_form,
            ui::menu::refresh_join_buttons,
            ui::menu::update_menu,
            ui::menu::menu_actions,
        )
            .chain()
            .run_if(in_state(GameState::Menu)),
    )
    // match lifecycle
    .add_systems(
        OnEnter(GameState::Playing),
        (setup_world, setup_visuals, render::animal_render::init_assets, minimap::spawn_minimap, ui::command_center::setup).chain(),
    )
    .add_systems(
        OnExit(GameState::Playing),
        (
            ui::hud::cleanup_hud,
            ui::pause::cleanup_pause,
            ui::pause::cleanup_loading,
            ui::pause::cleanup_match_failure,
            ui::pause::cleanup_disconnects,
            minimap::despawn_minimap,
        ),
    )
    .add_systems(FixedUpdate, drive_sim.run_if(in_state(GameState::Playing)))
    .add_systems(PostUpdate, render::picking::cache_static_bounds
        .after(bevy::camera::visibility::VisibilitySystems::CalculateBounds)
        .run_if(in_state(GameState::Playing)))
    .add_systems(Update, do_save.run_if(in_state(GameState::Playing)))
    // gameplay frame systems
    .add_systems(
        Update,
        (
            camera::pan_camera,
            camera::zoom_camera,
            camera::rotate_camera.run_if(not(ui::text_input::any_input_focused)),
            camera::drag_pan,
            camera::smooth_camera,
            camera::frame_keep,
            minimap::update_minimap_viewport,
            minimap::minimap_click,
            minimap::sync_blips,
            minimap::draw_view_rect,
            ui::hud::measure_hud.before(input::pointer_input),
            input::pointer_input.run_if(ui::pause::accepts_world_input),
            input::rotate_ghost.run_if(ui::pause::accepts_world_input),
            input::keyboard_input.run_if(not(ui::text_input::any_input_focused)).run_if(ui::pause::accepts_world_input),
            input::advance_march_queue,
            input::update_drag_box,
            selection::publish_selection,
            selection::draw_resource_highlight.after(selection::publish_selection),
        )
            .run_if(in_state(GameState::Playing)),
    )
    .add_systems(
        Update,
        (
            render::sync::rebuild_occupancy,
            render::sync::sync_render,
            render::sync::update_wall_arms,
            render::sync::update_building_lifecycle,
            render::sync::interpolate,
            render::sync::animate_units,
            render::sync::update_tool_visibility,
            render::animal_render::animate_animals
                .after(render::sync::sync_render)
                .after(render::sync::interpolate)
                .after(render::sync::rebuild_occupancy),
            render::sync::animate_crops,
            (render::sync::animate_fish, render::sync::animate_wakes),
            render::sync::animate_dying,
            render::sync::building_damage_fx,
            (render::sync::field_work_fx, render::sync::tick_particles),
            render::sync::update_hp_bars,
            render::sync::update_building_highlight,
            render::ghost::update_ghost,
            render::ghost::update_demolish_overlay,
            fx::spawn_arrows.after(render::sync::animate_units).after(render::sync::interpolate),
            fx::fly_arrows.after(fx::spawn_arrows),
            fx::melee_strike_dust,
        )
            .run_if(in_state(GameState::Playing)),
    )
    .add_systems(
        Update,
        (
            environment::animate_gulls,
            (ui::command_center::handle_client_actions.before(ui::actions::handle_actions).run_if(ui::pause::accepts_world_input),
             ui::command_center::update.after(selection::publish_selection).after(ui::actions::handle_actions),
             ui::command_center::placement_feedback.after(ui::command_center::update),
             ui::command_center::ledger.after(ui::command_center::update),
             ui::command_center::layout.after(ui::command_center::update),
             ui::command_center::feedback,
             ui::command_center::scroll),
            ui::hud::watch_toasts,
            ui::hud::watch_refusals,
            ui::hud::tick_toasts,
            ui::hud::render_toasts,
            ui::actions::handle_actions.run_if(ui::pause::accepts_world_input),
            perf::update_perf,
        )
            .run_if(in_state(GameState::Playing)),
    )
    .init_resource::<ui::pause::PauseScreen>()
    .init_resource::<ui::pause::Disconnects>()
    .init_resource::<ui::pause::MatchFailure>()
    .add_systems(
        Update,
        (
            ui::pause::pause_hotkey.before(input::pointer_input).run_if(render::readiness::presentation_ready).run_if(ui::pause::match_is_connected),
            ui::pause::update_pause_overlay,
            ui::pause::render_disconnect_banner,
            ui::pause::show_match_failure,
            ui::pause::leave_stopped_match,
        )
            .run_if(in_state(GameState::Playing)),
    )
    // settings buttons dispatch PauseActions from both the pause overlay and
    // the main menu's settings screen
    .add_systems(
        Update,
        ui::pause::pause_actions
            .run_if(in_state(GameState::Playing).or_else(in_state(GameState::Menu))),
    )
    .add_plugins(MatchLifecyclePlugin);

    // Insert the bundled UI font BEFORE run() — the initial state's OnEnter
    // (menu) runs before any Startup system, so a load-at-Startup is too late.
    {
        let data = include_bytes!("../assets/fonts/fira.ttf").to_vec();
        let handle =
            app.world_mut().resource_mut::<Assets<Font>>().add(Font::from_bytes(data));
        app.insert_resource(UiFont(handle));
        let title = app.world_mut().resource_mut::<Assets<Font>>().add(Font::from_bytes(
            include_bytes!("../assets/fonts/Cinzel-Regular.ttf").to_vec()));
        app.insert_resource(UiTitleFont(title));
    }
    // Same timing constraint for the procedurally baked UI art.
    {
        let server = app.world().resource::<AssetServer>().clone();
        let assets = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            ui::assets::build(&mut images, &server)
        };
        app.insert_resource(assets);
    }

    // The camera must exist before the initial OnEnter(Menu) lays out UI.
    camera::spawn_camera(app.world_mut());

    // `connect <addr>`: join a hosted game and sit in the lobby until the host
    // starts the match.
    if let Some(addr) = connect {
        let addr = if addr.contains(':') { addr } else { format!("{addr}:{HOST_PORT}") };
        let name = {
            let user = app.world().resource::<config::UserConfig>();
            if user.player_name.is_empty() { "Player".to_string() } else { user.player_name.clone() }
        };
        match saladin_protocol::TcpTransport::connect(&addr, &name, saladin_protocol::JoinIntent::Direct) {
            Ok(t) => {
                app.insert_resource(LobbyConn(std::sync::Mutex::new(Some(t))));
                app.insert_state(GameState::Lobby);
            }
            Err(e) => eprintln!("connect failed: {e}; starting single-player"),
        }
    }
    let _ = multiplayer;
    audio::register(&mut app);
    devctl_client::register(&mut app);
    dev::setup(&mut app);
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.world_mut().resource_mut::<ui::menu::MenuError>().0 = read_notice(&notice_path());
        app.add_systems(
            Update,
            leave_without_video_memory.run_if(resource_added::<render::core::memory::OutOfVideoMemory>),
        );
    }
    app.run();
}





/// In the lobby: pump the socket; when the host starts the match, promote the
/// connection into the lockstep transport and enter the game.
fn lobby_poll(world: &mut World) {
    let started = {
        let conn = world.resource_mut::<LobbyConn>();
        let guard = conn.0.lock().unwrap();
        let Some(t) = guard.as_ref() else { return };
        t.lobby().started
    };
    if !started {
        return;
    }
    let t = world.resource_mut::<LobbyConn>().0.lock().unwrap().take().unwrap();
    let l = t.lobby();
    let you = l.you;
    println!("match starting — you are player {you}, seed {}", l.seed);
    world.insert_resource(PendingMatch { seed: l.seed.max(1), preset: l.preset });
    world.insert_resource(LocalPlayer(you));
    world.insert_resource(Multiplayer(true));
    world.insert_resource(Net {
        driver: LockstepDriver::new(you, 3),
        transport: std::sync::Mutex::new(Box::new(t)),
    });
    world.resource_mut::<NextState<GameState>>().set(GameState::Loading);
}

// ── lockstep sim driver ──────────────────────────────────────────────────────

fn drive_sim(world: &mut World) {
    let inputs = std::mem::take(&mut world.resource_mut::<LocalInput>().0);
    let (events, failure) = world.resource_scope::<Net, _>(|world, net| {
        let net = net.into_inner();
        for c in inputs {
            net.driver.push(c);
        }
        let mut transport = net.transport.lock().unwrap();
        net.driver.advance(world, transport.as_mut());
        (transport.take_events(), net.driver.failure().cloned())
    });
    for event in events {
        match event {
            saladin_protocol::NetEvent::PeerLeft(id) => {
                let name = {
                    let mut q = world.query::<&Player>();
                    q.iter(world).find(|p| p.player_id == id).map(|p| p.name.clone())
                }.unwrap_or_else(|| format!("Player {id}"));
                println!("{name} disconnected");
                world.resource_mut::<ui::pause::Disconnects>().0.push(name);
            }
            saladin_protocol::NetEvent::Fatal(failure) => {
                eprintln!("match stopped: {failure:?}");
                world.resource_mut::<ui::pause::MatchFailure>().0 = Some(failure);
            }
        }
    }
    if failure.is_some() && world.resource::<ui::pause::MatchFailure>().0.is_none() {
        eprintln!("match stopped: {failure:?}");
        world.resource_mut::<ui::pause::MatchFailure>().0 = failure;
    }
}

fn prepare_saved_game(world: &mut World) -> bool {
    if !world.resource::<MenuConfig>().load || world.resource::<Multiplayer>().0 { return true; }
    #[cfg(not(target_arch = "wasm32"))]
    { prepare_saved_game_from(world, &save_path()) }
    #[cfg(target_arch = "wasm32")]
    {
        world.resource_mut::<MenuConfig>().load = false;
        world.resource_mut::<ui::menu::MenuError>().0 = Some("Saved games are unavailable in this build.".into());
        false
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn prepare_saved_game_from(world: &mut World, path: &std::path::Path) -> bool {
    let loaded = std::fs::read(path).map_err(|error| format!("The saved game could not be read: {error}"))
        .and_then(|bytes| saladin_protocol::save::from_bytes(&bytes)
            .ok_or_else(|| "This save is incompatible or damaged. It has been left unchanged.".to_string()));
    match loaded {
        Ok(save) => {
            world.resource_mut::<ui::menu::MenuError>().0 = None;
            world.insert_resource(LoadedGame(save));
            true
        }
        Err(error) => {
            world.resource_mut::<MenuConfig>().load = false;
            *world.resource_mut::<ui::menu::MenuScreen>() = ui::menu::MenuScreen::Main;
            world.resource_mut::<ui::menu::MenuError>().0 = Some(error);
            false
        }
    }
}

fn setup_world(world: &mut World) {
    let cfg = world.resource::<MenuConfig>().clone();
    let local = world.resource::<LocalPlayer>().0;
    let multiplayer = world.resource::<Multiplayer>().0;

    if cfg.load && !multiplayer {
        world.resource_mut::<MenuConfig>().load = false;
        if let Some(LoadedGame(save)) = world.remove_resource::<LoadedGame>() {
            saladin_protocol::save::restore(world, save);
        } else {
            world.resource_mut::<ui::menu::MenuError>().0 = Some("The saved game could not be prepared. It has been left unchanged.".into());
            world.resource_mut::<NextState<GameState>>().set(GameState::Menu);
        }
        return;
    }

    if multiplayer {
        // the host's Welcome fixes the seed + roster for everyone
        let pm = world.resource::<PendingMatch>().clone();
        world.resource_mut::<WorldConfig>().seed = saladin_sim::compose_seed(pm.seed.max(1), pm.preset);
        scatter_world_nodes(world, 1);
        return;
    }

    let mut seed=saladin_sim::compose_seed(cfg.seed.max(1), cfg.preset);
    if std::env::var_os("SALADIN_AUTO").is_some()
        && std::env::var("SALADIN_GENERATION").ok().as_deref()==Some("5") {
        seed=(seed&u32::MAX as u64)|(5u64<<32);
    }
    world.resource_mut::<WorldConfig>().seed = seed;
    // worldgen is deterministic + identical on every client (seeded, not networked)
    scatter_world_nodes(world, 1);
    let enemy = enemy_faction(cfg.faction);
    let inp = &mut world.resource_mut::<LocalInput>().0;
    inp.push(PlayerCommand::Join { player_id: local, name: "You".into(), faction: cfg.faction, match_id: 1 });
    for i in 0..cfg.opponents {
        inp.push(PlayerCommand::AddAi {
            player_id: 1000 + i as u64,
            host: local,
            difficulty: cfg.difficulty,
            faction: enemy,
            match_id: 1,
        });
    }
}

/// Terrain, height field, model/material caches, sky/ocean/light rig,
/// plants: everything visual for the seeded map.
fn setup_visuals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut grounds: ResMut<Assets<render::ground::material::GroundMaterial>>,
    mut waters: ResMut<Assets<render::water::WaterMaterial>>,
    mut grasses: ResMut<Assets<render::flora::grass::GrassMaterial>>,
    mut plants: ResMut<Assets<render::flora::plants::PlantMaterial>>,
    nodes: Query<&saladin_protocol::Pos, With<saladin_protocol::ResourceNode>>,
    cfg: Res<WorldConfig>,
    ui_assets: Res<ui::assets::UiAssets>,
) {
    let field = match render::core::world_file::from_env(cfg.seed) {
        Some(fields) => terrain::HeightField::new(std::sync::Arc::new(fields)),
        None => terrain::build_height_field(cfg.seed),
    };
    render::ground::spawn(&mut commands, &mut meshes, &mut grounds, &mut materials, &field);
    render::water::spawn(&mut commands, &mut meshes, &mut waters, &field);

    render::flora::grass::spawn(&mut commands, &mut meshes, &mut grasses, field.fields());
    let taken: std::collections::HashSet<i32> = nodes
        .iter()
        .map(|pos| saladin_sim::tile_key(pos.pos.x.to_num(), pos.pos.y.to_num()))
        .collect();
    let grid = render::flora::plants::spawn(&mut commands, &mut meshes, &mut plants, &field, |x, z| {
        taken.contains(&saladin_sim::tile_key(x, z))
    });
    commands.insert_resource(grid);
    let stone = materials.add(StandardMaterial { perceptual_roughness: 0.95, ..default() });
    render::flora::ruins::spawn(&mut commands, &mut meshes, stone, &field);

    let shore = environment::shoreline(&field);
    environment::spawn_gulls(&mut commands, &mut meshes, &mut materials, &shore, cfg.seed);
    commands.insert_resource(environment::ShoreList(shore));

    commands.insert_resource(field);
    commands.insert_resource(render::sync::build_assets(&mut meshes));
    commands.insert_resource(render::sync::build_materials(
        &mut materials,
        ui_assets.ring.clone(),
        ui_assets.flag.clone(),
    ));
    commands.insert_resource(fx::build_arrow_assets(&mut meshes, &mut materials));
}

fn check_gameover(
    local: Res<LocalPlayer>,
    q_players: Query<&Player>,
    mut next: ResMut<NextState<GameState>>,
) {
    let players: Vec<&Player> = q_players.iter().collect();
    if players.len() < 2 {
        return; // not fully set up yet
    }
    let me = local.0;
    let i_lost = players.iter().find(|p| p.player_id == me).map(|p| p.defeated).unwrap_or(true);
    let enemy_alive = players.iter().any(|p| p.player_id != me && !p.defeated);
    if i_lost || !enemy_alive {
        next.set(GameState::GameOver);
    }
}

/// Where the reason for an abrupt end waits for the next start.
#[cfg(not(target_arch = "wasm32"))]
fn notice_path() -> std::path::PathBuf {
    save_path().with_file_name("notice.txt")
}

/// Seconds a match must have run before losing it is worth a save slot.
#[cfg(not(target_arch = "wasm32"))]
const WORTH_KEEPING: u64 = 60;

/// The last picture stands still and no words can be drawn over it any more, so
/// the match is saved, the reason written down and the window closed.
#[cfg(not(target_arch = "wasm32"))]
fn leave_without_video_memory(world: &mut World) {
    leave_to(world, &save_path(), &notice_path());
    world.write_message(AppExit::error());
}

#[cfg(not(target_arch = "wasm32"))]
fn leave_to(world: &mut World, save: &std::path::Path, notice: &std::path::Path) {
    let playing = *world.resource::<State<GameState>>().get() == GameState::Playing;
    let alone = !world.resource::<Multiplayer>().0;
    let ran = world.resource::<saladin_protocol::Tick>().0 >= WORTH_KEEPING * 20;
    let kept = if playing && alone && ran {
        // A paused match would load into a settlement that never moves again.
        if world.query::<&MatchInfo>().iter(world).any(|m| m.status == saladin_sim::MatchStatus::Paused) {
            let player_id = world.resource::<LocalPlayer>().0;
            world.resource_mut::<saladin_protocol::CommandQueue>().0.push(PlayerCommand::Resume { player_id });
            saladin_protocol::step(world);
        }
        let snap = saladin_protocol::save::snapshot(world);
        match write_save(save, &saladin_protocol::save::to_bytes(&snap)) {
            Ok(()) => " Your match was saved.",
            Err(error) => {
                error!("the match could not be saved: {error}");
                " Your match could not be saved."
            }
        }
    } else {
        ""
    };
    let words = format!(
        "The graphics card ran out of memory and the game had to close.{kept} Close other programs or lower the graphics quality in Settings."
    );
    error!("{words}");
    if let Err(error) = write_save(notice, words.as_bytes()) {
        error!("{}: {error}", notice.display());
    }
}

/// Tells the player why the last session ended, once.
#[cfg(not(target_arch = "wasm32"))]
fn read_notice(path: &std::path::Path) -> Option<String> {
    let words = std::fs::read_to_string(path).ok()?;
    if let Err(error) = std::fs::remove_file(path) {
        warn!("{}: {error}", path.display());
    }
    Some(words)
}

/// Snapshot the sim to disk when Save & Quit was pressed, then back to menu.
fn do_save(world: &mut World) {
    #[cfg(not(target_arch = "wasm32"))]
    save_pending_to(world, &save_path());
}

#[cfg(not(target_arch = "wasm32"))]
fn save_pending_to(world: &mut World, path: &std::path::Path) {
    if !world.resource::<PendingSave>().0 { return; }
    if world.query::<&MatchInfo>().iter(world).any(|m| m.status == saladin_sim::MatchStatus::Paused) {
        return;
    }
    world.resource_mut::<PendingSave>().0 = false;
    let snap = saladin_protocol::save::snapshot(world);
    match write_save(path, &saladin_protocol::save::to_bytes(&snap)) {
        Ok(()) => {
            println!("saved to {}", path.display());
            world.resource_mut::<NextState<GameState>>().set(GameState::Menu);
        }
        Err(error) => {
            eprintln!("save failed: {error}");
            world.resource_mut::<ui::hud::Toasts>().0.push((format!("Save failed: {error}. Your settlement is still open."), 12.0));
            *world.resource_mut::<ui::pause::PauseScreen>() = ui::pause::PauseScreen::Menu;
            let player_id = world.resource::<LocalPlayer>().0;
            world.resource_mut::<LocalInput>().0.push(PlayerCommand::Pause { player_id });
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_save(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let directory = path.parent().ok_or_else(|| std::io::Error::other("save path has no parent"))?;
    std::fs::create_dir_all(directory)?;
    let (temporary, mut file) = loop {
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(".saladin-save-{}-{serial}.tmp", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary) {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(temporary, path)?;
    std::fs::File::open(directory)?.sync_all()
}

/// Tear down one match completely (sim rows, render trees, terrain, env, fx)
/// and reset the lockstep plumbing so the menu can start a fresh one.
#[allow(clippy::type_complexity)]
fn teardown_match(world: &mut World) {
    // sim entities (units/buildings/nodes/players/research) + match rows
    let sim: Vec<Entity> = {
        let mut q = world.query_filtered::<Entity, Or<(With<GameId>, With<MatchInfo>)>>();
        q.iter(world).collect()
    };
    // render trees, overlays, fx, environment, terrain/vegetation
    let vis: Vec<Entity> = {
        let mut q = world.query_filtered::<
            Entity,
            Or<(
                With<render::sync::RenderRoot>,
                With<render::sync::HpBar>,
                With<render::sync::BuildingSelRing>,
                With<render::sync::RallyFlag>,
                With<render::ghost::GhostCell>,
                With<render::ghost::DemolishOverlay>,
                With<fx::Arrow>,
                With<MatchScoped>,
            )>,
        >();
        q.iter(world).collect()
    };
    for e in sim.into_iter().chain(vis) {
        world.despawn(e);
    }

    // reset lockstep + per-match client state
    *world.resource_mut::<saladin_protocol::CommandQueue>() = default();
    *world.resource_mut::<saladin_protocol::NextEntityId>() = default();
    *world.resource_mut::<saladin_protocol::Tick>() = default();
    *world.resource_mut::<saladin_protocol::StateHash>() = default();
    *world.resource_mut::<saladin_protocol::SimRng>() = default();
    world.resource_mut::<saladin_protocol::MatchStats>().0.clear();
    world.resource_mut::<ui::pause::Disconnects>().0.clear();
    *world.resource_mut::<ui::pause::PauseScreen>() = default();
    world.resource_mut::<saladin_protocol::GameIndex>().0.clear();
    world.resource_mut::<saladin_protocol::MatchStatuses>().0.clear();
    world.resource_mut::<saladin_protocol::ShotEvents>().0.clear();
    *world.resource_mut::<selection::Selection>() = default();
    *world.resource_mut::<selection::ControlGroups>() = default();
    *world.resource_mut::<input::InputMode>() = default();
    *world.resource_mut::<input::MarchQueue>() = default();
    *world.resource_mut::<PendingSave>() = default();
    *world.resource_mut::<render::readiness::MatchPresentation>() = default();
    *world.resource_mut::<render::sync::RenderMap>() = default();
    world.remove_resource::<render::animal_render::AnimalAssets>();
    *world.resource_mut::<render::animal_render::AnimalVisuals>() = default();
    world.resource_mut::<PropGrid>().0.clear();
    world.remove_resource::<terrain::HeightField>();
    *world.resource_mut::<LocalInput>() = default();
    world.resource_mut::<camera::CameraState>().framed = false;
    let c = WORLD_SIZE as f32 / 2.0;
    world.resource_mut::<camera::CameraState>().snap_center(Vec3::new(c, 0.0, c));

    let (net, local, multiplayer) = build_net(None);
    world.insert_resource(net);
    world.insert_resource(LocalPlayer(local));
    world.insert_resource(Multiplayer(multiplayer));
    world.remove_resource::<PendingMatch>();
    world.remove_resource::<LoadedGame>();
}

fn disconnect_finished_match(world: &mut World) {
    if world.resource::<Multiplayer>().0 {
        let (net, _, _) = build_net(None);
        world.insert_resource(net);
    }
}

struct MatchLifecyclePlugin;

impl Plugin for MatchLifecyclePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnTransition { exited: GameState::Playing, entered: GameState::Menu }, teardown_match)
            .add_systems(Update, check_gameover.run_if(in_state(GameState::Playing)).run_if(ui::pause::match_is_connected))
            .add_systems(OnEnter(GameState::GameOver), (disconnect_finished_match, ui::menu::setup_gameover).chain())
            .add_systems(OnExit(GameState::GameOver), (ui::menu::cleanup_gameover, teardown_match))
            .add_systems(Update, ui::menu::gameover_actions.run_if(in_state(GameState::GameOver)));
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    struct DropTransport(std::sync::Arc<std::sync::atomic::AtomicBool>);

    impl saladin_protocol::Transport for DropTransport {
        fn submit(&mut self, _: u64, _: u64, _: Vec<PlayerCommand>) {}
        fn batch(&mut self, _: u64) -> Option<Vec<(u64, Vec<PlayerCommand>)>> { None }
    }

    impl Drop for DropTransport {
        fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::Release); }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_test_app() -> App {
        let mut app = App::new();
        app.add_plugins(saladin_protocol::SimPlugin)
            .insert_resource(PendingSave(true))
            .insert_resource(LocalPlayer(1))
            .init_resource::<LocalInput>()
            .init_resource::<NextState<GameState>>()
            .init_resource::<ui::hud::Toasts>()
            .init_resource::<ui::pause::PauseScreen>();
        app
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_rejected_save_load_preserves_the_file_and_does_not_found_a_new_match() {
        use std::io::Write;
        let mut app = save_test_app();
        app.insert_resource(MenuConfig { load: true, ..default() })
            .insert_resource(Multiplayer(false))
            .init_resource::<ui::menu::MenuScreen>()
            .init_resource::<ui::menu::MenuError>();
        let path = std::env::temp_dir().join(format!("saladin-damaged-load-{}.bin", std::process::id()));
        let bytes = b"a deliberately invalid saved match";
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path).unwrap().write_all(bytes).unwrap();
        let before = saladin_protocol::save::to_bytes(&saladin_protocol::save::snapshot(app.world_mut()));
        assert!(!prepare_saved_game_from(app.world_mut(), &path));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let after = saladin_protocol::save::to_bytes(&saladin_protocol::save::snapshot(app.world_mut()));
        assert_eq!(after, before, "failed loading must not mutate or replace the simulation");
        assert!(app.world().resource::<ui::menu::MenuError>().0.is_some());
        assert!(!app.world().resource::<MenuConfig>().load);
        assert!(!app.world().contains_resource::<LoadedGame>());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_prepared_save_enters_the_match_with_its_identity_and_results() {
        let mut source = save_test_app();
        source.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.push(PlayerCommand::Join {
            player_id: 1, name: "Salama".into(), faction: Faction::Crusader, match_id: 1,
        });
        saladin_protocol::step(source.world_mut());
        source.world_mut().resource_mut::<saladin_protocol::MatchStats>().0.insert(1,
            saladin_protocol::PlayerStats { trained: 18, lost: 4, gathered: 991 });
        let path = std::env::temp_dir().join(format!("saladin-prepared-load-{}/save.bin", std::process::id()));
        write_save(&path, &saladin_protocol::save::to_bytes(&saladin_protocol::save::snapshot(source.world_mut()))).unwrap();
        let mut loaded = save_test_app();
        loaded.insert_resource(MenuConfig { load: true, ..default() })
            .insert_resource(Multiplayer(false))
            .init_resource::<ui::menu::MenuScreen>()
            .init_resource::<ui::menu::MenuError>();
        assert!(prepare_saved_game_from(loaded.world_mut(), &path));
        setup_world(loaded.world_mut());
        assert!(!loaded.world().contains_resource::<LoadedGame>());
        assert!(!loaded.world().resource::<MenuConfig>().load);
        assert_eq!(loaded.world_mut().query::<&Player>().single(loaded.world()).unwrap().name, "Salama");
        assert_eq!(loaded.world().resource::<saladin_protocol::MatchStats>().0[&1].gathered, 991);
        assert_eq!(saladin_protocol::save::to_bytes(&saladin_protocol::save::snapshot(loaded.world_mut())),
            saladin_protocol::save::to_bytes(&saladin_protocol::save::snapshot(source.world_mut())));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_match_the_renderer_could_not_finish_is_saved_and_explained_once() {
        let mut app = save_test_app();
        app.insert_resource(Multiplayer(false)).insert_resource(State::new(GameState::Playing));
        let folder = std::env::temp_dir().join(format!("saladin-short-memory-{}", std::process::id()));
        let (save, notice) = (folder.join("save.bin"), folder.join("notice.txt"));
        app.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.extend([
            PlayerCommand::Join { player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1 },
            PlayerCommand::Pause { player_id: 1 },
        ]);
        saladin_protocol::step(app.world_mut());
        leave_to(app.world_mut(), &save, &notice);
        assert!(!save.exists(), "a match that has hardly begun does not cost an older save");
        assert!(!read_notice(&notice).unwrap().contains("saved"));

        app.world_mut().resource_mut::<saladin_protocol::Tick>().0 = WORTH_KEEPING * 20;
        leave_to(app.world_mut(), &save, &notice);
        let kept = saladin_protocol::save::from_bytes(&std::fs::read(&save).unwrap()).unwrap();
        let mut loaded = save_test_app();
        saladin_protocol::save::restore(loaded.world_mut(), kept);
        let info = loaded.world_mut().query::<&MatchInfo>().single(loaded.world()).unwrap();
        assert_eq!(info.status, saladin_sim::MatchStatus::Active);
        assert!(read_notice(&notice).unwrap().contains("Your match was saved."));
        assert_eq!(read_notice(&notice), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn failed_save_keeps_the_match_in_memory_and_reports_the_error() {
        let mut app = save_test_app();
        let path = std::env::temp_dir().join(format!("saladin-save-refusal-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        save_pending_to(app.world_mut(), &path);
        assert!(matches!(app.world().resource::<NextState<GameState>>(), NextState::Unchanged));
        assert!(!app.world().resource::<ui::hud::Toasts>().0.is_empty());
        assert!(!app.world().resource::<PendingSave>().0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn saving_waits_until_the_resume_command_has_reached_the_simulation() {
        let mut app = save_test_app();
        let path = std::env::temp_dir().join(format!("saladin-save-resume-{}/save.bin", std::process::id()));
        app.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.extend([
            PlayerCommand::Join { player_id: 1, name: "Salama".into(), faction: Faction::Ayyubid, match_id: 1 },
            PlayerCommand::Pause { player_id: 1 },
        ]);
        saladin_protocol::step(app.world_mut());
        let info = app.world_mut().query_filtered::<Entity, With<MatchInfo>>().single(app.world()).unwrap();
        save_pending_to(app.world_mut(), &path);
        assert!(app.world().resource::<PendingSave>().0, "save must wait for the lockstep resume");
        assert!(!path.exists(), "a paused snapshot would resume into an unresponsive settlement");
        app.world_mut().resource_mut::<saladin_protocol::CommandQueue>().0.push(PlayerCommand::Resume { player_id: 1 });
        saladin_protocol::step(app.world_mut());
        assert_eq!(app.world().get::<MatchInfo>(info).unwrap().status, saladin_sim::MatchStatus::Active);
        save_pending_to(app.world_mut(), &path);
        assert!(!app.world().resource::<PendingSave>().0);
        let saved = saladin_protocol::save::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
        let mut restored = save_test_app();
        saladin_protocol::save::restore(restored.world_mut(), saved);
        let statuses: Vec<_> = restored.world_mut().query::<&MatchInfo>().iter(restored.world()).map(|m| m.status).collect();
        assert_eq!(statuses, vec![saladin_sim::MatchStatus::Active]);
        assert!(matches!(app.world().resource::<NextState<GameState>>(), NextState::Pending(GameState::Menu)));
    }

    #[test]
    fn match_results_keep_the_world_and_scores_until_returning_to_menu() {
        for (won, multiplayer) in [(true, false), (false, false), (true, true), (false, true)] {
            let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin, saladin_protocol::SimPlugin))
                .add_message::<ui::press::Clicked>()
                .init_state::<GameState>()
                .insert_resource(LocalPlayer(1))
                .insert_resource(Multiplayer(multiplayer))
                .insert_resource(Net { driver: LockstepDriver::new(1, 2),
                    transport: std::sync::Mutex::new(Box::new(DropTransport(dropped.clone()))) })
                .insert_resource(UiFont(default()))
                .init_resource::<LocalInput>()
                .init_resource::<ui::pause::PauseScreen>()
                .init_resource::<ui::pause::Disconnects>()
                .init_resource::<ui::pause::MatchFailure>()
                .init_resource::<render::readiness::MatchPresentation>()
                .init_resource::<selection::Selection>()
                .init_resource::<selection::ControlGroups>()
                .init_resource::<input::InputMode>()
                .init_resource::<input::MarchQueue>()
                .init_resource::<PendingSave>()
                .init_resource::<render::sync::RenderMap>()
                .init_resource::<render::animal_render::AnimalVisuals>()
                .init_resource::<PropGrid>()
                .init_resource::<camera::CameraState>()
                .add_plugins(MatchLifecyclePlugin);
            app.update();
            app.world_mut().resource_mut::<NextState<GameState>>().set(GameState::Playing);
            app.update();
            for (id, name, defeated) in [(1, "Salama", !won), (2, "Opponent", won)] {
                app.world_mut().spawn((GameId(id), Player {
                    player_id: id, name: name.into(), faction: saladin_sim::Faction::Ayyubid,
                    stock: default(), color: 0, online: true, keep: 0, defeated, slot: (id - 1) as u8,
                    tech_mask: 0, hunger: 0, food_credit: saladin_sim::Fx::ZERO,
                }));
            }
            let terrain = app.world_mut().spawn(MatchScoped).id();
            app.world_mut().resource_mut::<saladin_protocol::MatchStats>().0.insert(1,
                saladin_protocol::PlayerStats { trained: 37, lost: 11, gathered: 9000123 });
            app.world_mut().resource_mut::<saladin_protocol::Tick>().0 = 2380;
            app.update();
            app.update();
            assert_eq!(*app.world().resource::<State<GameState>>().get(), GameState::GameOver);
            assert!(app.world().get_entity(terrain).is_ok());
            assert_eq!(dropped.load(std::sync::atomic::Ordering::Acquire), multiplayer,
                "a finished multiplayer client must release the room while preserving the results");
            assert_eq!(app.world().resource::<saladin_protocol::MatchStats>().0[&1].gathered, 9000123);
            let labels: Vec<_> = app.world_mut().query::<&Text>().iter(app.world()).map(|t| t.0.clone()).collect();
            for expected in [if won { "Victory" } else { "Defeat" }, "37", "11", "9000123", "Time in the field / 1:59"] {
                assert!(labels.iter().any(|t| t == expected), "missing {expected}: {labels:?}");
            }
            app.world_mut().resource_mut::<NextState<GameState>>().set(GameState::Menu);
            app.update();
            assert!(app.world().get_entity(terrain).is_err());
            assert!(dropped.load(std::sync::atomic::Ordering::Acquire));
            assert!(!app.world().resource::<Multiplayer>().0);
            assert_eq!(app.world().resource::<LocalPlayer>().0, 1);
            assert_eq!(app.world().resource::<Net>().driver.tick, 0);
            assert!(app.world().resource::<saladin_protocol::MatchStats>().0.is_empty());
            assert_eq!(app.world().resource::<saladin_protocol::Tick>().0, 0);
            assert_eq!(app.world_mut().query::<&Player>().iter(app.world()).count(), 0);
        }
    }
}
