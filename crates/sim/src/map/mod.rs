//! The ground a match is played on: immutable, shared by `Arc`, and the only way
//! gameplay may ask about terrain.

mod ascii;
mod generate;
mod types;

pub use types::*;

use crate::biomes::{biome_is_fresh_water, biome_is_water};
use crate::math::{Fnv1a, Fx, V2, dist2};
use crate::fortress::Layer;
use crate::pathfinding::{AStar, Ground, Spot, clear_straight_line};
use crate::surface::SurfaceGrid;
use crate::worldgen::Landscape;

/// Per-tile answers for one movement domain.
struct Going {
    open: Vec<bool>,
    cost: Vec<Fx>,
    region: Vec<RegionId>,
}

pub struct GameMap {
    spec: MapSpec,
    size: i32,
    tiles: Vec<TileInfo>,
    land: Going,
    sea: Going,
    main_sea: Option<RegionId>,
    buildable: Vec<bool>,
    surface: SurfaceGrid,
    /// Banks run inside tiles, so a point is tested against the surface as well.
    curved_banks: bool,
    plan: MapPlan,
    seats: Vec<Seat>,
    nodes: Vec<NodeSeed>,
    /// Drawn maps have none.
    landscape: Option<Landscape>,
    digest: u64,
}

impl GameMap {
    /// Pure and deterministic. Slow enough to belong off the render thread.
    pub fn generate(spec: MapSpec) -> GameMap {
        generate::generate(spec, None).sealed()
    }

    /// `generate` on a set number of threads. The map is the same for any.
    pub fn generate_on(spec: MapSpec, threads: usize) -> GameMap {
        generate::generate(spec, Some(threads)).sealed()
    }

    /// A hand-drawn map, one character per tile. See `ascii` for the legend.
    pub fn from_ascii(art: &str) -> GameMap {
        ascii::parse(art).sealed()
    }

    fn sealed(mut self) -> GameMap {
        let mut h = Fnv1a::default();
        h.write_u64(self.size as u64);
        for (i, t) in self.tiles.iter().enumerate() {
            h.write_u64(
                t.cover as u64
                    | (t.facet as u64) << 8
                    | u64::from(t.province) << 16
                    | u64::from(t.road) << 32
                    | u64::from(self.land.open[i]) << 33
                    | u64::from(self.sea.open[i]) << 34
                    | u64::from(self.buildable[i]) << 35,
            );
            for v in [t.slope, t.soil, t.ore, t.rain, self.land.cost[i]] {
                h.write_fx(v);
            }
        }
        let (ground, water) = self.surface.vertices();
        for v in ground.iter().chain(water) {
            h.write_fx(*v);
        }
        for s in &self.seats {
            h.write_v2(s.keep.centre());
        }
        for n in &self.nodes {
            h.write_v2(n.pos);
            h.write_u64(n.kind as u64 | (n.amount as u64) << 8 | (n.regen as u64) << 40);
        }
        for p in &self.plan.provinces {
            h.write_v2(p.anchor.centre());
        }
        for c in &self.plan.crossings {
            h.write_u64(c.kind as u64 | u64::from(c.from) << 8 | u64::from(c.to) << 24);
            h.write_v2(c.a.centre());
            h.write_v2(c.b.centre());
        }
        for (a, b) in &self.plan.borders {
            h.write_u64(u64::from(*a) | u64::from(*b) << 16);
        }
        for s in &self.plan.sites {
            h.write_u64(s.kind as u64);
            h.write_v2(s.at.centre());
        }
        for line in self.plan.roads.iter().chain(&self.plan.rivers) {
            h.write_u64(line.len() as u64);
            for t in line {
                h.write_v2(t.centre());
            }
        }
        self.digest = h.0;
        self
    }

    pub fn spec(&self) -> MapSpec {
        self.spec
    }

    /// Two peers may start together only when these agree.
    pub fn digest(&self) -> u64 {
        self.digest
    }

    pub fn size(&self) -> i32 {
        self.size
    }

    pub fn contains(&self, t: Tile) -> bool {
        t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size
    }

    pub fn index(&self, t: Tile) -> Option<usize> {
        self.contains(t).then(|| (t.ty * self.size + t.tx) as usize)
    }

    /// The tile, or the nearest one on the map.
    pub fn tile(&self, t: Tile) -> &TileInfo {
        let last = self.size - 1;
        &self.tiles[(t.ty.clamp(0, last) * self.size + t.tx.clamp(0, last)) as usize]
    }

    pub fn is_water(&self, t: Tile) -> bool {
        self.contains(t) && biome_is_water(self.tile(t).cover)
    }

    pub fn is_fresh_water(&self, t: Tile) -> bool {
        self.contains(t) && biome_is_fresh_water(self.tile(t).cover)
    }

    fn way(&self, domain: Domain) -> &Going {
        match domain {
            Domain::Land => &self.land,
            Domain::Sea => &self.sea,
        }
    }

    pub fn passable(&self, domain: Domain, t: Tile) -> bool {
        self.index(t).is_some_and(|i| self.way(domain).open[i])
    }

    pub fn point_clear(&self, domain: Domain, p: V2) -> bool {
        self.passable(domain, Tile::under(p))
            && (!self.curved_banks || self.surface.point_passable(domain, p))
    }

    pub fn segment_clear(&self, domain: Domain, a: V2, b: V2) -> bool {
        self.point_clear(domain, a)
            && self.point_clear(domain, b)
            && clear_straight_line(&|x, y| self.passable(domain, Tile::new(x, y)), a, b)
            && (!self.curved_banks || self.surface.segment_passable(domain, a, b))
    }

    /// Never below one, so the pathfinder's heuristic stays honest.
    pub fn move_cost(&self, domain: Domain, t: Tile) -> Fx {
        self.index(t).map_or(Fx::ONE, |i| self.way(domain).cost[i])
    }

    pub fn region(&self, domain: Domain, p: V2) -> Option<RegionId> {
        let id = self.way(domain).region[self.index(Tile::under(p))?];
        (id != NO_REGION).then_some(id)
    }

    pub fn connected(&self, domain: Domain, a: V2, b: V2) -> bool {
        self.region(domain, a).is_some_and(|r| self.region(domain, b) == Some(r))
    }

    pub fn main_sea(&self) -> Option<RegionId> {
        self.main_sea
    }

    pub fn buildable(&self, t: Tile) -> bool {
        self.index(t).is_some_and(|i| self.buildable[i])
    }

    pub fn ground(&self, p: V2) -> Fx {
        self.surface.sample(p).ground
    }

    pub fn water(&self, p: V2) -> Option<Fx> {
        self.surface.sample(p).water
    }

    pub fn surface(&self) -> &SurfaceGrid {
        &self.surface
    }

    pub fn plan(&self) -> &MapPlan {
        &self.plan
    }

    /// Laid out for exactly `spec().players`, in order round the City: any run
    /// of neighbours can be one team.
    pub fn seats(&self) -> &[Seat] {
        &self.seats
    }

    pub fn nodes(&self) -> &[NodeSeed] {
        &self.nodes
    }

    /// The ground as continuous fields, past the border as well.
    pub fn landscape(&self) -> Option<&Landscape> {
        self.landscape.as_ref()
    }

    /// Where men who come from `from` halt when they are sent to `p`: nobody can
    /// stand among the houses of a site, so they stop before it on their side.
    pub fn halt(&self, from: V2, p: V2) -> V2 {
        let t = Tile::under(p);
        let site = self.plan.sites.iter().find(|s| s.kind.covers(t.tx - s.at.tx, t.ty - s.at.ty));
        let Some(site) = site.filter(|_| !self.passable(Domain::Land, t)) else { return p };
        let heart = site.at.centre();
        let way = from.sub(heart);
        let long = way.len();
        if long < Fx::ONE { p } else { heart.add(way.scale(Fx::from_num(site.kind.reach() + 3) / long)) }
    }

    /// The nearest open point of `domain` to `p`, searched outward in rings.
    pub fn nearest_open(&self, domain: Domain, p: V2, radius: i32) -> Option<V2> {
        self.nearest(p, radius, |at| self.point_clear(domain, at))
    }

    /// The same for somebody at `from`, who cannot use what lies over the water.
    pub fn nearest_reachable(&self, domain: Domain, from: V2, p: V2, radius: i32) -> Option<V2> {
        let here = self.region(domain, from)?;
        self.nearest(p, radius, |at| self.region(domain, at) == Some(here) && self.point_clear(domain, at))
    }

    fn nearest(&self, p: V2, radius: i32, clear: impl Fn(V2) -> bool) -> Option<V2> {
        if clear(p) {
            return Some(p);
        }
        let home = Tile::under(p);
        for r in 0..=radius {
            let mut best: Option<(Fx, Tile)> = None;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    let t = home.step(dx, dy);
                    if clear(t.centre()) {
                        let rank = (dist2(t.centre(), p), t);
                        if best.is_none_or(|b| rank < b) {
                            best = Some(rank);
                        }
                    }
                }
            }
            if let Some((_, t)) = best {
                return Some(t.centre());
            }
        }
        None
    }

    /// Waypoints from `from` to `to`, or nothing when no way exists within
    /// `budget` expansions. `open` adds what people built on top of the ground.
    pub fn route(
        &self,
        astar: &mut AStar,
        domain: Domain,
        open: &impl Fn(Tile) -> bool,
        from: V2,
        to: V2,
        budget: usize,
    ) -> Vec<V2> {
        let way = astar.search(&Bare { map: self, domain, open }, Spot::ground(from), Spot::ground(to), budget);
        if way.whole { way.points[1..].iter().map(|p| p.at).collect() } else { Vec::new() }
    }
}

/// Ground of one domain with a say in what is built on it.
struct Bare<'a, F> {
    map: &'a GameMap,
    domain: Domain,
    open: &'a F,
}

impl<F: Fn(Tile) -> bool> Ground for Bare<'_, F> {
    fn size(&self) -> i32 {
        self.map.size
    }
    fn open(&self, t: Tile, layer: Layer) -> bool {
        layer == Layer::Ground && self.map.passable(self.domain, t) && (self.open)(t)
    }
    fn cost(&self, t: Tile, _: Layer) -> Fx {
        self.map.move_cost(self.domain, t)
    }
    fn clear(&self, a: V2, b: V2, layer: Layer) -> bool {
        clear_straight_line(&|x, y| self.open(Tile::new(x, y), layer), a, b)
            && (!self.map.curved_banks || self.map.surface.segment_passable(self.domain, a, b))
    }
    fn joined(&self, a: Tile, b: Tile, _: Layer) -> bool {
        !self.map.curved_banks || self.map.surface.segment_passable(self.domain, a.centre(), b.centre())
    }
}

/// Label four-connected open tiles. A diagonal step needs both its neighbours,
/// so this is exactly what a mover can reach.
fn label_regions(size: i32, open: &[bool]) -> Vec<RegionId> {
    let mut region = vec![NO_REGION; open.len()];
    let mut next: RegionId = 0;
    let mut queue = Vec::new();
    for start in 0..open.len() {
        if !open[start] || region[start] != NO_REGION {
            continue;
        }
        region[start] = next;
        queue.push(start as i32);
        while let Some(i) = queue.pop() {
            let (x, y) = (i % size, i / size);
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if nx < 0 || ny < 0 || nx >= size || ny >= size {
                    continue;
                }
                let j = (ny * size + nx) as usize;
                if open[j] && region[j] == NO_REGION {
                    region[j] = next;
                    queue.push(j as i32);
                }
            }
        }
        next += 1;
    }
    region
}

/// The largest region; the lower id wins a tie.
fn largest_region(region: &[RegionId]) -> Option<RegionId> {
    let mut count = std::collections::BTreeMap::new();
    for &r in region.iter().filter(|&&r| r != NO_REGION) {
        *count.entry(r).or_insert(0u32) += 1;
    }
    count.into_iter().max_by_key(|&(r, n)| (n, std::cmp::Reverse(r))).map(|(r, _)| r)
}
