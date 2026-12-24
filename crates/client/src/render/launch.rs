use bevy::mesh::morph::MeshMorphWeights;
use bevy::prelude::*;

#[derive(Component, Clone, Debug)]
pub struct LaunchPoint {
    pub position: Vec3,
    pub deltas: Vec<Vec3>,
}

impl LaunchPoint {
    pub fn position(&self, weights: Option<&MeshMorphWeights>) -> Vec3 {
        let Some(MeshMorphWeights::Value { weights }) = weights else {
            return self.position;
        };
        self.deltas
            .iter()
            .zip(weights)
            .fold(self.position, |point, (delta, weight)| {
                point + delta * weight
            })
    }

    pub fn scaled(mut self, scale: Vec3) -> Self {
        self.position *= scale;
        for delta in &mut self.deltas {
            *delta *= scale;
        }
        self
    }

    pub fn rotated(mut self, rotation: Quat) -> Self {
        self.position = rotation * self.position;
        for delta in &mut self.deltas {
            *delta = rotation * (*delta);
        }
        self
    }
}

#[derive(Component, Clone)]
pub struct LaunchSites(pub Vec<Vec3>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebased_weapon_launch_tracks_rig_pose_scale_and_morphs() {
        let launch = LaunchPoint {
            position: Vec3::new(0.0, 0.2, 0.4),
            deltas: vec![Vec3::new(0.0, 0.1, -0.1)],
        };
        let weights = MeshMorphWeights::Value {
            weights: vec![0.75],
        };
        let part = Transform::from_xyz(0.0, 0.7, 0.1).with_rotation(Quat::from_rotation_x(0.8));
        let root = Transform::from_xyz(14.0, 3.0, 9.0)
            .with_rotation(Quat::from_rotation_y(1.3))
            .with_scale(Vec3::splat(1.2));
        let position = root.transform_point(part.transform_point(launch.position(Some(&weights))));
        let expected = root.compute_affine() * part.compute_affine();
        assert!(position.distance(expected.transform_point3(Vec3::new(0.0, 0.275, 0.325))) < 1e-5);
        assert_eq!(launch.position(None), Vec3::new(0.0, 0.2, 0.4));
    }
}
