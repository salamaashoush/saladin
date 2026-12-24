//! Lays the ground of a match away from the main thread, then opens it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use saladin_bridge::{LandPicture, Loading, LocalPlayer, Notice, Screen};
use saladin_protocol::net_msg::Msg;
use saladin_protocol::save::Loaded;
use saladin_protocol::{LockstepDriver, Map, MatchSetup, MemTransport, PlayerCommand, Replay, TcpTransport, local_relay};
use saladin_sim::{GameMap, MapSpec};

use super::session::{Line, Session};
use crate::environment;
use crate::render::core::{chart::chart, sim_source, world_file};
use crate::render::{flora, ground, water};
use crate::terrain::HeightField;

/// Ticks between an order and its effect: alone, and at first over a network,
/// where the delay then follows the connection.
const DELAY_ALONE: u64 = 1;
const DELAY_WIRE: u64 = 3;

/// How the match begins once its ground is laid.
pub enum Opening {
    Skirmish(MatchSetup),
    Networked(MatchSetup, TcpTransport),
    Restored(Loaded),
}

impl Opening {
    fn spec(&self) -> MapSpec {
        match self {
            Self::Skirmish(setup) | Self::Networked(setup, _) => setup.map,
            Self::Restored(loaded) => loaded.map(),
        }
    }
}

struct Laid {
    map: Arc<GameMap>,
    field: HeightField,
    picture: Image,
}

#[derive(Resource)]
pub struct Laying {
    /// Behind a lock for the network line, which is not `Sync`.
    opening: std::sync::Mutex<Option<Opening>>,
    task: Task<Laid>,
    done: Arc<AtomicU8>,
}

const STEPS: [&str; 3] = ["Raising the land", "Reading the ground", "Planting and pouring"];

pub fn begin(world: &mut World, opening: Opening) {
    let spec = opening.spec();
    let done = Arc::new(AtomicU8::new(0));
    let count = done.clone();
    let task = AsyncComputeTaskPool::get().spawn(async move {
        let map = Arc::new(GameMap::generate(spec));
        count.store(1, Ordering::Release);
        let fields = world_file::from_env(map.digest()).unwrap_or_else(|| sim_source::read_world(&map));
        let field = HeightField::new(Arc::new(fields));
        let picture = picture(&field);
        count.store(2, Ordering::Release);
        Laid { map, field, picture }
    });
    world.insert_resource(Laying { opening: std::sync::Mutex::new(Some(opening)), task, done });
    world.insert_resource(Loading { share: 0.0, doing: STEPS[0] });
    world.resource_mut::<NextState<Screen>>().set(Screen::Loading);
}

fn picture(field: &HeightField) -> Image {
    const SIDE: u32 = 512;
    Image::new(
        Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
        TextureDimension::D2,
        chart(field.fields(), SIDE as usize),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Waits for the ground and starts the match on it.
pub fn settle(world: &mut World) {
    let Some(mut laying) = world.get_resource_mut::<Laying>() else { return };
    let step = laying.done.load(Ordering::Acquire);
    let laid = block_on(poll_once(&mut laying.task));
    let doing = STEPS[usize::from(step).min(STEPS.len() - 1)];
    world.resource_mut::<Loading>().set_if_neq(Loading { share: f32::from(step) * 0.35, doing });
    let Some(Laid { map, field, picture }) = laid else { return };
    let laying = world.remove_resource::<Laying>().expect("found above");
    let opening = laying.opening.into_inner().expect("nobody else holds it").expect("used once");
    match open(world, map.clone(), opening) {
        Ok(session) => world.insert_resource(session),
        Err(words) => {
            world.write_message(Notice::Said(words));
            world.resource_mut::<NextState<Screen>>().set(Screen::Menu);
            return;
        }
    };
    dress(world, &map, field);
    let picture = world.resource_mut::<Assets<Image>>().add(picture);
    world.insert_resource(LandPicture(Some(picture)));
    world.resource_mut::<Loading>().share = 0.9;
    world.resource_mut::<NextState<Screen>>().set(Screen::Playing);
}

fn open(world: &mut World, map: Arc<GameMap>, opening: Opening) -> Result<Session, String> {
    let spec = map.spec();
    let digest = map.digest();
    let team = |setup: &MatchSetup, you: u64| setup.seats.iter().find(|seat| seat.player == you).map_or(0, |s| s.team);
    match opening {
        Opening::Skirmish(setup) => {
            let you = setup
                .seats
                .iter()
                .find(|seat| seat.control == saladin_protocol::Control::Human)
                .map_or(0, |seat| seat.player);
            world.insert_resource(LocalPlayer { id: you, team: team(&setup, you) });
            world.insert_resource(Map(map));
            // A watcher has no seat but still keeps the clock.
            let clock = if you == 0 { setup.seats[0].player } else { you };
            let line = MemTransport::new(local_relay(&[clock], Some(PlayerCommand::Begin(setup))), clock);
            let mut driver = LockstepDriver::new(clock, DELAY_ALONE);
            driver.record(Replay::new(spec));
            Ok(Session::new(driver, Line::Alone(line)))
        }
        Opening::Networked(setup, mut line) => {
            let you = line.lobby().you;
            world.insert_resource(LocalPlayer { id: you, team: team(&setup, you) });
            world.insert_resource(Map(map));
            line.tell(&Msg::MapReady { digest });
            let mut driver = LockstepDriver::new(you, DELAY_WIRE);
            driver.adaptive = true;
            driver.record(Replay::new(spec));
            Ok(Session::new(driver, Line::Wire(line)))
        }
        Opening::Restored(loaded) => {
            loaded.restore(world, map).map_err(|error| error.to_string())?;
            let mut realms = world.query::<(&saladin_protocol::GameId, &saladin_protocol::Realm)>();
            let human = realms
                .iter(world)
                .filter(|(_, realm)| realm.control == saladin_protocol::Control::Human)
                .map(|(id, realm)| LocalPlayer { id: id.0, team: realm.team })
                .min_by_key(|local| local.id);
            let local = human.ok_or("Nobody was playing in the saved game")?;
            world.insert_resource(local);
            let line = MemTransport::new(local_relay(&[local.id], None), local.id);
            Ok(Session::new(LockstepDriver::new(local.id, DELAY_ALONE), Line::Alone(line)))
        }
    }
}

type Palette<'w, 's> = (
    Commands<'w, 's>,
    ResMut<'w, Assets<Mesh>>,
    ResMut<'w, Assets<StandardMaterial>>,
    ResMut<'w, Assets<ground::material::GroundMaterial>>,
    ResMut<'w, Assets<water::WaterMaterial>>,
    ResMut<'w, Assets<flora::grass::GrassMaterial>>,
    ResMut<'w, Assets<flora::plants::PlantMaterial>>,
);

fn dress(world: &mut World, map: &GameMap, field: HeightField) {
    let mut state: SystemState<Palette> = SystemState::new(world);
    let (mut commands, mut meshes, mut plain, mut grounds, mut waters, mut grasses, mut plants) =
        state.get_mut(world).expect("the renderer's assets are all registered");
    ground::spawn(&mut commands, &mut meshes, &mut grounds, &mut plain, &field);
    water::spawn(&mut commands, &mut meshes, &mut waters, &field);
    flora::grass::spawn(&mut commands, &mut meshes, &mut grasses, field.fields());
    let taken: std::collections::HashSet<saladin_sim::Tile> =
        map.nodes().iter().map(|node| saladin_sim::Tile::under(node.pos)).collect();
    let growth = flora::plants::spawn(&mut commands, &mut meshes, &mut plants, &field, |x, z| {
        taken.contains(&saladin_sim::Tile::new(x, z))
    });
    let stone = plain.add(StandardMaterial { perceptual_roughness: 0.95, ..default() });
    flora::ruins::spawn(&mut commands, &mut meshes, stone, &field);
    let shore = environment::shoreline(&field);
    let home = map.seats().first().map_or(Vec2::ZERO, |seat| sim_source::flat(seat.keep.centre()));
    commands.insert_resource(environment::Flock::over(&shore, home));
    commands.insert_resource(environment::ShoreList(shore));
    commands.insert_resource(growth);
    commands.insert_resource(field);
    state.apply(world);
}
