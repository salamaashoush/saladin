//! The baked plants and rocks of a landscape, at three levels of detail.

use std::path::PathBuf;

use bevy::camera::visibility::{NoCpuCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

use super::plants::PlantMaterial;
use crate::camera::CameraState;
use crate::render::sky::light_rig::SHADOW_STAND_INS;

/// Surface class of a leaf in the baked models.
const LEAF: f32 = 7.0;

/// View sizes at which a model gives way to its next level.
const MIDDLING: f32 = 21.0;
const FAR: f32 = 42.0;
/// View size past which hedges and most shrubs are specks between the men
/// rather than plants.
const VAST: f32 = 60.0;

/// Meshes for near, middling and far views.
#[derive(Component, Clone, Debug)]
pub struct Levels(pub [Handle<Mesh>; 3]);

/// The last level of `choose_level` something small is still drawn at.
#[derive(Component)]
pub struct UpTo(pub usize);

#[derive(Clone, Debug)]
pub struct Model {
    pub name: &'static str,
    pub drawn: Levels,
    /// What the sun sees of it.
    pub shade: Levels,
    /// Tiles from its foot to its top, as the file has it.
    pub tall: f32,
    /// What the file has to be multiplied by to stand at its real size.
    pub grown: f32,
}

impl Model {
    /// `massive` crowns throw the shadow of a single lump in far views.
    pub fn load(name: &'static str, massive: bool, meshes: &mut Assets<Mesh>) -> Option<Self> {
        let near = level(name, 0)?;
        let positions = near.attribute(Mesh::ATTRIBUTE_POSITION).and_then(VertexAttributeValues::as_float3)?;
        let tall = positions.iter().map(|p| p[1]).fold(0.05, f32::max);
        let middling = level(name, 1)?;
        let far = level(name, 2);
        let cheapest = far.as_ref().unwrap_or(&middling);
        let lump = blot(cheapest).filter(|_| massive).map(|mesh| meshes.add(mesh));
        let near = meshes.add(near);
        let middling = meshes.add(middling);
        let far = far.map_or_else(|| middling.clone(), |mesh| meshes.add(mesh));
        let lump = lump.unwrap_or_else(|| far.clone());
        Some(Self {
            name,
            shade: Levels([far.clone(), far.clone(), lump]),
            drawn: Levels([near, middling, far]),
            tall,
            grown: 1.0,
        })
    }

    pub fn body(&self, material: &Handle<PlantMaterial>, transform: Transform) -> impl Bundle + use<> {
        (
            Mesh3d(self.drawn.0[2].clone()),
            self.drawn.clone(),
            MeshMaterial3d(material.clone()),
            transform,
            NotShadowCaster,
            NoCpuCulling,
        )
    }

    /// The body that stands in for the model where the sun looks.
    pub fn shadow(&self, material: &Handle<PlantMaterial>, transform: Transform) -> impl Bundle + use<> {
        (
            Mesh3d(self.shade.0[2].clone()),
            self.shade.clone(),
            NoCpuCulling,
            MeshMaterial3d(material.clone()),
            transform,
            RenderLayers::layer(SHADOW_STAND_INS),
        )
    }
}

fn read(path: &std::path::Path) -> Option<Mesh> {
    let bytes = std::fs::read(path).ok()?;
    let glb = gltf::Gltf::from_slice(&bytes).ok()?;
    let blob = glb.blob.as_deref()?;
    let primitive = glb.meshes().next()?.primitives().next()?;
    mesh_from_primitive(&primitive, blob)
}

fn mesh_from_primitive(prim: &gltf::Primitive<'_>, blob: &[u8]) -> Option<Mesh> {
    let reader = prim.reader(|buffer| match buffer.source() {
        gltf::buffer::Source::Bin => Some(blob),
        gltf::buffer::Source::Uri(_) => None,
    });

    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    let normals: Vec<[f32; 3]> = reader.read_normals()?.collect();
    let indices: Vec<u32> = reader.read_indices()?.into_u32().collect();

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    if let Some(uvs) = reader.read_tex_coords(0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs.into_f32().collect::<Vec<_>>());
    }
    if let Some(uvs) = reader.read_tex_coords(1) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uvs.into_f32().collect::<Vec<_>>());
    }
    if let Some(colors) = reader.read_colors(0) {
        let colors: Vec<[f32; 4]> = colors.into_rgba_f32().collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    mesh.insert_indices(Indices::U32(indices));
    Some(mesh)
}

/// A lone monument, which has one level only.
pub fn baked(name: &str) -> Option<Mesh> {
    let path = crate::asset_root().join("models_v2/props").join(format!("{name}.glb"));
    let mesh = read(&path);
    if mesh.is_none() {
        warn!("no model for {name} at {}", path.display());
    }
    mesh
}

pub fn file(name: &str, level: usize) -> PathBuf {
    let ending = if level == 0 { String::new() } else { format!("_lod{level}") };
    crate::asset_root().join("models_v2/props").join(format!("{name}{ending}.glb"))
}

fn level(name: &str, level: usize) -> Option<Mesh> {
    trimmed(read(&file(name, level))?)
}

/// Only what the plant shader reads. Alpha tells it leaf from wood.
fn trimmed(mesh: Mesh) -> Option<Mesh> {
    let Some(VertexAttributeValues::Float32x2(classes)) = mesh.attribute(Mesh::ATTRIBUTE_UV_1) else { return None };
    let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { return None };
    let colors: Vec<[f32; 4]> =
        colors.iter().zip(classes).map(|([r, g, b, _], class)| [*r, *g, *b, f32::from(u8::from(class[0] == LEAF))]).collect();
    Some(
        Mesh::new(mesh.primitive_topology(), RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, mesh.attribute(Mesh::ATTRIBUTE_NORMAL)?.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_indices(mesh.indices()?.clone()),
    )
}

/// A lump on a stick, about as wide as the crown it stands for.
fn blot(mesh: &Mesh) -> Option<Mesh> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(VertexAttributeValues::as_float3)?;
    let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { return None };
    let leaves: Vec<Vec3> = positions.iter().zip(colors).filter(|(_, color)| color[3] > 0.5).map(|(p, _)| Vec3::from(*p)).collect();
    if leaves.is_empty() {
        return None;
    }
    let centre = leaves.iter().sum::<Vec3>() / leaves.len() as f32;
    let (low, high) = leaves.iter().fold((Vec3::MAX, Vec3::MIN), |(low, high), p| (low.min(*p), high.max(*p)));
    // Measured as if the crown were as tall as wide, or a slim one would bulge.
    let shape = (high - low).max(Vec3::splat(1e-3));
    let ball = Sphere::new(1.0).mesh().ico(1).expect("a coarse sphere has few vertices");
    let directions = ball.attribute(Mesh::ATTRIBUTE_POSITION).and_then(VertexAttributeValues::as_float3)?;
    let surface: Vec<[f32; 3]> = directions
        .iter()
        .map(|direction| {
            let direction = Vec3::from(*direction);
            let toward = leaves.iter().map(|p| (*p - centre) / shape).filter(|arm| arm.normalize_or_zero().dot(direction) > 0.8);
            let (sum, count) = toward.fold((0.0, 0.0), |(sum, count), arm| (sum + arm.length(), count + 1.0f32));
            (centre + shape * direction * sum / count.max(1.0) * 0.9).to_array()
        })
        .collect();
    let corners = surface.len() as u32;
    let width = centre.y * 0.07;
    let ring = |y: f32| [(-width, -width), (width, -width), (width, width), (-width, width)].map(|(x, z)| [x, y, z]);
    let faces: Vec<u32> = ball.indices()?.iter().map(|i| i as u32).collect();
    let stick = (0..4u32).flat_map(|i| {
        let j = (i + 1) % 4;
        [i, i + 4, j, j, i + 4, j + 4].map(|k| k + corners)
    });
    let positions = [surface, ring(0.0).to_vec(), ring(centre.y).to_vec()].concat();
    let count = positions.len();
    Some(
        Mesh::new(mesh.primitive_topology(), mesh.asset_usage)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.1f32, 0.1, 0.05, 0.0]; count])
            .with_inserted_indices(Indices::U32(faces.into_iter().chain(stick).collect())),
    )
}

pub fn choose_level(
    camera: Res<CameraState>,
    mut shown: Local<Option<usize>>,
    mut models: ParamSet<(Query<(&Levels, &mut Mesh3d), Changed<Levels>>, Query<(&Levels, &mut Mesh3d)>)>,
    mut brief: Query<(&mut Visibility, Ref<UpTo>)>,
) {
    let level = [MIDDLING, FAR, VAST].into_iter().filter(|view| camera.view_size > *view).count();
    let moved = *shown != Some(level);
    *shown = Some(level);
    for (mut visibility, last) in &mut brief {
        if moved || last.is_added() {
            visibility.set_if_neq(if level > last.0 { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
    let show = |(levels, mut mesh): (&Levels, Mut<Mesh3d>)| {
        mesh.set_if_neq(Mesh3d(levels.0[level.min(2)].clone()));
    };
    if moved {
        models.p1().iter_mut().for_each(show);
    } else {
        models.p0().iter_mut().for_each(show);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(mesh: &Mesh) -> (usize, Vec3) {
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let low = positions.iter().fold(Vec3::MAX, |a, p| a.min(Vec3::from(*p)));
        let high = positions.iter().fold(Vec3::MIN, |a, p| a.max(Vec3::from(*p)));
        (mesh.indices().unwrap().len() / 3, high - low)
    }

    #[test]
    fn a_lump_throws_about_the_shadow_of_its_crown() {
        for name in ["tree_broadleaf_1", "tree_cypress_1", "tree_cedar_1", "prop_shrub_1"] {
            let crown = level(name, 2).expect("the trees are baked");
            let lump = blot(&crown).unwrap();
            let ((many, wide), (few, still_wide)) = (size(&crown), size(&lump));
            assert!(few <= 100 && few < many, "{name}: {few} triangles for {many}");
            let share = still_wide / wide;
            assert!(share.x > 0.6 && share.x < 1.1 && share.z > 0.6 && share.z < 1.1, "{name}: {still_wide} for {wide}");
        }
    }

    #[test]
    fn only_leaves_are_marked_as_leaves() {
        let share = |name| {
            let mesh = level(name, 0).unwrap();
            let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
            colors.iter().filter(|color| color[3] > 0.5).count() as f32 / colors.len() as f32
        };
        assert!(share("tree_olive_1") > 0.5 && share("tree_olive_1") < 1.0);
        assert_eq!(share("drywall_1"), 0.0);
    }
}
