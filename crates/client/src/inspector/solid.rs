//! Geometry a ray can be tried against. What the renderer builds goes to the
//! graphics card and is forgotten, so files are read once more, when somebody
//! first points at what is drawn from them.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use crate::render::actors::structures::Posture;

/// How part of a building moves, as `structure.wesl` has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turning {
    Still,
    LeftLeaf,
    RightLeaf,
    Sails,
    Table,
}

#[derive(Clone, Debug)]
struct Part {
    turning: Turning,
    pivot: Vec3,
    triangles: Vec<[Vec3; 3]>,
}

#[derive(Clone, Debug)]
pub struct Solid {
    parts: Vec<Part>,
    pub low: Vec3,
    pub high: Vec3,
}

/// A ray in the space of the thing it is tried against, where it need not be of
/// unit length: distances along it stay those of the world.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub from: Vec3,
    pub way: Vec3,
    /// How far beside the ray something thin still counts, for every tile along
    /// it, in the space of the thing.
    pub slack: f32,
}

impl Probe {
    pub fn within(self, place: &GlobalTransform) -> Option<Probe> {
        let affine = place.affine();
        let inverse = affine.inverse();
        let size = affine.matrix3.x_axis.length().max(affine.matrix3.y_axis.length()).max(affine.matrix3.z_axis.length());
        let probe = Probe {
            from: inverse.transform_point3(self.from),
            way: inverse.transform_vector3(self.way),
            slack: self.slack / size,
        };
        (probe.from.is_finite() && probe.way.is_finite() && size > 0.0).then_some(probe)
    }

    fn turned_back(self, pivot: Vec3, turn: Quat) -> Probe {
        let back = turn.inverse();
        Probe { from: back * (self.from - pivot) + pivot, way: back * self.way, ..self }
    }

    pub fn at(&self, far: f32) -> Vec3 {
        self.from + self.way * far
    }

    /// Where an upright box is entered. One it starts in is entered at zero.
    pub fn enters(&self, low: Vec3, high: Vec3) -> Option<f32> {
        let (mut near, mut far) = (0.0_f32, f32::INFINITY);
        for axis in 0..3 {
            if self.way[axis].abs() < 1e-9 {
                if self.from[axis] < low[axis] || self.from[axis] > high[axis] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((low[axis] - self.from[axis]) / self.way[axis], (high[axis] - self.from[axis]) / self.way[axis]);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }

    /// Where a triangle is met from its front, or from either side.
    fn meets(&self, [a, b, c]: [Vec3; 3], both: bool) -> Option<f32> {
        let (ab, ac) = (b - a, c - a);
        let across = self.way.cross(ac);
        let det = ab.dot(across);
        if if both { det.abs() < 1e-12 } else { det < 1e-12 } {
            return None;
        }
        let away = self.from - a;
        let u = away.dot(across) / det;
        let up = away.cross(ab);
        let v = self.way.dot(up) / det;
        let far = ac.dot(up) / det;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far >= 0.0).then_some(far)
    }

    /// Where the ray passes a stroke from `a` to `b`, when it comes within
    /// `thick` of it, allowance made for how far off that is.
    pub fn passes(&self, a: Vec3, b: Vec3, thick: f32) -> Option<f32> {
        let along = b - a;
        let away = self.from - a;
        let (ww, wl, ll) = (self.way.length_squared(), self.way.dot(along), along.length_squared());
        let (wa, la) = (self.way.dot(away), along.dot(away));
        let det = ww * ll - wl * wl;
        let on = if det > 1e-12 { ((ww * la - wl * wa) / det).clamp(0.0, 1.0) } else { 0.0 };
        let point = a + along * on;
        let far = ((point - self.from).dot(self.way) / ww).max(0.0);
        (self.at(far).distance(point) <= thick + self.slack * far).then_some(far)
    }

    /// The first of some triangles in the way. Failing that, the first the ray
    /// passes close by: a leaf is less than a pixel wide.
    pub fn strikes(&self, triangles: impl Iterator<Item = [Vec3; 3]> + Clone, both: bool, top: f32) -> Option<f32> {
        let below = |far: &f32| self.at(*far).y <= top;
        let struck = triangles.clone().filter_map(|t| self.meets(t, both)).filter(below).min_by(f32::total_cmp);
        if struck.is_some() || self.slack <= 0.0 {
            return struck;
        }
        let edges = triangles.flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)]);
        edges.filter_map(|(a, b)| self.passes(a, b, 0.0)).filter(below).min_by(f32::total_cmp)
    }
}

impl Solid {
    /// Everything a file holds, with its nodes where they belong.
    pub fn read(bytes: &[u8]) -> Result<Solid, String> {
        let glb = gltf::Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
        let blob = glb.blob.as_deref();
        let mut parts = Vec::new();
        let mut open: Vec<(gltf::Node, Mat4)> = glb.scenes().flat_map(|scene| scene.nodes()).map(|node| (node, Mat4::IDENTITY)).collect();
        while let Some((node, over)) = open.pop() {
            let at = over * Mat4::from_cols_array_2d(&node.transform().matrix());
            open.extend(node.children().map(|child| (child, at)));
            for primitive in node.mesh().into_iter().flat_map(|mesh| mesh.primitives()) {
                let reader = primitive.reader(|buffer| match buffer.source() {
                    gltf::buffer::Source::Bin => blob,
                    gltf::buffer::Source::Uri(_) => None,
                });
                let points: Vec<Vec3> = reader.read_positions().ok_or("no positions")?.map(Vec3::from).collect();
                let order: Vec<u32> = match reader.read_indices() {
                    Some(order) => order.into_u32().collect(),
                    None => (0..points.len() as u32).collect(),
                };
                let size = extent(points.iter().copied()).map_or(Vec3::ZERO, |(low, high)| high - low);
                let corner = |i: u32| points.get(i as usize).map(|p| at.transform_point3(*p));
                let triangles = order.as_chunks::<3>().0.iter().filter_map(|[a, b, c]| Some([corner(*a)?, corner(*b)?, corner(*c)?])).collect();
                let name = node.name().unwrap_or_default();
                let turning = match name.split('.').next().unwrap_or(name) {
                    "GateLeafL" => Turning::LeftLeaf,
                    "GateLeafR" => Turning::RightLeaf,
                    // The rule by which the renderer tells a sail from a millstone.
                    "Rotor" if size.z < size.x * 0.35 => Turning::Sails,
                    "Rotor" => Turning::Table,
                    _ => Turning::Still,
                };
                parts.push(Part { turning, pivot: at.w_axis.truncate(), triangles });
            }
        }
        let corners = parts.iter().flat_map(|part| part.triangles.iter().flatten().copied());
        let (low, high) = extent(corners).ok_or("no triangles")?;
        Ok(Solid { parts, low, high })
    }

    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|part| part.triangles.len()).sum()
    }

    pub fn corners(&self) -> impl Iterator<Item = Vec3> {
        self.parts.iter().flat_map(|part| part.triangles.iter().flatten().copied())
    }

    /// `both`: drawn from both sides.
    pub fn strike(&self, probe: &Probe, posture: Option<Posture>, both: bool) -> Option<f32> {
        let top = posture.map_or(f32::INFINITY, |p| p.top);
        let hits = self.parts.iter().filter_map(|part| {
            let turn = posture.map_or(Quat::IDENTITY, |p| match part.turning {
                Turning::Still => Quat::IDENTITY,
                Turning::LeftLeaf => Quat::from_rotation_y(p.leaf),
                Turning::RightLeaf => Quat::from_rotation_y(-p.leaf),
                Turning::Sails => Quat::from_rotation_z(p.rotor),
                Turning::Table => Quat::from_rotation_y(p.rotor),
            });
            let probe = if part.turning == Turning::Still { *probe } else { probe.turned_back(part.pivot, turn) };
            probe.strikes(part.triangles.iter().copied(), both, top)
        });
        hits.min_by(f32::total_cmp)
    }
}

pub fn extent(points: impl Iterator<Item = Vec3>) -> Option<(Vec3, Vec3)> {
    points.fold(None, |box_, p| Some(box_.map_or((p, p), |(low, high): (Vec3, Vec3)| (low.min(p), high.max(p)))))
}

/// The triangles of a mesh that is still in memory.
pub fn triangles_of(mesh: &Mesh) -> Option<Vec<[Vec3; 3]>> {
    let points = mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).ok().and_then(VertexAttributeValues::as_float3)?;
    let order: Vec<usize> = mesh.try_indices().ok()?.iter().collect();
    let corner = |i: usize| points.get(i).map(|p| Vec3::from(*p));
    Some(order.as_chunks::<3>().0.iter().filter_map(|[a, b, c]| Some([corner(*a)?, corner(*b)?, corner(*c)?])).collect())
}

/// Files read so far, by their path under the asset root.
#[derive(Resource, Default)]
pub struct Solids(HashMap<String, Result<Arc<Solid>, String>>);

impl Solids {
    pub fn get(&mut self, file: &str) -> Result<Arc<Solid>, String> {
        if let Some(known) = self.0.get(file) {
            return known.clone();
        }
        let path = crate::asset_root().join(file);
        let read = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| Solid::read(&bytes));
        let read = read.map(Arc::new).map_err(|why| format!("{}: {why}", path.display()));
        self.0.insert(file.into(), read.clone());
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn down(from: Vec3, slack: f32) -> Probe {
        Probe { from, way: Vec3::NEG_Y, slack }
    }

    #[test]
    fn a_ray_meets_the_front_of_a_triangle_and_passes_through_its_back() {
        let flat = [Vec3::ZERO, Vec3::Z, Vec3::X];
        let above = down(Vec3::new(0.2, 3.0, 0.2), 0.0);
        assert_eq!(above.strikes([flat].into_iter(), false, f32::INFINITY), Some(3.0));
        let below = Probe { from: Vec3::new(0.2, -3.0, 0.2), way: Vec3::Y, slack: 0.0 };
        assert_eq!(below.strikes([flat].into_iter(), false, f32::INFINITY), None);
        assert_eq!(below.strikes([flat].into_iter(), true, f32::INFINITY), Some(3.0));
        assert_eq!(above.strikes([flat].into_iter(), false, -0.1), None, "not built that high yet");
    }

    #[test]
    fn a_thin_thing_is_met_a_little_to_one_side_of_it() {
        let flat = [Vec3::ZERO, Vec3::Z, Vec3::X];
        let beside = Vec3::new(-0.02, 2.0, 0.5);
        assert_eq!(down(beside, 0.0).strikes([flat].into_iter(), false, 9.0), None);
        assert!(down(beside, 0.015).strikes([flat].into_iter(), false, 9.0).is_some());
        assert!(down(beside, 0.005).strikes([flat].into_iter(), false, 9.0).is_none());
    }

    #[test]
    fn a_grown_thing_keeps_the_distances_of_the_world() {
        let place = GlobalTransform::from(Transform::from_xyz(5.0, 1.0, 5.0).with_scale(Vec3::splat(4.0)));
        let probe = down(Vec3::new(5.4, 11.0, 5.4), 0.0).within(&place).unwrap();
        let hit = probe.strikes([[Vec3::ZERO, Vec3::Z, Vec3::X]].into_iter(), false, 9.0).unwrap();
        assert!((hit - 10.0).abs() < 1e-4);
    }

    #[test]
    fn an_open_gate_lets_the_ray_through_where_a_shut_one_stops_it() {
        let file = std::fs::read(crate::asset_root().join("models_v2/packed/meshes/gatehouse_crusader.glb")).unwrap();
        let gate = Solid::read(&file).unwrap();
        let leaves: Vec<&Part> = gate.parts.iter().filter(|p| matches!(p.turning, Turning::LeftLeaf | Turning::RightLeaf)).collect();
        assert!(leaves.len() >= 2);
        let doors = Solid { parts: leaves.into_iter().cloned().collect(), low: gate.low, high: gate.high };
        let left = doors.parts.iter().find(|p| p.turning == Turning::LeftLeaf).unwrap();
        let (low, high) = extent(left.triangles.iter().flatten().copied()).unwrap();
        let middle = (low + high) * 0.5;
        let probe = Probe { from: middle + Vec3::Z * 9.0, way: Vec3::NEG_Z, slack: 0.0 };
        let posture = |leaf| Some(Posture { leaf, rotor: 0.0, top: f32::INFINITY });
        assert!(doors.strike(&probe, posture(0.0), true).is_some());
        assert!(doors.strike(&probe, posture(std::f32::consts::FRAC_PI_2), true).is_none());
    }
}
