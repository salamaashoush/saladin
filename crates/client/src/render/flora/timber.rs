//! The trees a player can fell. The scene lists them with the other scenery;
//! here each becomes one of the trees that grow where it stands.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::models::Levels;
use super::plants::{Foliage, PlannedOver, Seat, Sown, around, timber_of};
use crate::render::actors::props::is_tree;
use crate::render::actors::scene::{ActorId, ActorScene, PropDraw};
use crate::render::core::noise::draw;
use crate::render::core::sim_source::{APRON, TILES};
use crate::terrain::HeightField;

/// What is left to see of a tree that would hide the plan in the hand.
const BOWED: f32 = 0.32;

#[derive(Default)]
pub struct Stand {
    revision: u64,
    /// With each, how much larger than its file its kind stands.
    trees: HashMap<ActorId, (PropDraw, Entity, f32)>,
    bowed: HashSet<(i32, i32)>,
    /// Told of, but no tree of their kind has come from the disk yet.
    waiting: HashSet<ActorId>,
}

pub fn grow(
    mut commands: Commands,
    scene: Res<ActorScene>,
    planned: Res<PlannedOver>,
    foliage: Option<Res<Foliage>>,
    field: Option<Res<HeightField>>,
    mut stand: Local<Stand>,
    mut places: Query<&mut Transform, With<Levels>>,
) {
    let (Some(foliage), Some(field)) = (foliage, field) else { return };
    if stand.revision == scene.revision && !planned.is_changed() {
        return;
    }
    let fields = field.fields();
    let stand = &mut *stand;
    let bowed = around(&planned.0);
    let tile = |at: Vec3| (at.x.floor() as i32, at.z.floor() as i32);
    let whole = planned.is_changed() || !stand.waiting.is_empty();
    let told: Vec<&PropDraw> = match scene.restood(stand.revision).filter(|_| !whole) {
        Some(changed) => changed.iter().filter_map(|id| scene.standing.get(*id)).collect(),
        None => scene.standing.iter().collect(),
    };
    stand.revision = scene.revision;
    stand.waiting.clear();
    for tree in told.into_iter().filter(|draw| is_tree(draw.look)) {
        let (x, z) = tile(tree.at);
        let bows = bowed.contains(&(x, z));
        let place = |grown: f32| Transform {
            translation: tree.at,
            rotation: tree.turn,
            scale: tree.scale * grown * if bows { BOWED } else { 1.0 },
        };
        if let Some((known, entity, grown)) = stand.trees.get_mut(&tree.id) {
            if (known != tree || bows != stand.bowed.contains(&(x, z))) && let Ok(mut transform) = places.get_mut(*entity) {
                *transform = place(*grown);
                *known = *tree;
            }
            continue;
        }
        let at = |v: i32| (v + APRON as i32).clamp(0, TILES as i32 - 1) as usize;
        let kind = fields.kind[at(z) * TILES + at(x)];
        let roll = |salt: u32| draw(x, z, fields.identity as u32 ^ salt);
        let plant = timber_of(kind, roll(0x7b1));
        let Some(model) = foliage.model(plant, roll(0x7b2)) else {
            stand.waiting.insert(tree.id);
            continue;
        };
        let entity = commands
            .spawn((model.body(&foliage.leaves, place(model.grown)), Sown { plant, model: model.name, nth: 0, seat: Seat::Timber(tree.id) }))
            .with_child(model.shadow(&foliage.leaves, Transform::IDENTITY))
            .id();
        stand.trees.insert(tree.id, (*tree, entity, model.grown));
    }
    stand.bowed = bowed;
    stand.trees.retain(|id, (_, entity, _)| {
        let stays = scene.standing.get(*id).is_some();
        if !stays {
            commands.entity(*entity).despawn();
        }
        stays
    });
}
