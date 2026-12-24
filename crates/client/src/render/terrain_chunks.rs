use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

const EDGE: i32 = 32;

#[derive(Component)]
pub struct TerrainChunk;

pub fn casts_shadows(mesh: &Mesh) -> bool {
    match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(fields)) => fields.iter().any(|uv| uv[1] > 0.0),
        _ => true,
    }
}

fn selected(values: &VertexAttributeValues, vertices: &[usize]) -> VertexAttributeValues {
    macro_rules! select_values {
        ($($variant:ident),+ $(,)?) => {
            match values { $(VertexAttributeValues::$variant(data) =>
                VertexAttributeValues::$variant(vertices.iter().map(|&index| data[index]).collect()),)+ }
        };
    }
    select_values!(Uint8, Uint8x2, Uint8x4, Sint8, Sint8x2, Sint8x4,
        Unorm8, Unorm8x2, Unorm8x4, Snorm8, Snorm8x2, Snorm8x4,
        Uint16, Uint16x2, Uint16x4, Sint16, Sint16x2, Sint16x4,
        Unorm16, Unorm16x2, Unorm16x4, Snorm16, Snorm16x2, Snorm16x4,
        Float16, Float16x2, Float16x4, Float32, Float32x2, Float32x3, Float32x4,
        Uint32, Uint32x2, Uint32x3, Uint32x4, Sint32, Sint32x2, Sint32x3, Sint32x4,
        Float64, Float64x2, Float64x3, Float64x4, Unorm10_10_10_2, Unorm8x4Bgra)
}

pub fn partition(mesh: Mesh) -> Vec<Mesh> {
    assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(VertexAttributeValues::as_float3)
        .expect("terrain has world positions");
    let low = positions.iter().fold(Vec3::splat(f32::INFINITY), |a, p| a.min(Vec3::from(*p)));
    let high = positions.iter().fold(Vec3::splat(f32::NEG_INFINITY), |a, p| a.max(Vec3::from(*p)));
    let origin = (low.xz() / EDGE as f32).floor() * EDGE as f32;
    let extent = ((high.xz() - origin) / EDGE as f32).ceil().max(Vec2::ONE).as_uvec2();
    let mut bins: Vec<Vec<u32>> = (0..extent.x as usize * extent.y as usize).map(|_| Vec::new()).collect();
    let mut indices = mesh.indices().expect("terrain has indexed triangles").iter();
    while let Some(a) = indices.next() {
        let b = indices.next().expect("complete terrain triangle");
        let c = indices.next().expect("complete terrain triangle");
        let center = (Vec3::from(positions[a]) + Vec3::from(positions[b]) + Vec3::from(positions[c])) / 3.0;
        let cell = ((center.xz() - origin) / EDGE as f32).floor()
            .clamp(Vec2::ZERO, extent.as_vec2() - Vec2::ONE).as_uvec2();
        bins[cell.y as usize * extent.x as usize + cell.x as usize].extend([a as u32, b as u32, c as u32]);
    }
    let mut remap = vec![u32::MAX; positions.len()];
    let mut source = Vec::new();
    let mut chunks = Vec::new();
    for mut indices in bins {
        if indices.is_empty() { continue; }
        source.clear();
        for index in &mut indices {
            let original = *index as usize;
            if remap[original] == u32::MAX {
                remap[original] = source.len() as u32;
                source.push(original);
            }
            *index = remap[original];
        }
        let mut chunk = Mesh::new(PrimitiveTopology::TriangleList, mesh.asset_usage);
        for (attribute, values) in mesh.attributes() {
            chunk.insert_attribute(attribute.clone(), selected(values, &source));
        }
        chunk.insert_indices(Indices::U32(indices));
        chunks.push(chunk);
        for &original in &source { remap[original] = u32::MAX; }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(mesh: &Mesh) -> (usize, u64, u64) {
        let count = mesh.count_vertices();
        let mut vertices = vec![0xcbf29ce484222325u64; count];
        for (_, values) in mesh.attributes() {
            let bytes = values.get_bytes();
            let size = bytes.len() / count;
            for (hash, data) in vertices.iter_mut().zip(bytes.chunks_exact(size)) {
                for byte in data { *hash = (*hash ^ *byte as u64).wrapping_mul(0x100000001b3); }
            }
        }
        let mut result = (0, 0u64, 0u64);
        let mut indices = mesh.indices().unwrap().iter();
        while let Some(a) = indices.next() {
            let b = indices.next().unwrap(); let c = indices.next().unwrap();
            let hash = vertices[a].wrapping_mul(0x9e3779b97f4a7c15)
                ^ vertices[b].rotate_left(21) ^ vertices[c].rotate_left(43);
            result.0 += 1; result.1 = result.1.wrapping_add(hash); result.2 ^= hash;
        }
        result
    }

    #[test]
    fn chunking_preserves_the_actual_worlds_triangles_winding_and_all_vertex_fields() {
        let mesh = crate::terrain::build_terrain_mesh(saladin_sim::compose_seed(4, 0));
        let expected = digest(&mesh);
        let attributes: Vec<_> = mesh.attributes().map(|(attribute, _)| attribute.id).collect();
        let chunks = partition(mesh);
        assert!(chunks.len() > 100);
        let mut actual = (0, 0u64, 0u64);
        for chunk in chunks {
            assert_eq!(chunk.attributes().map(|(attribute, _)| attribute.id).collect::<Vec<_>>(), attributes);
            let values = digest(&chunk);
            actual.0 += values.0; actual.1 = actual.1.wrapping_add(values.1); actual.2 ^= values.2;
            let positions = chunk.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
            let low = positions.iter().fold(Vec3::splat(f32::INFINITY), |a, p| a.min(Vec3::from(*p)));
            let high = positions.iter().fold(Vec3::splat(f32::NEG_INFINITY), |a, p| a.max(Vec3::from(*p)));
            assert!(high.x - low.x <= EDGE as f32 + 2.0 && high.z - low.z <= EDGE as f32 + 2.0);
        }
        assert_eq!(actual, expected);
    }
}
