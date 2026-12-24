//! How large things look, for choosing a level of detail.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::camera::GameCamera;

#[derive(SystemParam)]
pub struct Lens<'w, 's> {
    camera: Query<'w, 's, (&'static Camera, &'static GlobalTransform, &'static Projection), With<GameCamera>>,
}

#[derive(Clone, Copy)]
pub struct Eye {
    pub at: Vec3,
    pub toward: Vec3,
    /// Pixels a one-tile object covers at a distance of one tile.
    pub focal: f32,
    /// Lines in the picture.
    pub lines: f32,
}

impl Lens<'_, '_> {
    pub fn eye(&self) -> Option<Eye> {
        let (camera, transform, projection) = self.camera.single().ok()?;
        let Projection::Perspective(lens) = projection else { return None };
        let height = camera.physical_viewport_size().map_or(1080.0, |s| s.y as f32);
        Some(Eye {
            at: transform.translation(),
            toward: transform.forward().into(),
            focal: height * 0.5 / (lens.fov * 0.5).tan(),
            lines: height,
        })
    }
}

impl Eye {
    pub fn pixels(&self, at: Vec3, size: f32) -> f32 {
        size * self.focal / (at - self.at).dot(self.toward).max(0.5)
    }

    /// The same, as if the picture were 1080 lines high.
    pub fn lines_of_1080(&self, at: Vec3, size: f32) -> f32 {
        self.pixels(at, size) * 1080.0 / self.lines
    }
}

/// The level for an apparent size, leaving the present one only once the size
/// is clearly past the border.
pub fn level<const N: usize>(pixels: f32, borders: [f32; N], present: usize) -> usize {
    let ideal = |scale: f32| borders.iter().take_while(|b| pixels * scale < **b).count();
    let (finer, coarser) = (ideal(1.15), ideal(0.87));
    present.clamp(finer, coarser)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_on_a_border_does_not_flicker_between_levels() {
        let borders = [100.0, 40.0, 10.0];
        assert_eq!(level(500.0, borders, 3), 0);
        assert_eq!(level(5.0, borders, 0), 3);
        assert_eq!(level(101.0, borders, 1), 1);
        assert_eq!(level(99.0, borders, 0), 0);
        assert_eq!(level(60.0, borders, 0), 1);
    }
}
