use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

/// Surface classes the art pipeline paints into the second UV channel.
pub mod class {
    pub const TIMBER: f32 = 1.0;
    pub const METAL: f32 = 2.0;
    pub const CLOTH: f32 = 3.0;
    pub const LEATHER: f32 = 5.0;
    pub const FOLIAGE: f32 = 7.0;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub color: Vec3,
    /// Share of the owner's colour.
    pub livery: f32,
    pub class: f32,
    pub bones: [u8; 2],
    /// Share of the first bone.
    pub weight: f32,
    /// Zero is always drawn; anything else only while the figure shows it.
    pub part: u8,
    /// Where surface patterns are anchored: the resting place in rig units,
    /// or a shield's own square.
    pub detail: Vec3,
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            color: Vec3::ONE,
            livery: 0.0,
            class: 0.0,
            bones: [0, 0],
            weight: 1.0,
            part: 0,
            detail: Vec3::ZERO,
        }
    }
}

/// Editable geometry between the loaded file and the mesh the GPU gets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Shape {
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn append(&mut self, other: &Shape) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    pub fn map(mut self, mut edit: impl FnMut(&mut Vertex)) -> Self {
        self.vertices.iter_mut().for_each(&mut edit);
        self
    }

    pub fn transformed(self, transform: Transform) -> Self {
        let mut out = self.map(|v| {
            v.position = transform.transform_point(v.position);
            v.normal = (transform.rotation * (v.normal / transform.scale)).normalize_or(Vec3::Y);
        });
        if transform.scale.element_product() < 0.0 {
            out.flip();
        }
        out
    }

    pub fn flip(&mut self) {
        for triangle in self.indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
    }

    /// Swaps left and right without turning the surface inside out.
    pub fn mirrored(self) -> Self {
        let mut out = self.map(|v| {
            v.position.x = -v.position.x;
            v.normal.x = -v.normal.x;
        });
        out.flip();
        out
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.vertices.iter().fold((Vec3::MAX, Vec3::MIN), |(low, high), v| (low.min(v.position), high.max(v.position)))
    }

    /// Cuts every triangle that crosses a horizontal plane, so a joint there
    /// has vertices to bend at.
    pub fn sliced(&self, height: f32) -> Self {
        let mut out = Shape { vertices: self.vertices.clone(), indices: Vec::with_capacity(self.indices.len()) };
        let mut cuts = std::collections::HashMap::new();
        for triangle in self.indices.as_chunks::<3>().0 {
            let side = |i: u32| self.vertices[i as usize].position.y - height;
            let above = triangle.iter().filter(|&&i| side(i) > 1e-4).count();
            let below = triangle.iter().filter(|&&i| side(i) < -1e-4).count();
            if above == 0 || below == 0 {
                out.indices.extend_from_slice(triangle);
                continue;
            }
            let mut cut = |a: u32, b: u32| {
                let key = (a.min(b), a.max(b));
                *cuts.entry(key).or_insert_with(|| {
                    let (from, to) = (self.vertices[key.0 as usize], self.vertices[key.1 as usize]);
                    let t = (height - from.position.y) / (to.position.y - from.position.y);
                    out.vertices.push(Vertex {
                        position: from.position.lerp(to.position, t),
                        normal: from.normal.lerp(to.normal, t).normalize_or(from.normal),
                        color: from.color.lerp(to.color, t),
                        livery: from.livery + (to.livery - from.livery) * t,
                        detail: from.detail.lerp(to.detail, t),
                        ..from
                    });
                    out.vertices.len() as u32 - 1
                })
            };
            let mut polygons: [Vec<u32>; 2] = [Vec::with_capacity(4), Vec::with_capacity(4)];
            for k in 0..3 {
                let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                let (da, db) = (side(a), side(b));
                if da >= -1e-4 {
                    polygons[0].push(a);
                }
                if da <= 1e-4 {
                    polygons[1].push(a);
                }
                if da * db < 0.0 && da.abs() > 1e-4 && db.abs() > 1e-4 {
                    let c = cut(a, b);
                    polygons[0].push(c);
                    polygons[1].push(c);
                }
            }
            for polygon in polygons {
                for k in 1..polygon.len().saturating_sub(1) {
                    out.indices.extend([polygon[0], polygon[k], polygon[k + 1]]);
                }
            }
        }
        out
    }

    pub fn from_mesh(mesh: &Mesh) -> Option<Self> {
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
        let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)?.as_float3()?;
        let classes = match mesh.attribute(Mesh::ATTRIBUTE_UV_1) {
            Some(VertexAttributeValues::Float32x2(uv)) => Some(uv),
            _ => None,
        };
        let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(colors)) => Some(colors),
            _ => None,
        };
        let vertices = positions
            .iter()
            .zip(normals)
            .enumerate()
            .map(|(i, (position, normal))| {
                let color = colors.map_or(Vec3::ONE, |c| Vec4::from_array(c[i]).truncate());
                Vertex {
                    position: Vec3::from_array(*position),
                    normal: Vec3::from_array(*normal),
                    color,
                    livery: f32::from(color.min_element() > 0.999),
                    class: classes.map_or(0.0, |uv| uv[i][0].round()),
                    ..default()
                }
            })
            .collect();
        let indices = match mesh.indices()? {
            Indices::U16(indices) => indices.iter().map(|&i| u32::from(i)).collect(),
            Indices::U32(indices) => indices.clone(),
        };
        Some(Self { vertices, indices })
    }

    /// The layout `actor.wesl` reads. Depth-only passes see nothing past the
    /// second UV channel, so everything that moves a vertex lives in the first
    /// two. The tangent slot carries the detail anchor.
    pub fn to_mesh(&self) -> Mesh {
        let column = |f: &dyn Fn(&Vertex) -> [f32; 2]| self.vertices.iter().map(f).collect::<Vec<_>>();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            self.vertices.iter().map(|v| v.position.to_array()).collect::<Vec<_>>(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            self.vertices.iter().map(|v| v.normal.to_array()).collect::<Vec<_>>(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            column(&|v| [f32::from(v.bones[0]) + f32::from(v.bones[1]) * 64.0, v.weight]),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, column(&|v| [v.class, f32::from(v.part)]));
        insert4(&mut mesh, Mesh::ATTRIBUTE_COLOR, self.vertices.iter().map(|v| v.color.extend(v.livery)));
        insert4(&mut mesh, Mesh::ATTRIBUTE_TANGENT, self.vertices.iter().map(|v| v.detail.extend(1.0)));
        mesh.insert_indices(Indices::U32(self.indices.clone()));
        mesh
    }
}

fn insert4(mesh: &mut Mesh, attribute: MeshVertexAttribute, values: impl Iterator<Item = Vec4>) {
    mesh.insert_attribute(attribute, values.map(|v| v.to_array()).collect::<Vec<_>>());
}

/// Small solids for things too simple to deserve a file: loads, poles, shafts.
pub mod solid {
    use super::*;

    pub fn block(low: Vec3, high: Vec3, color: Vec3, class: f32) -> Shape {
        let mut out = Shape::default();
        for axis in 0..3 {
            for end in [0.0, 1.0] {
                let mut normal = Vec3::ZERO;
                normal[axis] = end * 2.0 - 1.0;
                let base = out.vertices.len() as u32;
                for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let mut t = Vec3::ZERO;
                    t[axis] = end;
                    t[(axis + 1) % 3] = u;
                    t[(axis + 2) % 3] = v;
                    out.vertices.push(Vertex { position: low + (high - low) * t, normal, color, class, ..default() });
                }
                let face = if end > 0.5 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                out.indices.extend(face.map(|i| base + i));
            }
        }
        out
    }

    /// A surface of revolution about the y axis through `(radius, height)`.
    pub fn turned(profile: &[(f32, f32)], sides: u32, color: Vec3, class: f32) -> Shape {
        let mut out = Shape::default();
        for (i, &(radius, height)) in profile.iter().enumerate() {
            let before = profile[i.saturating_sub(1)];
            let after = profile[(i + 1).min(profile.len() - 1)];
            let slope = Vec2::new(after.1 - before.1, before.0 - after.0).normalize_or(Vec2::X);
            for side in 0..=sides {
                let (sin, cos) = (side as f32 / sides as f32 * std::f32::consts::TAU).sin_cos();
                out.vertices.push(Vertex {
                    position: Vec3::new(cos * radius, height, sin * radius),
                    normal: Vec3::new(cos * slope.x, slope.y, sin * slope.x),
                    color,
                    class,
                    ..default()
                });
            }
        }
        for ring in 0..profile.len() as u32 - 1 {
            for side in 0..sides {
                let a = ring * (sides + 1) + side;
                let b = a + sides + 1;
                out.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        out
    }

    pub fn rod(from: Vec3, to: Vec3, radius: f32, sides: u32, color: Vec3, class: f32) -> Shape {
        let along = to - from;
        let length = along.length();
        turned(&[(0.0, 0.0), (radius, 0.0), (radius, length), (0.0, length)], sides, color, class).transformed(
            Transform::from_translation(from).with_rotation(Quat::from_rotation_arc(Vec3::Y, along / length)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(shape: &Shape) -> f32 {
        shape
            .indices
            .as_chunks::<3>().0.iter()
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| shape.vertices[t[k] as usize].position);
                (b - a).cross(c - a).length() * 0.5
            })
            .sum()
    }

    fn faces_outward(shape: &Shape) -> bool {
        shape.indices.as_chunks::<3>().0.iter().all(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| shape.vertices[t[k] as usize]);
            let face = (b.position - a.position).cross(c.position - a.position);
            face.length() < 1e-9 || face.dot(a.normal + b.normal + c.normal) > 0.0
        })
    }

    #[test]
    fn a_cut_adds_vertices_on_the_plane_and_keeps_the_surface() {
        let block = solid::block(Vec3::ZERO, Vec3::new(1.0, 2.0, 1.0), Vec3::ONE, 0.0);
        let cut = block.sliced(0.7);
        assert!((area(&cut) - area(&block)).abs() < 1e-4);
        assert!(cut.vertices.iter().any(|v| (v.position.y - 0.7).abs() < 1e-5));
        assert!(faces_outward(&cut));
        for t in cut.indices.as_chunks::<3>().0 {
            let y = [0, 1, 2].map(|k| cut.vertices[t[k] as usize].position.y);
            assert!(y.iter().all(|&y| y <= 0.7001) || y.iter().all(|&y| y >= 0.6999));
        }
    }

    #[test]
    fn solids_and_mirrored_solids_face_outward() {
        let block = solid::block(Vec3::ZERO, Vec3::ONE, Vec3::ONE, 0.0);
        let rod = solid::rod(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0), 0.1, 6, Vec3::ONE, 0.0);
        for shape in [block, rod] {
            assert!(faces_outward(&shape));
            assert!(faces_outward(&shape.clone().mirrored()));
            let turned = Transform::from_rotation(Quat::from_rotation_x(1.0)).with_scale(Vec3::new(-1.0, 1.0, 2.0));
            assert!(faces_outward(&shape.transformed(turned)));
        }
    }
}
