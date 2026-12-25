use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use bevy::math::DMat4;
use bevy::prelude::*;

use super::shape::{Shape, Vertex};

/// Edge-collapse simplification with quadric error. Vertices only ever move
/// onto other vertices, so every surviving corner keeps authored colour,
/// weights and class.
pub fn simplify(shape: &Shape, target: usize) -> Shape {
    if shape.triangles() <= target {
        return shape.clone();
    }
    let mut points = HashMap::new();
    let mut wedges: Vec<Vec<u32>> = Vec::new();
    let point_of: Vec<u32> = shape
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let grid = (v.position * 4096.0).round().as_ivec3();
            let point = *points.entry((grid, v.bones, v.part)).or_insert_with(|| {
                wedges.push(Vec::new());
                wedges.len() as u32 - 1
            });
            wedges[point as usize].push(i as u32);
            point
        })
        .collect();
    let mut mesh = Collapser {
        shape,
        position: wedges.iter().map(|w| shape.vertices[w[0] as usize].position).collect(),
        quadric: vec![DMat4::ZERO; wedges.len()],
        faces: vec![Vec::new(); wedges.len()],
        version: vec![0; wedges.len()],
        gone: vec![false; wedges.len()],
        wedges,
        corners: Vec::with_capacity(shape.triangles()),
        alive: Vec::new(),
        point_of,
        heap: BinaryHeap::new(),
    };
    mesh.load();
    mesh.run(target);
    mesh.finish()
}

struct Candidate {
    cost: f64,
    from: u32,
    to: u32,
    versions: (u32, u32),
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Candidate {}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost).then((other.from, other.to).cmp(&(self.from, self.to)))
    }
}

struct Collapser<'a> {
    shape: &'a Shape,
    position: Vec<Vec3>,
    quadric: Vec<DMat4>,
    wedges: Vec<Vec<u32>>,
    faces: Vec<Vec<u32>>,
    version: Vec<u32>,
    gone: Vec<bool>,
    corners: Vec<[u32; 3]>,
    alive: Vec<bool>,
    point_of: Vec<u32>,
    heap: BinaryHeap<Candidate>,
}

impl Collapser<'_> {
    fn points(&self, face: u32) -> [u32; 3] {
        self.corners[face as usize].map(|v| self.point_of[v as usize])
    }

    fn plane(normal: Vec3, through: Vec3, weight: f32) -> DMat4 {
        let plane = normal.extend(-normal.dot(through)).as_dvec4();
        DMat4::from_cols(plane * plane.x, plane * plane.y, plane * plane.z, plane * plane.w) * f64::from(weight)
    }

    fn load(&mut self) {
        let mut edges: HashMap<(u32, u32), (u32, Vec3)> = HashMap::new();
        for triangle in self.shape.indices.as_chunks::<3>().0 {
            let corners = [triangle[0], triangle[1], triangle[2]];
            let points = corners.map(|v| self.point_of[v as usize]);
            if points[0] == points[1] || points[1] == points[2] || points[0] == points[2] {
                continue;
            }
            let face = self.corners.len() as u32;
            self.corners.push(corners);
            let at = points.map(|p| self.position[p as usize]);
            let cross = (at[1] - at[0]).cross(at[2] - at[0]);
            let area = cross.length() * 0.5;
            let normal = cross.normalize_or_zero();
            for k in 0..3 {
                self.faces[points[k] as usize].push(face);
                self.quadric[points[k] as usize] += Self::plane(normal, at[0], area);
                let (a, b) = (points[k], points[(k + 1) % 3]);
                edges.entry((a.min(b), a.max(b))).or_insert((0, normal)).0 += 1;
            }
        }
        self.alive = vec![true; self.corners.len()];
        for (&(a, b), &(uses, normal)) in &edges {
            if uses == 1 {
                let (from, to) = (self.position[a as usize], self.position[b as usize]);
                let along = to - from;
                let wall = along.cross(normal).normalize_or_zero();
                let border = Self::plane(wall, from, along.length_squared() * 2.0);
                self.quadric[a as usize] += border;
                self.quadric[b as usize] += border;
            }
        }
        for (a, b) in edges.into_keys() {
            self.propose(a, b);
            self.propose(b, a);
        }
    }

    fn vertex(&self, point: u32) -> &Vertex {
        &self.shape.vertices[self.wedges[point as usize][0] as usize]
    }

    /// How far the worst-served colour at `from` must change to move onto `to`.
    fn repaint(&self, from: u32, to: u32) -> f32 {
        let of = |point: u32| self.wedges[point as usize].iter().map(|&v| &self.shape.vertices[v as usize]);
        let apart = |a: &Vertex, b: &Vertex| {
            a.color.distance(b.color) + (a.livery - b.livery).abs() + f32::from(a.class != b.class) * 0.5
        };
        of(from).map(|a| of(to).map(|b| apart(a, b)).fold(f32::MAX, f32::min)).fold(0.0, f32::max)
    }

    fn propose(&mut self, from: u32, to: u32) {
        let at = self.position[to as usize].extend(1.0).as_dvec4();
        let error = at.dot((self.quadric[from as usize] + self.quadric[to as usize]) * at).max(0.0);
        let (a, b) = (self.vertex(from), self.vertex(to));
        if a.part != b.part {
            return;
        }
        let paint = self.repaint(from, to);
        let length = self.position[from as usize].distance_squared(self.position[to as usize]);
        // A bare quadric calls a flat colour seam free to erase.
        let cost = error + f64::from(length * length * paint) * 24.0 + f64::from(length) * 1e-7;
        self.heap.push(Candidate {
            cost,
            from,
            to,
            versions: (self.version[from as usize], self.version[to as usize]),
        });
    }

    fn run(&mut self, target: usize) {
        let mut remaining = self.corners.len();
        while remaining > target {
            let Some(next) = self.heap.pop() else { break };
            let (from, to) = (next.from as usize, next.to as usize);
            if self.gone[from] || self.gone[to] || next.versions != (self.version[from], self.version[to]) {
                continue;
            }
            if self.folds(next.from, next.to) {
                continue;
            }
            self.gone[from] = true;
            self.quadric[to] = self.quadric[to] + self.quadric[from];
            self.version[to] += 1;
            for face in std::mem::take(&mut self.faces[from]) {
                if !self.alive[face as usize] {
                    continue;
                }
                if self.points(face).contains(&next.to) {
                    self.alive[face as usize] = false;
                    remaining -= 1;
                    continue;
                }
                for k in 0..3 {
                    let corner = self.corners[face as usize][k];
                    if self.point_of[corner as usize] == next.from {
                        self.corners[face as usize][k] = self.closest_wedge(corner, next.to);
                    }
                }
                self.faces[to].push(face);
            }
            let mut around: Vec<u32> = self.faces[to]
                .iter()
                .filter(|&&f| self.alive[f as usize])
                .flat_map(|&f| self.points(f))
                .filter(|&p| p != next.to)
                .collect();
            around.sort_unstable();
            around.dedup();
            for point in around {
                self.propose(point, next.to);
                self.propose(next.to, point);
            }
        }
    }

    fn folds(&self, from: u32, to: u32) -> bool {
        self.faces[from as usize].iter().filter(|&&f| self.alive[f as usize]).any(|&face| {
            let points = self.points(face);
            if points.contains(&to) {
                return false;
            }
            let before = points.map(|p| self.position[p as usize]);
            let after = points.map(|p| self.position[if p == from { to } else { p } as usize]);
            let [old, new] = [before, after].map(|p| (p[1] - p[0]).cross(p[2] - p[0]));
            old.normalize_or_zero().dot(new.normalize_or_zero()) < 0.15
        })
    }

    fn closest_wedge(&self, corner: u32, point: u32) -> u32 {
        let old = self.shape.vertices[corner as usize];
        let score = |v: u32| {
            let new = self.shape.vertices[v as usize];
            new.normal.dot(old.normal) - 4.0 * new.color.distance(old.color) - f32::from(new.class != old.class)
        };
        *self.wedges[point as usize]
            .iter()
            .max_by(|&&a, &&b| score(a).total_cmp(&score(b)))
            .expect("a point is made of at least one vertex")
    }

    fn finish(self) -> Shape {
        let mut moved = HashMap::new();
        let mut out = Shape::default();
        for (corners, _) in self.corners.iter().zip(&self.alive).filter(|(_, alive)| **alive) {
            for &corner in corners {
                let index = *moved.entry(corner).or_insert_with(|| {
                    out.vertices.push(self.shape.vertices[corner as usize]);
                    out.vertices.len() as u32 - 1
                });
                out.indices.push(index);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::solid;
    use super::*;

    #[test]
    fn a_flat_sided_solid_loses_triangles_but_not_its_extent() {
        let mut tall = solid::block(Vec3::ZERO, Vec3::new(1.0, 2.0, 1.0), Vec3::ONE, 0.0);
        for step in 1..20 {
            tall = tall.sliced(step as f32 * 0.1);
        }
        let small = simplify(&tall, 14);
        assert!(small.triangles() <= 14, "{}", small.triangles());
        let ((a, b), (c, d)) = (tall.bounds(), small.bounds());
        assert!(a.distance(c) < 1e-4 && b.distance(d) < 1e-4);
    }

    #[test]
    fn a_round_solid_keeps_its_silhouette_and_its_colours() {
        let ball = |color| {
            let profile: Vec<_> = (0..=24)
                .map(|i| (i as f32 / 24.0 * std::f32::consts::PI).sin_cos())
                .map(|(s, c)| (s.max(0.0), -c))
                .collect();
            solid::turned(&profile, 32, color, 3.0)
        };
        let mut pair = ball(Vec3::X);
        pair.append(&ball(Vec3::Z).transformed(Transform::from_xyz(3.0, 0.0, 0.0)));
        let small = simplify(&pair, 160);
        assert!(small.triangles() <= 160);
        for v in &small.vertices {
            let red = v.position.x < 1.5;
            assert_eq!(v.color, if red { Vec3::X } else { Vec3::Z });
            assert!((v.position.distance(Vec3::X * if red { 0.0 } else { 3.0 }) - 1.0).abs() < 1e-3);
        }
        let (low, high) = small.bounds();
        assert!(low.x < -0.9 && high.x > 3.9 && high.y > 0.9);
    }
}
