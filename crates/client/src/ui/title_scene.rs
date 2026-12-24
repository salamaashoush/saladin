//! A settlement in the evening, behind the title: the game's own land drawn
//! by the game's own renderer.

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use saladin_sim::{BuildingKind, Faction};

use crate::camera::{CameraState, GameCamera};
use crate::render::flora::{grass, plants};
use crate::render::ground::{self, material::GroundMaterial};
use crate::render::models::{bake_team, baked};
use crate::render::sky::light_rig::LightKey;
use crate::render::sky::weather::{Held, Sky};
use crate::render::surface_material::SurfaceMaterial;
use crate::render::water::{self, WaterMaterial};
use crate::terrain::{HeightField, build_height_field, height_at};
use crate::{GameState, MatchScoped};

const SEED: (u64, u8) = (11, 1);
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
            .add_systems(OnEnter(GameState::Menu), open)
            .add_systems(
                Update,
                (raise.run_if(not(resource_exists::<HeightField>)), compose.run_if(resource_exists::<HeightField>))
                    .run_if(in_state(GameState::Menu)),
            )
            .add_systems(OnExit(GameState::Menu), close);
    }
}

fn open(mut land: ResMut<TitleLand>, mut held: ResMut<Held>) {
    held.0 = Some((LightKey::Golden, Sky::Fair));
    if land.field.is_none() && land.reading.is_none() {
        let seed = saladin_sim::compose_seed(SEED.0, SEED.1);
        land.reading = Some(AsyncComputeTaskPool::get().spawn(async move { build_height_field(seed) }));
    }
}

/// Middle of the town, on the ground.
fn seat(field: &HeightField) -> Vec3 {
    let at = field.fields().seats.first().copied().unwrap_or(Vec2::splat(192.0));
    Vec3::new(at.x, height_at(field, at.x, at.y), at.y)
}

type Models<'w> = (
    ResMut<'w, Assets<GroundMaterial>>,
    ResMut<'w, Assets<WaterMaterial>>,
    ResMut<'w, Assets<grass::GrassMaterial>>,
    ResMut<'w, Assets<plants::PlantMaterial>>,
    ResMut<'w, Assets<SurfaceMaterial>>,
);

fn raise(
    mut commands: Commands,
    mut land: ResMut<TitleLand>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    (mut grounds, mut waters, mut grasses, mut foliage, mut surfaces): Models,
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

    let surface = surfaces.add(SurfaceMaterial {
        base: StandardMaterial { perceptual_roughness: 0.82, ..default() },
        extension: default(),
    });
    let on_ground = |x: f32, z: f32| {
        let at = seat.xz() + Vec2::new(x, z);
        Vec3::new(at.x, height_at(&field, at.x, at.y), at.y)
    };
    for (kind, x, z, yaw) in [
        (BuildingKind::Keep, 0.0, 0.0, 0.0),
        (BuildingKind::House, 6.2, -3.4, -0.35),
        (BuildingKind::House, 7.4, 1.6, -0.9),
        (BuildingKind::House, -6.0, -5.4, 0.2),
        (BuildingKind::House, -2.0, -7.2, 0.6),
        (BuildingKind::Market, -1.6, 6.4, 0.5),
        (BuildingKind::Mosque, 4.6, -8.6, -0.1),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(bake_team(&baked::building_mesh(kind, Faction::Ayyubid), TEAM))),
            MeshMaterial3d(surface.clone()),
            Transform::from_translation(on_ground(x, z)).with_rotation(Quat::from_rotation_y(yaw)),
            MatchScoped,
        ));
    }
    for x in [-1.1, 1.1] {
        commands.spawn((
            PointLight { color: Color::srgb(1.0, 0.58, 0.22), intensity: 24_000.0, range: 7.0, radius: 0.04, ..default() },
            Transform::from_translation(on_ground(x, 3.2) + Vec3::Y * 1.4),
            MatchScoped,
        ));
    }
    commands.insert_resource(field);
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
) {
    held.0 = None;
    for entity in &scene {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<HeightField>();
    commands.insert_resource(crate::PropGrid::default());
    *state = CameraState::default();
    if let Ok((mut transform, mut projection)) = camera.single_mut() {
        crate::camera::snap_to_targets(&mut state, &mut transform, &mut projection);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    fn enter(app: &mut App, state: GameState) {
        app.world_mut().resource_mut::<NextState<GameState>>().set(state);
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
            .init_asset::<SurfaceMaterial>()
            .init_resource::<CameraState>()
            .init_resource::<Held>()
            .init_state::<GameState>()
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

        enter(&mut app, GameState::Menu);
        assert!(until_raised(&mut app, 12_000), "the land behind the title never came");
        assert!(drawn(&mut app) > 1000);
        assert!(app.world().resource::<Held>().0.is_some());

        enter(&mut app, GameState::Loading);
        assert_eq!(drawn(&mut app), 0);
        assert!(!app.world().contains_resource::<HeightField>());
        assert!(app.world().resource::<Held>().0.is_none(), "a match has its own light and weather");
        assert_eq!(app.world().resource::<CameraState>().target_center, CameraState::default().target_center);

        enter(&mut app, GameState::Menu);
        assert!(until_raised(&mut app, 3), "the land was read a second time");
    }
}
