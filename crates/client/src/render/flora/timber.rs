//! The trees a player can fell. The scene lists them with the other scenery;
//! here they get the same leaves, sway and thinned copies as the wood around.

use std::collections::{HashMap, HashSet};

use bevy::camera::visibility::NoCpuCulling;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::models::baked;
use super::plants::{PlantLevels, PlantMaterial, TREE_BUDGET, shadow_of, tree_material};
use super::thin::trimmed;
use crate::render::actors::props::is_tree;
use crate::render::actors::scene::{ActorId, ActorScene, PropDraw};

#[derive(Default)]
pub struct Stand {
    revision: u64,
    trees: HashMap<ActorId, (PropDraw, Entity)>,
    levels: HashMap<&'static str, Option<PlantLevels>>,
    leaves: Option<Handle<PlantMaterial>>,
}

pub fn grow(
    mut commands: Commands,
    scene: Res<ActorScene>,
    mut stand: Local<Stand>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PlantMaterial>>,
    mut places: Query<&mut Transform, With<PlantLevels>>,
) {
    if stand.revision == scene.revision {
        return;
    }
    let stand = &mut *stand;
    stand.revision = scene.revision;
    let leaves = stand.leaves.get_or_insert_with(|| materials.add(tree_material()));
    let mut present = HashSet::new();
    for draw in scene.props.iter().filter(|draw| is_tree(draw.look)) {
        present.insert(draw.id);
        let place = Transform { translation: draw.at, rotation: draw.turn, scale: draw.scale };
        if let Some((known, entity)) = stand.trees.get_mut(&draw.id) {
            if known != draw && let Ok(mut transform) = places.get_mut(*entity) {
                *transform = place;
                *known = *draw;
            }
            continue;
        }
        let levels = stand
            .levels
            .entry(draw.look)
            .or_insert_with(|| baked(draw.look).map(|full| PlantLevels::of(trimmed(full), TREE_BUDGET, true, &mut meshes)));
        let Some(levels) = levels else { continue };
        let tree = commands
            .spawn((levels.clone(), Mesh3d::default(), MeshMaterial3d(leaves.clone()), place, NotShadowCaster, NoCpuCulling))
            .with_child(shadow_of(levels, leaves, Transform::IDENTITY))
            .id();
        stand.trees.insert(draw.id, (*draw, tree));
    }
    stand.trees.retain(|id, (_, entity)| {
        let stays = present.contains(id);
        if !stays {
            commands.entity(*entity).despawn();
        }
        stays
    });
}
