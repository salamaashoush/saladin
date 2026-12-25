//! The country past the drawn world. Nobody goes there; it is what the haze
//! has to fade over. It is the near country folded over the border, as the
//! shaders fold their maps, with hills rising the farther out it lies.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::material::GroundMaterial;
use super::mesh::{self, CHUNKS};
use saladin_bridge::MatchScoped;
use crate::render::core::noise::{noise, ramp};
use crate::render::core::sim_source::{APRON, LATTICE, PLAY, WorldFields};

const LOW: f32 = -(APRON as f32);
const HIGH: f32 = (PLAY + APRON) as f32;
/// Chunks of far country on every side.
const RING: isize = 5;

/// Where the folded maps read what lies at `v`.
fn folded(v: f32) -> f32 {
    if v < LOW {
        2.0 * LOW - v
    } else if v > HIGH {
        2.0 * HIGH - v
    } else {
        v
    }
}

fn outside(p: Vec2) -> f32 {
    (Vec2::splat(LOW) - p).max(p - Vec2::splat(HIGH)).max(Vec2::ZERO).length()
}

/// Height the far country stands above what it was folded from.
fn lift(fields: &WorldFields, p: Vec2) -> f32 {
    let salt = fields.identity as u32 ^ 0xfa2;
    let near = Vec2::new(folded(p.x), folded(p.y));
    let sample = |v: f32| (((v - LOW) * 2.0).round().max(0.0) as usize).min(LATTICE - 1);
    let inland = ramp(1.5, 14.0, fields.shore[sample(near.y) * LATTICE + sample(near.x)]);
    let warped = p + Vec2::new(noise(p * 0.03, salt ^ 3), noise(p * 0.03, salt ^ 4)) * 26.0;
    let ridge = (1.0 - (noise(warped * 0.016, salt ^ 5) * 2.0 - 1.0).abs()).powi(2);
    ramp(0.0, 95.0, outside(p)) * inland * (ridge * 19.0 + noise(p * 0.07, salt ^ 6) * 4.0)
}

/// The point's double across the nearest border, and how far that stands
/// above the original.
pub fn double(fields: &WorldFields, at: Vec2) -> [(Vec2, f32); 2] {
    let across = |v: f32| if v < PLAY as f32 * 0.5 { 2.0 * LOW - v } else { 2.0 * HIGH - v };
    [Vec2::new(across(at.x), at.y), Vec2::new(at.x, across(at.y))].map(|p| (p, lift(fields, p)))
}

/// A chunk's mesh turned over the border, raised by the far hills if it is land.
fn turned(mesh: &Mesh, over: [Option<f32>; 2], raised: Option<&WorldFields>) -> Option<Mesh> {
    let source = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let positions: Vec<Vec3> = source
        .iter()
        .map(|p| {
            let turn = |v: f32, border: Option<f32>| border.map_or(v, |border| 2.0 * border - v);
            let at = Vec2::new(turn(p[0], over[0]), turn(p[2], over[1]));
            Vec3::new(at.x, p[1] + raised.map_or(0.0, |fields| lift(fields, at)), at.y)
        })
        .collect();
    let flips = over[0].is_some() != over[1].is_some();
    let indices: Vec<u32> = mesh
        .indices()?
        .iter()
        .collect::<Vec<_>>()
        .as_chunks::<3>().0.iter()
        .flat_map(|t| if flips { [t[0] as u32, t[2] as u32, t[1] as u32] } else { [t[0] as u32, t[1] as u32, t[2] as u32] })
        .collect();
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices));
    out.compute_smooth_normals();
    Some(out)
}

/// Every far chunk: the near one it doubles and the borders it is folded over.
fn chunks() -> impl Iterator<Item = ([usize; 2], [Option<f32>; 2])> {
    let count = CHUNKS as isize;
    let fold = move |c: isize| {
        if c < 0 {
            (-1 - c, Some(LOW))
        } else if c >= count {
            (2 * count - 1 - c, Some(HIGH))
        } else {
            (c, None)
        }
    };
    (-RING..count + RING)
        .flat_map(move |cz| (-RING..count + RING).map(move |cx| (fold(cx), fold(cz))))
        .filter(|(x, z)| x.1.is_some() || z.1.is_some())
        .map(|(x, z)| ([x.0 as usize, z.0 as usize], [x.1, z.1]))
}

pub fn spawn<M: Material>(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<M>,
    raised: Option<&WorldFields>,
    mut near: impl FnMut(usize, usize) -> Option<Mesh>,
) {
    let mut known = bevy::platform::collections::HashMap::<[usize; 2], Option<Mesh>>::default();
    for (from, over) in chunks() {
        let source = known.entry(from).or_insert_with(|| near(from[0], from[1]));
        let Some(mesh) = source.as_ref().and_then(|mesh| turned(mesh, over, raised)) else { continue };
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::IDENTITY,
            NotShadowCaster,
            MatchScoped,
        ));
    }
}

pub fn spawn_land(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    ground: &Handle<GroundMaterial>,
    fields: &WorldFields,
    normals: &[Vec3],
) {
    spawn(commands, meshes, ground, Some(fields), |cx, cz| Some(mesh::chunk(fields, normals, cx, cz, 4)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ground::mesh::CHUNK;

    #[test]
    fn far_chunks_ring_the_near_ones_without_gap_or_overlap() {
        let mut seen = std::collections::HashSet::new();
        for (from, over) in chunks() {
            let place = |k: usize| {
                let low = LOW + (from[k] * CHUNK) as f32;
                over[k].map_or(low, |border| 2.0 * border - low - CHUNK as f32) as i32
            };
            assert!(seen.insert((place(0), place(1))));
            assert!(outside(Vec2::new(place(0) as f32 + 1.0, place(1) as f32 + 1.0)) > 0.0);
        }
        let side = CHUNKS + 2 * RING as usize;
        assert_eq!(seen.len(), side * side - CHUNKS * CHUNKS);
    }

    #[test]
    fn far_ground_faces_up_and_starts_at_the_height_of_the_near() {
        let field = crate::terrain::HeightField::new(std::sync::Arc::new(crate::render::core::sim_source::read_world(&crate::render::core::sim_source::laid(11, 2))));
        let fields = field.fields();
        let normals = mesh::normals(&fields.ground);
        for (from, over) in chunks().step_by(17) {
            let mesh = turned(&mesh::chunk(fields, &normals, from[0], from[1], 4), over, Some(fields)).unwrap();
            let positions: Vec<Vec3> =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap().iter().map(|p| Vec3::from(*p)).collect();
            for t in mesh.indices().unwrap().iter().collect::<Vec<_>>().as_chunks::<3>().0 {
                assert!((positions[t[1]] - positions[t[0]]).cross(positions[t[2]] - positions[t[0]]).y > 0.0);
            }
            for p in positions.iter().filter(|p| outside(p.xz()) == 0.0) {
                assert!((p.y - crate::terrain::bed_height_at(&field, p.x, p.z)).abs() < 1e-3);
            }
        }
    }
}
