//! A settlement in the evening, behind the title: the game's own land drawn
//! by the game's own renderer.

use bevy::prelude::*;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use saladin_bridge::{MatchScoped, Screen};
use saladin_sim::{GameMap, MapSpec, Theatre};

use crate::camera::{CameraState, GameCamera};
use crate::render::actors::ActorSystems;
use crate::render::actors::scene::*;
use crate::render::core::sim_source;
use crate::render::flora::{grass, plants};
use crate::render::ground::{self, material::GroundMaterial};
use crate::render::readiness::MatchPresentation;
use crate::render::sky::light_rig::LightKey;
use crate::render::sky::weather::{Held, Sky};
use crate::render::water::{self, WaterMaterial};
use crate::terrain::{HeightField, height_at};

const LAND: MapSpec = MapSpec { seed: 11, theatre: Theatre::Outremer, players: 2 };
/// The line of the wall from the tile the Keep is centred on: west, east, north
/// and south. The gate stands in the south.
const LINE: [i32; 4] = [-12, 11, -13, 11];
/// The Keep's door, and how far down the road people come.
const ROAD: [f32; 2] = [4.6, 24.0];
/// No wild tree stands this near the wall.
const CLEAR: f32 = 4.0;
const TEAM: u32 = 0x58714A;

/// What the camera sees from, looking at the town.
const EYE: Vec3 = Vec3::new(21.0, 19.0, 28.0);
/// Tiles the town stands to the right of the middle, for a picture as wide as
/// it is high.
const ASIDE: f32 = 6.4;
/// The scene as it is first shown. `scripts/art/title_still.py` takes it.
const STILL: &[u8] = include_bytes!("title_still.jpg");
/// Seconds in which the still gives way to the living scene.
const FADE: f32 = 0.9;
/// Env: the scene holds its first moment with nothing in front of it, so that
/// the still can be taken.
const SIT: &str = "SALADIN_TITLE_STILL";

type Reading = JoinHandle<HeightField>;

/// Work begun before there was a program to give it to.
static AHEAD: Mutex<Option<Reading>> = Mutex::new(None);

/// The land behind the title. It is read once and kept for the next visit.
#[derive(Resource, Default)]
struct TitleLand {
    reading: Option<Reading>,
    field: Option<HeightField>,
}

/// Seconds the living scene has been on the screen.
#[derive(Resource, Default)]
struct Lived(f32);

/// The still, in front of the scene and behind the interface, and its size.
#[derive(Component)]
struct Veil(Vec2);

fn read() -> Reading {
    std::thread::spawn(|| HeightField::new(Arc::new(sim_source::read_world(&GameMap::generate(LAND)))))
}

/// Begins on the land at once. Opening the window and the graphics device takes
/// long enough for most of it.
pub fn read_ahead() {
    if let Ok(mut ahead) = AHEAD.lock() {
        *ahead = Some(read());
    }
}

pub struct TitleScenePlugin;

impl Plugin for TitleScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TitleLand>()
            .init_resource::<Lived>()
            .add_systems(OnEnter(Screen::Menu), (open, veil))
            .add_systems(
                Update,
                (
                    raise.run_if(not(resource_exists::<HeightField>)),
                    (live, describe, compose, unveil).chain().in_set(ActorSystems::Describe),
                )
                    .run_if(in_state(Screen::Menu)),
            )
            .add_systems(OnExit(Screen::Menu), close);
    }
}

fn open(mut land: ResMut<TitleLand>, mut held: ResMut<Held>, mut lived: ResMut<Lived>) {
    held.0 = Some((LightKey::Golden, Sky::Fair));
    lived.0 = 0.0;
    if land.field.is_none() && land.reading.is_none() {
        let ahead = AHEAD.lock().ok().and_then(|mut ahead| ahead.take());
        land.reading = Some(ahead.unwrap_or_else(read));
    }
}

fn still() -> Option<Image> {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(STILL), options);
    let pixels = decoder.decode().inspect_err(|problem| warn!("the still of the title is damaged: {problem}")).ok()?;
    let (width, height) = decoder.dimensions()?;
    let size = Extent3d { width: width as u32, height: height as u32, depth_or_array_layers: 1 };
    Some(Image::new(size, TextureDimension::D2, pixels, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD))
}

fn veil(mut commands: Commands, images: Option<ResMut<Assets<Image>>>) {
    if crate::dev::is_set(SIT) {
        return;
    }
    let (Some(mut images), Some(still)) = (images, still()) else { return };
    commands.spawn((
        Veil(still.size_f32()),
        ImageNode::new(images.add(still)),
        Node { position_type: PositionType::Absolute, ..default() },
        GlobalZIndex(-1),
        bevy::picking::Pickable::IGNORE,
    ));
}

/// Where the still lies on a screen: over all of it, with the town where the
/// camera will show it.
fn hang(screen: Vec2, still: Vec2) -> Rect {
    let size = still * (screen / still).max_element();
    let town = 0.5 + 0.5 * ASIDE / (EYE.length() * (crate::camera::CAMERA_FOV * 0.5).tan());
    Rect::from_corners(Vec2::ZERO, size).translate((screen - size) * Vec2::new(town.min(1.0), 0.5))
}

fn live(time: Res<Time>, shown: Option<Res<MatchPresentation>>, mut lived: ResMut<Lived>) {
    if shown.is_none_or(|shown| shown.ready) && !crate::dev::is_set(SIT) {
        lived.0 += time.delta_secs();
    }
}

fn unveil(
    mut commands: Commands,
    lived: Res<Lived>,
    windows: Query<&Window>,
    mut veils: Query<(Entity, &Veil, &mut ImageNode, &mut Node)>,
    scale: Option<Res<UiScale>>,
    mut others: Query<&mut Visibility, (With<Node>, Without<ChildOf>, Without<Veil>)>,
) {
    if crate::dev::is_set(SIT) {
        for mut visibility in &mut others {
            *visibility = Visibility::Hidden;
        }
    }
    for (entity, veil, mut image, mut node) in &mut veils {
        if lived.0 >= FADE {
            commands.entity(entity).despawn();
            continue;
        }
        let left = 1.0 - lived.0 / FADE;
        image.color = Color::WHITE.with_alpha(left * left * (3.0 - 2.0 * left));
        let Ok(window) = windows.single() else { continue };
        let screen = Vec2::new(window.width(), window.height()) / scale.as_ref().map_or(1.0, |scale| scale.0);
        let at = hang(screen, veil.0);
        (node.left, node.top) = (px(at.min.x), px(at.min.y));
        (node.width, node.height) = (px(at.width()), px(at.height()));
    }
}

/// Middle of the town, on the ground.
fn seat(field: &HeightField) -> Vec3 {
    let at = field.fields().seats.first().copied().unwrap_or(Vec2::splat(192.0));
    Vec3::new(at.x, height_at(field, at.x, at.y), at.y)
}

fn standing(field: &HeightField, seat: Vec3, x: f32, z: f32) -> Vec3 {
    Vec3::new(seat.x + x, height_at(field, seat.x + x, seat.z + z), seat.z + z)
}

type Models<'w> = (
    ResMut<'w, Assets<GroundMaterial>>,
    ResMut<'w, Assets<WaterMaterial>>,
    ResMut<'w, Assets<grass::GrassMaterial>>,
    ResMut<'w, Assets<plants::PlantMaterial>>,
);

fn raise(
    mut commands: Commands,
    mut land: ResMut<TitleLand>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    (mut grounds, mut waters, mut grasses, mut foliage): Models,
) {
    if let Some(reading) = land.reading.take_if(|reading| reading.is_finished()) {
        land.field = Some(reading.join().expect("the land behind the title is always the same"));
    }
    let Some(field) = land.field.clone() else { return };
    let seat = seat(&field);
    ground::spawn(&mut commands, &mut meshes, &mut grounds, &mut plain, &field);
    water::spawn(&mut commands, &mut meshes, &mut waters, &field);
    grass::spawn(&mut commands, &mut meshes, &mut grasses, field.fields());
    plants::spawn(&mut commands, &mut meshes, &mut foliage, &field, |x, z| {
        let at = Vec2::new(x as f32, z as f32) - seat.xz();
        let [west, east, north, south] = LINE.map(|line| line as f32);
        let road = at.x.abs() < CLEAR * 2.5 && at.y > 0.0 && at.y < ROAD[1] + CLEAR;
        road || at.x > west - CLEAR && at.x < east + CLEAR && at.y > north - CLEAR && at.y < south + CLEAR
    });

    let on_ground = |x: f32, z: f32| standing(&field, seat, x, z);
    for (x, z) in [(-1.6, ROAD[0]), (1.6, ROAD[0]), (-1.9, LINE[3] as f32 + 0.9), (1.9, LINE[3] as f32 + 0.9)] {
        commands.spawn((
            PointLight { color: Color::srgb(1.0, 0.58, 0.22), intensity: 24_000.0, range: 7.0, radius: 0.04, ..default() },
            Transform::from_translation(on_ground(x, z) + Vec3::Y * 1.4),
            MatchScoped,
        ));
    }
    commands.insert_resource(field);
}

/// A small town going about its morning, with a road round the keep.
/// Where somebody is who has gone `way` tiles down the road and back again,
/// keeping to one side, and which way he faces.
fn on_the_road(way: f32) -> (Vec2, f32) {
    use std::f32::consts::{PI, TAU};
    const SIDE: f32 = 0.42;
    let length = ROAD[1] - ROAD[0];
    let bend = PI * SIDE;
    let way = way.rem_euclid(2.0 * (length + bend));
    let (out, way) = (way < length + bend, way % (length + bend));
    let turn = ((way - length) / SIDE).max(0.0);
    let along = Vec2::new(SIDE * turn.cos(), way.min(length) + SIDE * turn.sin());
    let start = if out { ROAD[0] } else { ROAD[1] };
    let sign = if out { 1.0 } else { -1.0 };
    let facing = if out { 0.0 } else { PI } - turn;
    (Vec2::new(0.0, start) + along * sign, facing.rem_euclid(TAU))
}

/// The town wall: curtains between towers, and a gatehouse on the road.
fn wall(own: Livery, on: impl Fn(f32, f32) -> Vec3) -> Vec<StructureDraw> {
    use crate::render::sync::{links, roots};
    use saladin_sim::Tile;
    // Tiles have no negative side here, and the rules for joining do.
    const MIDST: i32 = 64;
    let [west, east, north, south] = LINE;
    let half = (east + west) / 2;
    let towers = [(west, north), (half, north), (east, north), (west, -1), (east, -1), (west, south), (east, south)];
    let gate = |x: i32, z: i32| z == south && x.abs() <= 1;
    let tower = |x: i32, z: i32| towers.iter().any(|t| (t.0 - x).abs() <= 1 && (t.1 - z).abs() <= 1);
    let line = |x: i32, z: i32| {
        ((z == north || z == south) && (west..=east).contains(&x)) || ((x == west || x == east) && (north..=south).contains(&z))
    };
    let from = |t: Tile| (i32::from(t.tx) - MIDST, i32::from(t.ty) - MIDST);
    let walled = |t: Tile| {
        let (x, z) = from(t);
        line(x, z) && !tower(x, z) && !gate(x, z)
    };
    let strong = |t: Tile| {
        let (x, z) = from(t);
        tower(x, z) || gate(x, z)
    };
    let draw = |id: u64, look, x: i32, z: i32| StructureDraw::new(id, look, own, on(x as f32, z as f32), 0.0);
    let mut out = vec![draw(100, StructureLook::Gatehouse, 0, south)];
    out.extend(towers.iter().zip(101..).map(|(&(x, z), id)| draw(id, StructureLook::Tower, x, z)));
    let ring = (north..=south).flat_map(|z| (west..=east).map(move |x| (x, z)));
    for ((x, z), id) in ring.zip(1000..) {
        let at = Tile::new((x + MIDST) as _, (z + MIDST) as _);
        if walled(at) {
            let mut piece = draw(id, StructureLook::Wall, x, z);
            piece.links = links(at, false, |t| walled(t) || strong(t));
            piece.roots = roots(at, strong, walled);
            out.push(piece);
        }
    }
    out
}

/// A walled town going about its evening. Told before there is ground to put it
/// on, so that its art is on the way.
fn describe(lived: Res<Lived>, field: Option<Res<HeightField>>, mut scene: ResMut<ActorScene>) {
    use std::f32::consts::{PI, TAU};
    let clock = lived.0;
    let own = Livery { side: Side::Ayyubid, colour: TEAM };
    let seat = field.as_ref().map_or(Vec3::ZERO, |field| seat(field));
    let on = |x: f32, z: f32| match &field {
        Some(field) => standing(field, seat, x, z),
        None => Vec3::new(x, 0.0, z),
    };
    let south = LINE[3] as f32;
    scene.begin(0.0);
    let buildings = [
        (StructureLook::HighKeep, 0.0, 0.0, 0.0),
        (StructureLook::Market, -6.5, 6.5, 0.0),
        (StructureLook::House, 5.0, 7.5, 0.0),
        (StructureLook::TallHouse, 7.8, 7.5, 0.0),
        (StructureLook::House, 8.8, 4.2, PI * 0.5),
        (StructureLook::TallHouse, 6.0, 4.4, 0.0),
        (StructureLook::House, -9.5, 2.5, -PI * 0.5),
        (StructureLook::Bakery, -7.5, -1.5, 0.0),
        (StructureLook::Shrine, 7.6, -4.5, 0.0),
        (StructureLook::House, -9.5, -5.5, 0.0),
        (StructureLook::TallHouse, -6.0, -7.0, 0.0),
        (StructureLook::Mill, -7.0, 22.0, 0.3),
    ];
    for ((look, x, z, facing), id) in buildings.into_iter().zip(1..) {
        let draw = StructureDraw::new(id, look, own, on(x, z), facing);
        scene.structures.push(StructureDraw { busy: true, open: look == StructureLook::HighKeep, ..draw });
    }
    scene.structures.extend(wall(own, on).into_iter().map(|draw| StructureDraw { open: true, ..draw }));
    let trees = [
        (-9.7, 8.6, "tree_olive", 0.9),
        (-3.6, 8.9, "tree_palm", 1.05),
        (3.0, 8.9, "tree_palm", 1.1),
        (9.3, 6.0, "tree_palm", 0.95),
        (-5.2, 2.6, "tree_olive", 0.8),
        (9.3, 0.6, "tree_palm", 1.2),
        (5.2, -9.6, "tree_olive", 1.0),
        (-10.5, 19.0, "tree_olive", 1.1),
        (15.4, 11.6, "tree_olive", 0.95),
    ];
    for ((x, z, look, scale), id) in trees.into_iter().zip(20..) {
        let turn = Quat::from_rotation_y(x * 0.7);
        scene.standing.set(PropDraw { id, look, at: on(x, z), turn, scale: Vec3::splat(scale), tint: Vec3::ONE });
    }
    let guards = [(-1.5, ROAD[0]), (1.5, ROAD[0]), (-2.0, south + 1.0), (2.0, south + 1.0)];
    for ((x, z), id) in guards.into_iter().zip(40..) {
        let mut draw = FigureDraw::new(id, FigureLook::SpearGuard, own, on(x, z), 0.0);
        draw.activity = Activity::Watch;
        scene.figures.push(draw);
    }
    // A troop drawn up before the gate, its captain in front.
    for n in 0..9 {
        let (file, rank) = if n == 0 { (1.5, -1.0) } else { (((n - 1) % 4) as f32, ((n - 1) / 4) as f32) };
        let at = on(4.2 + file * 1.1, south + 4.6 - rank * 1.5);
        let mut draw = FigureDraw::new(70 + n as u64, FigureLook::Mamluk, own, at, 0.0);
        draw.activity = Activity::Watch;
        draw.standard = n == 0;
        scene.figures.push(draw);
    }
    let loads = [Some(Good::Grain), None, Some(Good::Wood), None, Some(Good::Flour), Some(Good::Stone), None, Some(Good::Grain), None];
    let round = 2.0 * (ROAD[1] - ROAD[0]);
    for (n, load) in loads.into_iter().enumerate() {
        // Uneven, as people are.
        let begun = (n as f32 + (n as f32 * 2.4).sin() * 0.3) / loads.len() as f32 * round;
        let (at, facing) = on_the_road(begun + clock * 0.85);
        let mut draw = FigureDraw::new(50 + n as u64, FigureLook::Settler, own, on(at.x, at.y), facing);
        draw.load = load;
        scene.figures.push(draw);
    }
    // Round the foot of the Keep.
    for n in 0..4 {
        let way = if n % 2 == 0 { 1.0 } else { -1.0 };
        let radius = 5.2 + n as f32 * 0.12;
        let round = way * clock * 0.85 / radius + n as f32 * TAU / 4.0;
        let (sin, cos) = round.sin_cos();
        let facing = (way * cos).atan2(-way * sin);
        scene.figures.push(FigureDraw::new(90 + n as u64, FigureLook::Settler, own, on(sin * radius, cos * radius), facing));
    }
    for (n, (x, z)) in [(-6.0, 8.7), (-4.4, 7.4)].into_iter().enumerate() {
        scene.figures.push(FigureDraw::new(60 + n as u64, FigureLook::Settler, own, on(x, z), PI + x));
    }
}

/// The view drifts a few degrees to and fro; the town keeps to the right of
/// the title.
fn compose(
    lived: Res<Lived>,
    field: Option<Res<HeightField>>,
    mut state: ResMut<CameraState>,
    mut camera: Query<(&mut Transform, &Projection), With<GameCamera>>,
) {
    let Ok((mut transform, projection)) = camera.single_mut() else { return };
    let aspect = if let Projection::Perspective(p) = projection { p.aspect_ratio } else { 1.0 };
    let yaw = 0.05 * (lived.0 * 0.06).sin();
    let offset = Quat::from_rotation_y(yaw) * EYE;
    let right = Vec3::new(offset.z, 0.0, -offset.x).normalize();
    let seat = field.map_or(Vec3::ZERO, |field| seat(&field));
    let target = seat + Vec3::Y * 0.8 - right * (ASIDE * aspect.clamp(0.75, 1.8));
    state.snap_center(target);
    state.view_size = offset.length() * (crate::camera::CAMERA_FOV * 0.5).tan();
    *transform = Transform::from_translation(target + offset).looking_at(target, Vec3::Y);
}

fn close(
    mut commands: Commands,
    scene: Query<Entity, Or<(With<MatchScoped>, With<Veil>)>>,
    mut held: ResMut<Held>,
    mut camera: Query<(&mut Transform, &mut Projection), With<GameCamera>>,
    mut state: ResMut<CameraState>,
    mut actors: ResMut<ActorScene>,
) {
    actors.clear();
    held.0 = None;
    for entity in &scene {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<HeightField>();
    commands.insert_resource(plants::Growth::default());
    *state = CameraState::default();
    if let Ok((mut transform, mut projection)) = camera.single_mut() {
        crate::camera::snap_to_targets(&mut state, &mut transform, &mut projection);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    fn enter(app: &mut App, state: Screen) {
        app.world_mut().resource_mut::<NextState<Screen>>().set(state);
        app.update();
    }

    #[test]
    fn the_still_covers_every_screen_and_keeps_the_town_in_its_place() {
        let still = Vec2::new(2560.0, 1440.0);
        let town = |at: Rect| at.min.x / (at.width() - 1600.0).max(1.0);
        for screen in [Vec2::new(1600.0, 900.0), Vec2::new(1600.0, 1200.0), Vec2::new(3440.0, 1440.0), Vec2::new(960.0, 1400.0)] {
            let at = hang(screen, still);
            assert!(at.min.cmple(Vec2::splat(0.01)).all() && at.max.cmpge(screen - 0.01).all(), "{screen}: {at:?}");
            assert!((at.width() / at.height() - still.x / still.y).abs() < 1e-3);
        }
        assert!(town(hang(Vec2::new(1600.0, 1200.0), still)) < -0.6, "the town stands right of the middle");
        assert!(still_opens().is_some_and(|size| size == still));
    }

    fn still_opens() -> Option<Vec2> {
        super::still().map(|image| image.size_f32())
    }

    #[test]
    fn people_on_the_road_never_jump_and_look_where_they_go() {
        const STEP: f32 = 0.01;
        for n in 0..8000 {
            let ((a, facing), (b, _)) = (on_the_road(n as f32 * STEP), on_the_road((n + 1) as f32 * STEP));
            let gone = b - a;
            assert!((gone.length() - STEP).abs() < STEP * 0.1, "{n}: {gone}");
            let looks = Vec2::new(facing.sin(), facing.cos());
            assert!(looks.dot(gone.normalize()) > 0.98, "{n}: {looks} but goes {gone}");
        }
    }

    #[test]
    fn a_match_inherits_nothing_from_the_title_and_the_next_visit_finds_the_land_read() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<GroundMaterial>()
            .init_asset::<WaterMaterial>()
            .init_asset::<grass::GrassMaterial>()
            .init_asset::<plants::PlantMaterial>()
            .init_resource::<ActorScene>()
            .init_resource::<CameraState>()
            .init_resource::<Held>()
            .init_state::<Screen>()
            .add_plugins(TitleScenePlugin);
        app.world_mut().spawn((GameCamera, Transform::default(), Projection::default()));
        let drawn = |app: &mut App| app.world_mut().query_filtered::<(), With<MatchScoped>>().iter(app.world()).count();
        let until_raised = |app: &mut App, frames: usize| {
            (0..frames).any(|_| {
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(5));
                app.world().contains_resource::<HeightField>()
            })
        };

        enter(&mut app, Screen::Menu);
        assert!(until_raised(&mut app, 12_000), "the land behind the title never came");
        assert!(drawn(&mut app) > 1000);
        assert!(app.world().resource::<Held>().0.is_some());

        enter(&mut app, Screen::Loading);
        assert_eq!(drawn(&mut app), 0);
        assert!(!app.world().contains_resource::<HeightField>());
        assert!(app.world().resource::<Held>().0.is_none(), "a match has its own light and weather");
        assert_eq!(app.world().resource::<CameraState>().target_center, CameraState::default().target_center);

        enter(&mut app, Screen::Menu);
        assert!(until_raised(&mut app, 3), "the land was read a second time");
    }
}
