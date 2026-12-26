use bevy::prelude::*;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::render::core::sim_source::{APRON, LATTICE, WorldFields};

/// The land as it is drawn, for everything that has to stand on it.
#[derive(Resource, Clone)]
pub struct HeightField {
    fields: Arc<WorldFields>,
    /// The ground of `fields` with what has been dug taken out of it.
    ground: Arc<Vec<f32>>,
}

/// A lattice cell and the weights of its corners under the triangle a point
/// falls in.
struct Foot {
    corners: [usize; 3],
    weights: [f32; 3],
}

impl Foot {
    fn blend(&self, values: &[f32]) -> f32 {
        (0..3).map(|k| values[self.corners[k]] * self.weights[k]).sum()
    }
}

impl HeightField {
    pub fn new(fields: Arc<WorldFields>) -> Self {
        let ground = Arc::new(fields.ground.clone());
        Self { fields, ground }
    }

    /// Lattice heights of the ground as it is now.
    pub fn ground(&self) -> &[f32] {
        &self.ground
    }

    /// Takes earth out along these tiles, each so far down, and puts back what
    /// was out before. A tile falls away from its edges to its middle, and runs
    /// on level into the next one that is dug.
    pub fn dig(&mut self, tiles: &BTreeMap<(i32, i32), f32>) {
        let mut ground = self.fields.ground.clone();
        let deep = |x: i32, z: i32| tiles.get(&(x, z)).copied().unwrap_or(0.0);
        for &(x, z) in tiles.keys() {
            let (gx, gz) = ((x + APRON as i32) * 2, (z + APRON as i32) * 2);
            for (dx, dz) in (0..=2).flat_map(|dz| (0..=2).map(move |dx| (dx, dz))) {
                // The tiles that meet in this point: one, two or four.
                let (xs, zs) = ([x - i32::from(dx == 0), x + i32::from(dx == 2)], [z - i32::from(dz == 0), z + i32::from(dz == 2)]);
                let least = xs.iter().flat_map(|&x| zs.map(|z| deep(x, z))).fold(f32::MAX, f32::min);
                let (i, j) = (gx + dx, gz + dz);
                if (0..LATTICE as i32).contains(&i) && (0..LATTICE as i32).contains(&j) {
                    let at = j as usize * LATTICE + i as usize;
                    ground[at] = self.fields.ground[at] - least;
                }
            }
        }
        self.ground = Arc::new(ground);
    }

    pub fn fields(&self) -> &Arc<WorldFields> {
        &self.fields
    }

    fn foot(&self, x: f32, z: f32) -> Foot {
        let last = (LATTICE - 1) as f32;
        let place = |v: f32| ((v + APRON as f32) * 2.0).clamp(0.0, last);
        let (u, v) = (place(x), place(z));
        let (cx, cz) = ((u as usize).min(LATTICE - 2), (v as usize).min(LATTICE - 2));
        let (u, v) = (u - cx as f32, v - cz as f32);
        let a = cz * LATTICE + cx;
        let (b, c, d) = (a + 1, a + LATTICE, a + LATTICE + 1);
        let (corners, weights) = if self.fields.split[cz * (LATTICE - 1) + cx] {
            if u >= v { ([a, b, d], [1.0 - u, u - v, v]) } else { ([a, c, d], [1.0 - v, v - u, u]) }
        } else if u + v <= 1.0 {
            ([a, b, c], [1.0 - u - v, u, v])
        } else {
            ([d, b, c], [u + v - 1.0, 1.0 - v, 1.0 - u])
        };
        Foot { corners, weights }
    }
}

/// Height of what the camera sees at (x, z): the water surface where there is
/// water, the ground elsewhere.
pub fn height_at(field: &HeightField, x: f32, z: f32) -> f32 {
    let foot = field.foot(x, z);
    let ground = foot.blend(&field.ground);
    if foot.blend(&field.fields.shore) >= 0.0 {
        return ground;
    }
    ground.max(foot.blend(&field.fields.water))
}

/// Height of the ground itself, under water where there is water.
pub fn bed_height_at(field: &HeightField, x: f32, z: f32) -> f32 {
    field.foot(x, z).blend(&field.ground)
}

/// Level of the water at (x, z), also where a beach rises out of it.
pub fn water_height_at(field: &HeightField, x: f32, z: f32) -> f32 {
    field.foot(x, z).blend(&field.fields.water)
}

fn slope_normal(height: impl Fn(f32, f32) -> f32, x: f32, z: f32) -> Vec3 {
    let e = 0.6;
    let dx = height(x + e, z) - height(x - e, z);
    let dz = height(x, z + e) - height(x, z - e);
    Vec3::new(-dx, 2.0 * e, -dz).normalize()
}

pub fn normal_at(field: &HeightField, x: f32, z: f32) -> Vec3 {
    slope_normal(|x, z| height_at(field, x, z), x, z)
}

pub fn bed_normal_at(field: &HeightField, x: f32, z: f32) -> Vec3 {
    slope_normal(|x, z| bed_height_at(field, x, z), x, z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::core::sim_source::{laid, read_world};

    #[test]
    fn a_boat_floats_on_the_surface_and_wades_on_the_bed() {
        let field = HeightField::new(Arc::new(read_world(&laid(1, 1))));
        let fields = field.fields();
        let mut wet = 0;
        for i in (0..LATTICE * LATTICE).step_by(37) {
            let (x, z) = ((i % LATTICE) as f32 * 0.5 - APRON as f32, (i / LATTICE) as f32 * 0.5 - APRON as f32);
            let (surface, bed) = (height_at(&field, x, z), bed_height_at(&field, x, z));
            assert!((bed - fields.ground[i]).abs() < 1e-4, "a lattice sample answers with itself");
            assert!(surface >= bed - 1e-4);
            wet += usize::from(surface > bed + 0.1);
        }
        assert!(wet > 1000);
    }

    #[test]
    fn a_ditch_runs_on_between_its_tiles_and_leaves_its_banks_alone() {
        let mut field = HeightField::new(Arc::new(read_world(&laid(1, 1))));
        let was = field.clone();
        field.dig(&[((100, 90), 0.7), ((101, 90), 0.7), ((101, 91), 0.7)].into());
        let down = |x: f32, z: f32| bed_height_at(&was, x, z) - bed_height_at(&field, x, z);
        for (x, z) in [(100.5, 90.5), (101.0, 90.5), (101.5, 90.5), (101.5, 91.0), (101.5, 91.5)] {
            assert!((down(x, z) - 0.7).abs() < 1e-3, "{x} {z}: {}", down(x, z));
        }
        for (x, z) in [(100.5, 90.0), (100.0, 90.5), (101.0, 91.0), (102.0, 90.5), (101.5, 92.0), (99.0, 90.5)] {
            assert!(down(x, z).abs() < 1e-3, "{x} {z}: {}", down(x, z));
        }
        field.dig(&BTreeMap::new());
        assert_eq!(field.ground(), was.ground(), "filled in again");
    }

    #[test]
    fn heights_between_samples_lie_on_the_drawn_triangles() {
        let field = HeightField::new(Arc::new(read_world(&laid(4, 0))));
        let ground = &field.fields().ground;
        for i in 0..4000usize {
            let (cx, cz) = (i * 7 % (LATTICE - 1), i * 31 % (LATTICE - 1));
            let a = cz * LATTICE + cx;
            let split = field.fields().split[cz * (LATTICE - 1) + cx];
            let middle = if split { (ground[a] + ground[a + LATTICE + 1]) * 0.5 } else { (ground[a + 1] + ground[a + LATTICE]) * 0.5 };
            let at = |v: usize| (v as f32 + 0.5) * 0.5 - APRON as f32;
            assert!((bed_height_at(&field, at(cx), at(cz)) - middle).abs() < 1e-3);
        }
    }
}
