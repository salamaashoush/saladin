use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::render::core::sim_source::{LATTICE, TILES, WorldFields, lattice_at};
use crate::terrain::HeightField;

/// Tiles along a chunk's edge.
pub const CHUNK: usize = 32;
pub const CHUNKS: usize = TILES / CHUNK;

/// Normal at a point of the full lattice, so every level of detail shades alike.
fn normal(ground: &[f32], x: usize, z: usize) -> Vec3 {
    let last = LATTICE - 1;
    let (x0, x1, z0, z1) = (x.saturating_sub(1), (x + 1).min(last), z.saturating_sub(1), (z + 1).min(last));
    let dx = (ground[z * LATTICE + x1] - ground[z * LATTICE + x0]) / ((x1 - x0) as f32 * 0.5);
    let dz = (ground[z1 * LATTICE + x] - ground[z0 * LATTICE + x]) / ((z1 - z0) as f32 * 0.5);
    Vec3::new(-dx, 1.0, -dz).normalize()
}

/// Two triangles facing up, split from the low to the high corner or across.
pub fn cell(a: u32, b: u32, c: u32, d: u32, split: bool) -> [u32; 6] {
    if split { [a, c, d, a, d, b] } else { [a, c, b, b, c, d] }
}

/// One chunk drawn with every `step`-th lattice sample.
pub fn chunk(field: &HeightField, cx: usize, cz: usize, step: usize) -> Mesh {
    let ground = field.ground();
    let side = CHUNK * 2 / step + 1;
    let start = (cx * CHUNK * 2, cz * CHUNK * 2);
    let mut positions = Vec::with_capacity(side * side);
    let mut directions = Vec::with_capacity(side * side);
    for z in 0..side {
        for x in 0..side {
            let (gx, gz) = (start.0 + x * step, start.1 + z * step);
            let i = gz * LATTICE + gx;
            positions.push([lattice_at(gx), ground[i], lattice_at(gz)]);
            directions.push(normal(ground, gx, gz));
        }
    }
    let split = |x: usize, z: usize| {
        if step == 1 {
            return field.split()[(start.1 + z) * (LATTICE - 1) + start.0 + x];
        }
        let height = |x: usize, z: usize| positions[z * side + x][1];
        (height(x, z) - height(x + 1, z + 1)).abs() <= (height(x + 1, z) - height(x, z + 1)).abs()
    };
    let mut indices = Vec::with_capacity((side - 1) * (side - 1) * 6);
    for z in 0..side - 1 {
        for x in 0..side - 1 {
            let a = (z * side + x) as u32;
            indices.extend(cell(a, a + 1, a + side as u32, a + side as u32 + 1, split(x, z)));
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, directions)
        .with_inserted_indices(Indices::U32(indices))
}

/// A whole-tile stand-in that throws a chunk's shadow. It never rises above
/// the drawn ground, so the ground cannot shade itself through it.
pub fn shadow_proxy(field: &HeightField, cx: usize, cz: usize) -> Mesh {
    let side = CHUNK + 1;
    let start = (cx * CHUNK * 2, cz * CHUNK * 2);
    let ground = field.ground();
    let at = |x: usize, z: usize| ground[z.min(LATTICE - 1) * LATTICE + x.min(LATTICE - 1)];
    let mut positions = Vec::with_capacity(side * side);
    for z in 0..side {
        for x in 0..side {
            let (gx, gz) = (start.0 + x * 2, start.1 + z * 2);
            let here = at(gx, gz);
            let mut low = here;
            for (dx, dz) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let near = |reach: isize| {
                    at(gx.saturating_add_signed(dx * reach), gz.saturating_add_signed(dz * reach))
                };
                let bulge = (here + near(2)) * 0.5 - near(1);
                low = low.min(here - bulge.max(0.0));
            }
            positions.push([lattice_at(gx), low - 0.03, lattice_at(gz)]);
        }
    }
    let mut indices = Vec::with_capacity(CHUNK * CHUNK * 6);
    for z in 0..CHUNK {
        for x in 0..CHUNK {
            let a = z * side + x;
            let height = |i: usize| positions[i][1];
            let split = (height(a) - height(a + side + 1)).abs() <= (height(a + 1) - height(a + side)).abs();
            indices.extend(cell(a as u32, a as u32 + 1, (a + side) as u32, (a + side + 1) as u32, split));
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices))
}

/// Whether any of a chunk stands clear of the water.
pub fn has_land(fields: &WorldFields, cx: usize, cz: usize) -> bool {
    let (x0, z0) = (cx * CHUNK * 2, cz * CHUNK * 2);
    (z0..=z0 + CHUNK * 2).any(|z| fields.shore[z * LATTICE + x0..=z * LATTICE + x0 + CHUNK * 2].iter().any(|s| *s >= 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::core::sim_source::read_world;

    fn faces(mesh: &Mesh) -> Vec<[Vec3; 3]> {
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        indices.as_chunks::<3>().0.iter().map(|t| [0, 1, 2].map(|k| Vec3::from(positions[t[k]]))).collect()
    }

    #[test]
    fn the_drawn_ground_faces_up_and_is_the_ground_things_stand_on() {
        let field = HeightField::new(std::sync::Arc::new(read_world(&crate::render::core::sim_source::laid(8, 2))));
        for (cx, cz) in [(0, 0), (3, 5), (6, 6), (13, 13)] {
            for step in [1, 2] {
                let faces = faces(&chunk(&field, cx, cz, step));
                assert_eq!(faces.len(), (CHUNK * 2 / step).pow(2) * 2);
                for [a, b, c] in faces {
                    assert!((b - a).cross(c - a).y > 0.0, "a face points down at {a}");
                    if step == 1 {
                        let p = (a + b + c) / 3.0;
                        let stood = crate::terrain::bed_height_at(&field, p.x, p.z);
                        assert!((stood - p.y).abs() < 1e-3, "feet at {stood}, ground at {}", p.y);
                    }
                }
            }
        }
    }

    #[test]
    fn neighbouring_chunks_share_their_edge() {
        let mut field = HeightField::new(std::sync::Arc::new(read_world(&crate::render::core::sim_source::laid(4, 0))));
        let border_tile = (5 * CHUNK) as i32 - crate::render::core::sim_source::APRON as i32;
        field.dig(&(-2..2).map(|x| ((border_tile + x, border_tile + 9), crate::terrain::Spade { deep: 0.7, toward: None })).collect());
        let edge = |mesh: &Mesh, x: f32| {
            let mut points: Vec<_> = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap()
                .iter().filter(|p| p[0] == x).map(|p| p.map(f32::to_bits)).collect();
            points.sort();
            points
        };
        let border = lattice_at(5 * CHUNK * 2);
        for step in [1, 2] {
            let (left, right) = (chunk(&field, 4, 5, step), chunk(&field, 5, 5, step));
            assert_eq!(edge(&left, border), edge(&right, border));
        }
    }

    #[test]
    fn a_shadow_proxy_hides_under_the_ground_it_stands_in_for() {
        let field = HeightField::new(std::sync::Arc::new(read_world(&crate::render::core::sim_source::laid(11, 2))));
        let mut proud = 0;
        let mut total = 0;
        for (cx, cz) in [(4, 4), (7, 6), (9, 9)] {
            for [a, b, c] in faces(&shadow_proxy(&field, cx, cz)) {
                for p in [a, b, c, (a + b) * 0.5, (b + c) * 0.5, (c + a) * 0.5] {
                    total += 1;
                    proud += usize::from(p.y > crate::terrain::bed_height_at(&field, p.x, p.z) + 1e-3);
                }
            }
        }
        assert!(proud * 100 < total, "{proud} of {total} points stand proud");
    }
}
