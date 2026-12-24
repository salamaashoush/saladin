use crate::{Fx, V2, constants::WORLD_SIZE, fx, math::fx_sqrt};
const N: usize = WORLD_SIZE as usize;
pub const FIELD_SIZE: usize = N * 2 + 1;
const HALF: Fx = fx!("0.5");
const WADING_DEPTH: Fx = fx!("0.3");

pub(crate) struct ChannelInputs<'a> {
    pub flow: &'a [i32],
    pub discharge: &'a [Fx],
    pub active: &'a [bool],
    pub levels: &'a [Fx],
    pub ocean: &'a [bool],
    pub lake: &'a [bool],
    pub threshold: Fx,
    pub corner: &'a [Fx],
    pub elev_gain: Fx,
    pub physical_surface: bool,
}

pub(crate) struct ChannelShape {
    distance: Vec<Fx>,
    depth: Vec<Fx>,
    body: Vec<Fx>,
}

impl ChannelShape {
    pub(crate) fn sample(&self, point: V2) -> (Fx, Fx, Fx) {
        (ChannelField::sample_fine(&self.distance, point),
         ChannelField::sample_fine(&self.depth, point),
         ChannelField::sample_fine(&self.body, point))
    }
}

pub struct ChannelField {
    pub(crate) shape: Option<ChannelShape>,
    pub active: Vec<bool>,
    pub fine_h: Vec<Fx>,
    pub fine_water: Vec<Fx>,
    pub fine_deep: Vec<Fx>,
    pub water: Vec<Fx>,
    pub deep: Vec<Fx>,
    pub level: Vec<Fx>,
    pub radius: Vec<Fx>,
    pub depth: Vec<Fx>,
    pub flow_x: Vec<Fx>,
    pub flow_y: Vec<Fx>,
    pub influence: Vec<bool>,
    pub flow: Vec<i32>,
    pub center_levels: Vec<Fx>,
}
#[derive(Clone, Copy)]
struct Piece {
    a: V2,
    b: V2,
    ra: Fx,
    rb: Fx,
    ha: Fx,
    hb: Fx,
}
fn dot(a: V2, b: V2) -> Fx {
    a.x * b.x + a.y * b.y
}
fn lerp(a: Fx, b: Fx, t: Fx) -> Fx {
    a + (b - a) * t
}
fn center(i: usize) -> V2 {
    V2::new(Fx::from_num(i % N) + HALF, Fx::from_num(i / N) + HALF)
}
fn mid(a: V2, b: V2) -> V2 {
    a.add(b).scale(HALF)
}
fn deep_radius(radius: Fx) -> Fx {
    let depth = radius * fx!("0.2");
    if depth <= WADING_DEPTH {
        Fx::ZERO
    } else {
        radius * fx_sqrt(Fx::ONE - WADING_DEPTH / depth)
    }
}
impl Piece {
    fn sample(self, p: V2) -> (Fx, Fx, Fx, Fx, Fx) {
        let d = self.b.sub(self.a);
        let v = p.sub(self.a);
        let dr = self.rb - self.ra;
        let aa = d.len2() - dr * dr;
        let t = if aa > Fx::ZERO {
            ((dot(v, d) + self.ra * dr) / aa).clamp(Fx::ZERO, Fx::ONE)
        } else {
            if v.len2() - self.ra * self.ra <= p.sub(self.b).len2() - self.rb * self.rb {
                Fx::ZERO
            } else {
                Fx::ONE
            }
        };
        let radius = lerp(self.ra, self.rb, t);
        let distance = v.sub(d.scale(t)).len();
        let center_depth = radius * fx!("0.2");
        let depth = if distance < radius {
            let cross = distance / radius;
            center_depth * (Fx::ONE - cross * cross)
        } else {
            Fx::ZERO
        };
        let deep = if center_depth <= WADING_DEPTH {
            distance + (WADING_DEPTH - center_depth).max(Fx::from_bits(1))
        } else {
            distance - deep_radius(radius)
        };
        (
            distance - radius,
            deep,
            lerp(self.ha, self.hb, t),
            radius,
            depth,
        )
    }
}
fn body_distance(
    ocean: &[bool],
    lake: &[bool],
    levels: &[Fx],
    ground: &[Fx],
) -> (Vec<Fx>, Vec<Fx>) {
    let wet = |i| ocean[i] || lake[i];
    let mut distance = vec![Fx::from_num(WORLD_SIZE * 2); N * N];
    let mut surface = levels.to_vec();
    for y in 0..N {
        for x in 0..N {
            let i = y * N + x;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx >= 0 && ny >= 0 && nx < N as i32 && ny < N as i32 {
                    let j = ny as usize * N + nx as usize;
                    if wet(i) != wet(j) {
                        let level = if wet(i) { levels[i] } else { levels[j] };
                        let a = (ground[i] - level).abs();
                        let b = (ground[j] - level).abs();
                        let d = if a + b > Fx::ZERO { a / (a + b) } else { HALF };
                        if d < distance[i] {
                            distance[i] = d.max(Fx::from_bits(1));
                            surface[i] = level;
                        }
                    }
                }
            }
        }
    }
    for reverse in [false, true] {
        for at in 0..N * N {
            let i = if reverse { N * N - 1 - at } else { at };
            let x = (i % N) as i32;
            let y = (i / N) as i32;
            for (dx, dy) in if reverse {
                [(1, 0), (0, 1), (1, 1), (-1, 1)]
            } else {
                [(-1, 0), (0, -1), (-1, -1), (1, -1)]
            } {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= N as i32 || ny >= N as i32 {
                    continue;
                }
                let j = ny as usize * N + nx as usize;
                if wet(i) != wet(j) {
                    continue;
                }
                let step = if dx != 0 && dy != 0 {
                    fx!("1.4142135623")
                } else {
                    Fx::ONE
                };
                let candidate = distance[j] + step;
                if candidate < distance[i] {
                    distance[i] = candidate;
                    surface[i] = surface[j];
                }
            }
        }
    }
    for i in 0..N * N {
        if wet(i) {
            distance[i] = -distance[i]
        }
    }
    (distance, surface)
}

impl ChannelField {
    pub(crate) fn build(input: ChannelInputs<'_>) -> Self {
        let ChannelInputs {
            flow,
            discharge,
            active,
            levels,
            ocean,
            lake,
            threshold,
            corner,
            elev_gain,
            physical_surface,
        } = input;
        let mut radii: Vec<_> = discharge
            .iter()
            .map(|&q| HALF * fx_sqrt(q / threshold))
            .collect();
        for i in 0..N * N {
            if active[i] && flow[i] >= 0 {
                let j = flow[i] as usize;
                if ocean[j] || lake[j] {
                    radii[j] = radii[j].max(radii[i]);
                }
            }
        }
        let mut incoming = vec![0; N * N];
        for i in 0..N * N {
            if active[i] && flow[i] >= 0 {
                incoming[flow[i] as usize] += 1
            }
        }
        let mut previous = vec![usize::MAX; N * N];
        for i in 0..N * N {
            if active[i] && flow[i] >= 0 {
                previous[flow[i] as usize] = i;
            }
        }
        let mut nodes: Vec<_> = (0..N * N).map(center).collect();
        let mut next = nodes.clone();
        let ground = |p: V2| {
            let x = p.x.clamp(Fx::ZERO, Fx::from_num(N - 1));
            let y = p.y.clamp(Fx::ZERO, Fx::from_num(N - 1));
            let ix = x.floor().to_num::<usize>();
            let iy = y.floor().to_num::<usize>();
            let tx = x - x.floor();
            let ty = y - y.floor();
            let c = N + 1;
            lerp(
                lerp(corner[iy * c + ix], corner[iy * c + ix + 1], tx),
                lerp(corner[(iy + 1) * c + ix], corner[(iy + 1) * c + ix + 1], tx),
                ty,
            )
        };
        for _ in 0..64 {
            let mut change = Fx::ZERO;
            for i in 0..N * N {
                if !active[i] || incoming[i] != 1 || flow[i] < 0 || !active[flow[i] as usize] {
                    continue;
                }
                let j = flow[i] as usize;
                let mut p = mid(nodes[previous[i]], nodes[j]);
                let delta = p.sub(center(i));
                let distance = delta.len();
                let clearance = (radii[i] - HALF).max(Fx::ZERO);
                if distance > clearance {
                    p = center(i).add(delta.scale(clearance / distance));
                }
                if ground(p) > levels[i] + fx!("0.05") {
                    continue;
                }
                change = change.max(p.sub(nodes[i]).len2());
                next[i] = p;
            }
            std::mem::swap(&mut nodes, &mut next);
            next.copy_from_slice(&nodes);
            if change <= fx!("0.000001") {
                break;
            }
        }
        let mut pieces = Vec::new();
        for i in 0..N * N {
            if !active[i] || flow[i] < 0 {
                continue;
            }
            let j = flow[i] as usize;
            let a = nodes[i];
            let b = nodes[j];
            let boundary = mid(a, b);
            let r = lerp(radii[i], radii[j], HALF);
            let h = lerp(levels[i], levels[j], HALF);
            if incoming[i] == 0 {
                pieces.push(Piece {
                    a,
                    b: boundary,
                    ra: radii[i],
                    rb: r,
                    ha: levels[i],
                    hb: h,
                })
            }
            if active[j] && flow[j] >= 0 {
                let k = flow[j] as usize;
                let end = mid(b, nodes[k]);
                let er = lerp(radii[j], radii[k], HALF);
                let eh = lerp(levels[j], levels[k], HALF);
                let mut prev = boundary;
                let mut pr = r;
                let mut ph = h;
                for s in 1..=4 {
                    let t = Fx::from_num(s) / fx!("4");
                    let u = Fx::ONE - t;
                    let p = boundary
                        .scale(u * u)
                        .add(b.scale(fx!("2") * u * t))
                        .add(end.scale(t * t));
                    let rr = lerp(r, er, t);
                    let hh = lerp(h, eh, t);
                    pieces.push(Piece {
                        a: prev,
                        b: p,
                        ra: pr,
                        rb: rr,
                        ha: ph,
                        hb: hh,
                    });
                    prev = p;
                    pr = rr;
                    ph = hh;
                }
            } else {
                pieces.push(Piece {
                    a: boundary,
                    b,
                    ra: r,
                    rb: radii[j],
                    ha: h,
                    hb: levels[j],
                })
            }
        }
        let mut out = Self {
            shape: physical_surface.then(|| ChannelShape {
                distance: vec![Fx::from_num(WORLD_SIZE * 2); FIELD_SIZE * FIELD_SIZE],
                depth: vec![Fx::ZERO; FIELD_SIZE * FIELD_SIZE],
                body: vec![Fx::from_num(WORLD_SIZE * 2); FIELD_SIZE * FIELD_SIZE],
            }),
            active: active.to_vec(),
            fine_h: Vec::new(),
            fine_water: vec![Fx::from_num(WORLD_SIZE * 2); FIELD_SIZE * FIELD_SIZE],
            fine_deep: vec![Fx::from_num(WORLD_SIZE * 2); FIELD_SIZE * FIELD_SIZE],
            water: vec![Fx::from_num(WORLD_SIZE * 2); N * N],
            deep: vec![Fx::from_num(WORLD_SIZE * 2); N * N],
            level: levels.to_vec(),
            radius: vec![Fx::ONE; N * N],
            depth: vec![Fx::ZERO; N * N],
            flow_x: vec![Fx::ZERO; N * N],
            flow_y: vec![Fx::ZERO; N * N],
            influence: vec![false; N * N],
            flow: flow.to_vec(),
            center_levels: levels.to_vec(),
        };
        for p in pieces {
            let tangent = p.b.sub(p.a);
            let length = tangent.len();
            let direction = if length > Fx::ZERO { tangent.scale(Fx::ONE / length) } else { V2::ZERO };
            let r = p.ra.max(p.rb) * fx!("2") + fx!("2");
            let x0 = (p.a.x.min(p.b.x) - r)
                .floor()
                .to_num::<i32>()
                .clamp(0, N as i32 - 1);
            let x1 = (p.a.x.max(p.b.x) + r)
                .ceil()
                .to_num::<i32>()
                .clamp(0, N as i32 - 1);
            let y0 = (p.a.y.min(p.b.y) - r)
                .floor()
                .to_num::<i32>()
                .clamp(0, N as i32 - 1);
            let y1 = (p.a.y.max(p.b.y) + r)
                .ceil()
                .to_num::<i32>()
                .clamp(0, N as i32 - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = y as usize * N + x as usize;
                    let (water, deep, level, radius, depth) = p.sample(center(i));
                    if water < out.water[i] {
                        out.water[i] = water;
                        out.level[i] = level;
                        out.radius[i] = radius;
                        out.flow_x[i] = direction.x;
                        out.flow_y[i] = direction.y;
                    }
                    out.depth[i] = out.depth[i].max(depth);
                    out.deep[i] = out.deep[i].min(deep);
                    out.influence[i] = true;
                }
            }
            for y in y0 * 2..=(y1 * 2 + 2).min(N as i32 * 2) {
                for x in x0 * 2..=(x1 * 2 + 2).min(N as i32 * 2) {
                    let i = y as usize * FIELD_SIZE + x as usize;
                    let (water, deep, _, _, depth) =
                        p.sample(V2::new(Fx::from_num(x) * HALF, Fx::from_num(y) * HALF));
                    out.fine_water[i] = out.fine_water[i].min(water);
                    out.fine_deep[i] = out.fine_deep[i].min(deep);
                    if let Some(shape) = &mut out.shape {
                        shape.distance[i] = shape.distance[i].min(water);
                        shape.depth[i] = shape.depth[i].max(depth);
                    }
                }
            }
        }
        let ground: Vec<_> = (0..N * N)
            .map(|i| {
                let x = i % N;
                let y = i / N;
                let c = N + 1;
                (corner[y * c + x]
                    + corner[y * c + x + 1]
                    + corner[(y + 1) * c + x]
                    + corner[(y + 1) * c + x + 1])
                    / fx!("4")
            })
            .collect();
        let (bodies, body_levels) = body_distance(ocean, lake, levels, &ground);
        let body_depth: Vec<_> = (0..N * N)
            .map(|i| {
                (crate::terrain::surface_height(body_levels[i], elev_gain)
                    - crate::terrain::surface_height(ground[i], elev_gain))
                .max(Fx::ZERO)
            })
            .collect();
        let deep_body: Vec<_> = (0..N * N)
            .map(|i| ocean[i] || (lake[i] && body_depth[i] > WADING_DEPTH))
            .collect();
        let clearance: Vec<_> = (0..N * N)
            .map(|i| {
                if ocean[i] {
                    -Fx::ONE
                } else if lake[i] {
                    WADING_DEPTH - body_depth[i]
                } else {
                    bodies[i].max(Fx::from_bits(1))
                }
            })
            .collect();
        let (body_barrier, _) = body_distance(
            &vec![false; N * N],
            &deep_body,
            &vec![Fx::ZERO; N * N],
            &clearance,
        );
        for y in 0..FIELD_SIZE {
            for x in 0..FIELD_SIZE {
                let i = y * FIELD_SIZE + x;
                let p = V2::new(Fx::from_num(x) * HALF, Fx::from_num(y) * HALF);
                let body = out.sample(&bodies, p);
                out.fine_water[i] = out.fine_water[i].min(body);
                if let Some(shape) = &mut out.shape { shape.body[i] = body; }
                out.fine_deep[i] = out.fine_deep[i]
                    .min(out.sample(&body_barrier, p))
                    .max(out.fine_water[i]);
            }
        }
        for i in 0..N * N {
            if bodies[i] < out.water[i] {
                out.water[i] = bodies[i];
                out.level[i] = body_levels[i];
                out.radius[i] = Fx::ONE;
            }
            if ocean[i] || lake[i] {
                out.depth[i] = out.depth[i].max(body_depth[i]);
            }
            out.deep[i] = out.deep[i].min(body_barrier[i]).max(out.water[i]);
            out.influence[i] |= lake[i] || ocean[i] || bodies[i].abs() <= fx!("2");
            if active[i] {
                out.level[i] = levels[i];
                out.water[i] = out.water[i].min(-radii[i]);
                let r = deep_radius(radii[i]);
                if r > Fx::ZERO {
                    out.deep[i] = out.deep[i].min(-r)
                }
                out.depth[i] = out.depth[i].max(radii[i] * fx!("0.2"));
            }
            if ocean[i] || lake[i] {
                out.level[i] = levels[i];
            }
            let fine = (i / N * 2 + 1) * FIELD_SIZE + i % N * 2 + 1;
            out.fine_water[fine] = out.water[i];
            out.fine_deep[fine] = out.deep[i];
        }
        out
    }
    fn taps(p: V2) -> (usize, usize, usize, usize, Fx, Fx) {
        let x = (p.x - HALF).clamp(Fx::ZERO, Fx::from_num(N - 1));
        let y = (p.y - HALF).clamp(Fx::ZERO, Fx::from_num(N - 1));
        let ix = x.floor().to_num::<usize>();
        let iy = y.floor().to_num::<usize>();
        let jx = (ix + 1).min(N - 1);
        let jy = (iy + 1).min(N - 1);
        (
            iy * N + ix,
            iy * N + jx,
            jy * N + ix,
            jy * N + jx,
            x - x.floor(),
            y - y.floor(),
        )
    }
    pub fn sample(&self, values: &[Fx], p: V2) -> Fx {
        let (a, b, c, d, x, y) = Self::taps(p);
        lerp(
            lerp(values[a], values[b], x),
            lerp(values[c], values[d], x),
            y,
        )
    }
    fn sample_fine(values: &[Fx], p: V2) -> Fx {
        let x = (p.x * fx!("2")).clamp(Fx::ZERO, Fx::from_num(FIELD_SIZE - 1));
        let y = (p.y * fx!("2")).clamp(Fx::ZERO, Fx::from_num(FIELD_SIZE - 1));
        let ix = x.floor().to_num::<usize>();
        let iy = y.floor().to_num::<usize>();
        let jx = (ix + 1).min(FIELD_SIZE - 1);
        let jy = (iy + 1).min(FIELD_SIZE - 1);
        lerp(
            lerp(
                values[iy * FIELD_SIZE + ix],
                values[iy * FIELD_SIZE + jx],
                x - x.floor(),
            ),
            lerp(
                values[jy * FIELD_SIZE + ix],
                values[jy * FIELD_SIZE + jx],
                x - x.floor(),
            ),
            y - y.floor(),
        )
    }
    pub fn water_at(&self, p: V2) -> Fx {
        Self::sample_fine(&self.fine_water, p)
    }
    pub fn deep_value(&self, p: V2) -> Fx {
        Self::sample_fine(&self.fine_deep, p)
    }
    pub fn diagonal_at(&self, p: V2) -> bool {
        let (a, b, c, d, _, _) = Self::taps(p);
        if self.flow[a] == d as i32 || self.flow[d] == a as i32 {
            true
        } else if self.flow[b] == c as i32 || self.flow[c] == b as i32 {
            false
        } else {
            (a / N + a % N) % 2 == 0
        }
    }
    fn triangle(h: [Fx; 4], x: Fx, y: Fx, diagonal: bool) -> Fx {
        crate::surface::interpolate_quad(h,x,y,diagonal)
    }
    pub fn water_height(&self, p: V2) -> Fx {
        let (a, b, c, d, x, y) = Self::taps(p);
        Self::triangle(
            [self.level[a], self.level[b], self.level[c], self.level[d]],
            x,
            y,
            self.diagonal_at(p),
        )
    }
    pub fn affected(&self, p: V2) -> bool {
        let (a, b, c, d, _, _) = Self::taps(p);
        self.influence[a] || self.influence[b] || self.influence[c] || self.influence[d]
    }
    pub fn height(&self, p: V2, ground: Fx) -> Fx {
        if !self.affected(p) {
            return ground;
        }
        let water = self.water_at(p);
        let level = self.water_height(p);
        if water <= Fx::ZERO {
            return level;
        }
        let radius = self.sample(&self.radius, p).max(Fx::ONE);
        let t = (water / radius).clamp(Fx::ZERO, Fx::ONE);
        let t = t * t * (fx!("3") - fx!("2") * t);
        lerp(ground.min(level), ground, t)
    }
    pub fn mesh_heights(&mut self, corner: &[Fx], ocean: &[bool], lake: &[bool], levels: &[Fx]) {
        let n = N * 2 + 1;
        let c = N + 1;
        self.fine_h.reserve(n * n);
        for y in 0..n {
            for x in 0..n {
                let xx = Fx::from_num(x) * HALF;
                let yy = Fx::from_num(y) * HALF;
                let ix = (x / 2).min(N - 1);
                let iy = (y / 2).min(N - 1);
                let tx = xx - Fx::from_num(ix);
                let ty = yy - Fx::from_num(iy);
                let h = lerp(
                    lerp(corner[iy * c + ix], corner[iy * c + ix + 1], tx),
                    lerp(corner[(iy + 1) * c + ix], corner[(iy + 1) * c + ix + 1], tx),
                    ty,
                );
                let mut pinned = None;
                for dy in [-1, 0] {
                    for dx in [-1, 0] {
                        let (cx, cy) = (
                            xx.floor().to_num::<i32>() + dx,
                            yy.floor().to_num::<i32>() + dy,
                        );
                        if cx < 0 || cy < 0 || cx >= N as i32 || cy >= N as i32 {
                            continue;
                        }
                        if (x % 2 != 0 && dx < 0) || (y % 2 != 0 && dy < 0) {
                            continue;
                        }
                        let i = cy as usize * N + cx as usize;
                        if lake[i] || ocean[i] {
                            pinned = Some(pinned.map_or(levels[i], |v: Fx| v.min(levels[i])));
                        }
                    }
                }
                self.fine_h
                    .push(pinned.unwrap_or_else(|| self.height(V2::new(xx, yy), h)));
            }
        }
    }
    pub fn visible_height(&self, p: V2) -> Fx {
        let n = N * 2 + 1;
        let x = (p.x * fx!("2")).clamp(Fx::ZERO, Fx::from_num(n - 1));
        let y = (p.y * fx!("2")).clamp(Fx::ZERO, Fx::from_num(n - 1));
        let ix = x.floor().to_num::<usize>();
        let iy = y.floor().to_num::<usize>();
        let jx = (ix + 1).min(n - 1);
        let jy = (iy + 1).min(n - 1);
        let u = x - x.floor();
        let v = y - y.floor();
        let midpoint = V2::new(
            (Fx::from_num(ix) + HALF) * HALF,
            (Fx::from_num(iy) + HALF) * HALF,
        );
        Self::triangle(
            [
                self.fine_h[iy * n + ix],
                self.fine_h[iy * n + jx],
                self.fine_h[jy * n + ix],
                self.fine_h[jy * n + jx],
            ],
            u,
            v,
            self.diagonal_at(midpoint),
        )
    }
    pub fn deep_at(&self, p: V2) -> bool {
        self.affected(p) && self.deep_value(p) <= Fx::ZERO
    }
    pub fn segment_clear(&self, a: V2, b: V2, wet: bool) -> bool {
        // Each bilinear patch restricts to a quadratic along this segment.
        let delta = b.sub(a);
        let shifted_a = a.scale(fx!("2"));
        let shifted_b = b.scale(fx!("2"));
        crate::pathfinding::trace_line(&|_, _| true, shifted_a, shifted_b, |_, _, entry, exit| {
            let mid = (entry + exit) * HALF;
            let pa = a.add(delta.scale(entry));
            let pb = a.add(delta.scale(exit));
            let pm = a.add(delta.scale(mid));
            if !self.affected(pa) && !self.affected(pb) && !self.affected(pm) {
                return true;
            }
            let (fa, fm, fb) = (
                self.deep_value(pa),
                self.deep_value(pm),
                self.deep_value(pb),
            );
            let qa = fx!("2") * (fa + fb - fx!("2") * fm);
            let qb = fb - fa - qa;
            let mut low = fa.min(fb);
            let mut high = fa.max(fb);
            if (qb < Fx::ZERO && qb + fx!("2") * qa > Fx::ZERO)
                || (qb > Fx::ZERO && qb + fx!("2") * qa < Fx::ZERO)
            {
                let t = -qb / (fx!("2") * qa);
                if t > Fx::ZERO && t < Fx::ONE {
                    let f = qa * t * t + qb * t + fa;
                    low = low.min(f);
                    high = high.max(f)
                }
            }
            if wet {
                high <= Fx::ZERO
            } else {
                low > Fx::ZERO
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_shallow_channel_has_no_zero_radius_boat_domain_at_its_center() {
        let a = V2::new(fx!("1"), fx!("1"));
        let b = V2::new(fx!("2"), fx!("1"));
        let (_, deep, _, _, depth) = Piece {
            a,
            b,
            ra: Fx::ONE,
            rb: Fx::ONE,
            ha: Fx::ZERO,
            hb: Fx::ZERO,
        }
        .sample(a);
        assert!(depth < WADING_DEPTH);
        assert!(deep > Fx::ZERO);
    }
    #[test]
    fn a_lake_bank_crosses_where_its_substrate_meets_the_water_level() {
        let i = 100 * N + 100;
        let mut lake = vec![false; N * N];
        lake[i] = true;
        let ocean = vec![false; N * N];
        let levels = vec![fx!("0.5"); N * N];
        let mut ground = vec![fx!("0.7"); N * N];
        ground[i] = fx!("0.4");
        let (distance, surface) = body_distance(&ocean, &lake, &levels, &ground);
        let below = levels[i] - ground[i];
        let above = ground[i + 1] - levels[i];
        assert_eq!(distance[i], -below / (below + above));
        assert_eq!(distance[i + 1], above / (below + above));
        assert_eq!(surface[i + 1], levels[i]);
        let crossing = below / (below + above);
        assert!(lerp(distance[i], distance[i + 1], crossing).abs() <= Fx::from_bits(2));
        assert_ne!(crossing, HALF);
    }
    #[test]
    fn a_sweep_tests_the_bilinear_interior_between_valid_endpoints() {
        let mut f = ChannelField {
            shape: None,
            active: vec![],
            fine_h: vec![],
            fine_water: vec![],
            fine_deep: vec![],
            water: vec![],
            deep: vec![Fx::ONE; N * N],
            level: vec![],
            radius: vec![],
            depth: vec![],
            flow_x: vec![],
            flow_y: vec![],
            influence: vec![true; N * N],
            flow: vec![],
            center_levels: vec![],
        };
        f.deep[11 * N + 11] = -fx!("45");
        for y in 0..FIELD_SIZE {
            for x in 0..FIELD_SIZE {
                f.fine_deep.push(f.sample(
                    &f.deep,
                    V2::new(Fx::from_num(x) * HALF, Fx::from_num(y) * HALF),
                ));
            }
        }
        let a = V2::new(fx!("10.61"), fx!("10.69"));
        let b = V2::new(fx!("10.69"), fx!("10.61"));
        assert!(!f.deep_at(a) && !f.deep_at(b));
        assert!(f.deep_at(mid(a, b)));
        assert!(!f.segment_clear(a, b, false));
        for d in &mut f.fine_deep {
            *d = -*d
        }
        assert!(f.deep_at(a) && f.deep_at(b));
        assert!(!f.deep_at(mid(a, b)));
        assert!(!f.segment_clear(a, b, true));
    }
}
