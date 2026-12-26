//! What lies under the pointer, answered from the descriptions alone.

use bevy::prelude::*;

use super::catalogue::{CATALOGUE, man};
use super::rig::Skeleton;
use super::scene::{ActorId, ActorScene, FigureDraw, Stage};

/// Half width and height of the box a figure fills, in tiles.
pub fn figure_size(draw: &FigureDraw) -> (Vec2, f32) {
    let men = |wide: f32, long: f32, tall: f32| (Vec2::new(wide, long) * man(), tall * man());
    match CATALOGUE.figure(draw.look).motion.skeleton() {
        Skeleton::Foot => men(0.18, 0.18, 1.0),
        Skeleton::Mounted => men(0.25, 0.58, 1.53),
        Skeleton::Cart => men(0.47, 0.84, 1.26),
        Skeleton::Hull | Skeleton::Boat => draw.look.hull().unwrap_or_default(),
        // One is a small thing to hit from above, and swims.
        Skeleton::Fish => men(0.5, 0.75, 0.4),
        Skeleton::Beast => men(0.25, 0.58, 1.0),
        Skeleton::Still | Skeleton::Bird => (Vec2::ZERO, 0.0),
    }
}

/// How far along the ray an upright box is entered.
fn enter(ray: Ray3d, foot: Vec3, facing: f32, half: Vec2, height: f32) -> Option<f32> {
    let turn = Quat::from_rotation_y(-facing);
    let from = turn * (ray.origin - foot);
    let way = turn * *ray.direction;
    let (low, high) = (Vec3::new(-half.x, 0.0, -half.y), Vec3::new(half.x, height, half.y));
    let (mut near, mut far) = (0.0_f32, f32::INFINITY);
    for axis in 0..3 {
        if way[axis].abs() < 1e-6 {
            if from[axis] < low[axis] || from[axis] > high[axis] {
                return None;
            }
            continue;
        }
        let (a, b) = ((low[axis] - from[axis]) / way[axis], (high[axis] - from[axis]) / way[axis]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far && height > 0.0).then_some(near)
}

fn nearest(hits: impl Iterator<Item = (f32, ActorId)>) -> Option<(f32, ActorId)> {
    hits.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
}

impl ActorScene {
    pub fn figure_under(&self, ray: Ray3d) -> Option<(f32, ActorId)> {
        nearest(self.figures.iter().filter_map(|draw| {
            let (half, height) = figure_size(draw);
            Some((enter(ray, draw.at, draw.facing, half, height)?, draw.id))
        }))
    }

    pub fn structure_under(&self, ray: Ray3d) -> Option<(f32, ActorId)> {
        nearest(self.structures.iter().filter(|draw| draw.stage != Stage::Rubble).filter_map(|draw| {
            let spec = CATALOGUE.structure(draw.look);
            Some((enter(ray, draw.at, draw.facing, spec.half(), spec.height())?, draw.id))
        }))
    }

    /// Whether a building stands in the way within that reach. One the ray
    /// begins inside is not in the way.
    pub fn stands_between(&self, ray: Ray3d, reach: f32) -> bool {
        self.structures.iter().filter(|draw| draw.stage != Stage::Rubble).any(|draw| {
            let spec = CATALOGUE.structure(draw.look);
            enter(ray, draw.at, draw.facing, spec.half(), spec.height()).is_some_and(|at| at > 0.0 && at < reach)
        })
    }

    pub fn prop_under(&self, ray: Ray3d) -> Option<(f32, ActorId)> {
        nearest(self.props.iter().chain(self.standing.iter()).filter_map(|draw| {
            let spec = CATALOGUE.prop(draw.look);
            let half = Vec2::splat(spec.wide * draw.scale.x * 0.8);
            Some((enter(ray, draw.at, 0.0, half, spec.tall() * draw.scale.y)?, draw.id))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene::{FigureLook, Livery, PropDraw, StructureDraw, StructureLook};
    use super::*;

    fn down_at(target: Vec3) -> Ray3d {
        let eye = target + Vec3::new(3.0, 6.0, 7.0);
        Ray3d::new(eye, Dir3::new(target - eye).unwrap())
    }

    #[test]
    fn a_riders_head_belongs_to_the_rider_and_the_grass_beside_him_does_not() {
        let mut scene = ActorScene::default();
        let at = Vec3::new(30.0, 2.0, 30.0);
        scene.figures.push(FigureDraw::new(9, FigureLook::Knight, Livery::default(), at, 0.7));
        assert_eq!(scene.figure_under(down_at(at + Vec3::Y * man() * 1.4)).map(|hit| hit.1), Some(9));
        assert!(scene.figure_under(down_at(at + Vec3::X * 2.0)).is_none());
    }

    #[test]
    fn crowns_and_roofs_are_hit_where_they_are_drawn() {
        let mut scene = ActorScene::default();
        let at = Vec3::new(30.0, 2.0, 30.0);
        let tall = CATALOGUE.structure(StructureLook::Tower).height();
        scene.structures.push(StructureDraw::new(1, StructureLook::Tower, Livery::default(), at, 0.0));
        let turn = Quat::IDENTITY;
        let tree = at + Vec3::X * 9.0;
        scene.props.push(PropDraw { id: 2, look: "tree_conifer", at: tree, turn, scale: Vec3::ONE, tint: Vec3::ONE });
        assert_eq!(scene.structure_under(down_at(at + Vec3::Y * (tall - 0.1))).map(|hit| hit.1), Some(1));
        assert_eq!(scene.prop_under(down_at(tree + Vec3::Y * 2.4)).map(|hit| hit.1), Some(2));
        assert!(scene.prop_under(down_at(at + Vec3::Y)).is_none());
    }
}
