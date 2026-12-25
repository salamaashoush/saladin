//! Ladders swung up against a wall by the men who mean to climb it.

use std::collections::HashMap;

use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::figures::seed;
use super::material::SHOT_MATERIAL;
use super::scene::{ActorId, ActorScene, LadderDraw};
use super::shape::{Shape, class, solid};

const RUNG: f32 = 0.17;
const HALF_WIDTH: f32 = 0.13;
/// How far past the walk the rails reach: over the parapet, so they show above
/// the crowd at their foot.
const OVER: f32 = 0.7;
/// Radians short of flat on the ground at which the men take hold of it.
const LIFTED: f32 = 0.12;

/// A drawn ladder and how long it was cut.
#[derive(Component)]
pub struct Rungs {
    pub of: ActorId,
    pub length: f32,
}

#[derive(Resource, Default)]
struct Ladders {
    standing: HashMap<ActorId, Entity>,
    /// By length in hundredths of a tile.
    cut: HashMap<i32, Handle<Mesh>>,
    seen: u64,
}

pub struct LaddersPlugin;

impl Plugin for LaddersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ladders>().add_systems(Update, raise.in_set(super::ActorSystems::Draw));
    }
}

fn ladder(length: f32) -> Shape {
    let wood = |n: u64| Vec3::new(0.44, 0.30, 0.17) * (0.8 + 0.4 * seed(n, 71));
    let mut out = Shape::default();
    for (n, x) in [-HALF_WIDTH, HALF_WIDTH].into_iter().enumerate() {
        out.append(&solid::rod(Vec3::X * x, Vec3::new(x, length, 0.0), 0.028, 6, wood(n as u64), class::TIMBER));
    }
    for n in 1..(length / RUNG) as usize {
        let y = n as f32 * RUNG;
        let across = Vec3::X * (HALF_WIDTH + 0.03);
        out.append(&solid::rod(Vec3::Y * y - across, Vec3::Y * y + across, 0.017, 5, wood(n as u64 + 2), class::TIMBER));
    }
    out
}

/// Length of the ladder, and how it stands: it swings up from flat on the
/// ground behind its foot until it leans on the wall.
fn pose(draw: &LadderDraw) -> (f32, Transform) {
    let way = draw.head - draw.foot;
    let flat = Vec2::new(way.x, way.z);
    let lean = flat.length().atan2(way.y);
    let back = LIFTED - std::f32::consts::FRAC_PI_2;
    let up = draw.up.clamp(0.0, 1.0);
    let angle = back + (lean - back) * up * up * (3.0 - 2.0 * up);
    let turn = Quat::from_rotation_y(flat.x.atan2(flat.y)) * Quat::from_rotation_x(angle);
    (way.length() + OVER, Transform::from_translation(draw.foot).with_rotation(turn))
}

fn raise(
    mut commands: Commands,
    scene: Res<ActorScene>,
    mut ladders: ResMut<Ladders>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut placed: Query<&mut Transform>,
) {
    if ladders.seen == scene.revision {
        return;
    }
    let Ladders { standing, cut, seen } = &mut *ladders;
    *seen = scene.revision;
    standing.retain(|id, entity| {
        let kept = scene.ladders.iter().any(|draw| draw.id == *id);
        if !kept {
            commands.entity(*entity).despawn();
        }
        kept
    });
    for draw in &scene.ladders {
        let (length, place) = pose(draw);
        if let Some(entity) = standing.get(&draw.id) {
            if let Ok(mut current) = placed.get_mut(*entity) {
                current.set_if_neq(place);
            }
            continue;
        }
        let mesh = cut.entry((length * 100.0) as i32).or_insert_with(|| meshes.add(ladder(length).to_mesh())).clone();
        let entity = commands.spawn((Rungs { of: draw.id, length }, Mesh3d(mesh), MeshMaterial3d(SHOT_MATERIAL), MeshTag::new(0), place)).id();
        standing.insert(draw.id, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ladder_swings_from_the_ground_behind_it_to_the_wall_head() {
        let draw = LadderDraw { id: 1, foot: Vec3::new(4.0, 1.0, 7.0), head: Vec3::new(4.0, 2.4, 6.6), up: 1.0 };
        let top = |draw: &LadderDraw| {
            let (length, place) = pose(draw);
            place.transform_point(Vec3::Y * (length - OVER))
        };
        assert!(top(&draw).distance(draw.head) < 1e-3);
        let lying = top(&LadderDraw { up: 0.0, ..draw });
        assert!(lying.z > draw.foot.z + 1.0 && lying.y < draw.foot.y + 0.3, "{lying}");
        assert!((top(&LadderDraw { up: 0.5, ..draw }).y) > lying.y);
    }
}
