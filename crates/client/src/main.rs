//! The game as a player sees it. Draws the simulation and turns his hand into
//! commands; it never writes the simulation itself.

use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use saladin_bridge::{Act, BridgePlugin, FrameSet, Screen, Shell};

mod audio;
mod camera;
mod config;
mod control;
mod dev;
mod devctl_client;
mod environment;
mod game;
mod inspector;
mod over_field;
mod perf;
mod render;
mod terrain;
mod title_scene;

/// Where the art lies: beside the program, under the working directory, or in
/// the source tree.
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
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("assets"));
        }
        candidates.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
        let holds_art = |p: &&std::path::PathBuf| p.join("models").is_dir() || p.join("ground").is_dir();
        candidates.iter().find(holds_art).cloned().unwrap_or_else(|| "assets".into())
    })
}

fn copy_text(
    mut asked: MessageReader<saladin_interface::state::CopyText>,
    mut clipboard: ResMut<bevy::clipboard::Clipboard>,
) {
    for text in asked.read() {
        if let Err(problem) = clipboard.set_text(text.0.clone()) {
            warn!("nothing was copied: {problem:?}");
        }
    }
}

fn main() {
    std::sync::LazyLock::force(&render::readiness::BEGAN);
    title_scene::read_ahead();
    let args: Vec<String> = std::env::args().collect();
    let connect = args.iter().position(|a| a == "connect").and_then(|i| args.get(i + 1)).cloned();
    let settings = config::load();
    let mut app = App::new();
    // Known before the log begins, for it is one of the things that can be off.
    app.insert_resource(settings);
    app.add_plugins(audio::output(dev::windowing(
        DefaultPlugins
            .set(bevy::log::LogPlugin { custom_layer: inspector::trail::listen, ..default() })
            .set(AssetPlugin { file_path: asset_root().to_string_lossy().into_owned(), ..default() })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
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
                    focused: !dev::scripted(dev::is_set),
                    ..default()
                }),
                ..default()
            }),
    )))
    .add_plugins(FrameTimeDiagnosticsPlugin::default())
    .insert_resource(bevy::pbr::DefaultOpaqueRendererMethod::deferred())
    .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)))
    .add_plugins((BridgePlugin, saladin_protocol::SimPlugin))
    .insert_resource(config::load_preferences())
    .add_plugins(saladin_interface::InterfacePlugin)
    .add_systems(Update, (config::keep_preferences, copy_text))
    .add_plugins(render::SaladinRenderPlugins)
    .add_plugins((title_scene::TitleScenePlugin, game::GamePlugin, control::ControlPlugin))
    .init_resource::<camera::CameraState>()
    .init_resource::<camera::DragPan>()
    .init_resource::<environment::ShoreList>()
    .init_resource::<render::sync::SyncMemory>()
    .init_resource::<perf::PerfVisible>()
    .add_systems(Startup, perf::setup_perf)
    .add_systems(
        Update,
        (
            (camera::pan_camera, camera::zoom_camera, camera::rotate_camera, camera::drag_pan)
                .chain()
                .in_set(FrameSet::Control),
            (camera::frame_keep, camera::smooth_camera, camera::publish_view, over_field::hang).chain().in_set(FrameSet::Publish),
            render::sync::describe
                .in_set(render::actors::ActorSystems::Describe)
                .run_if(render::actors::showcase::off)
                .run_if(resource_exists::<saladin_protocol::Map>)
                .run_if(resource_exists::<terrain::HeightField>),
            render::sync::foresee.run_if(render::actors::showcase::off),
            perf::update_perf,
        )
            .run_if(in_state(Screen::Playing)),
    );
    camera::spawn_camera(app.world_mut());
    audio::register(&mut app);
    devctl_client::register(&mut app);
    app.add_plugins(inspector::InspectorPlugin);
    dev::setup(&mut app);
    if let Some(address) = connect {
        let intent = saladin_protocol::JoinIntent::Direct;
        app.world_mut().write_message(Act::Shell(Shell::Join { address, intent }));
    }
    app.run();
}
