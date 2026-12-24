//! The baked plants and stones, read straight into meshes this module can thin.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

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

pub fn baked(name: &str) -> Option<Mesh> {
    let path = crate::asset_root().join("models/props").join(format!("{name}.glb"));
    let mesh = read(&path);
    if mesh.is_none() {
        warn!("no model for {name} at {}", path.display());
    }
    mesh
}
