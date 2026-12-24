//! Every screen and state of the interface, from rows of the sim set by hand,
//! drawn without a window and written as pictures.
//!
//!   cargo run -p saladin-interface --example gallery -- <out dir>
//!       [--only name,name] [--size 1280x720,1920x1080] [--back <dir>] [--list] [--cost]
//!
//! `--cost` prints what a frame of it takes instead of drawing pictures.
//! `--back` holds pictures as PNG: `battle`, `town` and `title` of the world, to
//! lie behind the panels, and `land` from above, for the small map.

mod cost;
mod mock;
mod scenes;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::AssetPlugin;
use bevy::camera::RenderTarget;
use bevy::ecs::system::RunSystemOnce;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::render_resource::{PipelineCache, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{ExitCondition, WindowPlugin};
use bevy::winit::WinitPlugin;
use saladin_bridge::{BridgePlugin, LandPicture, Screen, Selection};
use saladin_interface::InterfacePlugin;
use saladin_interface::facts::tell::Tidings;
use saladin_interface::ground::{Ground, Survey};
use saladin_protocol::SimPlugin;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Component)]
struct Backdrop;

#[derive(Resource, Default)]
struct Taken(u32);

struct Asked {
    out: PathBuf,
    only: Vec<String>,
    sizes: Vec<UVec2>,
    back: Option<PathBuf>,
    cost: bool,
}

fn asked() -> Asked {
    let mut a = Asked { out: "gallery".into(), only: Vec::new(), sizes: vec![UVec2::new(1920, 1080)], back: None, cost: false };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{arg} needs a value"));
        match arg.as_str() {
            "--only" => a.only = value().split(',').map(Into::into).collect(),
            "--back" => a.back = Some(value().into()),
            "--size" => {
                a.sizes = value()
                    .split(',')
                    .map(|s| {
                        let (w, h) = s.split_once('x').expect("a size is written 1920x1080");
                        UVec2::new(w.parse().expect("a width"), h.parse().expect("a height"))
                    })
                    .collect();
            }
            "--cost" => a.cost = true,
            "--list" => {
                for s in scenes::ALL {
                    println!("{}", s.name);
                }
                std::process::exit(0);
            }
            other => a.out = other.into(),
        }
    }
    a
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .build()
            .disable::<WinitPlugin>()
            .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
            .set(AssetPlugin { file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").into(), ..default() }),
    )
    .add_plugins(ScheduleRunnerPlugin::default())
    .add_plugins((SimPlugin, BridgePlugin, InterfacePlugin))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(50)))
    .init_resource::<Taken>();
    app.finish();
    app.cleanup();
    app
}

/// A new target of this size, with the camera on it.
fn canvas(world: &mut World, size: UVec2) -> Handle<Image> {
    let mut image = saladin_interface::raster::blank(size.x, size.y);
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    let target = world.resource_mut::<Assets<Image>>().add(image);
    let old: Vec<Entity> = world.query_filtered::<Entity, With<Camera>>().iter(world).collect();
    for e in old {
        world.entity_mut(e).despawn();
    }
    world.spawn((
        Camera2d,
        Camera { clear_color: Color::srgb(0.36, 0.33, 0.24).into(), ..default() },
        RenderTarget::Image(target.clone().into()),
        IsDefaultUiCamera,
        Msaa::Off,
    ));
    target
}

fn picture(path: &std::path::Path) -> Image {
    let bytes = std::fs::read(path).expect("the picture was there");
    Image::from_buffer(
        &bytes,
        bevy::image::ImageType::Extension("png"),
        bevy::image::CompressedImageFormats::NONE,
        true,
        bevy::image::ImageSampler::linear(),
        bevy::asset::RenderAssetUsages::default(),
    )
    .expect("a picture")
}

fn backdrop(world: &mut World, dir: Option<&PathBuf>, name: &str, size: UVec2) {
    let old: Vec<Entity> = world.query_filtered::<Entity, With<Backdrop>>().iter(world).collect();
    for e in old {
        world.entity_mut(e).despawn();
    }
    let Some(path) = dir.map(|d| d.join(format!("{name}.png"))).filter(|p| p.exists()) else { return };
    let image = picture(&path);
    let (w, h) = (image.width() as f32, image.height() as f32);
    let scale = (size.x as f32 / w).max(size.y as f32 / h);
    let picture = world.resource_mut::<Assets<Image>>().add(image);
    world.spawn((Backdrop, Sprite::from_image(picture), Transform::from_scale(Vec3::splat(scale))));
}

fn compiling(app: &App) -> bool {
    app.get_sub_app(RenderApp).is_some_and(|r| r.world().resource::<PipelineCache>().waiting_pipelines().next().is_some())
}

fn behind(world: &World) -> &'static str {
    let selected = world.resource::<Selection>();
    let fighting = !selected.companies.is_empty() || world.resource::<Tidings>().hanging.len() > 2;
    match world.resource::<State<Screen>>().get() {
        Screen::Playing if fighting => "battle",
        Screen::Playing => "town",
        _ => "title",
    }
}

fn main() {
    let a = asked();
    std::fs::create_dir_all(&a.out).expect("a place for the pictures");
    let mut app = app();
    if let Some(path) = a.back.as_ref().map(|d| d.join("land.png")).filter(|p| p.exists()) {
        let land = app.world_mut().resource_mut::<Assets<Image>>().add(picture(&path));
        app.world_mut().insert_resource(LandPicture(Some(land)));
    }
    if a.cost {
        canvas(app.world_mut(), a.sizes[0]);
        return cost::tell(&mut app);
    }
    for size in &a.sizes {
        let target = canvas(app.world_mut(), *size);
        for scene in scenes::ALL.iter().filter(|s| a.only.is_empty() || a.only.iter().any(|n| s.name.starts_with(n.as_str()))) {
            scenes::clear(app.world_mut());
            app.update();
            (scene.set)(app.world_mut());
            for _ in 0..8 {
                app.update();
            }
            // Maps are painted off the frame.
            while app.world().resource::<Survey>().busy || app.world().resource::<Ground>().waiting() {
                app.update();
            }
            (scene.then)(app.world_mut());
            let behind = behind(app.world());
            backdrop(app.world_mut(), a.back.as_ref(), behind, *size);
            // The title comes up line by line.
            let least = Duration::from_millis(if scene.name.starts_with("title") { 2200 } else { 0 });
            let since = Instant::now();
            let mut frames = 0;
            while frames < 30 || since.elapsed() < least || compiling(&app) {
                app.update();
                frames += 1;
            }
            let path = a.out.join(format!("{}_{}x{}.png", scene.name, size.x, size.y));
            let before = app.world().resource::<Taken>().0;
            app.world_mut()
                .spawn(Screenshot::image(target.clone()))
                .observe(save_to_disk(path.clone()))
                .observe(|_: On<ScreenshotCaptured>, mut n: ResMut<Taken>| n.0 += 1);
            while app.world().resource::<Taken>().0 == before {
                app.update();
            }
            app.world_mut().run_system_once(report).expect("nothing to go wrong");
            println!("{}", path.display());
        }
    }
}

/// Name whatever hangs over the edge of the screen or of its panel.
fn report(
    nodes: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility, Option<&Text>)>,
    canvas: Res<saladin_interface::layout::Canvas>,
) {
    let edge = canvas.size * canvas.scale;
    for (n, at, seen, text) in &nodes {
        let half = n.size() / 2.;
        let (lo, hi) = (at.translation - half, at.translation + half);
        let out = lo.x < -1. || lo.y < -1. || hi.x > edge.x + 1. || hi.y > edge.y + 1.;
        if seen.get() && out && let Some(t) = text {
            println!("  past the edge: {:?} at {lo:?}", t.0);
        }
    }
}
