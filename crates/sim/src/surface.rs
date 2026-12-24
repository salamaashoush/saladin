use crate::{Fx, V2, fx};

pub fn elevation(height: Fx, gain: Fx) -> Fx {
    let h = height - crate::terrain::SEA;
    if h < Fx::ZERO {
        h * fx!("2.5") * gain
    } else {
        (h * fx!("2.5") + h * h * fx!("5") + h * h * h * fx!("20")) * gain
    }
}

pub(crate) fn elevation_parameter(world_height: Fx, gain: Fx) -> Fx {
    if world_height <= Fx::ZERO {
        return crate::terrain::SEA + world_height / (fx!("2.5") * gain);
    }
    let (mut low, mut high) = (crate::terrain::SEA, Fx::ONE);
    while high - low > Fx::from_bits(1) {
        let middle = (low + high) * fx!("0.5");
        if elevation(middle, gain) < world_height {
            low = middle;
        } else {
            high = middle;
        }
    }
    if (elevation(low, gain) - world_height).abs() < (elevation(high, gain) - world_height).abs() {
        low
    } else {
        high
    }
}

pub(crate) struct SurfaceInputs<'a> {
    pub channels: &'a crate::channels::ChannelField,
    pub substrate: &'a [Fx],
    pub ocean: &'a [bool],
    pub lake: &'a [bool],
    pub gain: Fx,
}

pub(crate) fn interpolate_quad(h: [Fx; 4], x: Fx, y: Fx, diagonal: bool) -> Fx {
    let [a, b, c, d] = h;
    if diagonal {
        if x >= y {
            a + (b - a) * x + (d - b) * y
        } else {
            a + (c - a) * y + (d - c) * x
        }
    } else if x + y <= Fx::ONE {
        a + (b - a) * x + (c - a) * y
    } else {
        d + (b - d) * (Fx::ONE - y) + (c - d) * (Fx::ONE - x)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceSample {
    pub ground: Fx,
    pub water: Option<Fx>,
}

impl SurfaceSample {
    pub fn depth(self) -> Fx {
        self.water
            .map_or(Fx::ZERO, |height| (height - self.ground).max(Fx::ZERO))
    }
}

#[derive(Clone)]
pub struct SurfaceGrid {
    side: usize,
    spacing: Fx,
    ground: Vec<Fx>,
    water: Vec<Fx>,
    wettable: Vec<bool>,
    marine: Vec<bool>,
    diagonals: Vec<bool>,
}

impl SurfaceGrid {
    pub(crate) fn from_channels(input: SurfaceInputs<'_>) -> Self {
        let n = crate::WORLD_SIZE as usize;
        let side = n * 2 + 1;
        let coarse = n + 1;
        let shape = input.channels.shape.as_ref().expect("physical channels retain their bed profiles");
        let mut ground = Vec::with_capacity(side * side);
        let mut water = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let p = V2::new(Fx::from_num(x) * fx!("0.5"), Fx::from_num(y) * fx!("0.5"));
                let cx = (x / 2).min(n - 1);
                let cy = (y / 2).min(n - 1);
                let u = p.x - Fx::from_num(cx);
                let v = p.y - Fx::from_num(cy);
                let a = cy * coarse + cx;
                let h = interpolate_quad(
                    [
                        input.substrate[a],
                        input.substrate[a + 1],
                        input.substrate[a + coarse],
                        input.substrate[a + coarse + 1],
                    ],
                    u,
                    v,
                    input.channels.diagonal_at(p),
                );
                let natural = elevation(h, input.gain);
                let mut stage = elevation(input.channels.water_height(p), input.gain);
                let mut body_stage: Option<Fx> = None;
                for dy in [-1, 0] {
                    for dx in [-1, 0] {
                        let bx = p.x.floor().to_num::<i32>() + dx;
                        let by = p.y.floor().to_num::<i32>() + dy;
                        if bx < 0
                            || by < 0
                            || bx >= n as i32
                            || by >= n as i32
                            || (x % 2 != 0 && dx < 0)
                            || (y % 2 != 0 && dy < 0)
                        {
                            continue;
                        }
                        let j = by as usize * n + bx as usize;
                        if input.ocean[j] || input.lake[j] {
                            let level = elevation(input.channels.center_levels[j], input.gain);
                            body_stage = Some(body_stage.map_or(level, |old| old.min(level)));
                        }
                    }
                }
                if let Some(level) = body_stage {
                    stage = level;
                }
                let (distance, depth, _) = shape.sample(p);
                let bed = if distance <= Fx::ZERO {
                    natural.min(stage - depth)
                } else {
                    let width =
                        fx!("0.65") + input.channels.sample(&input.channels.radius, p) * fx!("0.2");
                    if distance <= width {
                        let t = (distance / width).clamp(Fx::ZERO, Fx::ONE);
                        natural.min(stage + (natural - stage).max(Fx::ZERO) * t * t * (fx!("3") - fx!("2") * t))
                    } else {
                        natural
                    }
                };
                ground.push(bed);
                water.push(stage);
            }
        }
        let mut wettable = Vec::with_capacity((side - 1) * (side - 1));
        let mut marine = Vec::with_capacity(wettable.capacity());
        let mut diagonals = Vec::with_capacity(wettable.capacity());
        for y in 0..side - 1 {
            for x in 0..side - 1 {
                let p = V2::new(
                    (Fx::from_num(x) + fx!("0.5")) * fx!("0.5"),
                    (Fx::from_num(y) + fx!("0.5")) * fx!("0.5"),
                );
                let support = [
                    V2::new(Fx::from_num(x) * fx!("0.5"), Fx::from_num(y) * fx!("0.5")),
                    V2::new(
                        Fx::from_num(x + 1) * fx!("0.5"),
                        Fx::from_num(y) * fx!("0.5"),
                    ),
                    V2::new(
                        Fx::from_num(x) * fx!("0.5"),
                        Fx::from_num(y + 1) * fx!("0.5"),
                    ),
                    V2::new(
                        Fx::from_num(x + 1) * fx!("0.5"),
                        Fx::from_num(y + 1) * fx!("0.5"),
                    ),
                    p,
                ];
                wettable.push(
                    support
                        .into_iter()
                        .any(|point| {
                            let (channel, _, body) = shape.sample(point);
                            channel <= Fx::ZERO || body <= Fx::ONE
                        }),
                );
                marine.push(input.ocean[crate::worldgrid::tile_index(p.x, p.y)]);
                diagonals.push(input.channels.diagonal_at(p));
            }
        }
        let mut surface = Self::new(side, fx!("0.5"), ground, water, wettable, diagonals);
        surface.marine = marine;
        surface
    }

    pub fn dimensions(&self) -> (usize, Fx) {
        (self.side, self.spacing)
    }

    pub fn vertices(&self) -> (&[Fx], &[Fx]) {
        (&self.ground, &self.water)
    }

    pub fn diagonal(&self, x: usize, y: usize) -> bool {
        self.diagonals[y * (self.side - 1) + x]
    }

    pub fn wettable(&self, x: usize, y: usize) -> bool {
        self.wettable[y * (self.side - 1) + x]
    }

    pub fn new(
        side: usize,
        spacing: Fx,
        ground: Vec<Fx>,
        water: Vec<Fx>,
        wettable: Vec<bool>,
        diagonals: Vec<bool>,
    ) -> Self {
        assert!(side >= 2 && spacing > Fx::ZERO);
        assert_eq!(ground.len(), side * side);
        assert_eq!(water.len(), side * side);
        assert_eq!(wettable.len(), (side - 1) * (side - 1));
        assert_eq!(diagonals.len(), wettable.len());
        Self {
            side,
            spacing,
            ground,
            water,
            marine: vec![false; wettable.len()],
            wettable,
            diagonals,
        }
    }

    fn cell(&self, point: V2) -> (usize, usize, Fx, Fx) {
        let extent = Fx::from_num(self.side - 1);
        let x = (point.x / self.spacing).clamp(Fx::ZERO, extent);
        let y = (point.y / self.spacing).clamp(Fx::ZERO, extent);
        let ix = x.floor().to_num::<usize>().min(self.side - 2);
        let iy = y.floor().to_num::<usize>().min(self.side - 2);
        (ix, iy, x - Fx::from_num(ix), y - Fx::from_num(iy))
    }

    fn in_cell(&self, values: &[Fx], x: usize, y: usize, u: Fx, v: Fx) -> Fx {
        let a = y * self.side + x;
        let b = a + 1;
        let c = a + self.side;
        let d = c + 1;
        let terms = if self.diagonals[y * (self.side - 1) + x] {
            if u >= v {
                [(a, Fx::ONE - u), (b, u - v), (d, v)]
            } else {
                [(a, Fx::ONE - v), (c, v - u), (d, u)]
            }
        } else if u + v <= Fx::ONE {
            [(a, Fx::ONE - u - v), (b, u), (c, v)]
        } else {
            [(b, Fx::ONE - v), (c, Fx::ONE - u), (d, u + v - Fx::ONE)]
        };
        // Round once so interpolation cannot deepen a shoal beyond its vertices.
        let sum: i128 = terms
            .into_iter()
            .map(|(i, w)| i128::from(values[i].to_bits()) * i128::from(w.to_bits()))
            .sum();
        Fx::from_bits((sum >> 32) as i64)
    }

    pub fn sample(&self, point: V2) -> SurfaceSample {
        let (x, y, u, v) = self.cell(point);
        let ground = self.in_cell(&self.ground, x, y, u, v);
        let water = self.in_cell(&self.water, x, y, u, v);
        SurfaceSample {
            ground,
            water: (self.wettable[y * (self.side - 1) + x] && water > ground).then_some(water),
        }
    }

    pub fn water_level(&self, point: V2) -> Fx {
        let (x, y, u, v) = self.cell(point);
        self.in_cell(&self.water, x, y, u, v)
    }

    fn allows_depth(&self, domain: crate::Domain, x: usize, y: usize, depth: Fx) -> bool {
        match domain {
            crate::Domain::Land => depth < fx!("0.3"),
            crate::Domain::Sea if self.marine[y * (self.side - 1) + x] => depth > Fx::ZERO,
            crate::Domain::Sea => depth >= fx!("0.3"),
        }
    }

    pub fn point_passable(&self, domain: crate::Domain, point: V2) -> bool {
        let (x, y, _, _) = self.cell(point);
        self.allows_depth(domain, x, y, self.sample(point).depth())
    }

    pub fn segment_passable(&self, domain: crate::Domain, from: V2, to: V2) -> bool {
        self.visit_segment_depths(from, to, |x, y, depth| self.allows_depth(domain, x, y, depth))
    }

    pub fn segment_depths(&self, from: V2, to: V2) -> (Fx, Fx) {
        let mut low = Fx::MAX;
        let mut high = Fx::ZERO;
        self.visit_segment_depths(from, to, |_, _, depth| {
            low = low.min(depth);
            high = high.max(depth);
            true
        });
        if low == Fx::MAX {
            let depth = self.sample(from).depth();
            (depth, depth)
        } else {
            (low, high)
        }
    }

    fn visit_segment_depths(
        &self,
        from: V2,
        to: V2,
        mut visit: impl FnMut(usize, usize, Fx) -> bool,
    ) -> bool {
        let scale = Fx::ONE / self.spacing;
        let delta = to.sub(from);
        crate::pathfinding::trace_line(
            &|_, _| true,
            from.scale(scale),
            to.scale(scale),
            |x, y, entry, exit| {
                let x = x.clamp(0, self.side as i32 - 2) as usize;
                let y = y.clamp(0, self.side as i32 - 2) as usize;
                let wettable = self.wettable[y * (self.side - 1) + x];
                let diagonal = self.diagonals[y * (self.side - 1) + x];
                let coordinates = |t| {
                    let point = from.add(delta.scale(t));
                    (
                        (point.x / self.spacing - Fx::from_num(x)).clamp(Fx::ZERO, Fx::ONE),
                        (point.y / self.spacing - Fx::from_num(y)).clamp(Fx::ZERO, Fx::ONE),
                    )
                };
                let depth = |t| {
                    if !wettable {
                        return Fx::ZERO;
                    }
                    let (u, v) = coordinates(t);
                    (self.in_cell(&self.water, x, y, u, v) - self.in_cell(&self.ground, x, y, u, v))
                        .max(Fx::ZERO)
                };
                if !visit(x, y, depth(entry)) || !visit(x, y, depth(exit)) { return false; }
                let crossing = |t| {
                    let (u, v) = coordinates(t);
                    if diagonal { u - v } else { u + v - Fx::ONE }
                };
                let a = crossing(entry);
                let b = crossing(exit);
                if (a < Fx::ZERO && b > Fx::ZERO) || (a > Fx::ZERO && b < Fx::ZERO) {
                    let crossing = entry + (exit - entry) * (a / (a - b));
                    if !visit(x, y, depth(crossing)) { return false; }
                }
                true
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(depths: [Fx; 4], diagonal: bool) -> SurfaceGrid {
        SurfaceGrid::new(
            2,
            fx!("0.5"),
            depths.map(|d| -d).to_vec(),
            vec![Fx::ZERO; 4],
            vec![true],
            vec![diagonal],
        )
    }

    #[test]
    fn shallow_endpoints_do_not_hide_a_deep_midstream_crossing() {
        let field = surface([fx!("0.1"), fx!("0.8"), fx!("0.8"), fx!("0.1")], false);
        let a = V2::ZERO;
        let b = V2::new(fx!("0.5"), fx!("0.5"));
        assert!(field.sample(a).depth() < fx!("0.3") && field.sample(b).depth() < fx!("0.3"));
        assert_eq!(field.segment_depths(a, b), (fx!("0.1"), fx!("0.8")));
        assert_eq!(field.segment_depths(b, a), field.segment_depths(a, b));
    }

    #[test]
    fn deep_endpoints_do_not_hide_a_shoal_under_a_hull() {
        let field = surface([fx!("0.8"), fx!("0.1"), fx!("0.1"), fx!("0.8")], false);
        let a = V2::ZERO;
        let b = V2::new(fx!("0.5"), fx!("0.5"));
        assert!(field.sample(a).depth() > fx!("0.3") && field.sample(b).depth() > fx!("0.3"));
        assert_eq!(field.segment_depths(a, b).0, fx!("0.1"));
    }

    #[test]
    fn marine_endpoints_do_not_bypass_a_freshwater_draft_barrier() {
        let mut field = SurfaceGrid::new(4, Fx::ONE, vec![-fx!("0.1"); 16],
            vec![Fx::ZERO; 16], vec![true; 9], vec![false; 9]);
        for y in 0..3 {
            field.marine[y * 3] = true;
            field.marine[y * 3 + 2] = true;
        }
        let a = V2::new(fx!("0.25"), fx!("1.5"));
        let b = V2::new(fx!("2.75"), fx!("1.5"));
        let freshwater = V2::new(fx!("1.5"), fx!("1.5"));
        assert!(field.point_passable(crate::Domain::Sea, a));
        assert!(field.point_passable(crate::Domain::Sea, b));
        assert!(!field.point_passable(crate::Domain::Sea, freshwater));
        assert!(field.point_passable(crate::Domain::Land, freshwater));
        assert!(!field.segment_passable(crate::Domain::Sea, a, b));
        assert!(!field.segment_passable(crate::Domain::Sea, b, a));
        for y in 0..4 {
            field.ground[y * 4 + 1] = -fx!("0.3");
            field.ground[y * 4 + 2] = -fx!("0.3");
        }
        assert!(field.point_passable(crate::Domain::Sea, freshwater));
        assert!(!field.point_passable(crate::Domain::Land, freshwater));
        assert!(field.segment_passable(crate::Domain::Sea, a, b));
        assert!(field.segment_passable(crate::Domain::Sea, b, a));
    }

    #[test]
    fn shallow_marine_water_does_not_allow_crossing_a_dry_shore_diagonal() {
        for diagonal in [false, true] {
            let depths = if diagonal {
                [-fx!("0.1"), fx!("0.1"), fx!("0.1"), -fx!("0.1")]
            } else {
                [fx!("0.1"), -fx!("0.1"), -fx!("0.1"), fx!("0.1")]
            };
            let mut field = surface(depths, diagonal);
            field.marine[0] = true;
            let a = V2::new(Fx::ZERO, if diagonal { fx!("0.5") } else { Fx::ZERO });
            let b = V2::new(fx!("0.5"), if diagonal { Fx::ZERO } else { fx!("0.5") });
            assert!(field.point_passable(crate::Domain::Sea, a));
            assert!(field.point_passable(crate::Domain::Sea, b));
            assert_eq!(field.sample(a.add(b).scale(fx!("0.5"))).water, None);
            assert!(!field.segment_passable(crate::Domain::Sea, a, b));
            assert!(!field.segment_passable(crate::Domain::Sea, b, a));
        }
    }

    #[test]
    fn water_depth_is_derived_from_the_same_planes_as_the_bed() {
        let field = surface([fx!("0.8"), fx!("0.1"), fx!("0.4"), fx!("0.2")], true);
        for x in 0..=16 {
            for y in 0..=16 {
                let p = V2::new(Fx::from_num(x) / fx!("32"), Fx::from_num(y) / fx!("32"));
                let sample = field.sample(p);
                assert_eq!(sample.water.unwrap() - sample.ground, sample.depth());
            }
        }
        let dry = SurfaceGrid::new(
            2,
            Fx::ONE,
            vec![-Fx::ONE; 4],
            vec![Fx::ONE; 4],
            vec![false],
            vec![true],
        );
        assert_eq!(dry.sample(V2::ZERO).water, None);
        assert_eq!(
            dry.segment_depths(V2::ZERO, V2::new(Fx::ONE, Fx::ONE)),
            (Fx::ZERO, Fx::ZERO)
        );
    }
}
