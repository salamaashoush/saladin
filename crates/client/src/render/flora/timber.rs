//! The trees a player can fell. The match owns their rows and `render::sync`
//! their place and size; here each becomes one of the trees that grow where it
//! stands.

use bevy::camera::visibility::NoCpuCulling;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use saladin_sim::ResourceType;

use super::plants::{Foliage, PlantMaterial, timber_of};
use crate::render::core::noise::draw;
use crate::render::core::sim_source::{APRON, TILES};
use crate::render::sync::{NodeBaseScale, RenderAssets};
use crate::terrain::HeightField;

pub fn dress(
    mut commands: Commands,
    models: Option<Res<RenderAssets>>,
    foliage: Option<Res<Foliage>>,
    field: Option<Res<HeightField>>,
    fresh: Query<(Entity, &Mesh3d, &Transform), Added<NodeBaseScale>>,
) {
    let (Some(models), Some(foliage), Some(field)) = (models, foliage, field) else { return };
    let timber = &models.nodes[&ResourceType::Wood];
    let fields = field.fields();
    for (entity, mesh, place) in &fresh {
        if !timber.contains(&mesh.0) {
            continue;
        }
        let tile = (place.translation.xz() + APRON as f32).floor().clamp(Vec2::ZERO, Vec2::splat(TILES as f32 - 1.0));
        let kind = fields.kind[tile.y as usize * TILES + tile.x as usize];
        let roll = |salt: u32| draw(tile.x as i32, tile.y as i32, fields.identity as u32 ^ salt);
        let Some(model) = foliage.model(timber_of(kind, roll(0x7b1)), roll(0x7b2)) else { continue };
        let shadow = commands.spawn(model.shadow(&foliage.leaves, Transform::IDENTITY)).id();
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((
                Mesh3d(model.drawn.0[2].clone()),
                model.drawn.clone(),
                MeshMaterial3d::<PlantMaterial>(foliage.leaves.clone()),
                NotShadowCaster,
                NoCpuCulling,
            ))
            .add_child(shadow);
    }
}
