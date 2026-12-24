//! Switches for scripts and screenshots, all read from the environment. With
//! none set this does nothing.

use std::time::Duration;

use bevy::app::{PluginGroupBuilder, ScheduleRunnerPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::winit::WinitPlugin;
use saladin_bridge::{Act, Settings, Shell};
use saladin_protocol::{Control, MatchSetup, SeatSetup};
use saladin_sim::{Difficulty, Faction, MapSpec, Persona, Rules, Theatre};

use crate::camera::GameCamera;

/// A pointer held at a share of the view.
#[derive(Resource)]
pub struct PreviewCursor(pub Vec2);

/// The picture drawn into when there is no window to look at.
#[derive(Resource)]
pub struct CaptureTarget(pub Handle<Image>);

const CAPTURE_SIZE: UVec2 = UVec2::new(1920, 1080);

fn read<T: std::str::FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok()?.trim().parse().ok()
}

fn pair<T: std::str::FromStr>(name: &str, between: char) -> Option<(T, T)> {
    let value = std::env::var(name).ok()?;
    let (a, b) = value.split_once(between)?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

pub fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

/// Whether a script started this run rather than a player.
pub fn scripted(set: impl Fn(&str) -> bool) -> bool {
    ["SALADIN_CAPTURE", "SALADIN_AUTO", "SALADIN_DEVCTL"].into_iter().any(set)
}

/// Whether the picture is drawn aside with no window on the screen. A script
/// that has to have a real window sets SALADIN_NATIVE=1.
fn unseen() -> bool {
    scripted(is_set) && std::env::var("SALADIN_NATIVE").as_deref() != Ok("1")
}

/// Runs an unseen game without the window system: Wayland has no hidden
/// windows, so one that was opened would be shown and take the keyboard.
pub fn windowing(plugins: PluginGroupBuilder) -> PluginGroupBuilder {
    if !unseen() {
        return plugins;
    }
    let frame = Duration::from_secs_f64(if is_set("SALADIN_UNCAPPED") { 0.0 } else { 1.0 / 60.0 });
    plugins.disable::<WinitPlugin>().add(ScheduleRunnerPlugin::run_loop(frame))
}

/// One player against one bot.
pub fn skirmish(seed: u64, theatre: Theatre, faction: Faction) -> MatchSetup {
    let other = match faction {
        Faction::Ayyubid => Faction::Crusader,
        Faction::Crusader => Faction::Ayyubid,
    };
    let seat = |player: u64, name: &str, faction, control| SeatSetup {
        player,
        name: name.into(),
        faction,
        team: player as u8 - 1,
        control,
    };
    let bot = Control::Bot { difficulty: Difficulty::default(), persona: Persona::default() };
    MatchSetup {
        map: MapSpec { seed, theatre, players: 2 },
        rules: Rules::ALL,
        seats: vec![seat(1, "Salama", faction, Control::Human), seat(2, "Steward", other, bot)],
    }
}

pub fn from_env() -> MatchSetup {
    let theatre = read("SALADIN_THEATRE").and_then(Theatre::from_u8).unwrap_or_default();
    let faction = read("SALADIN_FACTION").and_then(Faction::from_u8).unwrap_or(Faction::Ayyubid);
    let mut setup = skirmish(read("SALADIN_SEED").unwrap_or(1), theatre, faction);
    if is_set("SALADIN_OPEN") {
        setup.rules = setup.rules.without(Rules::FOG);
    }
    setup
}

pub fn setup(app: &mut App) {
    let world = app.world_mut();
    if unseen() {
        let (w, h) = pair::<u32>("SALADIN_CAPTURE_SIZE", 'x').unwrap_or(CAPTURE_SIZE.into());
        let size = UVec2::new(w.clamp(640, 7680), h.clamp(480, 7680));
        let mut image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let handle = world.resource_mut::<Assets<Image>>().add(image);
        let mut cameras = world.query_filtered::<Entity, With<GameCamera>>();
        let cameras: Vec<Entity> = cameras.iter(world).collect();
        for camera in cameras {
            world.entity_mut(camera).insert(bevy::camera::RenderTarget::Image(handle.clone().into()));
        }
        world.insert_resource(CaptureTarget(handle));
        let mut windows = world.query::<&mut Window>();
        windows.iter_mut(world).for_each(|mut window| window.resolution.set_physical_resolution(size.x, size.y));
        world.resource_mut::<Settings>().edge_scroll = false;
    }
    if std::env::var_os("SALADIN_UNCAPPED").is_some() {
        let mut windows = world.query::<&mut Window>();
        windows.iter_mut(world).for_each(|mut window| window.present_mode = bevy::window::PresentMode::AutoNoVsync);
    }
    if let Some((x, y)) = pair::<f32>("SALADIN_CURSOR", ',') {
        world.insert_resource(PreviewCursor(Vec2::new(x, y)));
    }
    if std::env::var_os("SALADIN_AUTO").is_some() {
        world.write_message(Act::Shell(Shell::Skirmish(from_env())));
    }
}
