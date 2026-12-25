//! A settlement in the evening, behind the title: the game's own land drawn
//! by the game's own renderer.

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use saladin_bridge::{MatchScoped, Screen};
use saladin_sim::{GameMap, MapSpec, Theatre};

use crate::camera::{CameraState, GameCamera};
use crate::render::actors::ActorSystems;
use crate::render::actors::scene::*;
use crate::render::core::sim_source;
use crate::render::flora::{grass, plants};
use crate::render::ground::{self, material::GroundMaterial};
use crate::render::sky::light_rig::LightKey;
use crate::render::sky::weather::{Held, Sky};
use crate::render::water::{self, WaterMaterial};
use crate::terrain::{HeightField, height_at};

const LAND: MapSpec = MapSpec { seed: 11, theatre: Theatre::Outremer, players: 2 };
/// Tiles around the keep that no wild tree stands on.
const TOWN: f32 = 11.0;
const TEAM: u32 = 0x58714A;

/// The land behind the title. It is read once and kept for the next visit.
#[derive(Resource, Default)]
struct TitleLand {
    reading: Option<Task<HeightField>>,
    field: Option<HeightField>,
}

pub struct TitleScenePlugin;

impl Plugin for TitleScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TitleLand>()
            .add_systems(OnEnter(Screen::Menu), open)
            .add_systems(
                Update,
                (
                    raise.run_if(not(resource_exists::<HeightField>)),
                    (describe, compose).run_if(resource_exists::<HeightField>).in_set(ActorSystems::Describe),
                )
                    .run_if(in_state(Screen::Menu)),
            )
            .add_systems(OnExit(Screen::Menu), close);
    }
}

fn open(mut land: ResMut<TitleLand>, mut held: ResMut<Held>) {
    held.0 = Some((LightKey::Golden, Sky::Fair));
    if land.field.is_none() && land.reading.is_none() {
        land.reading = Some(AsyncComputeTaskPool::get().spawn(async {
            HeightField::new(std::sync::Arc::new(sim_source::read_world(&GameMap::generate(LAND))))
        }));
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
    if let Some(task) = &mut land.reading
        && let Some(field) = block_on(poll_once(task))
    {
        land.reading = None;
        land.field = Some(field);
    }
    let Some(field) = land.field.clone() else { return };
    let seat = seat(&field);
    ground::spawn(&mut commands, &mut meshes, &mut grounds, &mut plain, &field);
    water::spawn(&mut commands, &mut meshes, &mut waters, &field);
    grass::spawn(&mut commands, &mut meshes, &mut grasses, field.fields());
    plants::spawn(&mut commands, &mut meshes, &mut foliage, &field, |x, z| {
        Vec2::new(x as f32, z as f32).distance(seat.xz()) < TOWN
    });

    let on_ground = |x: f32, z: f32| standing(&field, seat, x, z);
    for x in [-1.1, 1.1] {
        commands.spawn((
            PointLight { color: Color::srgb(1.0, 0.58, 0.22), intensity: 24_000.0, range: 7.0, radius: 0.04, ..default() },
            Transform::from_translation(on_ground(x, 3.2) + Vec3::Y * 1.4),
            MatchScoped,
        ));
    }
    commands.insert_resource(field);
}

/// A small town going about its morning, with a road round the keep.
fn describe(time: Res<Time>, field: Res<HeightField>, mut scene: ResMut<ActorScene>) {
    use std::f32::consts::{PI, TAU};
    let clock = time.elapsed_secs();
    let own = Livery { side: Side::Ayyubid, colour: TEAM };
    let seat = seat(&field);
    let on = |x: f32, z: f32| standing(&field, seat, x, z);
    scene.begin(0.0);
    let buildings = [
        (StructureLook::HighKeep, 0.0, 0.0, 0.0),
        (StructureLook::House, 6.0, -3.6, -0.35),
        (StructureLook::TallHouse, -6.1, -5.3, 0.2),
        (StructureLook::House, 9.6, 1.3, -0.8),
        (StructureLook::Market, -6.2, 3.1, 0.15),
        (StructureLook::Bakery, -9.9, -1.6, 0.5),
        (StructureLook::Shrine, 7.7, -8.6, -0.1),
        (StructureLook::Mill, -2.1, -9.9, 0.3),
    ];
    for ((look, x, z, facing), id) in buildings.into_iter().zip(1..) {
        let draw = StructureDraw::new(id, look, own, on(x, z), facing);
        scene.structures.push(StructureDraw { busy: true, ..draw });
    }
    let trees = [
        (-9.6, 1.5, "tree_olive", 0.9),
        (-7.3, -6.4, "tree_olive", 1.05),
        (9.5, -1.6, "tree_palm", 1.1),
        (8.8, 4.8, "tree_palm", 0.95),
        (5.4, 6.8, "tree_olive", 0.8),
        (-8.4, 5.8, "tree_olive", 1.2),
        (9.3, -8.3, "tree_palm", 1.0),
    ];
    for ((x, z, look, scale), id) in trees.into_iter().zip(20..) {
        let turn = Quat::from_rotation_y(x * 0.7);
        scene.standing.set(PropDraw { id, look, at: on(x, z), turn, scale: Vec3::splat(scale), tint: Vec3::ONE });
    }
    let guards = [(FigureLook::SpearGuard, -0.8), (FigureLook::SpearGuard, 0.8), (FigureLook::Mamluk, 2.6)];
    for ((look, x), id) in guards.into_iter().zip(40..) {
        let mut draw = FigureDraw::new(id, look, own, on(x, 2.5), 0.0);
        draw.activity = Activity::Watch;
        draw.standard = look == FigureLook::Mamluk;
        scene.figures.push(draw);
    }
    let loads = [Some(Good::Grain), None, Some(Good::Wood), None, Some(Good::Flour), Some(Good::Stone), None];
    for (n, load) in loads.into_iter().enumerate() {
        let way = if n % 2 == 0 { 1.0 } else { -1.0 };
        let radius = 3.3 + n as f32 * 0.16;
        let round = way * clock * 0.85 / radius + n as f32 * TAU / 7.0;
        let (sin, cos) = round.sin_cos();
        let facing = (way * cos).atan2(-way * sin);
        let mut draw = FigureDraw::new(50 + n as u64, FigureLook::Settler, own, on(sin * radius, cos * radius), facing);
        draw.load = load;
        scene.figures.push(draw);
    }
    for (n, x) in [-5.6_f32, -4.0].into_iter().enumerate() {
        scene.figures.push(FigureDraw::new(60 + n as u64, FigureLook::Settler, own, on(x, 4.1), PI + x));
    }
}

/// The view drifts a few degrees to and fro; the town keeps to the right of
/// the title.
fn compose(
    time: Res<Time>,
    field: Res<HeightField>,
    mut state: ResMut<CameraState>,
    mut camera: Query<(&mut Transform, &Projection), With<GameCamera>>,
) {
    let Ok((mut transform, projection)) = camera.single_mut() else { return };
    let aspect = if let Projection::Perspective(p) = projection { p.aspect_ratio } else { 1.0 };
    let yaw = 0.05 * (time.elapsed_secs() * 0.06).sin();
    let offset = Quat::from_rotation_y(yaw) * Vec3::new(15.0, 15.5, 19.0);
    let right = Vec3::new(offset.z, 0.0, -offset.x).normalize();
    let target = seat(&field) + Vec3::Y * 0.8 - right * (4.6 * aspect.clamp(0.75, 1.8));
    state.snap_center(target);
    state.view_size = offset.length() * (20.0f32).to_radians().tan();
    *transform = Transform::from_translation(target + offset).looking_at(target, Vec3::Y);
}

fn close(
    mut commands: Commands,
    scene: Query<Entity, With<MatchScoped>>,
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
