//! The land itself: its mesh, its layered material and its shadow stand-in.

pub mod beyond;
pub mod blocks;
mod dig;
pub mod layers;
pub mod material;
pub mod mesh;

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use self::material::{GroundMaterial, ground_material};
use self::mesh::CHUNKS;
use super::sky::light_rig::SHADOW_STAND_INS;
use saladin_bridge::MatchScoped;
use crate::camera::CameraState;
use crate::terrain::HeightField;

/// From this view size up, whole-tile triangles are finer than the eye needs.
const COARSE_VIEW: f32 = 52.0;

/// A drawn piece of land and its meshes, finest first.
#[derive(Component)]
pub struct GroundChunk {
    levels: [Handle<Mesh>; 2],
    /// What throws its shadow, where it has any land.
    shade: Option<Handle<Mesh>>,
    at: (usize, usize),
}

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((layers::GroundLayersPlugin, material::GroundMaterialPlugin))
            .add_plugins(dig::plugin)
            .add_systems(Update, choose_level);
    }
}

pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    grounds: &mut Assets<GroundMaterial>,
    plain: &mut Assets<StandardMaterial>,
    field: &HeightField,
) {
    let fields = field.fields();
    let ground = grounds.add(ground_material());
    let shade = plain.add(StandardMaterial::default());
    beyond::spawn_land(commands, meshes, &ground, field);
    blocks::spawn(commands, meshes, &ground, field);
    for cz in 0..CHUNKS {
        for cx in 0..CHUNKS {
            let levels = [1, 2].map(|step| meshes.add(mesh::chunk(field, cx, cz, step)));
            let shade_mesh = mesh::has_land(fields, cx, cz).then(|| meshes.add(mesh::shadow_proxy(field, cx, cz)));
            commands.spawn((
                Mesh3d(levels[0].clone()),
                GroundChunk { levels, shade: shade_mesh.clone(), at: (cx, cz) },
                MeshMaterial3d(ground.clone()),
                Transform::IDENTITY,
                NotShadowCaster,
                MatchScoped,
            ));
            if let Some(shade_mesh) = shade_mesh {
                commands.spawn((
                    Mesh3d(shade_mesh),
                    MeshMaterial3d(shade.clone()),
                    Transform::IDENTITY,
                    RenderLayers::layer(SHADOW_STAND_INS),
                    MatchScoped,
                ));
            }
        }
    }
}

fn choose_level(
    camera: Res<CameraState>,
    added: Query<(), Added<GroundChunk>>,
    mut shown: Local<usize>,
    mut chunks: Query<(&GroundChunk, &mut Mesh3d)>,
) {
    let level = usize::from(camera.view_size > COARSE_VIEW);
    if *shown == level && added.is_empty() {
        return;
    }
    *shown = level;
    for (chunk, mut mesh) in &mut chunks {
        mesh.set_if_neq(Mesh3d(chunk.levels[level].clone()));
    }
}
