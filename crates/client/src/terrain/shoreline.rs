use bevy::prelude::*;
use saladin_sim::{Fx, V2, channels::ChannelField, surface_height};

pub const SHORE_EPSILON: f32 = 0.0005;

fn signed(value: f32) -> f32 {
    if value.abs() <= SHORE_EPSILON { 0.0 } else { value }
}

fn triangle_height([a,b,c,d]: [f32;4], u: f32, v: f32, diagonal: bool) -> f32 {
    if diagonal {
        if u >= v { a+(b-a)*u+(c-b)*v } else { a+(d-a)*v+(c-d)*u }
    } else if u+v <= 1.0 { a+(b-a)*u+(d-a)*v }
    else { c+(b-c)*(1.0-v)+(d-c)*(1.0-u) }
}

pub struct Vertex {
    pub position: Vec3,
    pub weights: Vec4,
}

pub struct Patch {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Patch {
    pub fn height(&self, point: Vec2) -> Option<f32> {
        self.height_with(point, |vertex| vertex.position.y)
    }

    pub fn height_with(&self, point: Vec2, height: impl Fn(&Vertex) -> f32) -> Option<f32> {
        self.indices.chunks_exact(3).find_map(|tri| {
            let a = self.vertices[tri[0] as usize].position;
            let b = self.vertices[tri[1] as usize].position;
            let c = self.vertices[tri[2] as usize].position;
            let ab = b.xz() - a.xz();
            let ac = c.xz() - a.xz();
            let ap = point - a.xz();
            let cross = |a: Vec2,b: Vec2| a.x as f64*b.y as f64-a.y as f64*b.x as f64;
            let area = cross(ab,ac);
            let u = cross(ap,ac) / area;
            let v = cross(ab,ap) / area;
            (u >= -0.00001 && v >= -0.00001 && u + v <= 1.00001)
                .then(|| {
                    let [a,b,c] = [tri[0],tri[1],tri[2]].map(|i| height(&self.vertices[i as usize]));
                    (a as f64 + (b as f64-a as f64)*u + (c as f64-a as f64)*v) as f32
                })
        })
    }
}

pub fn split(field: &ChannelField, gain: Fx, mut positions: [Vec3; 4], diagonal: bool) -> Option<Patch> {
    let point = |v: Vec3| V2::new(Fx::from_num(v.x), Fx::from_num(v.z));
    let signed = positions.map(|p| signed(field.water_at(point(p)).to_num::<f32>()));
    if signed.iter().all(|d| *d <= 0.0) || signed.iter().all(|d| *d > 0.0) {
        return None;
    }
    let water = positions.map(|p| surface_height(field.water_height(point(p)),gain).to_num::<f32>());
    for i in 0..4 { if signed[i] <= 0.0 { positions[i].y = water[i]; } }
    let patch = Patch {
        vertices: positions.into_iter().enumerate().map(|(i, position)| {
            let mut weights = Vec4::ZERO;
            weights[i] = 1.0;
            Vertex { position, weights }
        }).collect(),
        indices: Vec::with_capacity(18),
    };
    let cross = (signed[0] - signed[1] + signed[2] - signed[3]).abs();
    let mut resolution = 1usize;
    while cross / (4 * resolution * resolution) as f32 > 0.0005 { resolution *= 2; }
    let value = |x: usize, y: usize| {
        let u = x as f32 / resolution as f32;
        let v = y as f32 / resolution as f32;
        (signed[0] * (1.0-u) + signed[1] * u) * (1.0-v)
            + (signed[3] * (1.0-u) + signed[2] * u) * v
    };
    let mut pending = vec![(0usize, 0usize, resolution)];
    let mut leaves = Vec::new();
    while let Some((x,y,size)) = pending.pop() {
        let values = [value(x,y),value(x+size,y),value(x+size,y+size),value(x,y+size)];
        let mixed = values.iter().any(|v| *v <= 0.0) && values.iter().any(|v| *v > 0.0);
        if mixed && size > 1 {
            let half = size / 2;
            pending.extend([(x,y,half),(x+half,y,half),(x+half,y+half,half),(x,y+half,half)]);
        } else {
            leaves.push((x,y,size));
        }
    }
    let edge_roots = [(0,1),(1,2),(3,2),(0,3)].map(|(a,b)| {
        if (signed[a] <= 0.0) == (signed[b] <= 0.0) { return None; }
        let t = signed[a] / (signed[a] - signed[b]);
        let mut p = positions[a].lerp(positions[b], t);
        let u = (p.x-positions[0].x)/(positions[1].x-positions[0].x);
        let v = (p.z-positions[0].z)/(positions[3].z-positions[0].z);
        p.y = triangle_height(water,u,v,diagonal);
        Some((t,p))
    });
    let mut builder = Builder { field, water, positions, diagonal, edge_roots, patch,
        vertices: std::collections::HashMap::new(), edges: std::collections::HashMap::new() };
    for (i,p) in positions.iter().enumerate() {
        builder.vertices.insert((p.x.to_bits(),p.z.to_bits()),i as u32);
    }
    let stride = resolution + 1;
    let mut lattice = vec![None; stride * stride];
    for &(x,y,size) in &leaves {
        for (x,y) in [(x,y),(x+size,y),(x+size,y+size),(x,y+size)] {
            let i = y * stride + x;
            if lattice[i].is_none() {
                lattice[i] = Some(builder.sample(x as f32 / resolution as f32, y as f32 / resolution as f32));
            }
        }
    }
    for (x,y,size) in leaves {
        // Hanging corners are part of both incident leaf boundaries.
        let mut boundary = Vec::new();
        boundary.extend((y..y+size).filter_map(|y| lattice[y*stride+x]));
        boundary.extend((x..x+size).filter_map(|x| lattice[(y+size)*stride+x]));
        boundary.extend((y+1..=y+size).rev().filter_map(|y| lattice[y*stride+x+size]));
        boundary.extend((x+1..=x+size).rev().filter_map(|x| lattice[y*stride+x]));
        let centre = builder.sample((x as f32 + size as f32 * 0.5) / resolution as f32,
            (y as f32 + size as f32 * 0.5) / resolution as f32);
        for i in 0..boundary.len() {
            builder.clip([centre, boundary[i], boundary[(i+1)%boundary.len()]]);
        }
    }
    Some(builder.patch)
}

struct Builder<'a> {
    field: &'a ChannelField,
    water: [f32;4],
    positions: [Vec3;4],
    diagonal: bool,
    edge_roots: [Option<(f32,Vec3)>;4],
    patch: Patch,
    vertices: std::collections::HashMap<(u32,u32),u32>,
    edges: std::collections::HashMap<(u32,u32),u32>,
}

impl Builder<'_> {
    fn signed(&self, p: Vec3) -> f32 {
        signed(self.field.water_at(V2::new(Fx::from_num(p.x),Fx::from_num(p.z))).to_num())
    }

    fn water_height(&self, p: Vec3) -> f32 {
        let u = (p.x-self.positions[0].x)/(self.positions[1].x-self.positions[0].x);
        let v = (p.z-self.positions[0].z)/(self.positions[3].z-self.positions[0].z);
        triangle_height(self.water,u,v,self.diagonal)
    }

    fn insert(&mut self, vertex: Vertex) -> u32 {
        let key = (vertex.position.x.to_bits(),vertex.position.z.to_bits());
        *self.vertices.entry(key).or_insert_with(|| {
            let id = self.patch.vertices.len() as u32;
            self.patch.vertices.push(vertex);
            id
        })
    }

    fn sample(&mut self, u: f32, v: f32) -> u32 {
        let weights = Vec4::new((1.0-u)*(1.0-v),u*(1.0-v),u*v,(1.0-u)*v);
        let [a,b,c,d] = self.positions;
        let mut position = Vec3::new(a.x+(b.x-a.x)*u,0.0,a.z+(d.z-a.z)*v);
        let edge = if v == 0.0 { Some((0,u)) } else if u == 1.0 { Some((1,v)) }
            else if v == 1.0 { Some((2,u)) } else if u == 0.0 { Some((3,v)) } else { None };
        position.y = if let Some((edge,t)) = edge {
            let (lo,hi) = [(a,b),(b,c),(d,c),(a,d)][edge];
            // Neighbours may refine differently; every boundary stays on its shared shoreline polyline.
            if let Some((root,p)) = self.edge_roots[edge] {
                if t <= root && root > 0.0 { lo.y + (p.y-lo.y) * (t/root) }
                else { p.y + (hi.y-p.y) * ((t-root)/(1.0-root)).min(1.0) }
            } else { lo.y + (hi.y-lo.y)*t }
        } else if self.signed(position) <= 0.0 {
            self.water_height(position)
        } else if self.diagonal {
            if u >= v { a.y+(b.y-a.y)*u+(c.y-b.y)*v }
            else { a.y+(d.y-a.y)*v+(c.y-d.y)*u }
        } else if u+v <= 1.0 {
            a.y+(b.y-a.y)*u+(d.y-a.y)*v
        } else {
            c.y+(b.y-c.y)*(1.0-v)+(d.y-c.y)*(1.0-u)
        };
        self.insert(Vertex { position, weights })
    }

    fn crossing(&mut self, a: u32, b: u32) -> u32 {
        if self.signed(self.patch.vertices[a as usize].position) == 0.0 { return a; }
        if self.signed(self.patch.vertices[b as usize].position) == 0.0 { return b; }
        let key = (a.min(b),a.max(b));
        if let Some(&id) = self.edges.get(&key) { return id; }
        let a = &self.patch.vertices[a as usize];
        let b = &self.patch.vertices[b as usize];
        let (a,b) = if a.position.z < b.position.z || (a.position.z == b.position.z && a.position.x < b.position.x) { (a,b) } else { (b,a) };
        let edge = if a.position.z == self.positions[0].z && b.position.z == self.positions[0].z { Some(0) }
            else if a.position.x == self.positions[1].x && b.position.x == self.positions[1].x { Some(1) }
            else if a.position.z == self.positions[2].z && b.position.z == self.positions[2].z { Some(2) }
            else if a.position.x == self.positions[0].x && b.position.x == self.positions[0].x { Some(3) } else { None };
        let (position,t) = if let Some((_,p)) = edge.and_then(|edge| self.edge_roots[edge]) {
            let delta = b.position.xz()-a.position.xz();
            (p, (p.xz()-a.position.xz()).dot(delta)/delta.length_squared())
        } else {
            let (mut low,mut high) = (0.0,1.0);
            let wet = self.signed(a.position) <= 0.0;
            for _ in 0..20 {
                let t = (low+high)*0.5;
                let p = a.position.lerp(b.position,t);
                let value = self.field.water_at(V2::new(Fx::from_num(p.x),Fx::from_num(p.z)));
                if (value <= Fx::ZERO) == wet { low=t; } else { high=t; }
            }
            let t = (low+high)*0.5;
            let mut p = a.position.lerp(b.position,t);
            p.y = self.water_height(p);
            (p,t)
        };
        let weights = a.weights.lerp(b.weights,t);
        let id = self.insert(Vertex { position, weights });
        self.edges.insert(key,id);
        id
    }

    fn clip(&mut self, triangle: [u32;3]) {
        let signed = triangle.map(|i| self.signed(self.patch.vertices[i as usize].position));
        for wet in [true, false] {
            let mut polygon = Vec::with_capacity(4);
            for i in 0..3 {
                let a = triangle[i];
                let b = triangle[(i + 1) % 3];
                let inside_a = (signed[i] <= 0.0) == wet;
                let inside_b = (signed[(i+1)%3] <= 0.0) == wet;
                if inside_a { polygon.push(a); }
                if inside_a == inside_b { continue; }
                polygon.push(self.crossing(a,b));
            }
            for i in 1..polygon.len().saturating_sub(1) {
                let tri = [polygon[0], polygon[i], polygon[i + 1]];
                let [a,b,c] = tri.map(|j| self.patch.vertices[j as usize].position);
                if (b-a).cross(c-a).y > 0.0 { self.patch.indices.extend(tri); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wet_fan_vertices_share_the_water_planes_at_a_lake_junction() {
        let seed = (saladin_sim::compose_seed(1,1) & u32::MAX as u64) | (4u64 << 32);
        let field = saladin_sim::worldgrid::world_grid(seed).channels().unwrap();
        let gain = saladin_sim::seed_bias(seed).elev_gain;
        let mut tested = 0;
        let mut pinned_difference = 0.0f32;
        for y in 682..=684 { for x in 552..=554 {
            let points = [(x,y),(x+1,y),(x+1,y+1),(x,y+1)].map(|(x,y)|
                V2::new(Fx::from_num(x)*saladin_sim::fx!("0.5"),Fx::from_num(y)*saladin_sim::fx!("0.5")));
            let positions = points.map(|p| Vec3::new(p.x.to_num(),surface_height(field.visible_height(p),gain).to_num(),p.y.to_num()));
            let water = points.map(|p| surface_height(field.water_height(p),gain).to_num::<f32>());
            let mid = points[0].add(points[2]).scale(saladin_sim::fx!("0.5"));
            let diagonal = field.diagonal_at(mid);
            let Some(patch) = split(field,gain,positions,diagonal) else { continue; };
            for i in 0..4 {
                if field.water_at(points[i]) < saladin_sim::fx!("-0.001") {
                    pinned_difference = pinned_difference.max((positions[i].y-water[i]).abs());
                }
            }
            for vertex in &patch.vertices {
                let p = vertex.position;
                if field.water_at(V2::new(Fx::from_num(p.x),Fx::from_num(p.z))) >= saladin_sim::fx!("-0.001") { continue; }
                let u = (p.x-positions[0].x)*2.0;
                let v = (p.z-positions[0].z)*2.0;
                assert!((p.y-triangle_height(water,u,v,diagonal)).abs() < 0.0001,
                    "wet vertex uses a different surface at {p:?}");
                tested += 1;
            }
        }}
        assert!(pinned_difference > 0.01 && tested > 20);
    }

    #[test]
    fn curved_shores_bound_triangle_interiors_in_both_saddle_directions() {
        let seed = (saladin_sim::compose_seed(1, 1) & u32::MAX as u64) | (3u64 << 32);
        let field = saladin_sim::worldgrid::world_grid(seed).channels().unwrap();
        let gain = saladin_sim::seed_bias(seed).elev_gain;
        for (x, y, diagonal) in [(351, 535, true), (489, 385, false)] {
            let positions = [(x,y),(x+1,y),(x+1,y+1),(x,y+1)].map(|(x,y)| {
                let p = V2::new(Fx::from_num(x) * saladin_sim::fx!("0.5"), Fx::from_num(y) * saladin_sim::fx!("0.5"));
                Vec3::new(p.x.to_num(), surface_height(field.visible_height(p), gain).to_num(), p.y.to_num())
            });
            let patch = split(field, gain, positions, diagonal).unwrap();
            for triangle in patch.indices.chunks_exact(3) {
                let [a,b,c] = [triangle[0],triangle[1],triangle[2]].map(|i| patch.vertices[i as usize].position);
                assert!((b-a).cross(c-a).y > 0.0);
                let signed = |p: Vec3| field.water_at(V2::new(Fx::from_num(p.x), Fx::from_num(p.z))).to_num::<f32>();
                let wet = [a,b,c].into_iter().any(|p| signed(p) < -0.001);
                let dry = [a,b,c].into_iter().any(|p| signed(p) > 0.001);
                assert!(!(wet && dry));
                for u in 0..=10 { for v in 0..=10-u {
                    let p = a + (b-a) * (u as f32 / 10.0) + (c-a) * (v as f32 / 10.0);
                    let d = signed(p);
                    assert!(!wet || d <= 0.002, "wet face crosses dry ground at {p:?}: {d}");
                    assert!(!dry || d >= -0.002, "dry face crosses water at {p:?}: {d}");
                }}
            }
        }
    }

    #[test]
    fn adaptive_shore_edges_agree_with_neighbouring_cells() {
        let seed = (saladin_sim::compose_seed(1, 1) & u32::MAX as u64) | (3u64 << 32);
        let field = saladin_sim::worldgrid::world_grid(seed).channels().unwrap();
        let gain = saladin_sim::seed_bias(seed).elev_gain;
        let corners = |x,y| [(x,y),(x+1,y),(x+1,y+1),(x,y+1)].map(|(x,y)| {
            let p = V2::new(Fx::from_num(x) * saladin_sim::fx!("0.5"), Fx::from_num(y) * saladin_sim::fx!("0.5"));
            Vec3::new(p.x.to_num(),surface_height(field.visible_height(p),gain).to_num(),p.y.to_num())
        });
        let patch_at = |x,y| {
            let p = V2::new((Fx::from_num(x)+saladin_sim::fx!("0.5"))*saladin_sim::fx!("0.5"),
                (Fx::from_num(y)+saladin_sim::fx!("0.5"))*saladin_sim::fx!("0.5"));
            split(field,gain,corners(x,y),field.diagonal_at(p))
        };
        let mut shared = 0;
        for (x,y) in [(351,535),(489,385)] {
            let positions = corners(x,y);
            let patch = patch_at(x,y).unwrap();
            for vertex in &patch.vertices {
                assert!(vertex.position.is_finite() && vertex.weights.is_finite());
                assert!((vertex.weights.element_sum()-1.0).abs() < 0.00001);
                let reconstructed = (0..4).map(|i| positions[i].xz()*vertex.weights[i]).sum::<Vec2>();
                assert!(reconstructed.distance(vertex.position.xz()) < 0.0001);
                for (dx,dy,edge) in [(-1,0,0),(1,0,1),(0,-1,2),(0,1,3)] {
                    let p = vertex.position;
                    let on_edge = match edge {
                        0 => p.x == positions[0].x,
                        1 => p.x == positions[1].x,
                        2 => p.z == positions[0].z,
                        _ => p.z == positions[3].z,
                    };
                    if !on_edge { continue; }
                    let other = patch_at(x+dx,y+dy);
                    let height = other.as_ref().and_then(|patch| patch.height(p.xz())).unwrap_or_else(|| {
                        let (a,b) = match edge { 0 => (positions[0],positions[3]), 1 => (positions[1],positions[2]),
                            2 => (positions[0],positions[1]), _ => (positions[3],positions[2]) };
                        let t = (p.xz()-a.xz()).dot(b.xz()-a.xz())/(b.xz()-a.xz()).length_squared();
                        a.y+(b.y-a.y)*t
                    });
                    assert!((height-p.y).abs() < 0.0001,"shore edge cracked at {p:?}: neighbour {height}");
                    shared += 1;
                }
            }
        }
        assert!(shared > 30);
    }
}
