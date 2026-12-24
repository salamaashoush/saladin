use bevy::asset::RenderAssetUsages;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::camera::{CameraState, GameCamera};
use crate::render::actors::ActorSystems;
use crate::render::actors::scene::*;
use crate::render::terrain_material::TerrainMaterial;
use crate::GameState;
use super::menu::{MenuScreen, MenuRoot};

const MIDDLE: Vec3 = Vec3::new(192.0,0.0,192.0);

#[derive(Component)]
struct TitleScene;

pub struct TitleScenePlugin;

impl Plugin for TitleScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Menu), spawn)
            .add_systems(Update, (describe, compose).chain().in_set(ActorSystems::Describe).run_if(in_state(GameState::Menu)))
            .add_systems(OnExit(GameState::Menu), cleanup);
    }
}

fn ground_height(x: f32, z: f32) -> f32 {
    let radius = (x*x+z*z).sqrt();
    let hills = (x*0.16+z*0.09).sin()*0.8+(z*0.23-x*0.07).cos()*0.7;
    ((radius-7.0)/8.0).clamp(0.0,1.0)*hills
}

fn ground_mesh() -> Mesh {
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut uv0 = Vec::new();
    let mut uv1 = Vec::new();
    let mut indices = Vec::new();
    for z in 0..=64 {
        for x in 0..=64 {
            let (px,pz)=((x as f32-32.0)*1.5,(z as f32-32.0)*1.5);
            positions.push([px,ground_height(px,pz)-0.03,pz]);
            let variation=1.0+0.04*(px*0.7+pz*0.33).sin();
            let color=Color::srgb(0.55*variation,0.47*variation,0.32*variation).to_linear();
            colors.push([color.red,color.green,color.blue,0.0]);
            uv0.push([0.25,1.0]);
            uv1.push([0.85,0.6]);
            if x<64 && z<64 {
                let a=z*65+x;
                indices.extend([a,a+65,a+1,a+1,a+65,a+66]);
            }
        }
    }
    let mut mesh=Mesh::new(PrimitiveTopology::TriangleList,RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION,positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR,colors);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0,uv0);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1,uv1);
    mesh.insert_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<Entity, With<GameCamera>>,
) {
    let ground=terrains.add(TerrainMaterial { base: StandardMaterial {
        base_color: Color::WHITE, perceptual_roughness: 0.96, ..default()
    }, extension: default() });
    commands.spawn((TitleScene,Transform::from_translation(MIDDLE),Visibility::Inherited,
        Mesh3d(meshes.add(ground_mesh())),MeshMaterial3d(ground)));
    commands.spawn((TitleScene,DirectionalLight { color: Color::srgb(1.0,0.79,0.55),
        illuminance: 4200.0,shadow_maps_enabled: true,..default() },
        CascadeShadowConfigBuilder { maximum_distance: 100.0,..default() }.build(),
        Transform::from_xyz(175.0,25.0,204.0).looking_at(Vec3::new(192.0,0.0,192.0),Vec3::Y),Visibility::Inherited));
    commands.spawn((TitleScene, DirectionalLight { color: Color::srgb(0.52,0.66,0.88),
        illuminance: 1300.0, shadow_maps_enabled: false, ..default() },
        Transform::from_xyz(210.0,18.0,180.0).looking_at(Vec3::new(192.0,0.0,192.0),Vec3::Y),Visibility::Inherited));
    if let Ok(camera)=camera.single() {
        let mut sky=EnvironmentMapLight::hemispherical_gradient(&mut images,
            Color::srgb(0.38,0.48,0.65),Color::srgb(0.65,0.52,0.39),Color::srgb(0.14,0.16,0.18));
        sky.intensity=360.0;
        commands.entity(camera).insert((sky,AmbientLight { color: Color::srgb(0.55,0.65,0.78),brightness: 100.0,..default() },
            DistanceFog { color: Color::srgb(0.065,0.085,0.11),falloff: FogFalloff::Linear { start: 20.0,end: 65.0 },..default() }));
    }
}

const OLIVE_GREEN: u32 = 0x58714A;

/// A small town going about its morning, with a road round the keep.
fn describe(time: Res<Time>, mut scene: ResMut<ActorScene>) {
    use std::f32::consts::{PI, TAU};
    let clock = time.elapsed_secs();
    let own = Livery { side: Side::Ayyubid, colour: OLIVE_GREEN };
    let on = |x: f32, z: f32| MIDDLE + Vec3::new(x, ground_height(x, z), z);
    scene.begin(0.0);
    let buildings = [
        (StructureLook::Keep, 0.0, 0.0, 0.0),
        (StructureLook::House, 4.6, -2.8, -0.35),
        (StructureLook::House, -4.7, -4.1, 0.2),
        (StructureLook::House, 7.4, 1.0, -0.8),
        (StructureLook::Market, -4.8, 2.4, 0.15),
        (StructureLook::Bakery, -7.6, -1.2, 0.5),
        (StructureLook::Shrine, 5.9, -6.6, -0.1),
        (StructureLook::Mill, -1.6, -7.6, 0.3),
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
        scene.props.push(PropDraw { id, look, at: on(x, z), turn, scale: Vec3::splat(scale), tint: Vec3::ONE });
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

fn compose(
    time: Res<Time>,
    screen: Res<MenuScreen>,
    mut scene: Query<&mut Visibility, With<TitleScene>>,
    mut camera: Query<(&mut Transform, &Projection), With<GameCamera>>,
    roots: Query<(), With<MenuRoot>>,
    mut actors: ResMut<ActorScene>,
) {
    let visible=*screen==MenuScreen::Main && !roots.is_empty();
    for mut visibility in &mut scene { *visibility=if visible { Visibility::Inherited } else { Visibility::Hidden }; }
    if !visible {
        actors.clear();
        return;
    }
    if let Ok((mut transform,projection))=camera.single_mut() {
        let aspect=if let Projection::Perspective(p)=projection { p.aspect_ratio } else { 1.0 };
        let yaw=0.045*(time.elapsed_secs()*0.07).sin();
        let offset=Quat::from_rotation_y(yaw)*Vec3::new(9.3,7.1,12.9);
        let right=Vec3::new(offset.z,0.0,-offset.x).normalize();
        let target=MIDDLE+Vec3::Y*1.2-right*(2.6*aspect.clamp(0.75,1.8));
        *transform=Transform::from_translation(target+offset).looking_at(target,Vec3::Y);
    }
}

fn cleanup(
    mut commands: Commands,
    scene: Query<Entity, With<TitleScene>>,
    mut camera: Query<(Entity,&mut Transform,&mut Projection), With<GameCamera>>,
    mut state: ResMut<CameraState>,
    mut actors: ResMut<ActorScene>,
) {
    actors.clear();
    for entity in &scene { commands.entity(entity).despawn(); }
    *state=CameraState::default();
    if let Ok((entity,mut transform,mut projection))=camera.single_mut() {
        commands.entity(entity).remove::<(DistanceFog,EnvironmentMapLight,AmbientLight)>();
        crate::camera::snap_to_targets(&mut state,&mut transform,&mut projection);
    }
}
