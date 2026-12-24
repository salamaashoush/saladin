//! Loose and standing rock where the land breaks: blocks that lean out of a
//! cliff face, crown its lip and lie in heaps at its foot.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::material::GroundMaterial;
use super::mesh::{CHUNK, CHUNKS};
use saladin_bridge::MatchScoped;
use crate::render::core::crags;
use crate::render::core::noise::{draw, noise};
use crate::render::core::sim_source::{APRON, GroundKind, LATTICE, TILES};
use crate::render::flora::plants::road_tiles;
use crate::terrain::{HeightField, bed_height_at, height_at};

const SHAPES: u32 = 7;
/// Cuts across each face of the cube a block is broken from.
const CUTS: usize = 3;

type Shape = Vec<[Vec3; 3]>;

/// A block bounded by fracture planes, about two units across.
fn shape(salt: u32) -> Shape {
    let roll = |k: i32, axis: i32| draw(k, axis, salt ^ 0x9d) * 2.0 - 1.0;
    let planes: Vec<(Vec3, f32)> = (0..13)
        .map(|k| {
            // Rock parts along its beds and at right angles to them first.
            let normal = match k {
                0..6 => {
                    let axis = Vec3::AXES[k as usize / 2] * if k % 2 == 0 { 1.0 } else { -1.0 };
                    axis + Vec3::new(roll(k, 0), roll(k, 1), roll(k, 2)) * 0.22
                }
                _ => Vec3::new(roll(k, 0), roll(k, 1), roll(k, 2)) + Vec3::splat(0.01),
            };
            (normal.normalize(), if k < 6 { 0.72 + roll(k, 3) * 0.16 } else { 0.92 + roll(k, 3) * 0.14 })
        })
        .collect();
    let surface = |direction: Vec3| {
        let reach = planes
            .iter()
            .map(|(normal, distance)| distance / direction.dot(*normal).max(1e-3))
            .fold(f32::MAX, f32::min);
        direction * reach
    };
    let mut faces = Vec::new();
    for side in 0..6 {
        let out = Vec3::AXES[side / 2] * if side % 2 == 0 { 1.0 } else { -1.0 };
        let right = Vec3::AXES[(side / 2 + 1) % 3];
        let up = out.cross(right);
        let at = |u: usize, v: usize| {
            let place = |c: usize| c as f32 / CUTS as f32 * 2.0 - 1.0;
            surface((out + right * place(u) + up * place(v)).normalize())
        };
        for v in 0..CUTS {
            for u in 0..CUTS {
                let (a, b, c, d) = (at(u, v), at(u + 1, v), at(u, v + 1), at(u + 1, v + 1));
                faces.extend([[a, b, d], [a, d, c]]);
            }
        }
    }
    faces
}

#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub at: Vec3,
    pub size: Vec3,
    pub turn: Quat,
    shape: u32,
}

/// Every block of a world.
pub fn placed(field: &HeightField) -> Vec<Block> {
    let fields = field.fields();
    let salt = fields.identity as u32 ^ 0xb10c;
    let cliff = crags::share(&fields.kind, |kind| kind == GroundKind::Cliff);
    let roads = road_tiles(fields);
    let ground = |p: Vec2| bed_height_at(field, p.x, p.y);
    let mut out = Vec::new();
    for i in 0..TILES * TILES {
        let (tx, tz) = (i % TILES, i / TILES);
        let here = cliff[(tz * 2 + 1) * LATTICE + tx * 2 + 1];
        if here < 0.03 {
            continue;
        }
        let (x, z) = (tx as i32, tz as i32);
        for k in 0..3u32 {
            let roll = |n: u32| draw(x, z, salt ^ (k * 32 + n));
            let mut at = Vec2::new(tx as f32 + roll(0), tz as f32 + roll(1)) - APRON as f32;
            let slope = Vec2::new(
                ground(at + Vec2::X * 1.5) - ground(at - Vec2::X * 1.5),
                ground(at + Vec2::Y * 1.5) - ground(at - Vec2::Y * 1.5),
            ) / 3.0;
            let uphill = slope.normalize_or_zero();
            let (above, below) = (ground(at + uphill * 3.0) - ground(at), ground(at) - ground(at - uphill * 3.0));
            // Falls come down in places, not evenly along the wall.
            let fallen = noise(at * 0.13, salt ^ 0x77);
            let foot = above > 1.2 && above > below * 1.6;
            let (chance, size) = if foot {
                at -= uphill * roll(2) * 2.6;
                ((fallen - 0.28).max(0.0) * 1.5, 0.13 + roll(3).powi(3) * 0.62)
            } else if here > 0.55 && slope.length() > 0.5 && k == 0 {
                (0.13, 0.55 + roll(3) * 0.75)
            } else if below > 1.2 && k < 2 {
                (0.16, 0.25 + roll(3).powi(2) * 0.65)
            } else {
                (0.03, 0.2 + roll(3) * 0.3)
            };
            if roll(4) >= chance {
                continue;
            }
            let tile = (at + APRON as f32).floor();
            if tile.min_element() < 0.0 || tile.max_element() >= TILES as f32 {
                continue;
            }
            let tile = tile.y as usize * TILES + tile.x as usize;
            // A man must be able to walk where the ground looks open.
            let size = if fields.kind[tile] == GroundKind::Cliff { size } else { size.min(0.27) };
            if roads[tile] || height_at(field, at.x, at.y) > ground(at) + 0.05 {
                continue;
            }
            let tall = if foot { 0.75 } else { 1.0 + roll(5) * 0.6 };
            let lean = if foot { 0.9 } else { 0.22 };
            out.push(Block {
                at: Vec3::new(at.x, ground(at) + size * if foot { 0.30 } else { 0.05 }, at.y),
                size: Vec3::new(size * (0.8 + roll(6) * 0.5), size * tall, size * (0.8 + roll(7) * 0.5)),
                turn: Quat::from_rotation_y(roll(8) * std::f32::consts::TAU)
                    * Quat::from_rotation_x((roll(9) - 0.5) * lean)
                    * Quat::from_rotation_z((roll(10) - 0.5) * lean),
                shape: (roll(11) * SHAPES as f32) as u32 % SHAPES,
            });
        }
    }
    out
}

fn merged(blocks: &[Block], shapes: &[Shape]) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for block in blocks {
        for face in &shapes[block.shape as usize] {
            let corners = face.map(|p| block.at + block.turn * (p * block.size));
            let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y);
            positions.extend(corners.map(|p| p.to_array()));
            normals.extend([normal.to_array(); 3]);
        }
    }
    let count = positions.len() as u32;
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32((0..count).collect()))
}

pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, ground: &Handle<GroundMaterial>, field: &HeightField) {
    let shapes: Vec<Shape> = (0..SHAPES).map(shape).collect();
    let mut chunks = vec![Vec::new(); CHUNKS * CHUNKS];
    for block in placed(field) {
        let cell = |v: f32| (((v + APRON as f32) / CHUNK as f32) as usize).min(CHUNKS - 1);
        chunks[cell(block.at.z) * CHUNKS + cell(block.at.x)].push(block);
    }
    for blocks in chunks.iter().filter(|blocks| !blocks.is_empty()) {
        commands.spawn((
            Mesh3d(meshes.add(merged(blocks, &shapes))),
            MeshMaterial3d(ground.clone()),
            Transform::IDENTITY,
            MatchScoped,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_closed_and_faces_outward() {
        for salt in 0..SHAPES {
            for [a, b, c] in shape(salt) {
                let normal = (b - a).cross(c - a);
                assert!(normal.dot(a + b + c) > 0.0, "shape {salt} has a face turned in");
                assert!(a.length() < 1.8, "{a}");
            }
        }
    }

    #[test]
    fn open_ground_only_collects_stones_a_man_steps_over() {
        let field = crate::terrain::HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 2))));
        let blocks = placed(&field);
        assert!(blocks.len() > 300, "{} blocks", blocks.len());
        for block in blocks {
            let tile = (block.at.xz() + APRON as f32).floor();
            let kind = field.fields().kind[tile.y as usize * TILES + tile.x as usize];
            assert!(kind == GroundKind::Cliff || block.size.max_element() < 0.5, "{block:?} on {kind:?}");
        }
    }
}
