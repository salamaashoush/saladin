//! The timber cage masons stand on while a building goes up around them.

use std::collections::HashMap;

use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::catalogue::CATALOGUE;
use super::figures::seed;
use super::material::SHOT_MATERIAL;
use super::scene::{Stage, StructureLook};
use super::shape::{Shape, class, solid};
use super::structures::Structure;

/// Height of one stage of planks above the last.
const LIFT: f32 = 0.62;
/// How far the cage stands off the wall.
const CLEAR: f32 = 0.14;

/// The timbers standing round a building, and how many lifts they have.
#[derive(Component)]
struct Scaffold {
    lifts: u8,
}

#[derive(Resource, Default)]
struct Cages(HashMap<(StructureLook, u8), Handle<Mesh>>);

pub struct ScaffoldPlugin;

impl Plugin for ScaffoldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cages>().add_systems(Update, raise.after(super::ActorSystems::Draw));
    }
}

/// Lifts a site needs: one more than the walls have reached, never above the
/// wall head. Nothing low enough to work on from the ground has any.
fn lifts(look: StructureLook, done: f32) -> u8 {
    let spec = CATALOGUE.structure(look);
    if spec.size < 2.0 || matches!(look, StructureLook::Farm | StructureLook::Camp) {
        return 0;
    }
    let most = (spec.height / LIFT).floor().max(1.0);
    ((0.2 + 0.8 * done) * spec.height / LIFT).ceil().clamp(1.0, most) as u8
}

fn cage(half: Vec2, lifts: u8) -> Shape {
    let wood = |n: u64| Vec3::new(0.40, 0.27, 0.15) * (0.75 + 0.5 * seed(n, 61));
    let mut out = Shape::default();
    let mut count = 0;
    let mut timber = |out: &mut Shape, from: Vec3, to: Vec3, thick: f32| {
        count += 1;
        out.append(&solid::rod(from, to, thick, 5, wood(count), class::TIMBER));
    };
    let top = f32::from(lifts) * LIFT;
    let (x, z) = (half.x + CLEAR, half.y + CLEAR);
    let corners = [Vec2::new(-x, z), Vec2::new(x, z), Vec2::new(x, -z), Vec2::new(-x, -z)];
    for (side, from) in corners.into_iter().enumerate() {
        let to = corners[(side + 1) % 4];
        let way = (to - from).normalize();
        let outward = Vec2::new(-way.y, way.x);
        let bays = ((to - from).length() / 0.85).round().max(2.0) as usize;
        let post = |n: usize| from.lerp(to, n as f32 / bays as f32);
        let at = |p: Vec2, y: f32| Vec3::new(p.x, y, p.y);
        for n in 0..bays {
            let sway = (seed((side * 16 + n) as u64, 62) - 0.5) * 0.05;
            let over = 0.18 + 0.22 * seed((side * 16 + n) as u64, 63);
            timber(&mut out, at(post(n), -0.1), at(post(n) + way * sway, top + over), 0.026);
        }
        for level in 1..=lifts {
            let y = f32::from(level) * LIFT;
            timber(&mut out, at(from - way * 0.10, y - 0.03), at(to + way * 0.10, y - 0.03), 0.020);
            // Every other side carries planks, a stage higher each time round.
            if (side + usize::from(level)) % 2 == 0 || level == lifts {
                let (a, b) = (from - outward * 0.09, to - outward * 0.09);
                let turn = Quat::from_rotation_y(-way.y.atan2(way.x));
                let long = Vec3::new(a.distance(b) * 0.5, 0.012, 0.075);
                let boards = solid::block(-long, long, wood(90 + level as u64) * 1.25, class::TIMBER);
                let middle = at((a + b) * 0.5, y);
                out.append(&boards.transformed(Transform::from_translation(middle).with_rotation(turn)));
            }
        }
        // One brace leans across each face.
        let (low, high) = if side % 2 == 0 { (0, bays) } else { (bays, 0) };
        timber(&mut out, at(post(low) + outward * 0.03, 0.0), at(post(high) + outward * 0.03, top), 0.018);
    }
    // A ladder up the front, and what the masons have been brought.
    let foot = Vec3::new(-x * 0.35, 0.0, z + 0.34);
    let head = Vec3::new(-x * 0.35, LIFT + 0.22, z + 0.04);
    for off in [-0.07, 0.07] {
        timber(&mut out, foot + Vec3::X * off, head + Vec3::X * off, 0.014);
    }
    for rung in 1..7 {
        let at = foot.lerp(head, rung as f32 / 7.0);
        timber(&mut out, at - Vec3::X * 0.07, at + Vec3::X * 0.07, 0.010);
    }
    for n in 0..9u64 {
        let layer = (n / 4) as f32;
        let at = Vec3::new(x * 0.55 + (n % 4) as f32 * 0.13 + layer * 0.06, 0.05 + layer * 0.09, z + 0.30);
        let size = Vec3::new(0.058, 0.044, 0.07) * (0.85 + 0.3 * seed(n, 64));
        let turn = Quat::from_rotation_y((seed(n, 65) - 0.5) * 0.5);
        let block = solid::block(-size, size, Vec3::new(0.50, 0.44, 0.34) * (0.8 + 0.4 * seed(n, 66)), 0.0);
        out.append(&block.transformed(Transform::from_translation(at).with_rotation(turn)));
    }
    out
}

fn raise(
    mut commands: Commands,
    mut cages: ResMut<Cages>,
    mut meshes: ResMut<Assets<Mesh>>,
    sites: Query<(Entity, &Structure, &Children), Changed<Structure>>,
    mut standing: Query<(&mut Scaffold, &mut Mesh3d)>,
) {
    for (entity, structure, children) in &sites {
        let Stage::Rising(done) = structure.draw.stage else { continue };
        let look = structure.draw.look;
        let wanted = lifts(look, done);
        if wanted == 0 {
            continue;
        }
        let spec = CATALOGUE.structure(look);
        let mesh = cages.0.entry((look, wanted)).or_insert_with(|| meshes.add(cage(spec.half(), wanted).to_mesh())).clone();
        let current = children.iter().find(|child| standing.contains(*child));
        if let Some((mut scaffold, mut shown)) = current.and_then(|child| standing.get_mut(child).ok()) {
            if scaffold.lifts != wanted {
                scaffold.lifts = wanted;
                shown.0 = mesh;
            }
            continue;
        }
        commands.entity(entity).with_child((
            Scaffold { lifts: wanted },
            Mesh3d(mesh),
            MeshMaterial3d(SHOT_MATERIAL),
            MeshTag::new(0),
            // The building's own foot is stretched; the cage is cut to size.
            Transform::from_scale(Vec3::splat(1.0 / spec.stretch())),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cage_grows_with_the_walls_and_stays_off_them() {
        let look = StructureLook::Keep;
        assert!(lifts(look, 0.0) < lifts(look, 0.5));
        assert!(lifts(look, 0.5) < lifts(look, 1.0));
        assert_eq!(lifts(StructureLook::Farm, 0.5), 0);
        let half = CATALOGUE.structure(look).half();
        let (low, high) = cage(half, 3).bounds();
        assert!(low.x < -half.x && high.x > half.x && high.z > half.y);
        assert!(high.x < half.x + 0.5, "it keeps to its own plot");
    }
}
