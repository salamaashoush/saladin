//! Cheaper copies of foliage. A crown is hundreds of separate leaves, so it
//! loses leaves and grows the rest to fill the gaps; its outline survives where
//! merging vertices would melt it.

use std::collections::HashMap;

use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;

struct Pieces(Vec<u32>);

impl Pieces {
    fn root(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// Only what the plant shader reads.
pub fn trimmed(mesh: Mesh) -> Mesh {
    let mut out = Mesh::new(mesh.primitive_topology(), bevy::asset::RenderAssetUsages::default());
    for attribute in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL, Mesh::ATTRIBUTE_COLOR] {
        if let Some(values) = mesh.attribute(attribute.clone()) {
            out.insert_attribute(attribute, values.clone());
        }
    }
    if let Some(indices) = mesh.indices() {
        out.insert_indices(indices.clone());
    }
    out
}

/// Fewest leaves a crown can lose the rest around and still read as a crown.
const SPARSEST: f32 = 0.022;

/// A copy of about `budget` triangles. Anything longer than a third of the
/// plant is trunk or branch and stays whole; leaves make up the rest.
pub fn thinned(mesh: &Mesh, budget: usize) -> Mesh {
    let (Some(positions), Some(indices)) =
        (mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(VertexAttributeValues::as_float3), mesh.indices())
    else {
        return mesh.clone();
    };
    if indices.len() / 3 <= budget {
        return mesh.clone();
    }
    let indices: Vec<u32> = indices.iter().map(|i| i as u32).collect();
    let mut pieces = Pieces((0..positions.len() as u32).collect());
    let mut welded: HashMap<[u32; 3], u32> = HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        let first = *welded.entry(p.map(f32::to_bits)).or_insert(i as u32);
        pieces.join(first, i as u32);
    }
    for t in indices.chunks_exact(3) {
        pieces.join(t[0], t[1]);
        pieces.join(t[1], t[2]);
    }
    let mut bounds: HashMap<u32, (Vec3, Vec3)> = HashMap::new();
    let mut whole = (Vec3::MAX, Vec3::MIN);
    for (i, p) in positions.iter().enumerate() {
        let p = Vec3::from(*p);
        let part = bounds.entry(pieces.root(i as u32)).or_insert((Vec3::MAX, Vec3::MIN));
        *part = (part.0.min(p), part.1.max(p));
        whole = (whole.0.min(p), whole.1.max(p));
    }
    let long = (whole.1 - whole.0).max_element() * 0.33;
    let wooden = |(low, high): (Vec3, Vec3)| (high - low).max_element() > long;
    let mut wood = indices.chunks_exact(3).filter(|t| wooden(bounds[&pieces.root(t[0])])).count();
    // A tuft is nothing but long blades, and gives up some of those instead.
    let tuft = wood > budget;
    if tuft {
        wood = 0;
    }
    let share = (budget.saturating_sub(wood) as f32 / (indices.len() / 3 - wood).max(1) as f32).clamp(SPARSEST, 1.0);
    let grown = share.sqrt().recip().min(if tuft { 1.6 } else { 4.5 });
    // Golden-ratio steps through the pieces in order keep the choice even over
    // the crown, since neighbours in space are neighbours in the file.
    let mut order: Vec<u32> = bounds.keys().copied().collect();
    order.sort_unstable();
    let fate: HashMap<u32, Option<(Vec3, f32)>> = order
        .into_iter()
        .enumerate()
        .map(|(n, piece)| {
            let (low, high) = bounds[&piece];
            let fate = if !tuft && wooden((low, high)) {
                Some((Vec3::ZERO, 1.0))
            } else if (n as f32 * 0.618_034).fract() < share {
                Some(((low + high) * 0.5, grown))
            } else {
                None
            };
            (piece, fate)
        })
        .collect();

    let mut renumbered = vec![u32::MAX; positions.len()];
    let mut kept: Vec<usize> = Vec::new();
    let mut moved: Vec<[f32; 3]> = Vec::new();
    let mut faces: Vec<u32> = Vec::new();
    for t in indices.chunks_exact(3) {
        let Some((centre, scale)) = fate[&pieces.root(t[0])] else { continue };
        for i in t {
            let slot = &mut renumbered[*i as usize];
            if *slot == u32::MAX {
                *slot = kept.len() as u32;
                kept.push(*i as usize);
                moved.push((centre + (Vec3::from(positions[*i as usize]) - centre) * scale).to_array());
            }
            faces.push(*slot);
        }
    }
    let mut out = Mesh::new(mesh.primitive_topology(), mesh.asset_usage).with_inserted_indices(Indices::U32(faces));
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, moved);
    if let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, kept.iter().map(|i| normals[*i]).collect::<Vec<_>>());
    }
    if let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        out.insert_attribute(Mesh::ATTRIBUTE_COLOR, kept.iter().map(|i| colors[*i]).collect::<Vec<_>>());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::models::baked::baked;

    fn size(mesh: &Mesh) -> (usize, Vec3) {
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let low = positions.iter().fold(Vec3::MAX, |a, p| a.min(Vec3::from(*p)));
        let high = positions.iter().fold(Vec3::MIN, |a, p| a.max(Vec3::from(*p)));
        (mesh.indices().unwrap().len() / 3, high - low)
    }

    #[test]
    fn a_thinned_tree_keeps_its_outline() {
        for name in ["tree_broadleaf", "tree_conifer", "tree_olive"] {
            let full = trimmed(baked("props", name).expect("the trees are baked"));
            let thin = thinned(&full, 1000);
            let ((many, tall), (few, still_tall)) = (size(&full), size(&thin));
            assert!(few * 3 < many, "{name}: {few} of {many} triangles left");
            assert!((still_tall / tall - 1.0).abs().max_element() < 0.2, "{name}: {tall} became {still_tall}");
        }
    }
}
