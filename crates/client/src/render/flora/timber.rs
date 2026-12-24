//! The trees a player can fell. The match owns their rows and `render::sync`
//! their place and size; here they get the same leaves, sway and thinned
//! copies as the rest of the wood.

use bevy::camera::visibility::NoCpuCulling;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use saladin_sim::ResourceType;

use super::plants::{FoliageMaterials, PlantLevels, PlantMaterial, TREE_BUDGET, shadow_of};
use super::thin::trimmed;
use crate::render::sync::{NodeBaseScale, RenderAssets};

pub fn dress(
    mut commands: Commands,
    models: Option<Res<RenderAssets>>,
    foliage: Option<Res<FoliageMaterials>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut known: Local<HashMap<AssetId<Mesh>, PlantLevels>>,
    fresh: Query<(Entity, &Mesh3d), Added<NodeBaseScale>>,
) {
    let (Some(models), Some(foliage)) = (models, foliage) else { return };
    if models.is_changed() {
        known.clear();
    }
    let timber = &models.nodes[&ResourceType::Wood];
    for (entity, mesh) in &fresh {
        if !timber.contains(&mesh.0) {
            continue;
        }
        let levels = match known.get(&mesh.id()) {
            Some(levels) => levels.clone(),
            None => {
                let Some(full) = meshes.get(&mesh.0).cloned() else { continue };
                let levels = PlantLevels::of(trimmed(full), TREE_BUDGET, true, &mut meshes);
                known.insert(mesh.id(), levels.clone());
                levels
            }
        };
        let shadow = commands.spawn(shadow_of(&levels, &foliage.tree, Transform::IDENTITY)).id();
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((levels, MeshMaterial3d::<PlantMaterial>(foliage.tree.clone()), NotShadowCaster, NoCpuCulling))
            .add_child(shadow);
    }
}
