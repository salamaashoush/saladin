use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::render::core::sim_source::{LATTICE, WorldFields, lattice_at};
use crate::render::ground::mesh::{CHUNK, cell};

/// Half tiles the sheet reaches in under the banks.
const TUCK: usize = 3;

/// Water level on every wet sample and a short way into the banks around it;
/// NaN where there is no water near.
pub fn levels(fields: &WorldFields) -> Vec<f32> {
    let mut levels: Vec<f32> =
        fields.water.iter().zip(&fields.shore).map(|(level, shore)| if *shore < 0.0 { *level } else { f32::NAN }).collect();
    let mut edge: Vec<usize> = (0..levels.len()).filter(|i| !levels[*i].is_nan()).collect();
    for _ in 0..TUCK {
        let mut reached = Vec::new();
        for i in edge {
            let (x, z) = (i % LATTICE, i / LATTICE);
            for dz in -1..=1isize {
                for dx in -1..=1isize {
                    let (Some(nx), Some(nz)) = (x.checked_add_signed(dx), z.checked_add_signed(dz)) else { continue };
                    if nx >= LATTICE || nz >= LATTICE {
                        continue;
                    }
                    let j = nz * LATTICE + nx;
                    if levels[j].is_nan() {
                        // Where two levels meet the lower one wins, or the
                        // upper would hang in the air past its bank.
                        reached.push((j, levels[i]));
                    }
                }
            }
        }
        for (j, level) in &reached {
            levels[*j] = if levels[*j].is_nan() { *level } else { levels[*j].min(*level) };
        }
        edge = reached.into_iter().map(|(j, _)| j).collect();
        edge.sort_unstable();
        edge.dedup();
    }
    levels
}

pub fn sheet(fields: &WorldFields, levels: &[f32], cx: usize, cz: usize) -> Option<Mesh> {
    const SIDE: usize = CHUNK * 2;
    let (x0, z0) = (cx * SIDE, cz * SIDE);
    let at = |x: usize, z: usize| (z0 + z) * LATTICE + x0 + x;
    let level = levels[at(0, 0)];
    let open = (0..=SIDE).all(|z| (0..=SIDE).all(|x| fields.shore[at(x, z)] < 0.0 && levels[at(x, z)] == level));
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    if open {
        // Open water is one flat fan that still owns every vertex its
        // neighbours have along the shared edges.
        let middle = SIDE / 2;
        positions.push([lattice_at(x0 + middle), level, lattice_at(z0 + middle)]);
        let rim = (0..SIDE).map(|i| (0, i))
            .chain((0..SIDE).map(|i| (i, SIDE)))
            .chain((0..SIDE).map(|i| (SIDE, SIDE - i)))
            .chain((0..SIDE).map(|i| (SIDE - i, 0)));
        positions.extend(rim.map(|(x, z)| [lattice_at(x0 + x), level, lattice_at(z0 + z)]));
        let count = positions.len() as u32 - 1;
        indices.extend((0..count).flat_map(|i| [0, i + 1, (i + 1) % count + 1]));
    } else {
        let mut index = vec![u32::MAX; (SIDE + 1) * (SIDE + 1)];
        for z in 0..SIDE {
            for x in 0..SIDE {
                let corners = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)];
                if corners.iter().any(|(x, z)| levels[at(*x, *z)].is_nan()) {
                    continue;
                }
                let [a, b, c, d] = corners.map(|(x, z)| {
                    let slot = &mut index[z * (SIDE + 1) + x];
                    if *slot == u32::MAX {
                        *slot = positions.len() as u32;
                        positions.push([lattice_at(x0 + x), levels[at(x, z)], lattice_at(z0 + z)]);
                    }
                    *slot
                });
                indices.extend(cell(a, b, c, d, (x + z) % 2 == 0));
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; positions.len()])
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_indices(Indices::U32(indices)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::core::sim_source::read_world;
    use crate::render::ground::mesh::CHUNKS;

    #[test]
    fn the_sheet_faces_up_and_covers_all_the_water() {
        let fields = read_world(&crate::render::core::sim_source::laid(11, 3));
        let levels = levels(&fields);
        let mut covered = vec![false; LATTICE * LATTICE];
        let mut open = 0;
        for cz in 0..CHUNKS {
            for cx in 0..CHUNKS {
                let Some(mesh) = sheet(&fields, &levels, cx, cz) else { continue };
                let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
                let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
                for t in indices.as_chunks::<3>().0 {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(positions[i]));
                    assert!((b - a).cross(c - a).y > 0.0);
                }
                if positions.len() == CHUNK * 8 + 1 {
                    open += 1;
                    for z in 0..=CHUNK * 2 {
                        let row = (cz * CHUNK * 2 + z) * LATTICE + cx * CHUNK * 2;
                        covered[row..=row + CHUNK * 2].fill(true);
                    }
                }
                for p in positions {
                    let place = |v: f32| ((v - lattice_at(0)) * 2.0) as usize;
                    covered[place(p[2]) * LATTICE + place(p[0])] = true;
                }
            }
        }
        assert!(open > 0, "open sea is drawn cheaply");
        assert!((0..covered.len()).all(|i| covered[i] || fields.shore[i] >= 0.0), "every wet sample lies under the sheet");
    }
}
