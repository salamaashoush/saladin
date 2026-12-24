use bevy::asset::RenderAssetUsages;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use saladin_sim::{BuildingKind, Faction, ResourceType};

use crate::camera::{CameraState, GameCamera};
use crate::render::models::{baked, bake_team};
use crate::render::surface_material::SurfaceMaterial;
use crate::render::terrain_material::TerrainMaterial;
use crate::GameState;
use super::menu::{MenuScreen, MenuRoot};

#[derive(Component)]
struct TitleScene;

pub struct TitleScenePlugin;

impl Plugin for TitleScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Menu), spawn)
            .add_systems(Update, compose.run_if(in_state(GameState::Menu)))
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
            let (px,pz)=(x as f32-32.0,z as f32-32.0);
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
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut surfaces: ResMut<Assets<SurfaceMaterial>>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<Entity, With<GameCamera>>,
) {
    let surface=surfaces.add(SurfaceMaterial { base: StandardMaterial {
        base_color: Color::WHITE, perceptual_roughness: 0.82, ..default()
    }, extension: default() });
    let ground=terrains.add(TerrainMaterial { base: StandardMaterial {
        base_color: Color::WHITE, perceptual_roughness: 0.96, ..default()
    }, extension: default() });
    let foliage=materials.add(StandardMaterial { base_color: Color::WHITE,
        perceptual_roughness: 0.92, ..default() });
    let trees: Vec<_>=baked::resource_node_meshes(ResourceType::Wood).into_iter().map(|m| meshes.add(m)).collect();
    let faction=Faction::Ayyubid;
    let buildings=[
        (BuildingKind::Keep,0.0,0.0,0.0),
        (BuildingKind::House,4.6,-2.8,-0.35),
        (BuildingKind::House,-4.7,-4.1,0.2),
        (BuildingKind::Market,-4.8,2.4,0.15),
        (BuildingKind::Mosque,5.9,-6.6,-0.1),
    ];
    commands.spawn((TitleScene,Transform::from_xyz(192.0,0.0,192.0).with_scale(Vec3::splat(1.4)),Visibility::Inherited))
        .with_children(|p| {
            p.spawn((Mesh3d(meshes.add(ground_mesh())),MeshMaterial3d(ground)));
            for (kind,x,z,yaw) in buildings {
                p.spawn((Mesh3d(meshes.add(bake_team(&baked::building_mesh(kind,faction),0x58714A))),
                    MeshMaterial3d(surface.clone()),Transform::from_xyz(x,ground_height(x,z),z)
                        .with_rotation(Quat::from_rotation_y(yaw))));
            }
            for (x,z,kind,scale) in [(-7.3,1.5,3,0.9),(-6.3,-6.0,3,1.05),(7.5,-1.0,4,1.1),
                (8.5,4.8,4,0.95),(5.4,6.8,3,0.8),(-8.4,5.8,3,1.2),(9.3,-8.3,4,1.0)] {
                p.spawn((Mesh3d(trees[kind].clone()),MeshMaterial3d(foliage.clone()),
                    Transform::from_xyz(x,ground_height(x,z),z).with_scale(Vec3::splat(scale))
                        .with_rotation(Quat::from_rotation_y(x*0.7))));
            }
            for x in [-0.85,0.85] {
                p.spawn((PointLight { color: Color::srgb(1.0,0.58,0.22),intensity: 450.0,range: 5.0,radius: 0.04,..default() },
                    Transform::from_xyz(x,1.1,2.45)));
            }
        });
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

fn compose(
    time: Res<Time>,
    screen: Res<MenuScreen>,
    mut scene: Query<&mut Visibility, With<TitleScene>>,
    mut camera: Query<(&mut Transform, &Projection), With<GameCamera>>,
    roots: Query<(), With<MenuRoot>>,
) {
    let visible=*screen==MenuScreen::Main && !roots.is_empty();
    for mut visibility in &mut scene { *visibility=if visible { Visibility::Inherited } else { Visibility::Hidden }; }
    if !visible { return; }
    if let Ok((mut transform,projection))=camera.single_mut() {
        let aspect=if let Projection::Perspective(p)=projection { p.aspect_ratio } else { 1.0 };
        let yaw=0.045*(time.elapsed_secs()*0.07).sin();
        let offset=Quat::from_rotation_y(yaw)*Vec3::new(13.0,10.0,18.0);
        let right=Vec3::new(offset.z,0.0,-offset.x).normalize();
        let target=Vec3::new(192.0,1.7,192.0)-right*(3.7*aspect.clamp(0.75,1.8));
        *transform=Transform::from_translation(target+offset).looking_at(target,Vec3::Y);
    }
}

fn cleanup(
    mut commands: Commands,
    scene: Query<Entity, With<TitleScene>>,
    mut camera: Query<(Entity,&mut Transform,&mut Projection), With<GameCamera>>,
    mut state: ResMut<CameraState>,
) {
    for entity in &scene { commands.entity(entity).despawn(); }
    *state=CameraState::default();
    if let Ok((entity,mut transform,mut projection))=camera.single_mut() {
        commands.entity(entity).remove::<(DistanceFog,EnvironmentMapLight,AmbientLight)>();
        crate::camera::snap_to_targets(&mut state,&mut transform,&mut projection);
    }
}
